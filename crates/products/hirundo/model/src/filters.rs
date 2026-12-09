//! The filters of `{{ value | filter(args) | … }}` — a small shell-like toolbox for shaping a value.
//!
//! A filter takes the value so far (text, or a list of texts) and its arguments and gives back a new value.
//! Filters chain left to right, like a pipe: `{{ name | trim | lower | urlencode }}`.
//!
//! Lists and maps are **plain text** with a convention: `[a, b, c]` or `a,b,c` is a list; `{k: v, k2: v2}`, a
//! JSON object or `k=v&k2=v2` is a map. Nothing is declared: a variable holding such text works with the list
//! and map filters (`split`, `join`, `pick`, `query`, …), so a response body can feed them directly.
//!
//! [`FILTER_CATALOG`] is the single description of what exists — completion, hover and the documentation read it.

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;

use crate::kv::{percent_decode, percent_encode};
use crate::scan::{find_top, split_top, unquote};

/// How a list is laid out when it ends up in a query or a form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListStyle {
    /// Items joined with commas.
    Plain,
    /// One parameter per item with the same name: `id=1&id=2`.
    Repeat,
    /// One parameter per item with an index: `id[0]=1&id[1]=2`.
    Indexed,
    /// Items are `key=value` pairs: a row holding it becomes one parameter per pair.
    Pairs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Text(String),
    List(Vec<String>, ListStyle),
}

impl Value {
    /// The value as one text.
    pub fn text(&self) -> String {
        match self {
            Value::Text(s) => s.clone(),
            Value::List(items, ListStyle::Pairs) => items
                .iter()
                .map(|i| {
                    let (k, v) = split_pair(i);
                    format!("{}={}", percent_encode(k), percent_encode(v))
                })
                .collect::<Vec<_>>()
                .join("&"),
            Value::List(items, _) => items.join(","),
        }
    }

    fn items(&self) -> Vec<String> {
        match self {
            Value::Text(s) => parse_list(s),
            Value::List(items, _) => items.clone(),
        }
    }
}

/// `k=v` as `(k, v)`; a lone `k` has an empty value.
pub fn split_pair(item: &str) -> (&str, &str) {
    item.split_once('=').unwrap_or((item, ""))
}

/// A list from text: `[a, "b c", 3]`, `a,b,c`, or one item per line.
pub fn parse_list(text: &str) -> Vec<String> {
    let t = text.trim();
    if t.is_empty() {
        return Vec::new();
    }
    let inner = t.strip_prefix('[').and_then(|r| r.strip_suffix(']')).unwrap_or(t);
    let sep = if inner.contains('\n') && find_top(inner, ",").is_none() { "\n" } else { "," };
    split_top(inner, sep).into_iter().map(|s| unquote(s.trim())).collect()
}

/// A map from text: `{a: 1, b: "x"}`, a JSON object, `a=1&b=2`, or one `key: value` per line. Order is kept.
pub fn parse_map(text: &str) -> Vec<(String, String)> {
    parse_map_raw(text).into_iter().map(|(k, v)| (k, unquote(&v))).collect()
}

/// [`parse_map`] with each value as it was written, quotes included: `"1"` is a text, `1` a number.
fn parse_map_raw(text: &str) -> Vec<(String, String)> {
    let t = text.trim();
    let inner = t.strip_prefix('{').and_then(|r| r.strip_suffix('}')).unwrap_or(t);
    let sep = if find_top(inner, ",").is_some() {
        ","
    } else if inner.contains('\n') {
        "\n"
    } else if find_top(inner, "&").is_some() && !inner.contains(':') {
        "&"
    } else {
        ","
    };
    split_top(inner, sep)
        .into_iter()
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(|e| match [find_top(e, ":"), find_top(e, "=")].into_iter().flatten().min() {
            Some(at) => (unquote(e[..at].trim()), e[at + 1..].trim().to_string()),
            None => (unquote(e), String::new()),
        })
        .collect()
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\""))
}

/// A map as text again, in the form [`parse_map`] reads back.
pub fn map_text(pairs: &[(String, String)]) -> String {
    format!("{{{}}}", pairs.iter().map(|(k, v)| format!("{}: {}", json_str(k), json_str(v))).collect::<Vec<_>>().join(", "))
}

/// A claims or header map as compact JSON, in the order written. A value written in quotes is a string; a bare
/// number, `true`, `false`, `null`, object or array is taken as JSON; any other bare word is a string.
fn json_object(map: &str) -> String {
    let members: Vec<String> = parse_map_raw(map)
        .into_iter()
        .map(|(k, raw)| {
            let value = if raw.starts_with('"') {
                json_str(&unquote(&raw))
            } else if serde_json::from_str::<serde_json::Value>(&raw).is_ok() {
                raw
            } else {
                json_str(&raw)
            };
            format!("{}:{value}", json_str(&k))
        })
        .collect();
    format!("{{{}}}", members.join(","))
}

/// The bytes of a signing key: the text itself, or `hex:…` / `base64:…` when the key is binary — a SHA-256 digest used
/// as the secret, say, which is 32 raw bytes that no text spells.
fn key_bytes(key: &str) -> Result<Vec<u8>, String> {
    if let Some(digits) = key.strip_prefix("hex:") {
        return unhex(digits.trim());
    }
    if let Some(b64) = key.strip_prefix("base64:") {
        let b64 = b64.trim();
        return STANDARD.decode(b64).or_else(|_| URL_SAFE_NO_PAD.decode(b64.trim_end_matches('='))).map_err(|_| "filter `jwt`: the base64 key is not valid Base64".to_string());
    }
    Ok(key.as_bytes().to_vec())
}

/// `header.payload.signature` for the claims in `claims`. Supports `HS256` and `none`.
fn sign_jwt(claims: &str, key: &str, alg: &str, extra_header: &str) -> Result<String, String> {
    let alg = alg.trim();
    let normalized = if alg.eq_ignore_ascii_case("none") { "none".to_string() } else { alg.to_ascii_uppercase() };
    if normalized != "HS256" && normalized != "none" {
        return Err(format!("filter `jwt`: the algorithm `{alg}` is not supported (HS256, none)"));
    }
    let mut header = vec![("alg".to_string(), format!("\"{normalized}\"")), ("typ".to_string(), "\"JWT\"".to_string())];
    for (k, v) in parse_map_raw(extra_header) {
        match header.iter_mut().find(|(name, _)| *name == k) {
            Some(slot) => slot.1 = v,
            None => header.push((k, v)),
        }
    }
    let header_json = json_object(&format!("{{{}}}", header.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join(", ")));
    let signing_input = format!("{}.{}", URL_SAFE_NO_PAD.encode(header_json.as_bytes()), URL_SAFE_NO_PAD.encode(json_object(claims).as_bytes()));
    let signature = if normalized == "none" { String::new() } else { URL_SAFE_NO_PAD.encode(hmac_sha256(&key_bytes(key)?, signing_input.as_bytes())) };
    Ok(format!("{signing_input}.{signature}"))
}

/// One part (0 header, 1 payload) of a JWT, decoded to its JSON text.
fn jwt_part(token: &str, index: usize) -> Result<String, String> {
    let part = token.trim().trim_start_matches("Bearer ").split('.').nth(index).ok_or("filter `jwt_payload`: not a JWT (header.payload.signature)")?;
    let bytes = URL_SAFE_NO_PAD.decode(part.trim_end_matches('=')).map_err(|_| "a JWT part is not valid Base64".to_string())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn list_text(items: &[String]) -> String {
    format!("[{}]", items.iter().map(|i| json_str(i)).collect::<Vec<_>>().join(", "))
}

// ── The catalog ──────────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct FilterInfo {
    pub group: &'static str,
    pub name: &'static str,
    /// The arguments as written in a call, `""` when it takes none.
    pub args: &'static str,
    pub help: &'static str,
}

const fn f(group: &'static str, name: &'static str, args: &'static str, help: &'static str) -> FilterInfo {
    FilterInfo { group, name, args, help }
}

/// Every filter, grouped. Aliases are listed in the help of the main name.
pub const FILTER_CATALOG: &[FilterInfo] = &[
    f("text", "upper", "", "UPPER CASE (alias: uppercase)"),
    f("text", "lower", "", "lower case (alias: lowercase)"),
    f("text", "capitalize", "", "First letter up, the rest down"),
    f("text", "trim", "", "Without the spaces around"),
    f("text", "replace", "from, to", "Every `from` replaced by `to` (alias: sed)"),
    f("text", "remove", "text", "Every `text` taken out"),
    f("text", "tr", "chars, with", "Each char of `chars` becomes the one at the same place in `with`; with no `with` they are deleted"),
    f("text", "prefix", "text", "`text` in front"),
    f("text", "suffix", "text", "`text` at the end"),
    f("text", "default", "text", "`text` when the value is empty"),
    f("text", "left", "n", "The first n characters"),
    f("text", "right", "n", "The last n characters"),
    f("text", "substr", "start, length", "length characters from start (0-based)"),
    f("text", "pad_left", "n, char", "Padded on the left to n characters (default char: space)"),
    f("text", "pad_right", "n, char", "Padded on the right to n characters"),
    f("text", "slug", "", "`Hello World!` → `hello-world`"),
    f("text", "snake", "", "`Hello World` → `hello_world`"),
    f("text", "kebab", "", "`Hello World` → `hello-world`"),
    f("text", "camel", "", "`hello world` → `helloWorld`"),
    f("text", "length", "", "Characters of a text, items of a list (aliases: len, wc)"),
    f("text", "then", "yes, no", "`yes` when the value is set (not empty, `false` or `0`), else `no`"),
    f("lines", "lines", "", "The text as a list, one item per line"),
    f("lines", "words", "", "The text as a list of words"),
    f("lines", "head", "n", "The first n lines (or items of a list)"),
    f("lines", "tail", "n", "The last n lines (or items of a list)"),
    f("lines", "cut", "separator, n", "The n-th field (from 1) of the text split at `separator`"),
    f("lines", "grep", "text", "Only the items containing `text`"),
    f("lines", "grep_v", "text", "Only the items NOT containing `text`"),
    f("list", "split", "separator", "The text as a list, cut at `separator` (default `,`)"),
    f("list", "join", "separator", "The items as one text (default separator `,`)"),
    f("list", "csv", "", "Items joined with commas"),
    f("list", "repeat", "", "In a query: one parameter per item with the same name, `id=1&id=2`"),
    f("list", "indexed", "", "In a query: one parameter per item with an index, `id[0]=1&id[1]=2`"),
    f("list", "first", "", "The first item"),
    f("list", "last", "", "The last item"),
    f("list", "nth", "i", "The item at position i (0-based)"),
    f("list", "take", "n", "The first n items"),
    f("list", "skip", "n", "Without the first n items"),
    f("list", "count", "", "How many items"),
    f("list", "sort", "", "Sorted (numerically when every item is a number)"),
    f("list", "uniq", "", "Without repeated items"),
    f("list", "compact", "", "Without empty items"),
    f("list", "reverse", "", "In reverse order (alias: rev; also reverses a text)"),
    f("list", "sum", "", "The sum of the numbers in the list"),
    f("map", "query", "", "A map as parameters: only the entries that have a value. In a query row it spreads into parameters (alias: pairs)"),
    f("map", "keys", "", "The keys of a map, as a list"),
    f("map", "values", "", "The values of a map, as a list"),
    f("map", "pick", "key, …", "A map with only these keys"),
    f("map", "omit", "key, …", "A map without these keys"),
    f("map", "merge", "map", "The map with the entries of another one added (the other wins)"),
    f("map", "get", "key", "The value of a key"),
    f("map", "compactmap", "", "A map without the entries that have no value"),
    f("encode", "urlencode", "", "Percent-encoded for a URL (alias: url)"),
    f("encode", "urldecode", "", "Percent-decoded"),
    f("encode", "base64", "", "Base64 (alias: b64)"),
    f("encode", "base64url", "", "URL-safe Base64 without padding"),
    f("encode", "unbase64", "", "Decoded from Base64 (alias: b64d)"),
    f("encode", "hex", "", "Each byte as two hex digits (alias: xxd)"),
    f("encode", "unhex", "", "Hex digits back to text"),
    f("encode", "json", "", "As a JSON string, quotes included"),
    f("encode", "html", "", "`&` `<` `>` `\"` escaped"),
    f("jwt", "jwt", "key, algorithm, header", "The claims map as a signed JWT. Algorithms: HS256 (default), none. `header` adds header fields: `{kid: k1}`"),
    f("jwt", "jwt_payload", "", "The claims of a JWT, as JSON (the signature is not checked)"),
    f("jwt", "jwt_header", "", "The header of a JWT, as JSON"),
    f("hash", "sha256", "encoding", "SHA-256 as hex (or `base64`, `base64url`, `key` for a `jwt` signing key)"),
    f("hash", "hmac_sha256", "key, encoding", "HMAC-SHA-256 with `key` (text, or `hex:…` / `base64:…` for binary), as hex (or `base64`, `base64url`)"),
    f("number", "add", "n", "Plus n. On a date or timestamp n is a duration: `add(-7d)`, `add(2h)`"),
    f("number", "sub", "n", "Minus n"),
    f("number", "mul", "n", "Times n"),
    f("number", "div", "n", "Divided by n"),
    f("number", "mod", "n", "Remainder of the division by n"),
    f("number", "abs", "", "Without the sign"),
    f("number", "round", "decimals", "Rounded (default 0 decimals)"),
    f("number", "floor", "", "Rounded down"),
    f("number", "ceil", "", "Rounded up"),
    f("number", "min", "n", "The smaller of the value and n"),
    f("number", "max", "n", "The larger of the value and n"),
    f("date", "date", "", "The day of a timestamp, `2026-12-24`"),
    f("date", "epoch", "", "A date or timestamp as seconds since 1970"),
    f("date", "iso", "", "Seconds since 1970 as `2026-12-24T10:00:00Z`"),
    f("json", "jp", "path", "The value at `path` in a JSON text: `user.id`, `items[0].name`, `$.total` (aliases: jq, path)"),
    f("json", "pretty", "", "JSON indented"),
    f("json", "minify", "", "JSON on one line"),
];

/// Whether `name` is a filter (aliases included).
pub fn is_filter(name: &str) -> bool {
    canonical(name).is_some()
}

fn canonical(name: &str) -> Option<&'static str> {
    let main = match name {
        "uppercase" => "upper",
        "lowercase" => "lower",
        "sed" => "replace",
        "len" | "wc" => "length",
        "rev" => "reverse",
        "pairs" | "spread" => "query",
        "url" => "urlencode",
        "b64" => "base64",
        "b64d" => "unbase64",
        "xxd" => "hex",
        "jq" | "path" => "jp",
        other => other,
    };
    FILTER_CATALOG.iter().find(|i| i.name == main).map(|i| i.name)
}

// ── Applying ─────────────────────────────────────────────────────────────────────────────────────

fn arg<'a>(args: &'a [String], i: usize, filter: &str) -> Result<&'a str, String> {
    args.get(i).map(String::as_str).ok_or_else(|| format!("filter `{filter}` needs an argument"))
}

fn count(args: &[String], filter: &str) -> Result<usize, String> {
    let a = arg(args, 0, filter)?;
    a.trim().parse().map_err(|_| format!("filter `{filter}`: `{a}` is not a count"))
}

fn num(text: &str, filter: &str) -> Result<f64, String> {
    text.trim().parse().map_err(|_| format!("filter `{filter}`: `{}` is not a number", text.trim()))
}

fn number_text(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

fn truthy(s: &str) -> bool {
    let s = s.trim();
    !(s.is_empty() || s == "false" || s == "0")
}

fn words_of(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

fn encode_bytes(bytes: &[u8], encoding: &str) -> Result<String, String> {
    match encoding {
        "" | "hex" => Ok(hex_of(bytes)),
        "base64" => Ok(STANDARD.encode(bytes)),
        "base64url" => Ok(URL_SAFE_NO_PAD.encode(bytes)),
        // `hex:…`, the spelling `jwt` reads back as those bytes: a digest used as a signing key.
        "key" => Ok(format!("hex:{}", hex_of(bytes))),
        other => Err(format!("unknown encoding `{other}` (hex, base64, base64url, key)")),
    }
}

fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>, String> {
    let digits: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if digits.len() % 2 != 0 {
        return Err("filter `unhex`: an odd number of hex digits".to_string());
    }
    digits
        .chunks(2)
        .map(|p| std::str::from_utf8(p).ok().and_then(|h| u8::from_str_radix(h, 16).ok()).ok_or_else(|| "filter `unhex`: not hex digits".to_string()))
        .collect()
}

fn sorted(mut items: Vec<String>) -> Vec<String> {
    let numbers: Option<Vec<f64>> = items.iter().map(|i| i.trim().parse().ok()).collect();
    if numbers.is_some() {
        items.sort_by(|a, b| a.trim().parse::<f64>().unwrap_or(0.0).total_cmp(&b.trim().parse::<f64>().unwrap_or(0.0)));
    } else {
        items.sort();
    }
    items
}

/// Apply the filter `name` to `v`. An error names the filter and says what was wrong; the caller keeps the value.
pub fn apply(name: &str, v: &Value, args: &[String]) -> Result<Value, String> {
    let main = canonical(name).ok_or_else(|| format!("unknown filter `{name}`"))?;
    let text = v.text();
    let t = |s: String| Ok(Value::Text(s));
    let list = |items: Vec<String>| Ok(Value::List(items, ListStyle::Plain));
    match main {
        "upper" => t(text.to_uppercase()),
        "lower" => t(text.to_lowercase()),
        "capitalize" => {
            let mut cs = text.chars();
            t(cs.next().map(|c| c.to_uppercase().collect::<String>() + &cs.as_str().to_lowercase()).unwrap_or_default())
        }
        "trim" => t(text.trim().to_string()),
        "replace" => t(text.replace(arg(args, 0, main)?, args.get(1).map_or("", String::as_str))),
        "remove" => t(text.replace(arg(args, 0, main)?, "")),
        "tr" => {
            let (from, to): (Vec<char>, Vec<char>) = (arg(args, 0, main)?.chars().collect(), args.get(1).map_or(Vec::new(), |s| s.chars().collect()));
            t(text
                .chars()
                .filter_map(|c| match from.iter().position(|f| *f == c) {
                    Some(i) if to.is_empty() => {
                        let _ = i;
                        None
                    }
                    Some(i) => Some(*to.get(i).unwrap_or(to.last().unwrap_or(&c))),
                    None => Some(c),
                })
                .collect())
        }
        "prefix" => t(format!("{}{text}", arg(args, 0, main)?)),
        "suffix" => t(format!("{text}{}", arg(args, 0, main)?)),
        "default" => t(if text.is_empty() { arg(args, 0, main)?.to_string() } else { text }),
        "left" => t(text.chars().take(count(args, main)?).collect()),
        "right" => {
            let n = count(args, main)?;
            let all: Vec<char> = text.chars().collect();
            t(all[all.len().saturating_sub(n)..].iter().collect())
        }
        "substr" => {
            let start: usize = arg(args, 0, main)?.trim().parse().map_err(|_| "filter `substr`: the start is not a number".to_string())?;
            let len = args.get(1).and_then(|l| l.trim().parse().ok()).unwrap_or(usize::MAX);
            t(text.chars().skip(start).take(len).collect())
        }
        "pad_left" | "pad_right" => {
            let n = count(args, main)?;
            let pad = args.get(1).and_then(|p| p.chars().next()).unwrap_or(' ');
            let missing = n.saturating_sub(text.chars().count());
            let fill: String = std::iter::repeat(pad).take(missing).collect();
            t(if main == "pad_left" { format!("{fill}{text}") } else { format!("{text}{fill}") })
        }
        "slug" | "kebab" => t(words_of(&text).join("-").to_lowercase()),
        "snake" => t(words_of(&text).join("_").to_lowercase()),
        "camel" => t(words_of(&text)
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let lower = w.to_lowercase();
                if i == 0 {
                    lower
                } else {
                    let mut cs = lower.chars();
                    cs.next().map(|c| c.to_uppercase().collect::<String>() + cs.as_str()).unwrap_or_default()
                }
            })
            .collect()),
        "length" => t(match v {
            Value::List(items, _) => items.len(),
            Value::Text(s) => s.chars().count(),
        }
        .to_string()),
        "then" => {
            let (yes, no) = (arg(args, 0, main)?, args.get(1).map_or("", String::as_str));
            t(if truthy(&text) { yes } else { no }.to_string())
        }
        "lines" => list(text.lines().map(str::to_string).collect()),
        "words" => list(text.split_whitespace().map(str::to_string).collect()),
        "head" | "tail" => {
            let n = count(args, main)?;
            let items: Vec<String> = match v {
                Value::List(items, _) => items.clone(),
                Value::Text(s) => s.lines().map(str::to_string).collect(),
            };
            let kept: Vec<String> = if main == "head" { items.into_iter().take(n).collect() } else { items.iter().skip(items.len().saturating_sub(n)).cloned().collect() };
            match v {
                Value::List(_, style) => Ok(Value::List(kept, *style)),
                Value::Text(_) => t(kept.join("\n")),
            }
        }
        "cut" => {
            let (sep, n) = (arg(args, 0, main)?, args.get(1).and_then(|n| n.trim().parse::<usize>().ok()).unwrap_or(1));
            t(text.split(sep).nth(n.saturating_sub(1)).unwrap_or_default().to_string())
        }
        "grep" | "grep_v" => {
            let needle = arg(args, 0, main)?;
            let keep = main == "grep";
            list(v.items().into_iter().filter(|i| i.contains(needle) == keep).collect())
        }
        "split" => list(text.split(args.first().map_or(",", String::as_str)).map(|s| s.trim().to_string()).collect()),
        "join" => t(v.items().join(args.first().map_or(",", String::as_str))),
        "csv" => t(v.items().join(",")),
        "repeat" => Ok(Value::List(v.items(), ListStyle::Repeat)),
        "indexed" => Ok(Value::List(v.items(), ListStyle::Indexed)),
        "first" => t(v.items().into_iter().next().unwrap_or_default()),
        "last" => t(v.items().pop().unwrap_or_default()),
        "nth" => t(v.items().get(count(args, main)?).cloned().unwrap_or_default()),
        "take" => list(v.items().into_iter().take(count(args, main)?).collect()),
        "skip" => list(v.items().into_iter().skip(count(args, main)?).collect()),
        "count" => t(v.items().len().to_string()),
        "sort" => list(sorted(v.items())),
        "uniq" => {
            let mut seen: Vec<String> = Vec::new();
            for i in v.items() {
                if !seen.contains(&i) {
                    seen.push(i);
                }
            }
            list(seen)
        }
        "compact" => list(v.items().into_iter().filter(|i| !i.trim().is_empty()).collect()),
        "reverse" => match v {
            Value::List(items, style) => Ok(Value::List(items.iter().rev().cloned().collect(), *style)),
            Value::Text(s) => {
                let parsed = parse_list(s);
                if s.trim_start().starts_with('[') {
                    list(parsed.into_iter().rev().collect())
                } else {
                    t(s.chars().rev().collect())
                }
            }
        },
        "sum" => {
            let mut total = 0.0;
            for i in v.items() {
                total += num(&i, main)?;
            }
            t(number_text(total))
        }
        "query" => Ok(Value::List(parse_map(&text).into_iter().filter(|(_, val)| !val.is_empty()).map(|(k, val)| format!("{k}={val}")).collect(), ListStyle::Pairs)),
        "keys" => list(parse_map(&text).into_iter().map(|(k, _)| k).collect()),
        "values" => list(parse_map(&text).into_iter().map(|(_, val)| val).collect()),
        "pick" | "omit" => {
            let wanted: Vec<&str> = args.iter().flat_map(|a| a.split(',')).map(str::trim).collect();
            let keep = main == "pick";
            t(map_text(&parse_map(&text).into_iter().filter(|(k, _)| wanted.contains(&k.as_str()) == keep).collect::<Vec<_>>()))
        }
        "merge" => {
            let mut map = parse_map(&text);
            for (k, val) in parse_map(arg(args, 0, main)?) {
                match map.iter_mut().find(|(existing, _)| *existing == k) {
                    Some(slot) => slot.1 = val,
                    None => map.push((k, val)),
                }
            }
            t(map_text(&map))
        }
        "get" => {
            let key = arg(args, 0, main)?;
            t(parse_map(&text).into_iter().find(|(k, _)| k == key).map(|(_, val)| val).unwrap_or_default())
        }
        "compactmap" => t(map_text(&parse_map(&text).into_iter().filter(|(_, val)| !val.is_empty()).collect::<Vec<_>>())),
        "urlencode" => t(percent_encode(&text)),
        "urldecode" => t(percent_decode(&text)),
        "base64" => t(STANDARD.encode(text.as_bytes())),
        "base64url" => t(URL_SAFE_NO_PAD.encode(text.as_bytes())),
        "unbase64" => {
            let bytes = STANDARD.decode(text.trim()).or_else(|_| URL_SAFE_NO_PAD.decode(text.trim().trim_end_matches('='))).map_err(|_| "filter `unbase64`: not valid Base64".to_string())?;
            t(String::from_utf8_lossy(&bytes).into_owned())
        }
        "hex" => t(hex_of(text.as_bytes())),
        "unhex" => t(String::from_utf8_lossy(&unhex(&text)?).into_owned()),
        "json" => t(json_str(&text)),
        "html" => t(text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")),
        "jwt" => t(sign_jwt(&text, arg(args, 0, main).unwrap_or(""), args.get(1).map_or("HS256", String::as_str), args.get(2).map_or("", String::as_str))?),
        "jwt_payload" => t(jwt_part(&text, 1)?),
        "jwt_header" => t(jwt_part(&text, 0)?),
        "sha256" => t(encode_bytes(&sha256(text.as_bytes()), args.first().map_or("", String::as_str))?),
        "hmac_sha256" => t(encode_bytes(&hmac_sha256(&key_bytes(arg(args, 0, main)?)?, text.as_bytes()), args.get(1).map_or("", String::as_str))?),
        "add" | "sub" => {
            let amount = arg(args, 0, main)?;
            let sign = if main == "sub" { -1 } else { 1 };
            match (crate::stamp::parse(&text), crate::stamp::duration_secs(amount)) {
                (Some(stamp), Some(secs)) => t(crate::stamp::shifted(stamp, sign * secs)),
                _ => t(number_text(num(&text, main)? + f64::from(sign as i32) * num(amount, main)?)),
            }
        }
        "mul" => t(number_text(num(&text, main)? * num(arg(args, 0, main)?, main)?)),
        "div" => {
            let by = num(arg(args, 0, main)?, main)?;
            if by == 0.0 {
                return Err("filter `div`: division by zero".to_string());
            }
            t(number_text(num(&text, main)? / by))
        }
        "mod" => {
            let by = num(arg(args, 0, main)?, main)?;
            if by == 0.0 {
                return Err("filter `mod`: division by zero".to_string());
            }
            t(number_text(num(&text, main)? % by))
        }
        "abs" => t(number_text(num(&text, main)?.abs())),
        "round" => {
            let places = args.first().and_then(|p| p.trim().parse::<i32>().ok()).unwrap_or(0);
            let scale = 10f64.powi(places);
            t(number_text((num(&text, main)? * scale).round() / scale))
        }
        "floor" => t(number_text(num(&text, main)?.floor())),
        "ceil" => t(number_text(num(&text, main)?.ceil())),
        "min" => t(number_text(num(&text, main)?.min(num(arg(args, 0, main)?, main)?))),
        "max" => t(number_text(num(&text, main)?.max(num(arg(args, 0, main)?, main)?))),
        "date" => t(crate::stamp::parse(&text).map(crate::stamp::day_text).ok_or("filter `date`: not a date or timestamp")?),
        "epoch" => t(crate::stamp::parse(&text).map(crate::stamp::epoch_secs).ok_or("filter `epoch`: not a date or timestamp")?.to_string()),
        "iso" => {
            let secs: i64 = text.trim().parse().map_err(|_| "filter `iso`: not seconds since 1970".to_string())?;
            t(crate::httpfile::iso_from_ms(secs * 1000))
        }
        "jp" => t(crate::assertion::json_text(&text, arg(args, 0, main)?).unwrap_or_default()),
        "pretty" => t(serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|j| serde_json::to_string_pretty(&j).ok()).ok_or("filter `pretty`: not JSON")?),
        "minify" => t(serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|j| serde_json::to_string(&j).ok()).ok_or("filter `minify`: not JSON")?),
        other => Err(format!("unknown filter `{other}`")),
    }
}

/// The items of a list as text, for the documentation of a result: `[a, b]`.
pub fn list_as_text(items: &[String]) -> String {
    list_text(items)
}

// ── SHA-256 / HMAC (no dependency for two functions) ─────────────────────────────────────────────

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
    0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
    0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
    0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(v);
        }
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k = if key.len() > 64 { sha256(key).to_vec() } else { key.to_vec() };
    k.resize(64, 0);
    let mut inner: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    inner.extend_from_slice(data);
    let mut outer: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    outer.extend_from_slice(&sha256(&inner));
    sha256(&outer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(chain: &[(&str, &[&str])], start: &str) -> String {
        let mut v = Value::Text(start.to_string());
        for (name, args) in chain {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            v = apply(name, &v, &args).unwrap_or_else(|e| panic!("{e}"));
        }
        v.text()
    }

    #[test]
    fn sha256_and_hmac_match_the_published_test_vectors() {
        assert_eq!(hex_of(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex_of(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    }

    #[test]
    fn text_filters_chain_like_a_pipe() {
        assert_eq!(run(&[("trim", &[]), ("upper", &[]), ("prefix", &["id-"])], "  abc "), "id-ABC");
        assert_eq!(run(&[("slug", &[])], "Hello, World!"), "hello-world");
        assert_eq!(run(&[("camel", &[])], "hello big world"), "helloBigWorld");
        assert_eq!(run(&[("pad_left", &["5", "0"])], "42"), "00042");
        assert_eq!(run(&[("then", &["on", "off"])], "false"), "off");
    }

    #[test]
    fn lists_split_sort_and_join() {
        assert_eq!(run(&[("split", &[";"]), ("sort", &[]), ("join", &["|"])], "10;9;100"), "9|10|100");
        assert_eq!(run(&[("uniq", &[]), ("count", &[])], "[a, b, a]"), "2");
        assert_eq!(run(&[("lines", &[]), ("grep", &["x"]), ("csv", &[])], "ax\nb\nxc"), "ax,xc");
        assert_eq!(run(&[("sum", &[])], "[1, 2, 3.5]"), "6.5");
    }

    #[test]
    fn a_map_becomes_only_the_parameters_that_have_a_value() {
        assert_eq!(run(&[("query", &[])], "{status: OPEN, page: , size: 20}"), "status=OPEN&size=20");
        assert_eq!(run(&[("pick", &["a"]), ("keys", &[]), ("csv", &[])], "{a: 1, b: 2}"), "a");
        assert_eq!(run(&[("omit", &["a"]), ("query", &[])], "a=1&b=2&c=3"), "b=2&c=3");
        assert_eq!(run(&[("merge", &["{b: 9, d: 4}"]), ("query", &[])], "{a: 1, b: 2}"), "a=1&b=9&d=4");
        assert_eq!(run(&[("get", &["b"])], "{\"a\": \"x y\", \"b\": \"2\"}"), "2");
    }

    #[test]
    fn a_list_keeps_its_layout_for_the_query() {
        let v = apply("repeat", &Value::Text("1,2".into()), &[]).unwrap();
        assert_eq!(v, Value::List(vec!["1".into(), "2".into()], ListStyle::Repeat));
    }

    #[test]
    fn encodings_round_trip() {
        assert_eq!(run(&[("base64", &[]), ("unbase64", &[])], "user:pässword"), "user:pässword");
        assert_eq!(run(&[("hex", &[]), ("unhex", &[])], "ok"), "ok");
        assert_eq!(run(&[("urlencode", &[])], "a b&c"), "a%20b%26c");
        assert_eq!(run(&[("sha256", &["base64"])], "abc"), STANDARD.encode(sha256(b"abc")));
    }

    #[test]
    fn numbers_and_dates() {
        assert_eq!(run(&[("add", &["2"]), ("mul", &["3"])], "1"), "9");
        assert_eq!(run(&[("div", &["4"]), ("round", &["1"])], "10"), "2.5");
        assert_eq!(run(&[("add", &["-7d"])], "2026-12-10"), "2026-12-03");
        assert_eq!(run(&[("add", &["1h"])], "2026-12-10T10:00:00Z"), "2026-12-10T11:00:00Z");
        assert_eq!(run(&[("epoch", &[])], "1970-01-02"), "86400");
    }

    #[test]
    fn a_jwt_is_signed_like_the_reference_example_and_read_back() {
        let claims = "{sub: \"1234567890\", name: \"John Doe\", iat: 1516239022}";
        let token = sign_jwt(claims, "your-256-bit-secret", "HS256", "").unwrap();
        assert_eq!(
            token,
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4gRG9lIiwiaWF0IjoxNTE2MjM5MDIyfQ.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c"
        );
        assert_eq!(run(&[("jwt_payload", &[]), ("jp", &["name"])], &token), "John Doe");
        assert_eq!(run(&[("jwt_header", &[]), ("jp", &["alg"])], &format!("Bearer {token}")), "HS256");
        assert_eq!(sign_jwt(claims, "hex:6b6579", "HS256", "").unwrap(), sign_jwt(claims, "key", "HS256", "").unwrap(), "a hex key is the same bytes as the text");
        assert_eq!(sign_jwt(claims, "base64:a2V5", "HS256", "").unwrap(), sign_jwt(claims, "key", "HS256", "").unwrap());
        assert!(sign_jwt("{a: 1}", "k", "RS256", "").unwrap_err().contains("not supported"));
        assert!(sign_jwt("{a: 1}", "", "none", "").unwrap().ends_with('.'), "an unsigned token has an empty signature");
        let with_kid = sign_jwt("{a: true}", "k", "hs256", "{kid: k1}").unwrap();
        assert_eq!(run(&[("jwt_header", &[]), ("jp", &["kid"])], &with_kid), "k1");
    }

    #[test]
    fn json_filters_read_a_path() {
        assert_eq!(run(&[("jp", &["user.id"])], "{\"user\":{\"id\":7}}"), "7");
        assert_eq!(run(&[("jp", &["items[1].n"])], "{\"items\":[{\"n\":\"a\"},{\"n\":\"b\"}]}"), "b");
        assert_eq!(run(&[("minify", &[])], "{ \"a\" : 1 }"), "{\"a\":1}");
    }

    #[test]
    fn an_unknown_filter_or_a_missing_argument_says_so() {
        assert!(apply("nope", &Value::Text("x".into()), &[]).unwrap_err().contains("unknown filter"));
        assert!(apply("replace", &Value::Text("x".into()), &[]).unwrap_err().contains("needs an argument"));
    }

    #[test]
    fn every_catalog_entry_is_a_known_filter() {
        for info in FILTER_CATALOG {
            assert!(is_filter(info.name), "{}", info.name);
        }
    }
}
