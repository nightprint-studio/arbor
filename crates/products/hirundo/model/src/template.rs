//! Template expressions: what goes between `{{` and `}}`.
//!
//! ```text
//! {{ name }}                      a variable
//! {{ status? }}                   optional: when it has no value the whole parameter / header / line is left out
//! {{ size ?? 20 }}                with a default for when it has none (or is empty)
//! {{ page:int ?? 0 }}             typed: a value that is not an int is reported before the request is sent
//! {{ user ~ ":" ~ password }}     pieces joined with `~`
//! {{ name | trim | lower }}       filters, left to right — see [`crate::filters`]
//! {{ login.response.body.id }}    something the answer of an earlier request said
//! {{ $uuid }}                     a dynamic value
//! ```
//!
//! Parsing never fails: text that is not a well-formed expression is kept as it was written, and a problem found
//! while evaluating (an unknown filter, a value of the wrong type) is *reported* in [`Rendered::errors`] next to
//! the text it produced, so the preview can show both.

use crate::filters::{self, ListStyle, Value};
use crate::scan::{find_top, split_top, unquote};
use crate::vars::{Resolved, ResolvedVars, VarScope, VarSource};

/// How deep `{{a}}` → `{{b}}` → … is followed before giving up (a variable that refers to itself).
pub(crate) const MAX_DEPTH: u32 = 6;

#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    /// Text as written: `"abc"`, a number.
    Literal(String),
    /// A variable or dynamic value: it must have a value.
    Var(String),
    /// A filter argument: the variable of that name when there is one, else the word itself.
    Bare(String),
    /// A filter argument that is an expression of its own — `jwt(chiave | sha256("key"))`, `pad_left(5, a ~ b)`.
    Expr(Box<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub name: String,
    pub args: Vec<Term>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub terms: Vec<Term>,
    pub ty: Option<String>,
    pub optional: bool,
    pub default: Option<String>,
    pub filters: Vec<Call>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Text(String),
    /// `source` is the `{{…}}` as written; `start` its byte offset in the parsed text.
    Expr { expr: Expr, source: String, start: usize },
}

const TYPES: [&str; 11] = ["string", "text", "int", "integer", "number", "float", "bool", "boolean", "date", "datetime", "uuid"];

/// Whether `ty` (the part after `:` in `{{ x:int }}`) names a type.
pub fn is_known_type(ty: &str) -> bool {
    let ty = ty.trim();
    TYPES.contains(&ty) || (ty.starts_with("enum(") && ty.ends_with(')'))
}

fn term_of(text: &str) -> Term {
    let t = text.trim();
    if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2) || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2) {
        return Term::Literal(unquote(t));
    }
    if t.parse::<f64>().is_ok() {
        return Term::Literal(t.to_string());
    }
    Term::Var(t.to_string())
}

fn arg_of(text: &str) -> Term {
    if ["|", "~", "??"].iter().any(|op| find_top(text, op).is_some()) {
        return Term::Expr(Box::new(expr_of(text)));
    }
    match term_of(text) {
        Term::Var(name) => Term::Bare(name),
        other => other,
    }
}

fn call_of(text: &str) -> Call {
    let t = text.trim();
    match t.split_once('(') {
        Some((name, rest)) => {
            let inner = rest.trim_end().strip_suffix(')').unwrap_or(rest);
            let args = if inner.trim().is_empty() { Vec::new() } else { split_top(inner, ",").into_iter().map(arg_of).collect() };
            Call { name: name.trim().to_string(), args }
        }
        None => Call { name: t.to_string(), args: Vec::new() },
    }
}

fn expr_of(inner: &str) -> Expr {
    let mut parts = split_top(inner, "|").into_iter();
    let head = parts.next().unwrap_or("").trim();
    let filters = parts.map(call_of).collect();

    let (left, default) = match find_top(head, "??") {
        Some(at) => (head[..at].trim(), Some(unquote(head[at + 2..].trim()))),
        None => (head, None),
    };
    let (left, optional) = match left.strip_suffix('?') {
        Some(l) => (l.trim_end(), true),
        None => (left, false),
    };
    let (left, ty) = match left.rfind(':') {
        Some(at) if is_known_type(&left[at + 1..]) => (left[..at].trim_end(), Some(left[at + 1..].trim().to_string())),
        _ => (left, None),
    };
    let terms = split_top(left, "~").into_iter().map(term_of).collect();
    Expr { terms, ty, optional, default, filters }
}

/// The pieces of a text: plain text and `{{…}}` expressions, in order.
pub fn parse(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut offset = 0;
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        let inner = &after[..end];
        if start > 0 {
            out.push(Piece::Text(rest[..start].to_string()));
        }
        let source = &rest[start..start + end + 4];
        if inner.trim().is_empty() {
            out.push(Piece::Text(source.to_string()));
        } else {
            out.push(Piece::Expr { expr: expr_of(inner), source: source.to_string(), start: offset + start });
        }
        offset += start + end + 4;
        rest = &after[end + 2..];
    }
    if !rest.is_empty() {
        out.push(Piece::Text(rest.to_string()));
    }
    out
}

impl Expr {
    /// The variables the head of the expression needs (not the filter arguments).
    pub fn variables(&self) -> std::vec::IntoIter<&str> {
        let mut out = Vec::new();
        self.collect_variables(&mut out);
        out.into_iter()
    }

    /// The head's variables first, then those of filter arguments that are expressions.
    fn collect_variables<'a>(&'a self, out: &mut Vec<&'a str>) {
        for term in &self.terms {
            if let Term::Var(name) = term {
                out.push(name.as_str());
            }
        }
        for call in &self.filters {
            for arg in &call.args {
                if let Term::Expr(inner) = arg {
                    inner.collect_variables(out);
                }
            }
        }
    }
}

/// The variable names a text uses, once each, in order.
pub fn references(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for piece in parse(text) {
        if let Piece::Expr { expr, .. } = piece {
            for name in expr.variables() {
                if !names.iter().any(|n| n == name) {
                    names.push(name.to_string());
                }
            }
        }
    }
    names
}

// ── Rendering ────────────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    /// An optional expression had no value: whatever holds this text (a parameter, a header, a JSON property) is to be left out.
    pub omitted: bool,
    /// Variables that had no value, once each. Their `{{…}}` is left in the text.
    pub unresolved: Vec<String>,
    /// Things wrong with the expressions themselves: an unknown filter, a value of the wrong type.
    pub errors: Vec<String>,
    /// Set when the whole text is one expression that produced a list with a layout (`repeat`, `indexed`, `query`).
    pub list: Option<(Vec<String>, ListStyle)>,
}

#[derive(Default)]
struct Acc {
    unresolved: Vec<String>,
    errors: Vec<String>,
    omitted: bool,
    list: Option<(Vec<String>, ListStyle)>,
}

enum Outcome {
    Text(String),
    List(Vec<String>, ListStyle),
    Omit,
    Missing(String),
}

/// `text` with every `{{…}}` evaluated against `vars`.
pub fn render(text: &str, vars: &ResolvedVars) -> Rendered {
    let mut acc = Acc::default();
    let text = run(text, vars, 0, &mut acc);
    Rendered { text, omitted: acc.omitted, unresolved: acc.unresolved, errors: acc.errors, list: acc.list }
}

/// The value of one name (a variable, or a part of an earlier answer), with its own `{{…}}` filled in.
pub fn lookup_value(name: &str, vars: &ResolvedVars) -> Option<String> {
    lookup(name, vars, 0, &mut Acc::default())
}

fn run(text: &str, vars: &ResolvedVars, depth: u32, acc: &mut Acc) -> String {
    let pieces = parse(text);
    let single = pieces.len() == 1;
    let mut out = String::with_capacity(text.len());
    for piece in &pieces {
        match piece {
            Piece::Text(t) => out.push_str(t),
            Piece::Expr { expr, source, .. } => match eval(expr, vars, depth, acc) {
                Outcome::Text(s) => out.push_str(&s),
                Outcome::List(items, style) => {
                    out.push_str(&Value::List(items.clone(), style).text());
                    if single && depth == 0 && style != ListStyle::Plain {
                        acc.list = Some((items, style));
                    }
                }
                Outcome::Omit => acc.omitted = true,
                Outcome::Missing(name) => {
                    if !name.is_empty() && !acc.unresolved.contains(&name) {
                        acc.unresolved.push(name);
                    }
                    out.push_str(source);
                }
            },
        }
    }
    out
}

fn lookup(name: &str, vars: &ResolvedVars, depth: u32, acc: &mut Acc) -> Option<String> {
    if let Some(found) = vars.values.get(name) {
        return (depth < MAX_DEPTH).then(|| run(&found.value, vars, depth + 1, acc));
    }
    response_ref(vars, name)
}

/// `login.response.status`, `login.response.body`, `login.response.body.user.id`, `login.response.headers.X-Id`.
fn response_ref(vars: &ResolvedVars, name: &str) -> Option<String> {
    let (request, rest) = name.split_once(".response.")?;
    let r = vars.responses.get(request.trim())?;
    match rest {
        "status" => Some(r.status.to_string()),
        "time" => Some(r.time_ms.to_string()),
        "body" => Some(r.body.clone()),
        _ => {
            if let Some(header) = rest.strip_prefix("headers.") {
                return r.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(header)).map(|(_, v)| v.clone());
            }
            let path = rest.strip_prefix("body.").or_else(|| rest.strip_prefix("body")).unwrap_or(rest);
            crate::assertion::json_text(&r.body, path)
        }
    }
}

fn value_of(term: &Term, vars: &ResolvedVars, depth: u32, acc: &mut Acc) -> Result<String, String> {
    match term {
        Term::Literal(s) => Ok(s.clone()),
        Term::Var(name) => lookup(name, vars, depth, acc).ok_or_else(|| name.clone()),
        Term::Bare(name) => Ok(lookup(name, vars, depth, acc).unwrap_or_else(|| name.clone())),
        Term::Expr(inner) => match eval(inner, vars, depth, acc) {
            Outcome::Text(s) => Ok(s),
            Outcome::List(items, style) => Ok(Value::List(items, style).text()),
            Outcome::Omit => Ok(String::new()),
            // A variable the argument needs has no value: the whole expression is unresolved, like a missing head would be.
            Outcome::Missing(name) => {
                if !acc.unresolved.contains(&name) {
                    acc.unresolved.push(name);
                }
                Ok(String::new())
            }
        },
    }
}

fn describe(expr: &Expr) -> String {
    expr.variables().next().unwrap_or("expression").to_string()
}

fn eval(expr: &Expr, vars: &ResolvedVars, depth: u32, acc: &mut Acc) -> Outcome {
    let mut value: Result<String, String> = Ok(String::new());
    for term in &expr.terms {
        let piece = value_of(term, vars, depth, acc);
        value = match (value, piece) {
            (Ok(mut joined), Ok(p)) => {
                joined.push_str(&p);
                Ok(joined)
            }
            (Ok(_), Err(name)) => Err(name),
            (failed, _) => failed,
        };
    }
    if value.as_ref().map_or(true, |s| s.is_empty()) {
        if let Some(default) = &expr.default {
            value = Ok(default.clone());
        }
    }
    let text = match value {
        Ok(s) if !(s.is_empty() && expr.optional) => s,
        Ok(_) => return Outcome::Omit,
        Err(_) if expr.optional => return Outcome::Omit,
        Err(name) => return Outcome::Missing(name),
    };
    if let Some(ty) = &expr.ty {
        if let Err(why) = check_type(ty, &text) {
            acc.errors.push(format!("`{}`: {why}", describe(expr)));
        }
    }
    let mut current = Value::Text(text);
    for call in &expr.filters {
        let args: Vec<String> = call.args.iter().map(|a| value_of(a, vars, depth, acc).unwrap_or_default()).collect();
        let applied = match function_def(vars, &call.name).filter(|_| !filters::is_filter(&call.name)) {
            Some(def) => call_function(&call.name, def, &current, &args, vars, depth, acc),
            None => filters::apply(&call.name, &current, &args),
        };
        match applied {
            Ok(next) => current = next,
            Err(why) => acc.errors.push(why),
        }
    }
    match current {
        Value::Text(s) => Outcome::Text(s),
        Value::List(items, style) => Outcome::List(items, style),
    }
}

/// The `params = body` of a `@fn` the file defines (kept next to the variables under `fn name`).
fn function_def<'a>(vars: &'a ResolvedVars, name: &str) -> Option<&'a str> {
    vars.values.get(&format!("fn {name}")).map(|r| r.value.as_str())
}

/// A user function used as a filter: `{{ claims | bearer(key) }}` runs the body of `@fn bearer(claims, key) = …`
/// with `claims` bound to the value on the left and `key` to the argument. The body sees everything else the
/// request sees, its own parameters taking precedence.
fn call_function(name: &str, def: &str, input: &Value, args: &[String], vars: &ResolvedVars, depth: u32, acc: &mut Acc) -> Result<Value, String> {
    let (params, body) = def.split_once('=').ok_or_else(|| format!("function `{name}` is malformed"))?;
    let params: Vec<&str> = params.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
    let mut given = vec![input.text()];
    given.extend(args.iter().cloned());
    if given.len() != params.len() {
        return Err(format!("`{name}({})` takes {} value(s) (the one on the left of `|` is the first), got {}", params.join(", "), params.len(), given.len()));
    }
    if depth >= MAX_DEPTH {
        return Err(format!("function `{name}` calls itself too deep"));
    }
    let mut scope = vars.clone();
    for (param, value) in params.iter().zip(given) {
        scope.values.insert((*param).to_string(), Resolved { value, source: VarSource::new(VarScope::Runtime, "fn"), secret: false });
    }
    let body = body.trim();
    let template = if body.contains("{{") { body.to_string() } else { format!("{{{{ {body} }}}}") };
    let mut inner = Acc::default();
    let text = run(&template, &scope, depth + 1, &mut inner);
    acc.unresolved.extend(inner.unresolved.into_iter().filter(|n| !params.contains(&n.as_str())));
    acc.errors.extend(inner.errors);
    Ok(Value::Text(text))
}

fn check_type(ty: &str, value: &str) -> Result<(), String> {
    let (ty, v) = (ty.trim(), value.trim());
    let bad = |what: &str| Err(format!("`{v}` is not {what}"));
    match ty {
        "string" | "text" => Ok(()),
        "int" | "integer" => v.parse::<i64>().map(|_| ()).or_else(|_| bad("an integer")),
        "number" | "float" => v.parse::<f64>().map(|_| ()).or_else(|_| bad("a number")),
        "bool" | "boolean" => if v == "true" || v == "false" { Ok(()) } else { bad("true or false") },
        "date" => if matches!(crate::stamp::parse(v), Some(crate::stamp::Stamp::Date(_))) { Ok(()) } else { bad("a date (yyyy-mm-dd)") },
        "datetime" => if matches!(crate::stamp::parse(v), Some(crate::stamp::Stamp::Iso(_))) { Ok(()) } else { bad("a timestamp (yyyy-mm-ddThh:mm:ssZ)") },
        "uuid" => {
            let groups: Vec<&str> = v.split('-').collect();
            let shape = [8, 4, 4, 4, 12];
            if groups.len() == 5 && groups.iter().zip(shape).all(|(g, n)| g.len() == n && g.bytes().all(|b| b.is_ascii_hexdigit())) { Ok(()) } else { bad("a UUID") }
        }
        _ => match ty.strip_prefix("enum(").and_then(|r| r.strip_suffix(')')) {
            Some(options) => {
                let options: Vec<String> = split_top(options, ",").into_iter().map(unquote).collect();
                if options.iter().any(|o| o == v) { Ok(()) } else { Err(format!("`{v}` is not one of {}", options.join(", "))) }
            }
            None => Err(format!("unknown type `{ty}`")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kv::KeyValue;
    use crate::vars::{resolve, StoredResponse, VarLayer, VarScope, VarSource};

    fn vars(pairs: &[(&str, &str)]) -> ResolvedVars {
        let layer = VarLayer { source: VarSource::new(VarScope::Environment, "e"), vars: pairs.iter().map(|(k, v)| KeyValue::new(k, v)).collect() };
        resolve(&[layer], &|_, _| None)
    }

    #[test]
    fn an_optional_expression_without_a_value_asks_to_be_left_out() {
        let v = vars(&[("empty", "")]);
        for text in ["{{ nope? }}", "{{empty?}}"] {
            let r = render(text, &v);
            assert!(r.omitted, "{text}");
            assert!(r.unresolved.is_empty(), "{text}");
        }
        assert!(!render("{{nope}}", &v).omitted);
        assert_eq!(render("{{nope}}", &v).unresolved, ["nope"]);
        assert_eq!(render("{{empty}}", &v).text, "", "an empty value is a value unless the expression is optional");
    }

    #[test]
    fn a_default_stands_in_for_a_missing_or_empty_value() {
        let v = vars(&[("size", "5"), ("blank", "")]);
        assert_eq!(render("{{size ?? 20}}", &v).text, "5");
        assert_eq!(render("{{nope ?? 20}}", &v).text, "20");
        assert_eq!(render("{{blank ?? \"a b\"}}", &v).text, "a b");
        assert_eq!(render("{{nope ?? guest | upper}}", &v).text, "GUEST");
    }

    #[test]
    fn a_file_function_works_as_a_filter() {
        let v = vars(&[("fn wrap", "text, edge = edge ~ text ~ edge"), ("fn twice", "x = x | wrap(\"-\") | wrap(\"+\")"), ("name", "ab")]);
        assert_eq!(render("{{ name | wrap(\"*\") }}", &v).text, "*ab*");
        assert_eq!(render("{{ name | upper | wrap(name) }}", &v).text, "abABab");
        assert_eq!(render("{{ name | twice }}", &v).text, "+-ab-+", "a function may call another");
        let wrong = render("{{ name | wrap }}", &v);
        assert!(wrong.errors.iter().any(|e| e.contains("takes 2")), "{:?}", wrong.errors);
        let missing = render("{{ name | wrap(nope) }}", &v);
        assert_eq!(missing.unresolved, ["nope"]);
    }

    #[test]
    fn a_filter_argument_can_be_an_expression() {
        let v = vars(&[("a", "x"), ("b", "y")]);
        assert_eq!(render("{{ a | prefix(b | upper) }}", &v).text, "Yx");
        assert_eq!(render("{{ a | suffix(b ~ \"-\" ~ b) }}", &v).text, "xy-y");
        let r = render("{{ a | prefix(nope | upper) }}", &v);
        assert_eq!(r.unresolved, ["nope"], "a missing variable inside an argument is reported");
        assert_eq!(references("{{ a | prefix(b | upper) }}"), ["a", "b"]);
    }

    #[test]
    fn terms_are_joined_and_filters_chain() {
        let v = vars(&[("user", "mario"), ("pw", "s3")]);
        assert_eq!(render("Basic {{ user ~ \":\" ~ pw | base64 }}", &v).text, "Basic bWFyaW86czM=");
        assert_eq!(render("{{ user | upper | prefix(\"u-\") }}", &v).text, "u-MARIO");
        assert!(render("{{ user | nope }}", &v).errors[0].contains("unknown filter"));
    }

    #[test]
    fn a_filter_argument_is_a_variable_when_there_is_one() {
        let v = vars(&[("secret", "Jefe"), ("body", "what do ya want for nothing?")]);
        assert_eq!(render("{{ body | hmac_sha256(secret) }}", &v).text, "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        assert_eq!(render("{{ body | replace(what, which) | left(5) }}", &v).text, "which");
    }

    #[test]
    fn a_typed_value_is_checked() {
        let v = vars(&[("page", "abc"), ("status", "OPEN")]);
        assert!(render("{{page:int}}", &v).errors[0].contains("not an integer"));
        assert!(render("{{status:enum(OPEN,CLOSED)}}", &v).errors.is_empty());
        assert!(render("{{status:enum(NEW,CLOSED)}}", &v).errors[0].contains("not one of"));
        assert!(render("{{nope:date?}}", &v).omitted);
        assert_eq!(render("{{page:int ?? 0}}", &vars(&[])).text, "0");
    }

    #[test]
    fn a_list_keeps_its_layout_when_it_is_the_whole_value() {
        let v = vars(&[("ids", "1,2,3"), ("filters", "{status: OPEN, page: }")]);
        assert_eq!(render("{{ids | repeat}}", &v).list, Some((vec!["1".into(), "2".into(), "3".into()], ListStyle::Repeat)));
        assert_eq!(render("{{ids | csv}}", &v).text, "1,2,3");
        let q = render("{{filters | query}}", &v);
        assert_eq!(q.list, Some((vec!["status=OPEN".into()], ListStyle::Pairs)));
        assert_eq!(q.text, "status=OPEN");
        assert!(render("x{{ids | repeat}}", &v).list.is_none());
    }

    #[test]
    fn what_an_earlier_answer_said_is_available_by_name() {
        let mut v = vars(&[]);
        v.responses.insert(
            "login".into(),
            StoredResponse { status: 200, time_ms: 12, headers: vec![("X-Id".into(), "9".into())], body: "{\"token\":\"abc\",\"user\":{\"id\":7},\"items\":[{\"n\":1}]}".into() },
        );
        assert_eq!(render("{{login.response.body.token}}", &v).text, "abc");
        assert_eq!(render("{{login.response.body.user.id}}", &v).text, "7");
        assert_eq!(render("{{login.response.body.items[0].n}}", &v).text, "1");
        assert_eq!(render("{{login.response.status}} {{login.response.headers.x-id}}", &v).text, "200 9");
        assert_eq!(render("{{other.response.body}}", &v).unresolved, ["other.response.body"]);
    }

    #[test]
    fn variables_refer_to_each_other_and_a_loop_stops() {
        let v = vars(&[("host", "api.it"), ("base", "https://{{host}}/v1"), ("a", "{{a}}!")]);
        assert_eq!(render("{{ base }}/x", &v).text, "https://api.it/v1/x");
        assert!(render("{{a}}", &v).text.len() < 200);
    }

    #[test]
    fn text_that_is_not_an_expression_is_kept() {
        let v = vars(&[]);
        assert_eq!(render("plain { text } {x} {{ }} {{broken", &v).text, "plain { text } {x} {{ }} {{broken");
        assert_eq!(parse("a{{ x }}b").len(), 3);
    }

    #[test]
    fn the_names_a_text_uses_are_listed_once() {
        assert_eq!(references("{{a}} {{ b? }} {{a | upper}} {{ c ~ \"x\" }} {{ $uuid }}"), ["a", "b", "c", "$uuid"]);
    }
}
