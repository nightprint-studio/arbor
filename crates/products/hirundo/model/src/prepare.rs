//! From what the user wrote to what goes on the wire.
//!
//! A request in the tree is *not* what is sent: its URL has `{{baseUrl}}` in it, its auth may come from the
//! folder above, the collection adds a header, the body has `{{id}}`. [`prepare`] folds all of that, once and
//! purely, into a [`Prepared`] — a method, a URL, headers and a body, with every variable replaced. The sender
//! does nothing but send it; "copy as cURL" prints it; the preview shows it. Whatever the preview shows is
//! therefore what is sent, because it is the same value.
//!
//! Called with *no* variables the result keeps its `{{…}}`, which is how "copy as cURL, variables
//! unresolved" works.

use std::cell::RefCell;

use crate::auth::{self, Auth};
use crate::filters::{split_pair, ListStyle};
use crate::kv::{enabled_pairs, percent_encode, KeyValue};
use crate::multipart::{parts_of, FormPart};
use crate::method::Method;
use crate::request::{BodyKind, HttpRequest};
use crate::soap::{add_username_token, protocol_headers};
use crate::template::{parse, render, Piece, Rendered};
use crate::vars::ResolvedVars;

/// A param whose key starts with this is a **path variable** (`path:id`), not a query parameter: its value
/// replaces `{{id}}` in the URL. It is how a request made from a Spring `/orders/{id}` keeps the `id` as a row of its
/// own — typed, required, with a sample — instead of a variable that has to be defined somewhere.
pub const PATH_PARAM_PREFIX: &str = "path:";

/// The URL with each `{{name}}` that has a path row (`path:name`) with a value replaced by that value.
fn with_path_params(url: &str, params: &[KeyValue]) -> String {
    let mut out = url.to_string();
    for row in params.iter().filter(|r| r.enabled && !r.value.is_empty()) {
        let Some(name) = row.key.trim().strip_prefix(PATH_PARAM_PREFIX) else { continue };
        for pattern in [format!("{{{{{name}}}}}"), format!("{{{{ {name} }}}}")] {
            out = out.replace(&pattern, &row.value);
        }
    }
    out
}

/// What the levels above a request contribute, outermost first (the collection, then its folders).
#[derive(Debug, Clone, Default)]
pub struct Inherited<'a> {
    pub auth: Vec<&'a Auth>,
    pub headers: Vec<&'a [KeyValue]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    /// A multipart body, as parts the sender reads the files of and frames (the `Content-Type` and its boundary are its).
    pub multipart: Option<Vec<FormPart>>,
    /// Send and keep cookies (see [`crate::cookies`]).
    pub cookie_jar: bool,
    pub timeout_ms: u64,
    pub follow_redirects: bool,
    pub verify_tls: bool,
    /// Variables that had no value, once each. A request with any of these should not be sent.
    pub unresolved: Vec<String>,
    /// What is wrong with the expressions themselves — an unknown filter, a value that is not of its declared
    /// type. A request with any of these should not be sent either.
    pub invalid: Vec<String>,
}

fn set_header(headers: &mut Vec<(String, String)>, name: String, value: String) {
    match headers.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&name)) {
        Some(slot) => *slot = (name, value),
        None => headers.push((name, value)),
    }
}

fn has_header(headers: &[(String, String)], name: &str) -> bool {
    headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
}

/// `http://` in front of a URL that names no scheme, as every client does for `localhost:8080/x`.
fn with_scheme(url: &str) -> String {
    if url.is_empty() || url.contains("://") || url.starts_with("{{") { url.to_string() } else { format!("http://{url}") }
}

/// The rows as `(name, value)` pairs, each evaluated. A row with an optional part (`{{x?}}`) that has no value is left
/// out; a row whose name is a map (`{{filters | query}}`) becomes one pair per entry, and a value that is a list
/// (`{{ids | repeat}}`, `{{ids | indexed}}`) one pair per item.
fn expand_rows(rows: &[KeyValue], eval: &dyn Fn(&str) -> Rendered) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (key, value) in enabled_pairs(rows) {
        let (k, v) = (eval(&key), eval(&value));
        if k.omitted || v.omitted {
            continue;
        }
        if let Some((items, ListStyle::Pairs)) = &k.list {
            out.extend(items.iter().map(|item| {
                let (name, val) = split_pair(item);
                (name.to_string(), val.to_string())
            }));
            continue;
        }
        match &v.list {
            Some((items, ListStyle::Repeat)) => out.extend(items.iter().map(|item| (k.text.clone(), item.clone()))),
            Some((items, ListStyle::Indexed)) => out.extend(items.iter().enumerate().map(|(n, item)| (format!("{}[{n}]", k.text), item.clone()))),
            _ => out.push((k.text, v.text)),
        }
    }
    out
}

/// The value of a JSON property written on one line: `"note": "{{note?}}",` → `"{{note?}}"`.
fn property_value(line: &str) -> Option<&str> {
    let rest = line.trim().strip_prefix('"')?;
    let (mut escaped, mut close) = (false, None);
    for (i, c) in rest.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            close = Some(i);
            break;
        }
    }
    let after = rest[close? + 1..].trim_start().strip_prefix(':')?;
    Some(after.trim().trim_end_matches(',').trim())
}

/// Whether a JSON value is nothing but one optional expression: `{{x?}}` or `"{{x?}}"`.
fn is_optional_only(value: &str) -> bool {
    matches!(parse(value.trim().trim_matches('"')).as_slice(), [Piece::Expr { expr, .. }] if expr.optional)
}

/// A JSON body with its expressions evaluated. A property whose whole value is an optional expression without a
/// value is taken out of the object (and the comma it leaves behind with it).
fn render_json(text: &str, eval: &dyn Fn(&str) -> Rendered) -> String {
    let mut kept: Vec<String> = Vec::new();
    for line in text.lines() {
        if property_value(line).is_some_and(|v| is_optional_only(v) && eval(v.trim().trim_matches('"')).omitted) {
            if !line.trim_end().ends_with(',') {
                if let Some(previous) = kept.last_mut() {
                    *previous = previous.trim_end().trim_end_matches(',').to_string();
                }
            }
            continue;
        }
        kept.push(eval(line).text);
    }
    kept.join("\n")
}

pub fn prepare(req: &HttpRequest, inherited: &Inherited<'_>, vars: &ResolvedVars) -> Prepared {
    let unresolved = RefCell::new(Vec::<String>::new());
    let invalid = RefCell::new(Vec::<String>::new());
    // Every piece of text goes through here: a variable with no value is noted, so is a problem with an expression.
    let eval = |text: &str| -> Rendered {
        let done = render(text, vars);
        for name in &done.unresolved {
            let mut seen = unresolved.borrow_mut();
            if !seen.contains(name) {
                seen.push(name.clone());
            }
        }
        for why in &done.errors {
            let mut seen = invalid.borrow_mut();
            if !seen.contains(why) {
                seen.push(why.clone());
            }
        }
        done
    };
    let mut fill = |text: &str| -> String { eval(text).text };

    // Headers: the levels above first, so a request's own header replaces an inherited one of the same name.
    let mut headers: Vec<(String, String)> = Vec::new();
    for rows in inherited.headers.iter().copied().chain(std::iter::once(req.headers.as_slice())) {
        for (k, v) in expand_rows(rows, &eval) {
            set_header(&mut headers, k, v);
        }
    }

    // Query: the request's own params, then whatever the auth adds (an API key in the query).
    let own_params: Vec<KeyValue> = req.params.iter().filter(|r| !r.key.trim().starts_with(PATH_PARAM_PREFIX)).cloned().collect();
    let mut query: Vec<(String, String)> = expand_rows(&own_params, &eval).into_iter().map(|(k, v)| (percent_encode(&k), percent_encode(&v))).collect();

    let mut ws_security: Option<(String, String)> = None;
    let mut chain: Vec<&Auth> = inherited.auth.clone();
    chain.push(&req.auth);
    if let Some(found) = auth::effective(&chain) {
        let filled = match found {
            Auth::Bearer { token } => Auth::Bearer { token: fill(token) },
            Auth::Basic { username, password } => Auth::Basic { username: fill(username), password: fill(password) },
            Auth::ApiKey { name, value, location } => Auth::ApiKey { name: fill(name), value: fill(value), location: *location },
            Auth::WsSecurity { username, password } => {
                ws_security = Some((fill(username), fill(password)));
                Auth::NoAuth
            }
            other => other.clone(),
        };
        auth::apply(&filled, &mut headers, &mut query);
    }

    let base = with_scheme(fill(&with_path_params(req.url.trim(), &req.params)).trim());
    let url = if query.is_empty() {
        base
    } else {
        let joined = query.iter().map(|(k, v)| if v.is_empty() { k.clone() } else { format!("{k}={v}") }).collect::<Vec<_>>().join("&");
        format!("{base}{}{joined}", if base.contains('?') { '&' } else { '?' })
    };

    let mut multipart: Option<Vec<FormPart>> = None;
    let (body, content_type) = match req.body.kind {
        BodyKind::Multipart => {
            multipart = Some(parts_of(&req.body.form, &mut fill));
            (None, None)
        }
        BodyKind::Empty => (None, None),
        BodyKind::Json => (Some(render_json(&req.body.text, &eval)), Some("application/json")),
        BodyKind::Text => (Some(fill(&req.body.text)), Some("text/plain")),
        BodyKind::Xml => (Some(fill(&req.body.text)), Some("application/xml")),
        BodyKind::Soap => {
            // The protocol decides the content type (and, in 1.1, the SOAPAction header); an explicit header still wins.
            let action = fill(&req.soap.action);
            for (k, v) in protocol_headers(req.soap.version, &action) {
                if !has_header(&headers, &k) {
                    headers.push((k, v));
                }
            }
            let envelope = fill(&req.body.text);
            let envelope = match &ws_security {
                Some((user, pass)) => add_username_token(&envelope, user, pass),
                None => envelope,
            };
            (Some(envelope), None)
        }
        BodyKind::Form => {
            let pairs: Vec<String> = expand_rows(&req.body.form, &eval).into_iter().map(|(k, v)| format!("{}={}", percent_encode(&k), percent_encode(&v))).collect();
            (Some(pairs.join("&")), Some("application/x-www-form-urlencoded"))
        }
    };
    if let (Some(ct), true) = (content_type, body.is_some()) {
        if !has_header(&headers, "Content-Type") {
            headers.push(("Content-Type".into(), ct.into()));
        }
    }

    Prepared {
        method: req.method,
        url,
        headers,
        body,
        multipart,
        cookie_jar: req.settings.cookie_jar,
        timeout_ms: req.settings.timeout_ms,
        follow_redirects: req.settings.follow_redirects,
        verify_tls: req.settings.verify_tls,
        unresolved: unresolved.into_inner(),
        invalid: invalid.into_inner(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request::Body;
    use crate::vars::{resolve, VarLayer, VarScope, VarSource};

    fn vars(pairs: &[(&str, &str)]) -> ResolvedVars {
        let layer = VarLayer { source: VarSource::new(VarScope::Environment, "e"), vars: pairs.iter().map(|(k, v)| KeyValue::new(k, v)).collect() };
        resolve(&[layer], &|_, _| None)
    }

    fn req() -> HttpRequest {
        HttpRequest { name: "Lista bandi".into(), url: "{{baseUrl}}/api/bandi".into(), params: vec![KeyValue::new("stato", "APERTO"), KeyValue::new("page", "0")], ..Default::default() }
    }

    #[test]
    fn the_url_is_filled_in_and_the_params_make_its_query() {
        let p = prepare(&req(), &Inherited::default(), &vars(&[("baseUrl", "https://stg.example.it")]));
        assert_eq!(p.url, "https://stg.example.it/api/bandi?stato=APERTO&page=0");
        assert_eq!(p.method, Method::Get);
        assert!(p.unresolved.is_empty());
        assert!(p.body.is_none());
    }

    #[test]
    fn a_path_row_fills_the_url_and_is_not_a_query_parameter() {
        let mut r = req();
        r.url = "{{baseUrl}}/orders/{{id}}/lines/{{ line }}".into();
        r.params = vec![KeyValue::new("path:id", "42"), KeyValue::new("path:line", "7"), KeyValue::new("expand", "all")];
        let p = prepare(&r, &Inherited::default(), &vars(&[("baseUrl", "http://x")]));
        assert_eq!(p.url, "http://x/orders/42/lines/7?expand=all");
        assert!(p.unresolved.is_empty());
    }

    #[test]
    fn an_empty_path_row_leaves_the_variable_to_be_reported() {
        let mut r = req();
        r.url = "http://x/orders/{{id}}".into();
        r.params = vec![KeyValue::new("path:id", "")];
        let p = prepare(&r, &Inherited::default(), &vars(&[]));
        assert_eq!(p.unresolved, ["id"]);
        assert_eq!(p.url, "http://x/orders/{{id}}", "no query from the path row");
    }

    #[test]
    fn params_are_encoded_and_an_existing_query_is_extended() {
        let mut r = req();
        r.url = "http://x/a?fixed=1".into();
        r.params = vec![KeyValue::new("q", "hello world"), KeyValue { enabled: false, ..KeyValue::new("off", "1") }];
        assert_eq!(prepare(&r, &Inherited::default(), &vars(&[])).url, "http://x/a?fixed=1&q=hello%20world");
    }

    #[test]
    fn a_url_with_no_scheme_gets_http() {
        let mut r = req();
        r.url = "localhost:8080/ping".into();
        r.params.clear();
        assert_eq!(prepare(&r, &Inherited::default(), &vars(&[])).url, "http://localhost:8080/ping");
    }

    #[test]
    fn what_has_no_value_is_reported_and_left_visible() {
        let p = prepare(&req(), &Inherited::default(), &vars(&[]));
        assert_eq!(p.unresolved, ["baseUrl"]);
        assert!(p.url.starts_with("http://{{baseUrl}}") || p.url.starts_with("{{baseUrl}}"), "{}", p.url);
    }

    #[test]
    fn auth_comes_from_the_nearest_level_and_is_filled_in() {
        let coll = Auth::Bearer { token: "{{token}}".into() };
        let inherited = Inherited { auth: vec![&coll, &Auth::Inherit], headers: vec![] };
        let p = prepare(&req(), &inherited, &vars(&[("baseUrl", "http://x"), ("token", "abc")]));
        assert!(p.headers.contains(&("Authorization".to_string(), "Bearer abc".to_string())));

        let mut own = req();
        own.auth = Auth::NoAuth;
        let p = prepare(&own, &inherited, &vars(&[("baseUrl", "http://x"), ("token", "abc")]));
        assert!(!p.headers.iter().any(|(k, _)| k == "Authorization"), "the request opted out");
    }

    #[test]
    fn an_api_key_in_the_query_joins_the_query() {
        let key = Auth::ApiKey { name: "key".into(), value: "{{k}}".into(), location: crate::auth::ApiKeyIn::Query };
        let mut r = req();
        r.auth = key;
        let p = prepare(&r, &Inherited::default(), &vars(&[("baseUrl", "http://x"), ("k", "s3")]));
        assert_eq!(p.url, "http://x/api/bandi?stato=APERTO&page=0&key=s3");
    }

    #[test]
    fn a_request_header_replaces_an_inherited_one_of_the_same_name() {
        let above = vec![KeyValue::new("Accept", "text/plain"), KeyValue::new("X-Team", "bandi")];
        let inherited = Inherited { auth: vec![], headers: vec![above.as_slice()] };
        let mut r = req();
        r.headers = vec![KeyValue::new("accept", "application/json")];
        let p = prepare(&r, &inherited, &vars(&[("baseUrl", "http://x")]));
        assert_eq!(p.headers, [("accept".to_string(), "application/json".to_string()), ("X-Team".to_string(), "bandi".to_string())]);
    }

    #[test]
    fn a_json_body_sets_its_content_type_unless_the_request_did() {
        let mut r = req();
        r.method = Method::Post;
        r.body = Body { kind: BodyKind::Json, text: "{\"id\": {{id}}}".into(), form: vec![] };
        let p = prepare(&r, &Inherited::default(), &vars(&[("baseUrl", "http://x"), ("id", "42")]));
        assert_eq!(p.body.as_deref(), Some("{\"id\": 42}"));
        assert!(p.headers.contains(&("Content-Type".to_string(), "application/json".to_string())));

        r.headers = vec![KeyValue::new("content-type", "application/vnd.api+json")];
        let p = prepare(&r, &Inherited::default(), &vars(&[("baseUrl", "http://x"), ("id", "1")]));
        assert_eq!(p.headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("content-type")).count(), 1);
    }

    #[test]
    fn a_form_body_is_urlencoded() {
        let mut r = req();
        r.method = Method::Post;
        r.body = Body { kind: BodyKind::Form, text: String::new(), form: vec![KeyValue::new("user", "mario rossi"), KeyValue::new("pw", "a&b")] };
        let p = prepare(&r, &Inherited::default(), &vars(&[("baseUrl", "http://x")]));
        assert_eq!(p.body.as_deref(), Some("user=mario%20rossi&pw=a%26b"));
        assert!(p.headers.contains(&("Content-Type".to_string(), "application/x-www-form-urlencoded".to_string())));
    }

    #[test]
    fn an_optional_param_or_header_without_a_value_is_left_out() {
        let mut r = req();
        r.params = vec![KeyValue::new("status", "{{status?}}"), KeyValue::new("page", "{{page ?? 0}}"), KeyValue::new("sort", "{{sort?}}")];
        r.headers = vec![KeyValue::new("X-Trace", "{{trace?}}"), KeyValue::new("Accept", "application/json")];
        let p = prepare(&r, &Inherited::default(), &vars(&[("baseUrl", "http://x"), ("sort", "name")]));
        assert_eq!(p.url, "http://x/api/bandi?page=0&sort=name");
        assert_eq!(p.headers, [("Accept".to_string(), "application/json".to_string())]);
        assert!(p.unresolved.is_empty() && p.invalid.is_empty());
    }

    #[test]
    fn a_map_spreads_into_params_and_a_list_into_one_param_per_item() {
        let mut r = req();
        r.params = vec![KeyValue::new("{{filters | query}}", ""), KeyValue::new("id", "{{ids | repeat}}"), KeyValue::new("n", "{{ids | indexed}}")];
        let p = prepare(&r, &Inherited::default(), &vars(&[("baseUrl", "http://x"), ("filters", "{status: OPEN, page: , size: 20}"), ("ids", "1,2")]));
        assert_eq!(p.url, "http://x/api/bandi?status=OPEN&size=20&id=1&id=2&n%5B0%5D=1&n%5B1%5D=2");
    }

    #[test]
    fn a_json_property_that_is_an_optional_without_a_value_is_taken_out() {
        let mut r = req();
        r.method = Method::Post;
        r.body = Body { kind: BodyKind::Json, text: "{\n  \"customerId\": {{customerId}},\n  \"note\": \"{{note?}}\",\n  \"coupon\": \"{{coupon?}}\",\n  \"priority\": {{priority ?? 0}}\n}".into(), form: vec![] };
        let p = prepare(&r, &Inherited::default(), &vars(&[("baseUrl", "http://x"), ("customerId", "7"), ("coupon", "XMAS")]));
        assert_eq!(p.body.as_deref(), Some("{\n  \"customerId\": 7,\n  \"coupon\": \"XMAS\",\n  \"priority\": 0\n}"));

        r.body.text = "{\n  \"a\": 1,\n  \"b\": \"{{b?}}\"\n}".into();
        let p = prepare(&r, &Inherited::default(), &vars(&[("baseUrl", "http://x")]));
        assert_eq!(p.body.as_deref(), Some("{\n  \"a\": 1\n}"), "the comma before the property that went is taken with it");
    }

    #[test]
    fn a_bad_expression_is_reported_not_sent() {
        let mut r = req();
        r.params = vec![KeyValue::new("page", "{{page:int}}"), KeyValue::new("q", "{{q | nope}}")];
        let p = prepare(&r, &Inherited::default(), &vars(&[("baseUrl", "http://x"), ("page", "abc"), ("q", "x")]));
        assert_eq!(p.invalid.len(), 2, "{:?}", p.invalid);
    }

    #[test]
    fn the_request_settings_travel_with_it() {
        let mut r = req();
        r.settings.timeout_ms = 1500;
        r.settings.verify_tls = false;
        let p = prepare(&r, &Inherited::default(), &vars(&[]));
        assert_eq!((p.timeout_ms, p.follow_redirects, p.verify_tls), (1500, true, false));
    }
}
