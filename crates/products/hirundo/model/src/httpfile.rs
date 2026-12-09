//! `.http` / `.rest` files — the plain-text request format IntelliJ's HTTP Client made common — read into
//! requests and written back from them, plus the two things that make such a file runnable: the dynamic
//! variables (`{{$uuid}}`…) and the environment files (`http-client.env.json`).
//!
//! ```text
//! ### Login                         a block per request; the text after ### is its title
//! @name login                        directives: see [`crate::directives`] (`# @name login` still reads)
//! POST {{host}}/api/login            [METHOD] URL [HTTP/1.1] — the method defaults to GET
//!   ?remember=true                   an indented line continues the URL
//!   &page={{page ?? 0}}              `{{x?}}` / `{{x ?? default}}` / `{{x | filter}}`: see [`crate::template`]
//!   #&debug=true                     a switched-off parameter (the same `#` works on a header line)
//! Content-Type: application/json     headers, until a blank line
//!
//! { "user": "bob" }                  the body — or `< ./body.json` to take it from a file
//! @expect status == 200              assertions on the answer may follow the body
//!
//! > {% client.global.set("t", response.body.token); %}     a response handler (JavaScript)
//! > ./last-response.json             where to save the response
//! ```
//!
//! What is **not** carried over: JavaScript response handlers (`> {% … %}`) and `<>` response references are read
//! and reported as warnings, never run. Hirundo's own directives (`@expect`, `@for`, `@if`, …) are written bare;
//! IntelliJ ignores a line it does not know, so a file still opens there with those features inert.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use crate::auth::{ApiKeyIn, Auth};
use crate::cond;
use crate::directives::{self, directive, Condition, Directives, Line, RowCondition, RowTarget};
use crate::env::Environment;
use crate::kv::{enabled_pairs, parse_text, KeyValue};
use crate::method::Method;
use crate::request::{split_query, Body, BodyKind, HttpRequest, Settings};
use crate::soap;

const HTTP_BOUNDARY: &str = "HirundoBoundary";
const TEST_MARK: &str = "@hirundo-test ";
const LUA_MARK: &str = "@hirundo-lua ";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct HttpEntry {
    /// The text after `###`, or the request's `@name`.
    pub title: String,
    pub request: HttpRequest,
    /// `< ./file`: the body is to be read from this path (relative to the `.http` file); the body text is empty until then.
    pub body_file: Option<String>,
    /// Where the response is to be saved (`> path`), which Hirundo does not do.
    pub save_to: Option<String>,
    /// What was read but cannot be carried over, in words.
    pub warnings: Vec<String>,
    /// What the `@` lines ask for: conditions, loops, lets, retries, an environment.
    pub directives: Directives,
    /// 1-based lines in the file: where the block starts (its `###` line), the request line, and where the block ends.
    pub start_line: usize,
    pub request_line: usize,
    pub end_line: usize,
}

/// What a `@fragment name` block holds, for `@use name`: its directives (`@let`, `@expect`, …), each on one line,
/// and the lines of the request it adds (headers, body).
#[derive(Default, Clone)]
struct Fragment {
    head: Vec<String>,
    body: Vec<String>,
}

type Fragments = BTreeMap<String, Fragment>;

// ── Reading ──────────────────────────────────────────────────────────────────────────────────────

fn is_comment(line: &str) -> bool {
    let t = line.trim_start();
    (t.starts_with('#') && !t.starts_with("###")) || t.starts_with("//")
}

/// Before the request line: blank lines, comments, variables and `@` lines.
fn is_head_line(line: &str) -> bool {
    let t = line.trim();
    t.is_empty() || is_comment(line) || t.starts_with('@')
}

/// The blocks of a file, each with its title (the text after `###`) and its lines. Text before the first
/// separator is a block of its own (with no title).
fn blocks(text: &str) -> Vec<(String, usize, Vec<&str>)> {
    // (title, 1-based number of the first content line, lines)
    let mut out: Vec<(String, usize, Vec<&str>)> = vec![(String::new(), 1, Vec::new())];
    for (i, line) in text.lines().enumerate() {
        if let Some(rest) = line.trim_start().strip_prefix("###") {
            out.push((rest.trim_matches(|c: char| c == '#' || c.is_whitespace()).to_string(), i + 2, Vec::new()));
        } else if let Some((_, _, lines)) = out.last_mut() {
            lines.push(line);
        }
    }
    out
}

/// A `@name = value` line: a file variable (IntelliJ), not a request.
fn file_variable(line: &str) -> Option<KeyValue> {
    let rest = line.trim().strip_prefix('@')?;
    let (name, value) = rest.split_once('=')?;
    let name = name.trim();
    (!name.is_empty() && !name.contains(char::is_whitespace)).then(|| KeyValue::new(name, value.trim()))
}

/// The most lines one `@` line may take when it opens a bracket and goes on.
const MAX_SPAN: usize = 60;

/// How much `{` `[` `(` a line opens more than it closes, outside quotes (a `{{ }}` counts both ways, so it cancels).
fn bracket_balance(line: &str) -> i32 {
    let (mut depth, mut quoted, mut escaped) = (0i32, false, false);
    for c in line.chars() {
        if quoted {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => quoted = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' => depth -= 1,
            _ => {}
        }
    }
    depth
}

/// How many lines, from `lines[at]`, one `@let` or `@name = …` takes: more than one when it opens a `{`, `[` or `(`
/// it does not close, so a map of claims can be written one entry per line. A bracket that is never closed (or
/// a blank line first) leaves the line as written.
fn span_of(lines: &[&str], at: usize) -> usize {
    let first = lines[at].trim();
    let is_value_line = file_variable(first).is_some() || directive(first).is_some_and(|d| matches!(d.keyword, "let" | "fn") && !d.commented);
    if !is_value_line {
        return 1;
    }
    // Only a value that *starts* with a bracket goes on: a secret like `ab[c` is just text.
    let value = first.split_once('=').map_or("", |(_, v)| v.trim_start());
    if !value.starts_with(['{', '[', '(']) {
        return 1;
    }
    let mut balance = bracket_balance(first);
    let mut taken = 1;
    let ends_the_value = |l: &str| l.trim().is_empty() || l.trim_start().starts_with(['@', '#']);
    while balance > 0 && at + taken < lines.len() && taken < MAX_SPAN && !ends_the_value(lines[at + taken]) {
        balance += bracket_balance(lines[at + taken]);
        taken += 1;
    }
    if balance > 0 {
        1
    } else {
        taken
    }
}

/// `lines[at .. at + count]` as one line: each trimmed, joined by a space.
fn joined(lines: &[&str], at: usize, count: usize) -> String {
    lines[at..at + count].iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ")
}

/// The prefix of the key a function is kept under next to the variables (`fn bearer`): no variable can have it, since
/// names have no spaces. The value is `params = body`.
pub const FUNCTION_KEY: &str = "fn ";

/// A `@fn name(a, b) = body` line, as the variable it is stored as.
fn function_def(line: &str) -> Option<KeyValue> {
    let d = directive(line).filter(|d| d.keyword == "fn" && !d.commented)?;
    let (name, params, body) = directives::parse_fn(d.rest)?;
    Some(KeyValue::new(&format!("{FUNCTION_KEY}{name}"), &format!("{} = {body}", params.join(", "))))
}

/// The `@name = value` variables of a file, in order (a later one replaces an earlier one of the same name).
/// The `@fn` functions are among them, under a key that starts with [`FUNCTION_KEY`].
pub fn file_variables(text: &str) -> Vec<KeyValue> {
    let all: Vec<&str> = text.lines().collect();
    let mut found: Vec<KeyValue> = Vec::new();
    let mut at = 0;
    while at < all.len() {
        let span = span_of(&all, at);
        let line = joined(&all, at, span);
        found.extend(file_variable(&line).or_else(|| function_def(&line)));
        at += span;
    }
    let mut out: Vec<KeyValue> = Vec::new();
    for v in found {
        match out.iter_mut().find(|r| r.key == v.key) {
            Some(row) => row.value = v.value,
            None => out.push(v),
        }
    }
    out
}

// An expression keeps its spaces, `?` and `&`, none of which may cut a URL or a query: they are set aside while
// the line is split, and put back in each piece.

const PLACEHOLDER: char = '\u{1}';

fn shield_into(text: &str, saved: &mut Vec<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        out.push_str(&rest[..start]);
        out.push(PLACEHOLDER);
        out.push_str(&saved.len().to_string());
        out.push(PLACEHOLDER);
        saved.push(rest[start..start + end + 4].to_string());
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

fn unshield(text: &str, saved: &[String]) -> String {
    if saved.is_empty() || !text.contains(PLACEHOLDER) {
        return text.to_string();
    }
    let mut parts = text.split(PLACEHOLDER);
    let mut out = parts.next().unwrap_or("").to_string();
    while let (Some(index), Some(after)) = (parts.next(), parts.next()) {
        out.push_str(index.parse::<usize>().ok().and_then(|i| saved.get(i)).map_or("", String::as_str));
        out.push_str(after);
    }
    out
}

/// The name a block gives itself with `@fragment name`, if it does.
fn fragment_name(lines: &[&str]) -> Option<String> {
    for line in lines {
        if !is_head_line(line) {
            break;
        }
        if file_variable(line).is_some() {
            continue;
        }
        if let Some(d) = directive(line).filter(|d| d.keyword == "fragment" && !d.rest.is_empty()) {
            return Some(d.rest.to_string());
        }
    }
    None
}

fn fragments_of(blocks: &[(String, usize, Vec<&str>)]) -> Fragments {
    let mut out = Fragments::new();
    for (_, _, lines) in blocks {
        if let Some(name) = fragment_name(lines) {
            let body = lines.iter().filter(|l| !is_head_line(l)).map(|l| l.to_string()).collect();
            out.insert(name, Fragment { head: fragment_head(lines), body });
        }
    }
    out
}

/// The directives of a fragment block (all but `@fragment` itself), multi-line values joined.
fn fragment_head(lines: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() && is_head_line(lines[i]) {
        let span = span_of(lines, i);
        let text = joined(lines, i, span);
        let keeps = directive(&text).is_some_and(|d| !d.commented && !matches!(d.keyword, "fragment" | "name" | "doc"));
        if keeps {
            out.push(text);
        }
        i += span;
    }
    out
}

/// `lines` with each `@use name` replaced by the lines of that fragment.
fn expand_uses(lines: &[&str], fragments: &Fragments, warnings: &mut Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        match directive(line).filter(|d| d.keyword == "use" && !d.commented) {
            Some(d) => match fragments.get(d.rest) {
                Some(found) => out.extend(found.body.iter().cloned()),
                None => warnings.push(format!("There is no fragment named `{}`.", d.rest)),
            },
            None => out.push(line.to_string()),
        }
    }
    out
}

/// What the directives of a request have said so far.
#[derive(Default)]
struct Head {
    name: Option<String>,
    docs: Vec<String>,
    tests: Vec<String>,
    lua: Vec<String>,
    settings: Settings,
    directives: Directives,
    warnings: Vec<String>,
}

impl Head {
    /// Take in one directive. `@if` / `@unless` are the caller's: they mean the request or one line, by where they stand.
    fn note(&mut self, line: &Line<'_>) {
        let bad = |what: &str, rest: &str| format!("`@{what} {rest}` was not understood.");
        match line.keyword {
            "name" => self.name = Some(line.rest.to_string()),
            "doc" => self.docs.push(line.rest.to_string()),
            "expect" | "hirundo-test" => self.tests.push(directives::expectation(line.rest)),
            "hirundo-lua" => self.lua.push(line.raw_rest.to_string()),
            "timeout" => match directives::duration_ms(line.rest) {
                Some(ms) => self.settings.timeout_ms = ms,
                None => self.warnings.push(bad("timeout", line.rest)),
            },
            "retry" => match directives::parse_retry(line.rest) {
                Some(r) => self.directives.retry = Some(r),
                None => self.warnings.push(bad("retry", line.rest)),
            },
            "no-redirect" => self.settings.follow_redirects = false,
            "insecure" => self.settings.verify_tls = false,
            "env" if !line.rest.is_empty() => self.directives.env = Some(line.rest.to_string()),
            "for" => match directives::parse_loop(line.rest) {
                Some(l) => self.directives.loops.push(l),
                None => self.warnings.push(bad("for", line.rest)),
            },
            "let" => match directives::parse_let(line.rest) {
                Some(l) => self.directives.lets.push(l),
                None => self.warnings.push(bad("let", line.rest)),
            },
            _ => {}
        }
    }
}

/// One comment, variable or directive line from before the request line. A `@use` takes in the directives of
/// the fragment too (its own lines are added later, with the rest of the request); a fragment does not use another.
fn note_head_line(head: &mut Head, line: &str, fragments: &Fragments, nested: bool) {
    if file_variable(line).is_some() {
        return;
    }
    let Some(d) = directive(line) else {
        if let Some(word) = directives::unknown_keyword(line) {
            head.warnings.push(format!("Unknown directive `@{word}`."));
        }
        return;
    };
    match d.keyword {
        "if" | "unless" => head.directives.when = Some(directives::condition(&d)),
        "use" if !d.commented && !nested => match fragments.get(d.rest) {
            Some(found) => found.head.iter().for_each(|l| note_head_line(head, l, fragments, true)),
            None => head.warnings.push(format!("There is no fragment named `{}`.", d.rest)),
        },
        _ => head.note(&d),
    }
}

fn entry_of(title: &str, first_line: usize, lines: &[&str], fragments: &Fragments) -> Option<HttpEntry> {
    let mut head = Head::default();

    // Comments, variables and directives before the request line.
    let mut i = 0;
    while i < lines.len() && is_head_line(lines[i]) {
        let span = span_of(lines, i);
        note_head_line(&mut head, &joined(lines, i, span), fragments, false);
        i += span;
    }
    let first = lines.get(i)?;
    let request_line = first_line + i;

    // The request line: [METHOD] URL [HTTP/x.y].
    let mut saved: Vec<String> = Vec::new();
    let shielded_first = shield_into(first, &mut saved);
    let mut words = shielded_first.split_whitespace();
    let head_word = words.next()?;
    let (method, url_word) = match Method::parse(head_word) {
        Some(m) => (m, words.next().unwrap_or("")),
        None => (Method::Get, head_word),
    };
    let mut url = url_word.to_string();

    let owned = expand_uses(&lines[i + 1..], fragments, &mut head.warnings);
    let rest: Vec<&str> = owned.iter().map(String::as_str).collect();
    let mut j = 0;

    // Indented lines go on with the URL (`  ?a=1`, `  &b=2`); a `#` in front switches one off, an `@if` conditions the next.
    let mut disabled_params: Vec<KeyValue> = Vec::new();
    let mut pending: Option<Condition> = None;
    while j < rest.len() && rest[j].starts_with([' ', '\t']) && !rest[j].trim().is_empty() {
        let trimmed = rest[j].trim();
        j += 1;
        if let Some(d) = directive(trimmed).filter(|d| !d.commented) {
            match d.keyword {
                "if" | "unless" => pending = Some(directives::condition(&d)),
                _ => head.note(&d),
            }
            continue;
        }
        if let Some(off) = trimmed.strip_prefix('#').or_else(|| trimmed.strip_prefix("//")) {
            let shielded = shield_into(off.trim_start().trim_start_matches(['&', '?']), &mut saved);
            for mut row in parse_text(&shielded) {
                row.enabled = false;
                disabled_params.push(row);
            }
            pending = None;
            continue;
        }
        let text = shield_into(trimmed, &mut saved);
        if let Some(condition) = pending.take() {
            let key = text.trim_start_matches(['&', '?']).split(['=', '&']).next().unwrap_or("").trim().to_string();
            head.directives.rows.push(RowCondition { target: RowTarget::Param, key: unshield(&key, &saved), condition });
        }
        url.push_str(&text);
    }
    let (path, params) = split_query(&url);
    let path = unshield(&path, &saved);
    let params: Vec<KeyValue> = params
        .into_iter()
        .chain(disabled_params)
        .map(|mut row| {
            row.key = unshield(&row.key, &saved);
            row.value = unshield(&row.value, &saved);
            row
        })
        .collect();

    // Headers, until a blank line. `#` in front switches one off; an `@if` conditions the next.
    let mut headers: Vec<KeyValue> = Vec::new();
    while j < rest.len() && !rest[j].trim().is_empty() {
        let line = rest[j];
        let t = line.trim_start();
        if t.starts_with('>') || t.starts_with("<>") {
            break;
        }
        if let Some(d) = directive(line) {
            match d.keyword {
                "if" | "unless" if !d.commented => pending = Some(directives::condition(&d)),
                _ => head.note(&d),
            }
            j += 1;
            continue;
        }
        if let Some(off) = t.strip_prefix('#').or_else(|| t.strip_prefix("//")) {
            if let Some((k, v)) = off.trim_start().split_once(':') {
                if !k.trim().is_empty() && !k.trim().contains(' ') {
                    let mut row = KeyValue::new(k.trim(), v.trim());
                    row.enabled = false;
                    headers.push(row);
                }
            }
            j += 1;
            continue;
        }
        match line.split_once(':') {
            Some((k, v)) if !k.trim().is_empty() && !k.contains(' ') => {
                let key = k.trim().to_string();
                headers.push(KeyValue::new(&key, v.trim()));
                if let Some(condition) = pending.take() {
                    head.directives.rows.push(RowCondition { target: RowTarget::Header, key, condition });
                }
            }
            _ => break,
        }
        j += 1;
    }

    // The body and what follows it.
    let mut body_lines: Vec<&str> = Vec::new();
    let mut body_file = None;
    let mut save_to = None;
    let mut handler = false;
    while j < rest.len() {
        let line = rest[j];
        let t = line.trim_start();
        let run_directive = directive(line).filter(|d| !d.commented && matches!(d.keyword, "expect" | "hirundo-test" | "hirundo-lua" | "timeout" | "retry" | "no-redirect" | "insecure" | "doc" | "env"));
        if let Some(d) = run_directive {
            head.note(&d);
        } else if t.starts_with("> {%") || t.starts_with(">{%") {
            handler = true;
            // Skip to the closing `%}`.
            while j < rest.len() && !rest[j].contains("%}") {
                j += 1;
            }
        } else if let Some(target) = t.strip_prefix(">>!").or_else(|| t.strip_prefix(">>")).or_else(|| t.strip_prefix('>')) {
            save_to = Some(target.trim().to_string());
        } else if t.starts_with("<>") {
            head.warnings.push("A `<>` response reference was ignored.".to_string());
        } else if body_lines.iter().all(|l| l.trim().is_empty()) && t.starts_with("< ") {
            body_file = Some(t[2..].trim().to_string());
        } else {
            body_lines.push(line);
        }
        j += 1;
    }
    if handler {
        head.warnings.push("A JavaScript response handler (`> {% … %}`) was ignored: Hirundo's tests are assertions and Lua.".to_string());
    }
    if save_to.is_some() {
        head.warnings.push("Saving the response to a file (`> path`) is not supported.".to_string());
    }
    while body_lines.first().is_some_and(|l| l.trim().is_empty()) {
        body_lines.remove(0);
    }
    while body_lines.last().is_some_and(|l| l.trim().is_empty()) {
        body_lines.pop();
    }
    let data = body_lines.join("\n");

    let content_type = headers.iter().find(|h| h.key.eq_ignore_ascii_case("content-type")).map(|h| h.value.to_ascii_lowercase()).unwrap_or_default();
    let mut soap_settings = soap::SoapSettings::default();
    let body = if data.is_empty() {
        Body::default()
    } else if let Some(found) = soap::from_headers(&mut headers, &content_type, &data) {
        soap_settings = found;
        Body { kind: BodyKind::Soap, text: data, form: Vec::new() }
    } else if content_type.contains("json") || (content_type.is_empty() && data.trim_start().starts_with(['{', '['])) {
        headers.retain(|h| !(h.key.eq_ignore_ascii_case("content-type") && h.value.to_ascii_lowercase().starts_with("application/json")));
        Body { kind: BodyKind::Json, text: data, form: Vec::new() }
    } else if content_type.contains("xml") {
        Body { kind: BodyKind::Xml, text: data, form: Vec::new() }
    } else if content_type.contains("x-www-form-urlencoded") {
        headers.retain(|h| !h.key.eq_ignore_ascii_case("content-type"));
        Body { kind: BodyKind::Form, text: String::new(), form: parse_text(&data) }
    } else {
        Body { kind: BodyKind::Text, text: data, form: Vec::new() }
    };

    let Head { name, docs, tests, lua, settings, directives, warnings } = head;
    let mut test_text = tests.join("\n");
    if !lua.is_empty() {
        test_text = format!("{test_text}\n--- lua\n{}", lua.join("\n")).trim_start().to_string();
    }
    let display = name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| if title.is_empty() { format!("{} {}", method.as_str(), path.rsplit('/').find(|s| !s.is_empty()).unwrap_or(&path)) } else { title.to_string() });
    Some(HttpEntry {
        title: display.clone(),
        request: HttpRequest { name: display, method, url: path, params, headers, body, soap: soap_settings, tests: test_text, docs: docs.join("\n"), settings, ..HttpRequest::default() },
        body_file,
        save_to,
        warnings,
        directives,
        start_line: first_line.saturating_sub(1).max(1),
        request_line,
        end_line: first_line + lines.len().saturating_sub(1),
    })
}

/// Every request in a `.http` text, in order. Blocks with no request line (only comments), and the blocks that
/// define a `@fragment`, are skipped.
pub fn parse_http_file(text: &str) -> Vec<HttpEntry> {
    let blocks = blocks(text);
    let fragments = fragments_of(&blocks);
    blocks.iter().filter(|(_, _, lines)| fragment_name(lines).is_none()).filter_map(|(title, first, lines)| entry_of(title, *first, lines, &fragments)).collect()
}

// ── Writing ──────────────────────────────────────────────────────────────────────────────────────

fn pair_text(k: &str, v: &str) -> String {
    if v.is_empty() {
        k.to_string()
    } else {
        format!("{k}={v}")
    }
}

fn query_of(r: &HttpRequest, extra: &[(String, String)]) -> String {
    let pairs: Vec<(String, String)> = enabled_pairs(&r.params).into_iter().chain(extra.iter().cloned()).collect();
    if pairs.is_empty() {
        return String::new();
    }
    format!("?{}", pairs.iter().map(|(k, v)| pair_text(k, v)).collect::<Vec<_>>().join("&"))
}

/// The request line and, when some parameter is switched off, the query on lines of its own so that it can say so:
/// `    ?a=1`, `    &b=2`, `    #&c=3`.
fn request_line_text(r: &HttpRequest, extra: &[(String, String)]) -> String {
    let off: Vec<&KeyValue> = r.params.iter().filter(|p| !p.enabled && !p.key.trim().is_empty()).collect();
    if off.is_empty() {
        return format!("{} {}{}\n", r.method.as_str(), r.url, query_of(r, extra));
    }
    let mut out = format!("{} {}\n", r.method.as_str(), r.url);
    let on: Vec<(String, String)> = enabled_pairs(&r.params).into_iter().chain(extra.iter().cloned()).collect();
    for (i, (k, v)) in on.iter().enumerate() {
        out.push_str(&format!("    {}{}\n", if i == 0 { '?' } else { '&' }, pair_text(k, v)));
    }
    for p in off {
        out.push_str(&format!("    #&{}\n", pair_text(p.key.trim(), &p.value)));
    }
    out
}

fn request_to_block(r: &HttpRequest) -> String {
    let mut out = format!("### {}\n", r.name);
    if !r.docs.trim().is_empty() {
        for line in r.docs.lines().take(3) {
            out.push_str(&format!("# {line}\n"));
        }
    }
    let (declarative, lua) = crate::assertion::split_lua(&r.tests);
    for line in declarative.lines().map(str::trim).filter(|l| !l.is_empty()) {
        out.push_str(&format!("# {TEST_MARK}{line}\n"));
    }
    for line in lua.iter().flat_map(|l| l.lines()) {
        out.push_str(&format!("# {LUA_MARK}{line}\n"));
    }

    let mut headers: Vec<(String, String)> = enabled_pairs(&r.headers);
    let mut extra_query = Vec::new();
    match &r.auth {
        Auth::Bearer { token } => headers.push(("Authorization".into(), format!("Bearer {token}"))),
        Auth::Basic { username, password } => headers.push(("Authorization".into(), format!("Basic {username} {password}"))),
        Auth::ApiKey { name, value, location: ApiKeyIn::Header } => headers.push((name.clone(), value.clone())),
        Auth::ApiKey { name, value, location: ApiKeyIn::Query } => extra_query.push((name.clone(), value.clone())),
        Auth::WsSecurity { .. } | Auth::Inherit | Auth::NoAuth => {}
    }
    let has = |headers: &[(String, String)], name: &str| headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name));
    let body = match r.body.kind {
        BodyKind::Empty => None,
        BodyKind::Json => Some((r.body.text.clone(), "application/json".to_string())),
        BodyKind::Text => Some((r.body.text.clone(), "text/plain".to_string())),
        BodyKind::Xml => Some((r.body.text.clone(), "application/xml".to_string())),
        BodyKind::Form => Some((enabled_pairs(&r.body.form).iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&"), "application/x-www-form-urlencoded".to_string())),
        BodyKind::Multipart => {
            // IntelliJ's shape: a boundary in the content type, one block per part, a file as `< ./path`.
            if !has(&headers, "Content-Type") {
                headers.push(("Content-Type".into(), format!("multipart/form-data; boundary={HTTP_BOUNDARY}")));
            }
            let mut text = String::new();
            for part in crate::multipart::parts_of(&r.body.form, &mut |s| s.to_string()) {
                text.push_str(&format!("--{HTTP_BOUNDARY}\nContent-Disposition: form-data; name=\"{}\"", part.name));
                if let Some(file) = &part.file {
                    text.push_str(&format!("; filename=\"{}\"", crate::multipart::file_name(file)));
                }
                text.push('\n');
                if let Some(ct) = part.content_type.clone().or_else(|| part.file.as_deref().map(|f| crate::multipart::guess_content_type(f).to_string())) {
                    text.push_str(&format!("Content-Type: {ct}\n"));
                }
                text.push('\n');
                text.push_str(&part.file.as_ref().map_or(part.value.clone(), |f| format!("< {f}")));
                text.push('\n');
            }
            text.push_str(&format!("--{HTTP_BOUNDARY}--"));
            Some((text, String::new()))
        }
        BodyKind::Soap => {
            for (k, v) in soap::protocol_headers(r.soap.version, &r.soap.action) {
                if !has(&headers, &k) {
                    headers.push((k, v));
                }
            }
            Some((r.body.text.clone(), String::new()))
        }
    };
    if let Some((_, ct)) = &body {
        if !ct.is_empty() && !has(&headers, "Content-Type") {
            headers.push(("Content-Type".into(), ct.clone()));
        }
    }

    out.push_str(&request_line_text(r, &extra_query));
    for (k, v) in &headers {
        out.push_str(&format!("{k}: {v}\n"));
    }
    for h in r.headers.iter().filter(|h| !h.enabled && !h.key.trim().is_empty()) {
        out.push_str(&format!("#{}: {}\n", h.key.trim(), h.value));
    }
    if let Some((text, _)) = body {
        out.push_str(&format!("\n{text}\n"));
    }
    out
}

/// Requests as a `.http` file, one block each.
pub fn to_http_file(requests: &[HttpRequest]) -> String {
    requests.iter().map(request_to_block).collect::<Vec<_>>().join("\n")
}

// ── Dynamic variables ────────────────────────────────────────────────────────────────────────────

/// The `{{$name}}` placeholders a request uses, once each.
pub fn dynamic_names(request: &HttpRequest) -> Vec<String> {
    let mut texts: Vec<&str> = vec![&request.url, &request.body.text, &request.soap.action];
    for row in request.params.iter().chain(&request.headers).chain(&request.body.form) {
        texts.push(&row.key);
        texts.push(&row.value);
    }
    dynamic_names_in(&texts)
}

/// The `$dynamic` names the texts use, once each, in order.
pub fn dynamic_names_in(texts: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for text in texts {
        for name in crate::template::references(text) {
            if name.starts_with('$') && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

#[allow(dead_code)]
fn dynamic_names_legacy(request: &HttpRequest) -> Vec<String> {
    let mut texts: Vec<&str> = vec![&request.url, &request.body.text, &request.soap.action];
    for row in request.params.iter().chain(&request.headers).chain(&request.body.form) {
        texts.push(&row.key);
        texts.push(&row.value);
    }
    let mut names: Vec<String> = Vec::new();
    for text in texts {
        let mut rest = text;
        while let Some(start) = rest.find("{{") {
            let after = &rest[start + 2..];
            let Some(end) = after.find("}}") else { break };
            let name = after[..end].trim();
            if name.starts_with('$') && !names.iter().any(|n| n == name) {
                names.push(name.to_string());
            }
            rest = &after[end + 2..];
        }
    }
    names
}

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The value of one dynamic variable. `now_ms` and `entropy` come from the caller (the model has no clock and
/// no randomness): `$uuid`, `$timestamp` (seconds), `$isoTimestamp`, `$randomInt` (0–999) and
/// `$random.integer(from, to)`. `None` for a name it does not know.
pub fn dynamic_value(name: &str, now_ms: i64, entropy: u64) -> Option<String> {
    let mut state = entropy;
    match name {
        "$uuid" | "$random.uuid" => {
            let (a, b) = (splitmix(&mut state), splitmix(&mut state));
            let hex = format!("{a:016x}{b:016x}");
            Some(format!("{}-{}-4{}-{:x}{}-{}", &hex[0..8], &hex[8..12], &hex[13..16], 8 + (splitmix(&mut state) % 4), &hex[17..20], &hex[20..32]))
        }
        "$timestamp" => Some((now_ms / 1000).to_string()),
        "$isoTimestamp" => Some(iso_from_ms(now_ms)),
        "$randomInt" => Some((splitmix(&mut state) % 1000).to_string()),
        "$date" => Some(iso_from_ms(now_ms)[..10].to_string()),
        "$time" => Some(iso_from_ms(now_ms)[11..19].to_string()),
        "$epochMs" => Some(now_ms.to_string()),
        other if other.starts_with("$random.hex(") || other.starts_with("$random.string(") => {
            let hex = other.starts_with("$random.hex(");
            let inner = other.split_once('(')?.1.strip_suffix(')')?;
            let len: usize = inner.trim().parse().ok().filter(|n| (1..=256).contains(n))?;
            let alphabet: &[u8] = if hex { b"0123456789abcdef" } else { b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789" };
            Some((0..len).map(|_| alphabet[(splitmix(&mut state) % alphabet.len() as u64) as usize] as char).collect())
        }
        other => {
            let args = other.strip_prefix("$random.integer(")?.strip_suffix(')')?;
            let (from, to) = args.split_once(',')?;
            let (from, to): (i64, i64) = (from.trim().parse().ok()?, to.trim().parse().ok()?);
            let (lo, hi) = (from.min(to), from.max(to));
            Some((lo + (splitmix(&mut state) % ((hi - lo + 1) as u64)) as i64).to_string())
        }
    }
}

/// `2026-11-04T09:30:00Z` from unix milliseconds (civil-from-days, no calendar crate).
pub(crate) fn iso_from_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// The dynamic variables a request uses, with values, as the runtime layer of the variable cascade.
pub fn dynamic_vars(request: &HttpRequest, now_ms: i64, entropy: u64) -> Vec<KeyValue> {
    dynamic_names(request)
        .into_iter()
        .enumerate()
        .filter_map(|(i, name)| dynamic_value(&name, now_ms, entropy.wrapping_add(i as u64 * 0x1234_5678_9ABC)).map(|v| KeyValue::new(&name, &v)))
        .collect()
}

// ── Diagnostics ──────────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diag {
    /// 1-based line, and 0-based character columns of the span.
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub error: bool,
    pub message: String,
}

const DYNAMIC: [&str; 8] = ["$uuid", "$random.uuid", "$timestamp", "$isoTimestamp", "$randomInt", "$date", "$time", "$epochMs"];
const DYNAMIC_CALLS: [&str; 3] = ["$random.integer(", "$random.hex(", "$random.string("];

fn is_dynamic(name: &str) -> bool {
    DYNAMIC.contains(&name) || DYNAMIC_CALLS.iter().any(|p| name.starts_with(p) && name.ends_with(')'))
}

/// What one block defines for its own request: the variable of each `@for`, the name of each `@let`.
fn run_names(lines: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in lines.iter().filter(|l| file_variable(l).is_none()) {
        if let Some(d) = directive(line).filter(|d| !d.commented) {
            match d.keyword {
                "for" => out.extend(directives::parse_loop(d.rest).map(|l| l.var)),
                "let" => out.extend(directives::parse_let(d.rest).map(|(name, _)| name)),
                _ => {}
            }
        }
    }
    out
}

/// `run_names` of a block, plus those of every fragment it `@use`s.
fn names_with_fragments(lines: &[&str], fragments: &Fragments) -> Vec<String> {
    let mut out = run_names(lines);
    for d in lines.iter().filter_map(|l| directive(l)).filter(|d| d.keyword == "use" && !d.commented) {
        if let Some(found) = fragments.get(d.rest) {
            let head: Vec<&str> = found.head.iter().map(String::as_str).collect();
            out.extend(run_names(&head));
        }
    }
    out
}

/// The directives that act on a request: with no request in their block they do nothing.
const REQUEST_DIRECTIVES: [&str; 11] = ["let", "for", "if", "unless", "expect", "retry", "timeout", "no-redirect", "insecure", "env", "use"];

/// A block of the file for the diagnostics: the lines it covers, what its request can see, whether it has one.
struct Scope {
    first: usize,
    last: usize,
    names: Vec<String>,
    has_request: bool,
    is_fragment: bool,
}

fn scopes_of(text: &str) -> Vec<Scope> {
    let all = blocks(text);
    let fragments = fragments_of(&all);
    all.iter()
        .map(|(title, first, lines)| Scope {
            first: *first,
            last: first + lines.len().saturating_sub(1),
            names: names_with_fragments(lines, &fragments),
            has_request: entry_of(title, *first, lines, &fragments).is_some(),
            is_fragment: fragment_name(lines).is_some(),
        })
        .collect()
}

/// The `@name` of each request, for `{{name.response…}}`.
fn request_names(text: &str) -> Vec<String> {
    text.lines().filter(|l| file_variable(l).is_none()).filter_map(directive).filter(|d| d.keyword == "name").map(|d| d.rest.to_string()).collect()
}

fn diag(line: usize, start: usize, end: usize, error: bool, message: String) -> Diag {
    Diag { line, start, end, error, message }
}

/// What is wrong with one `@` directive, without running anything.
fn check_directive(d: &Line<'_>, line: usize, span: (usize, usize), fragments: &[String]) -> Option<Diag> {
    let wrong = |message: String| Some(diag(line, span.0, span.1, true, message));
    match d.keyword {
        "if" | "unless" => cond::check(d.rest).err().map(|e| diag(line, span.0, span.1, true, format!("the condition is not valid: {e}"))),
        "for" if directives::parse_loop(d.rest).is_none() => wrong("expected `@for name in values` (`1,2,3`, `1..5`, `@file.csv`)".to_string()),
        "let" if directives::parse_let(d.rest).is_none() => wrong("expected `@let name = value`".to_string()),
        "fn" => match directives::parse_fn(d.rest) {
            None => wrong("expected `@fn name(value, other) = expression`".to_string()),
            Some((name, _, _)) if crate::filters::is_filter(&name) => Some(diag(line, span.0, span.1, false, format!("`{name}` is a built-in filter, and the built-in is the one that runs"))),
            Some(_) => None,
        },
        "retry" if directives::parse_retry(d.rest).is_none() => wrong("expected `@retry 3 on 502,503 backoff 500ms`".to_string()),
        "timeout" if directives::duration_ms(d.rest).is_none() => wrong("expected a duration such as `5s` or `500ms`".to_string()),
        "expect" => crate::assertion::check_line(&directives::expectation(d.rest)).err().map(|e| diag(line, span.0, span.1, true, e)),
        "use" if !fragments.iter().any(|f| f == d.rest) => Some(diag(line, span.0, span.1, false, format!("there is no fragment named `{}`", d.rest))),
        _ => None,
    }
}

/// The `{{…}}` of one line that refer to something nobody defined, filters and types that do not exist.
/// `lenient`: inside a `@fragment`, whose variables come from the requests that `@use` it, so none is missing.
fn check_expressions(text: &str, line: usize, defined: &[String], known: &[String], requests: &[String], functions: &[String], lenient: bool, out: &mut Vec<Diag>) {
    for piece in crate::template::parse(text) {
        let crate::template::Piece::Expr { expr, source, start } = piece else { continue };
        let cs = text[..start].chars().count();
        let ce = cs + source.chars().count();
        let mut warn = |message: String| out.push(diag(line, cs, ce, false, message));
        for name in expr.variables() {
            if name.starts_with('$') {
                if !is_dynamic(name) {
                    warn(format!("unknown dynamic variable `{name}`"));
                }
            } else if let Some((request, _)) = name.split_once(".response.") {
                if !requests.iter().any(|r| r == request) {
                    warn(format!("no request is named `{request}`"));
                }
            } else if !(lenient || expr.optional || expr.default.is_some()) {
                let base = name.split('.').next().unwrap_or(name);
                if !(defined.iter().any(|v| v == name || v == base) || known.iter().any(|v| v == name)) {
                    warn(format!("variable `{name}` is not defined"));
                }
            }
        }
        for call in &expr.filters {
            if !crate::filters::is_filter(&call.name) && !functions.contains(&call.name) {
                warn(format!("unknown filter `{}`", call.name));
            }
        }
        if let Some(ty) = expr.ty.as_deref().filter(|t| !crate::template::is_known_type(t)) {
            warn(format!("unknown type `{ty}`"));
        }
    }
}

/// `Name: value` with a plausible header name.
fn looks_like_header(line: &str) -> bool {
    line.split_once(':').is_some_and(|(name, _)| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
}

/// A request with no headers whose body is nothing but `Name: value` lines: a blank line stands between the request
/// line and what were meant to be its headers, so they are sent as the body.
fn headers_in_body(text: &str, entry: &HttpEntry) -> Option<Diag> {
    let body = entry.request.body.text.trim();
    let all_headers = !body.is_empty() && body.lines().map(str::trim).filter(|l| !l.is_empty()).all(looks_like_header);
    if !entry.request.headers.is_empty() || !all_headers {
        return None;
    }
    let lines: Vec<&str> = text.lines().collect();
    let first = (entry.request_line..lines.len()).find(|&i| lines[i].trim().is_empty())?;
    let at = (first..lines.len()).find(|&i| !lines[i].trim().is_empty())?;
    let width = lines[at].trim_end().chars().count();
    Some(diag(at + 1, 0, width, false, "this looks like a header, but a blank line above it ends the headers: it is sent as the body".to_string()))
}

/// What is wrong in a `.http` text that can be said without sending it: a request with no URL, a variable
/// nobody defines (not in the file, not in `known`, not a dynamic one), an unknown filter, a directive that
/// does not parse.
pub fn diagnose(text: &str, known: &[String]) -> Vec<Diag> {
    let mut out = Vec::new();
    let file_vars: Vec<String> = file_variables(text).into_iter().map(|v| v.key).collect();
    let functions: Vec<String> = file_vars.iter().filter_map(|k| k.strip_prefix(FUNCTION_KEY)).map(str::to_string).collect();
    let requests = request_names(text);
    let scopes = scopes_of(text);
    let fragments: Vec<String> = blocks(text).iter().filter_map(|(_, _, lines)| fragment_name(lines)).collect();
    for (n, line) in text.lines().enumerate() {
        let lineno = n + 1;
        if file_variable(line).is_some() || is_comment(line) {
            continue;
        }
        let scope = scopes.iter().find(|s| s.first <= lineno && lineno <= s.last);
        // A request sees the file's variables and what its own block defines — not another request's `@let`.
        let mut defined = file_vars.clone();
        defined.extend(scope.map(|s| s.names.clone()).unwrap_or_default());
        let indent = line.chars().count() - line.trim_start().chars().count();
        let span = (indent, line.trim_end().chars().count());
        if let Some(d) = directive(line) {
            out.extend(check_directive(&d, lineno, span, &fragments));
            if d.keyword == "fn" {
                continue; // its body speaks of its own parameters
            }
            let orphan = scope.is_some_and(|s| !s.has_request && !s.is_fragment);
            if orphan && !d.commented && REQUEST_DIRECTIVES.contains(&d.keyword) {
                out.push(diag(lineno, span.0, span.1, false, format!("`@{}` belongs to the request below a `###` title; there is none here, so it does nothing", d.keyword)));
            }
        } else if let Some(word) = directives::unknown_keyword(line) {
            out.push(diag(lineno, span.0, span.1, false, format!("unknown directive `@{word}`")));
        }
        check_expressions(line, lineno, &defined, known, &requests, &functions, scope.is_some_and(|s| s.is_fragment), &mut out);
    }
    for entry in parse_http_file(text) {
        if entry.request.url.trim().is_empty() {
            let width = text.lines().nth(entry.request_line.saturating_sub(1)).map_or(0, |l| l.chars().count());
            out.push(diag(entry.request_line, 0, width, true, "the request has no URL".to_string()));
        }
        out.extend(headers_in_body(text, &entry));
    }
    out.sort_by_key(|d| (d.line, d.start));
    out
}

// ── Environment files ────────────────────────────────────────────────────────────────────────────

fn scalar(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// `http-client.env.json` (and, merged over it, `http-client.private.env.json`) as environments: one per
/// top-level key, `$shared` merged into each, a type guessed from the name (`dev`, `local`, `staging`, `prod`).
pub fn parse_http_env(public: &str, private: Option<&str>) -> Result<Vec<Environment>, String> {
    let read = |text: &str, what: &str| -> Result<serde_json::Map<String, Value>, String> {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(o)) => Ok(o),
            Ok(_) => Err(format!("{what} must be a JSON object of environments")),
            Err(e) => Err(format!("{what} is not valid JSON: {e}")),
        }
    };
    let public = read(public, "http-client.env.json")?;
    let private = private.map(|p| read(p, "http-client.private.env.json")).transpose()?.unwrap_or_default();

    let mut names: Vec<String> = Vec::new();
    for key in public.keys().chain(private.keys()) {
        if key != "$shared" && !names.contains(key) {
            names.push(key.clone());
        }
    }

    let vars_of = |name: &str| -> Vec<KeyValue> {
        let mut vars: Vec<KeyValue> = Vec::new();
        for source in [public.get("$shared"), private.get("$shared"), public.get(name), private.get(name)].into_iter().flatten().filter_map(Value::as_object) {
            for (k, v) in source {
                match vars.iter_mut().find(|r| r.key == *k) {
                    Some(row) => row.value = scalar(v),
                    None => vars.push(KeyValue::new(k, &scalar(v))),
                }
            }
        }
        vars
    };
    Ok(names
        .into_iter()
        .map(|name| {
            let lower = name.to_ascii_lowercase();
            let type_id = ["local", "dev", "staging", "prod"]
                .into_iter()
                .find(|t| lower.contains(t) || (*t == "staging" && (lower.contains("stage") || lower.contains("test"))) || (*t == "prod" && lower.contains("production")))
                .unwrap_or("")
                .to_string();
            Environment { id: crate::slug::slugify(&name), vars: vars_of(&name), name, type_id }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\
### Login
# @name login
# @hirundo-test status == 200
POST {{host}}/api/login
  ?remember=true
Content-Type: application/json

{ \"user\": \"bob\" }

> {% client.global.set(\"t\", response.body.token); %}

###
// no title: named after the path
GET {{host}}/api/items/42
Accept: application/json
Authorization: Bearer {{token}}

### Form
POST {{host}}/form
Content-Type: application/x-www-form-urlencoded

a=1&b=two

### From file
PUT {{host}}/up
Content-Type: application/json

< ./body.json
> ./out.json
";

    #[test]
    fn a_file_is_read_block_by_block() {
        let entries = parse_http_file(FILE);
        assert_eq!(entries.len(), 4);
        let login = &entries[0].request;
        assert_eq!((login.name.as_str(), login.method, login.url.as_str()), ("login", Method::Post, "{{host}}/api/login"));
        assert_eq!(login.params, vec![KeyValue::new("remember", "true")], "the indented line continued the URL");
        assert_eq!((login.body.kind, login.body.text.as_str()), (BodyKind::Json, "{ \"user\": \"bob\" }"));
        assert!(login.headers.is_empty(), "the JSON content type is implied by the body kind");
        assert_eq!(login.tests, "status == 200");
        assert!(entries[0].warnings.iter().any(|w| w.contains("JavaScript")));
    }

    #[test]
    fn the_method_defaults_to_get_and_a_missing_title_is_made_from_the_path() {
        let get = &parse_http_file(FILE)[1].request;
        assert_eq!((get.method, get.name.as_str()), (Method::Get, "GET 42"));
        assert_eq!(get.headers.len(), 2);
    }

    #[test]
    fn form_bodies_and_body_files_are_understood() {
        let entries = parse_http_file(FILE);
        assert_eq!(entries[2].request.body.kind, BodyKind::Form);
        assert_eq!(entries[2].request.body.form, vec![KeyValue::new("a", "1"), KeyValue::new("b", "two")]);
        assert_eq!(entries[3].body_file.as_deref(), Some("./body.json"));
        assert_eq!(entries[3].save_to.as_deref(), Some("./out.json"));
        assert!(entries[3].warnings.iter().any(|w| w.contains("Saving the response")));
    }

    #[test]
    fn a_soap_call_is_recognised_by_its_action() {
        let text = "### Soap\nPOST http://svc/ws\nContent-Type: text/xml\nSOAPAction: \"urn:Op\"\n\n<s:Envelope xmlns:s=\"x\"><s:Body/></s:Envelope>\n";
        let r = &parse_http_file(text)[0].request;
        assert_eq!((r.body.kind, r.soap.action.as_str()), (BodyKind::Soap, "urn:Op"));
    }

    #[test]
    fn requests_survive_a_round_trip_through_the_file() {
        let original: Vec<HttpRequest> = parse_http_file(FILE).into_iter().take(3).map(|e| e.request).collect();
        let text = to_http_file(&original);
        let back: Vec<HttpRequest> = parse_http_file(&text).into_iter().map(|e| e.request).collect();
        assert_eq!(back.len(), 3);
        for (a, b) in original.iter().zip(&back) {
            assert_eq!((&a.name, a.method, &a.url, &a.params, &a.body.kind, &a.body.text, &a.tests), (&b.name, b.method, &b.url, &b.params, &b.body.kind, &b.body.text, &b.tests));
        }
    }

    #[test]
    fn auth_is_written_as_the_header_intellij_reads() {
        let r = HttpRequest { name: "a".into(), url: "http://x".into(), auth: Auth::Bearer { token: "{{t}}".into() }, ..Default::default() };
        assert!(to_http_file(&[r]).contains("Authorization: Bearer {{t}}"));
    }

    #[test]
    fn hirundo_tests_and_lua_travel_in_comments() {
        let r = HttpRequest { name: "t".into(), url: "http://x".into(), tests: "status == 200\n--- lua\nhirundo.expect(true)".into(), ..Default::default() };
        let text = to_http_file(&[r.clone()]);
        assert!(text.contains("# @hirundo-test status == 200") && text.contains("# @hirundo-lua hirundo.expect(true)"));
        assert_eq!(parse_http_file(&text)[0].request.tests, r.tests);
    }

    #[test]
    fn dynamic_variables_are_found_and_valued() {
        let r = HttpRequest { url: "http://x/{{$uuid}}?t={{ $timestamp }}".into(), body: Body { kind: BodyKind::Text, text: "{{$randomInt}} {{$uuid}} {{name}}".into(), form: vec![] }, ..Default::default() };
        assert_eq!(dynamic_names(&r), ["$uuid", "$timestamp", "$randomInt"]);
        let vars = dynamic_vars(&r, 1_762_248_600_000, 7);
        assert_eq!(vars.len(), 3);
        let uuid = &vars[0].value;
        assert_eq!(uuid.len(), 36);
        assert_eq!(&uuid[14..15], "4", "version 4");
        assert_eq!(vars[1].value, "1762248600");
        assert!(vars[2].value.parse::<u32>().unwrap() < 1000);
        assert_eq!(dynamic_value("$uuid", 0, 7), dynamic_value("$uuid", 0, 7), "same entropy, same value");
        assert_ne!(dynamic_value("$uuid", 0, 7), dynamic_value("$uuid", 0, 8));
        let n: i64 = dynamic_value("$random.integer(5, 9)", 0, 3).unwrap().parse().unwrap();
        assert!((5..=9).contains(&n));
        assert_eq!(dynamic_value("$nope", 0, 0), None);
    }

    #[test]
    fn the_iso_timestamp_is_a_real_date() {
        assert_eq!(iso_from_ms(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_from_ms(1_762_248_600_000), "2025-11-04T09:30:00Z");
    }

    #[test]
    fn intellij_environment_files_become_environments() {
        let public = r#"{ "$shared": { "api": "v1" }, "dev": { "host": "localhost:8080", "token": "" }, "production": { "host": "https://api.example.com" } }"#;
        let private = r#"{ "dev": { "token": "secret" } }"#;
        let envs = parse_http_env(public, Some(private)).unwrap();
        assert_eq!(envs.iter().map(|e| (e.id.as_str(), e.type_id.as_str())).collect::<Vec<_>>(), [("dev", "dev"), ("production", "prod")]);
        let dev = &envs[0];
        assert_eq!(dev.vars.iter().map(|v| (v.key.as_str(), v.value.as_str())).collect::<Vec<_>>(), [("api", "v1"), ("host", "localhost:8080"), ("token", "secret")], "private beats public, $shared first");
        assert!(parse_http_env("[1]", None).unwrap_err().contains("object"));
        assert!(parse_http_env("{", None).unwrap_err().contains("not valid JSON"));
    }

    #[test]
    fn entries_know_their_lines_and_file_variables_are_not_requests() {
        let text = "@host = http://x\n@token=abc\n\n### One\nGET {{host}}/a\n\n### Two\n# note\nPOST {{host}}/b\n";
        let entries = parse_http_file(text);
        assert_eq!(entries.len(), 2, "the @ lines before the first ### are variables, not a request");
        assert_eq!((entries[0].start_line, entries[0].request_line, entries[0].end_line), (4, 5, 6));
        assert_eq!((entries[1].start_line, entries[1].request_line), (7, 9));
        assert_eq!(file_variables(text), vec![KeyValue::new("host", "http://x"), KeyValue::new("token", "abc")]);
    }

    #[test]
    fn a_request_with_no_url_and_an_undefined_variable_are_reported_where_they_are() {
        let text = "@a = 1\n### x\nGET\n\n### y\nGET {{a}}/{{b}}/{{$uuid}}/{{$nope}}\n";
        let d = diagnose(text, &["known".to_string()]);
        assert!(d.iter().any(|x| x.error && x.line == 3 && x.message.contains("no URL")), "{d:?}");
        let b = d.iter().find(|x| x.message.contains("`b`")).unwrap();
        assert_eq!((b.line, b.start, b.end, b.error), (6, 10, 15, false));
        assert!(d.iter().any(|x| x.message.contains("$nope")));
        assert!(!d.iter().any(|x| x.message.contains("`a`") || x.message.contains("$uuid")), "defined and dynamic variables are fine");
        assert!(diagnose("### z\nGET {{known}}/x\n", &["known".to_string()]).is_empty());
    }

    #[test]
    fn bare_directives_fill_the_entry() {
        let text = "@fragment json\nAccept: application/json\n\n### Make\n@name make\n@if env != \"prod\"\n@let trace = $uuid\n@for id in 1..3\n@expect status 201\n@retry 2 on 503 backoff 100ms\n@timeout 5s\nPOST {{host}}/x\n@use json\n\n{\"a\": 1}\n";
        let entries = parse_http_file(text);
        assert_eq!(entries.len(), 1, "the fragment is not a request");
        let e = &entries[0];
        assert_eq!(e.title, "make");
        assert_eq!(e.directives.when.as_ref().map(|c| c.expr.as_str()), Some("env != \"prod\""));
        assert_eq!(e.directives.lets, vec![("trace".to_string(), "$uuid".to_string())]);
        assert_eq!(e.directives.loops.len(), 1);
        assert_eq!(e.directives.retry.as_ref().map(|r| r.times), Some(2));
        assert_eq!(e.request.settings.timeout_ms, 5000);
        assert_eq!(e.request.tests, "status == 201");
        assert!(e.request.headers.iter().any(|h| h.key == "Accept"), "the fragment's header was added");
    }

    #[test]
    fn an_expression_with_spaces_does_not_cut_the_url_and_a_switched_off_row_survives() {
        let text = "### q\nGET {{host}}/a\n  ?x={{x ?? 1}}\n  &y={{y | upper}}\n  #&z=3\n  @if debug\n  &d=1\n";
        let e = &parse_http_file(text)[0];
        assert_eq!(e.request.url, "{{host}}/a");
        let keys: Vec<(&str, &str, bool)> = e.request.params.iter().map(|p| (p.key.as_str(), p.value.as_str(), p.enabled)).collect();
        assert_eq!(keys, vec![("x", "{{x ?? 1}}", true), ("y", "{{y | upper}}", true), ("d", "1", true), ("z", "3", false)]);
        assert_eq!(e.directives.rows.len(), 1);
        assert_eq!(e.directives.rows[0].key, "d");
        let written = to_http_file(&[e.request.clone()]);
        assert!(written.contains("#&z=3"), "{written}");
    }

    #[test]
    fn unknown_directives_filters_and_conditions_are_reported() {
        let d = diagnose("### a\n@frob x\n@if a ==\nGET http://x/{{v | nope}}\n", &[]);
        assert!(d.iter().any(|x| x.message.contains("@frob")));
        assert!(d.iter().any(|x| x.message.contains("condition")));
        assert!(d.iter().any(|x| x.message.contains("unknown filter")));
    }

    #[test]
    fn headers_after_a_blank_line_are_flagged_as_the_body() {
        let d = diagnose("### a\nGET http://x\n\nAccept: a/b\nX-Id: 1\n", &[]);
        assert!(d.iter().any(|x| x.line == 4 && x.message.contains("sent as the body")), "{d:?}");
        let fine = diagnose("### a\nPOST http://x\nContent-Type: application/json\n\n{\"a\": 1}\n", &[]);
        assert!(fine.is_empty(), "{fine:?}");
    }

    #[test]
    fn a_secret_with_a_bracket_is_just_text() {
        let text = "@chiave = ab[c]d]\n@other = x(y\n@claims = {\n a: 1\n}\n";
        let vars = file_variables(text);
        assert_eq!(vars[0], KeyValue::new("chiave", "ab[c]d]"));
        assert_eq!(vars[1], KeyValue::new("other", "x(y"), "an unclosed bracket in the middle of a value takes nothing after it");
        assert_eq!(vars[2], KeyValue::new("claims", "{ a: 1 }"));
    }

    #[test]
    fn a_fn_line_defines_a_function_and_is_not_a_request() {
        let text = "@fn bearer(claims, key) = claims | jwt(key | sha256(\"key\"))\n\n### a\nGET http://x\nAuthorization: Bearer {{ c | bearer(k) }}\n";
        let vars = file_variables(text);
        assert_eq!(vars, vec![KeyValue::new("fn bearer", "claims, key = claims | jwt(key | sha256(\"key\"))")]);
        assert_eq!(parse_http_file(text).len(), 1);
        let d = diagnose(text, &["c".to_string(), "k".to_string()]);
        assert!(d.is_empty(), "the function's own parameters and its use are fine: {d:?}");
        let bad = diagnose("@fn oops = 1\n### a\nGET http://x\n", &[]);
        assert!(bad.iter().any(|x| x.line == 1 && x.error), "{bad:?}");
        let unknown = diagnose("### a\nGET http://x/{{ a | nofn }}\n", &["a".to_string()]);
        assert!(unknown.iter().any(|x| x.message.contains("unknown filter")), "{unknown:?}");
    }

    #[test]
    fn a_fragment_carries_its_lets_to_every_request_that_uses_it() {
        let text = "### auth\n@fragment auth\n@let token = {{ secret | sha256 }}\nAuthorization: Bearer {{token}}\n\n### a\n@use auth\nGET http://x/a\n\n### b\n@use auth\nGET http://x/b\n";
        let entries = parse_http_file(text);
        assert_eq!(entries.len(), 2, "the fragment is not a request");
        for e in &entries {
            assert_eq!(e.directives.lets.len(), 1, "{:?}", e.directives.lets);
            assert_eq!(e.directives.lets[0].0, "token");
            assert!(e.request.headers.iter().any(|h| h.key == "Authorization"));
        }
        // The variable is defined by the fragment, not missing; and the fragment itself is not nagged about it.
        let d = diagnose(&text.replace("{{ secret | sha256 }}", "abc"), &[]);
        assert!(d.is_empty(), "{d:?}");
    }

    #[test]
    fn a_let_belongs_to_the_request_of_its_block() {
        // Above the first `###` there is no request: the @let does nothing, and the request below does not see it.
        let d = diagnose("@let claims = {a: 1}\n\n### r\nGET http://x\nX: {{claims}}\n", &[]);
        assert!(d.iter().any(|x| x.line == 1 && x.message.contains("belongs to the request")), "{d:?}");
        assert!(d.iter().any(|x| x.line == 5 && x.message.contains("claims")), "{d:?}");
        // Under its own title it is defined for that request.
        let ok = diagnose("### r\n@let claims = {a: 1}\nGET http://x\nX: {{claims}}\n", &[]);
        assert!(ok.is_empty(), "{ok:?}");
        // And not for the next one.
        let other = diagnose("### a\n@let c = 1\nGET http://x\n\n### b\nGET http://y/{{c}}\n", &[]);
        assert!(other.iter().any(|x| x.line == 6), "{other:?}");
    }

    #[test]
    fn a_map_can_be_written_over_several_lines() {
        let text = "### a\n@let claims = {\n  iat: 1,\n  ok: true\n}\nGET http://x\n";
        let e = &parse_http_file(text)[0];
        assert_eq!(e.directives.lets, vec![("claims".to_string(), "{ iat: 1, ok: true }".to_string())]);
        assert_eq!(e.request.url, "http://x", "the lines of the map are not the request");
        assert_eq!(file_variables("@m = [\n a,\n b\n]\n")[0].value, "[ a, b ]");
        // A bracket that is never closed leaves the line alone instead of swallowing the request.
        let open = &parse_http_file("### a\n@let x = {\nGET http://y\n")[0];
        assert_eq!(open.request.url, "http://y");
    }
}
