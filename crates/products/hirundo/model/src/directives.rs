//! The `@` lines of a `.http` file.
//!
//! A directive is a line that starts with `@` and a keyword — no `#` in front (the old `# @name` still reads):
//!
//! ```text
//! @name login                       the request's name
//! @doc what it is for               a line of notes (shown in Docs)
//! @if env == "staging"              the request (or the next header / query line) only when the condition holds
//! @unless env == "prod"             … only when it does not
//! @for id in 1,2,3                  run the request once per value; also `1..5` and `@users.csv`
//! @let trace = $uuid                a value computed once per run and available as {{trace}}
//! @expect status == 201             an assertion on the answer (the same ones as Hirundo's tests)
//! @timeout 5s                       seconds / milliseconds the request may take
//! @retry 3 on 502,503 backoff 500ms run again when the answer is one of those statuses
//! @no-redirect                      do not follow redirects
//! @insecure                         accept any TLS certificate
//! @env staging                      run in this environment whatever is selected
//! @fragment json-headers            a block of header lines, defined once …
//! @use json-headers                 … and added to a request here
//! ```
//!
//! `@name = value` (with an `=`) is a file variable, not a directive: variables win on a name that is also a keyword.

use serde::Serialize;

/// A condition as written, and whether it is negated (`@unless`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Condition {
    pub expr: String,
    pub negate: bool,
}

/// `@for var in source`: the source as written (`1,2,3`, `1..5`, `@users.csv`, `{{ids}}`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Loop {
    pub var: String,
    pub source: String,
}

/// `@retry 3 on 502,503 backoff 500ms`. No statuses means any 5xx answer or a failure to connect.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Retry {
    pub times: u32,
    pub statuses: Vec<u16>,
    pub backoff_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RowTarget {
    Param,
    Header,
}

/// A condition on one query or header line: the line only counts when it holds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RowCondition {
    pub target: RowTarget,
    /// The row's name as written.
    pub key: String,
    pub condition: Condition,
}

/// What the directives of one request ask for, beyond what the request itself holds.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Directives {
    pub when: Option<Condition>,
    pub loops: Vec<Loop>,
    /// `(name, expression)`, in order.
    pub lets: Vec<(String, String)>,
    pub retry: Option<Retry>,
    pub env: Option<String>,
    pub rows: Vec<RowCondition>,
}

pub const KEYWORDS: [&str; 17] =
    ["name", "doc", "if", "unless", "for", "let", "expect", "timeout", "retry", "no-redirect", "insecure", "env", "use", "fragment", "fn", "hirundo-test", "hirundo-lua"];

/// `@fn bearer(claims, key) = claims | jwt(key)` → its name, parameters and body. The first parameter takes the
/// value on the left of the `|` the function is called after; the others take its arguments.
pub fn parse_fn(rest: &str) -> Option<(String, Vec<String>, String)> {
    let open = rest.find('(')?;
    let close = rest.find(')')?;
    let name = rest[..open].trim();
    let valid_name = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    if close < open || !valid_name {
        return None;
    }
    let body = rest[close + 1..].trim().strip_prefix('=')?.trim();
    let params: Vec<String> = rest[open + 1..close].split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    let valid_params = !params.is_empty() && params.iter().all(|p| p.chars().all(|c| c.is_alphanumeric() || c == '_'));
    (valid_params && !body.is_empty()).then(|| (name.to_string(), params, body.to_string()))
}

/// One directive line.
#[derive(Debug, Clone, PartialEq)]
pub struct Line<'a> {
    pub keyword: &'a str,
    /// What follows the keyword, trimmed.
    pub rest: &'a str,
    /// What follows the keyword as written, only the one space after it taken off (a Lua line keeps its indentation).
    pub raw_rest: &'a str,
    /// Written as a comment (`# @name x`): the form IntelliJ's client reads.
    pub commented: bool,
}

/// The directive on `line`, if it is one. Variables (`@x = 1`) are for the caller to tell apart first.
pub fn directive(line: &str) -> Option<Line<'_>> {
    let t = line.trim();
    let (body, commented) = match t.strip_prefix("//").or_else(|| t.strip_prefix('#')) {
        Some(inner) if !t.starts_with("###") => (inner.trim_start(), true),
        _ => (t, false),
    };
    let after = body.strip_prefix('@')?;
    let end = after.find(char::is_whitespace).unwrap_or(after.len());
    let keyword = &after[..end];
    if !KEYWORDS.contains(&keyword) {
        return None;
    }
    let raw = &after[end..];
    Some(Line { keyword, rest: raw.trim(), raw_rest: raw.strip_prefix(' ').unwrap_or(raw), commented })
}

/// The word of a bare `@word …` line that is no keyword (and, for the caller to have checked, no variable).
pub fn unknown_keyword(line: &str) -> Option<&str> {
    let after = line.trim().strip_prefix('@')?;
    let word = &after[..after.find(char::is_whitespace).unwrap_or(after.len())];
    (!word.is_empty() && !KEYWORDS.contains(&word)).then_some(word)
}

pub fn condition(line: &Line<'_>) -> Condition {
    Condition { expr: line.rest.to_string(), negate: line.keyword == "unless" }
}

/// `@for id in 1,2,3` → `Loop { id, "1,2,3" }`.
pub fn parse_loop(rest: &str) -> Option<Loop> {
    let (var, source) = rest.split_once(" in ")?;
    let (var, source) = (var.trim(), source.trim());
    (!var.is_empty() && !var.contains(char::is_whitespace) && !source.is_empty()).then(|| Loop { var: var.to_string(), source: source.to_string() })
}

/// `@let name = expression` → `(name, expression)`.
pub fn parse_let(rest: &str) -> Option<(String, String)> {
    let (name, value) = rest.split_once('=')?;
    let name = name.trim();
    (!name.is_empty() && !name.contains(char::is_whitespace)).then(|| (name.to_string(), value.trim().to_string()))
}

/// `5s`, `500ms`, `2m`; a bare number is milliseconds.
pub fn duration_ms(text: &str) -> Option<u64> {
    let t = text.trim();
    if let Some(n) = t.strip_suffix("ms") {
        return n.trim().parse().ok();
    }
    if let Some(n) = t.strip_suffix('s') {
        return n.trim().parse::<f64>().ok().map(|s| (s * 1000.0) as u64);
    }
    if let Some(n) = t.strip_suffix('m') {
        return n.trim().parse::<f64>().ok().map(|m| (m * 60_000.0) as u64);
    }
    t.parse().ok()
}

/// `@retry 3 on 502,503 backoff 500ms`.
pub fn parse_retry(rest: &str) -> Option<Retry> {
    let mut words = rest.split_whitespace();
    let times: u32 = words.next()?.parse().ok()?;
    let mut retry = Retry { times, statuses: Vec::new(), backoff_ms: 0 };
    while let Some(word) = words.next() {
        match word {
            "on" => retry.statuses = words.next().map(|l| l.split(',').filter_map(|s| s.trim().parse().ok()).collect()).unwrap_or_default(),
            "backoff" => retry.backoff_ms = words.next().and_then(duration_ms).unwrap_or(0),
            _ => return None,
        }
    }
    Some(retry)
}

/// The assertion an `@expect` line stands for: Hirundo's own grammar, plus the short `status 201` for `status == 201`.
pub fn expectation(rest: &str) -> String {
    let rest = rest.trim();
    if let Some(code) = rest.strip_prefix("status ") {
        let code = code.trim();
        if !code.is_empty() && code.chars().all(|c| c.is_ascii_digit()) {
            return format!("status == {code}");
        }
    }
    rest.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directive_is_read_with_or_without_the_comment_mark() {
        let bare = directive("  @if env == \"staging\" ").unwrap();
        assert_eq!((bare.keyword, bare.rest, bare.commented), ("if", "env == \"staging\"", false));
        let old = directive("# @name login").unwrap();
        assert_eq!((old.keyword, old.rest, old.commented), ("name", "login", true));
        assert!(directive("@host = http://x").is_none(), "an unknown word is not a directive");
        assert!(directive("### @name x").is_none());
        assert!(directive("GET http://x").is_none());
        assert_eq!(directive("# @hirundo-lua   indented").unwrap().raw_rest, "  indented");
        assert_eq!(unknown_keyword("@frob x"), Some("frob"));
        assert_eq!(unknown_keyword("@if x"), None);
    }

    #[test]
    fn the_arguments_of_the_directives_are_parsed() {
        assert_eq!(parse_loop("id in 1,2,3"), Some(Loop { var: "id".into(), source: "1,2,3".into() }));
        assert_eq!(parse_loop("id 1,2"), None);
        assert_eq!(parse_let("trace = $uuid"), Some(("trace".into(), "$uuid".into())));
        assert_eq!(parse_retry("3 on 502,503 backoff 500ms"), Some(Retry { times: 3, statuses: vec![502, 503], backoff_ms: 500 }));
        assert_eq!(parse_retry("2"), Some(Retry { times: 2, statuses: vec![], backoff_ms: 0 }));
        assert_eq!(parse_retry("x"), None);
        assert_eq!((duration_ms("5s"), duration_ms("250ms"), duration_ms("1.5s"), duration_ms("2m"), duration_ms("90")), (Some(5000), Some(250), Some(1500), Some(120_000), Some(90)));
    }

    #[test]
    fn expect_takes_the_short_form_for_a_status() {
        assert_eq!(expectation("status 201"), "status == 201");
        assert_eq!(expectation("status >= 200"), "status >= 200");
        assert_eq!(expectation("body.id exists"), "body.id exists");
    }
}
