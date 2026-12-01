//! An interface's fields turned into getters: `String nome;` → `String getNome();`. What someone
//! writes when an interface was sketched from a class (its fields pasted in) and is meant to be the
//! contract of its accessors — and what a field in an interface is not: Java reads it as a
//! `public static final` constant, so the paste compiles to something nobody meant.
//!
//! Two forms. The plain one declares abstract getters, the default an interface member takes. The
//! `default` one, asked for explicitly, keeps what the field held: `String NOME = "x";` →
//! `default String getNome() { return "x"; }` — a field with no value returns its type's zero.
//!
//! Annotations on a field stay on its getter, comments between the fields stay where they are,
//! methods and nested types are left alone. Only the interface around the caret is touched — the
//! innermost one, when they nest.

use crate::accessor_stub::{accessor_name, Accessor, FieldSpec};
use crate::scan::{block_comment_end, line_comment_end, string_end};
use crate::Edit;

/// The source with every comment and the inside of every literal blanked (same length, newlines
/// kept), so braces, semicolons and keywords can be found by looking at bytes.
fn masked(src: &str) -> Vec<u8> {
    let b = src.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    while i < b.len() {
        let end = match b[i] {
            b'"' | b'\'' => {
                let e = string_end(b, i);
                (i + 1..e.saturating_sub(1)).for_each(|k| out[k] = b' ');
                i = e;
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => line_comment_end(b, i),
            b'/' if b.get(i + 1) == Some(&b'*') => block_comment_end(b, i),
            _ => {
                i += 1;
                continue;
            }
        };
        for k in i..end {
            if out[k] != b'\n' {
                out[k] = b' ';
            }
        }
        i = end;
    }
    out
}

/// The `}` closing the `{` at `open` in masked bytes.
fn closing_brace(m: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (k, c) in m.iter().enumerate().skip(open) {
        match c {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

fn word_at(m: &[u8], at: usize, word: &[u8]) -> bool {
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'$';
    m[at..].starts_with(word) && (at == 0 || !ident(m[at - 1])) && m.get(at + word.len()).map_or(true, |c| !ident(*c))
}

/// The body (`{`, `}`) of the innermost interface whose declaration or body holds `offset`.
fn interface_body(m: &[u8], offset: usize) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for at in 0..m.len() {
        // `@interface` declares an annotation: its members are elements, not fields
        if !word_at(m, at, b"interface") || (at > 0 && m[at - 1] == b'@') {
            continue;
        }
        let Some(open) = m[at..].iter().position(|c| *c == b'{').map(|p| at + p) else { continue };
        let Some(close) = closing_brace(m, open) else { continue };
        if (at..=close).contains(&offset) && best.map_or(true, |(o, _)| open > o) {
            best = Some((open, close));
        }
    }
    best
}

/// One field declaration of the interface: where its text starts and ends (the `;` included).
struct FieldDecl {
    start: usize,
    end: usize,
}

/// The top-level members of a body that end with `;` and declare no method: its fields.
fn field_decls(m: &[u8], open: usize, close: usize) -> Vec<FieldDecl> {
    let mut out = Vec::new();
    let (mut braces, mut parens) = (0i32, 0i32);
    let mut start = open + 1;
    for k in open + 1..close {
        match m[k] {
            b'{' => braces += 1,
            b'}' => {
                braces -= 1;
                if braces == 0 {
                    // a method with a body or a nested type ends here
                    start = k + 1;
                }
            }
            b'(' => parens += 1,
            b')' => parens -= 1,
            b';' if braces == 0 && parens == 0 => {
                let text = &m[start..k];
                let first = text.iter().position(|c| !c.is_ascii_whitespace()).map(|p| start + p);
                let eq = text.iter().position(|c| *c == b'=');
                let paren = text.iter().position(|c| *c == b'(');
                // `@Ann(x) Type name` has a paren before the name: an annotation's, not a method's
                let method = match (paren, eq) {
                    (Some(p), Some(e)) => p < e && !annotation_paren(text, p),
                    (Some(p), None) => !annotation_paren(text, p),
                    _ => false,
                };
                if let Some(first) = first.filter(|_| !method) {
                    out.push(FieldDecl { start: first, end: k + 1 });
                }
                start = k + 1;
            }
            _ => {}
        }
    }
    out
}

/// Whether the `(` at `p` of a member's text opens an annotation's arguments (`@Size(max = 3)`).
fn annotation_paren(text: &[u8], p: usize) -> bool {
    let before = &text[..p];
    let name_start = before.iter().rposition(|c| !(c.is_ascii_alphanumeric() || *c == b'_' || *c == b'.')).map_or(0, |i| i + 1);
    name_start > 0 && before[name_start - 1] == b'@'
}

/// A declaration split into its annotations, its type and its declarators (`name`, initializer).
struct Parsed {
    annotations: Vec<String>,
    ty: String,
    declarators: Vec<(String, Option<String>)>,
}

const MODIFIERS: &[&str] = &["public", "private", "protected", "static", "final", "transient", "volatile"];

fn parse(decl: &str) -> Option<Parsed> {
    let mut rest = decl.trim().trim_end_matches(';').trim();
    let mut annotations = Vec::new();
    // leading annotations, each with its arguments
    while let Some(after) = rest.strip_prefix('@') {
        let name_len = after.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).unwrap_or(after.len());
        let mut end = 1 + name_len;
        if rest[end..].trim_start().starts_with('(') {
            let open = end + rest[end..].find('(')?;
            end = open + matching(&rest[open..], '(', ')')? + 1;
        }
        annotations.push(rest[..end].to_string());
        rest = rest[end..].trim_start();
    }
    // modifiers say nothing about a getter
    loop {
        let word = rest.split_whitespace().next().unwrap_or("");
        if MODIFIERS.contains(&word) {
            rest = rest[word.len()..].trim_start();
        } else {
            break;
        }
    }
    let parts = declarators(rest);
    let (first_lhs, first_init) = parts.first()?.clone();
    let name_at = first_lhs.rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).map_or(0, |i| i + 1);
    let ty = first_lhs[..name_at].trim().to_string();
    if ty.is_empty() {
        return None;
    }
    let mut decls = vec![(first_lhs[name_at..].to_string(), first_init)];
    decls.extend(parts.into_iter().skip(1).map(|(n, i)| (n.trim().to_string(), i)));
    decls.iter().all(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$')).then_some(Parsed { annotations, ty, declarators: decls })
}

/// The index of the `close` matching the `open` at the start of `s`.
fn matching(s: &str, open: char, close: char) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// `Type a = 1, b` → `("Type a", Some("1"))`, `("b", None)`: commas split only outside brackets, and
/// a type's `<…>` is a bracket only before the `=` (after it, `<` may be a comparison).
fn declarators(s: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    let (mut depth, mut angle) = (0i32, 0i32);
    let mut in_init = false;
    let mut cur = String::new();
    let flush = |cur: &mut String, out: &mut Vec<(String, Option<String>)>| {
        let (lhs, init) = match cur.split_once('=') {
            Some((l, r)) => (l.trim().to_string(), Some(r.trim().to_string())),
            None => (cur.trim().to_string(), None),
        };
        out.push((lhs, init));
        cur.clear();
    };
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for c in s.chars() {
        // inside a literal nothing is a bracket nor a separator
        if let Some(q) = quote {
            cur.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '<' if !in_init => angle += 1,
            '>' if !in_init => angle -= 1,
            '=' if depth == 0 && angle == 0 => in_init = true,
            ',' if depth == 0 && angle == 0 => {
                flush(&mut cur, &mut out);
                in_init = false;
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        flush(&mut cur, &mut out);
    }
    out
}

/// What a getter with nothing to return gives back.
fn zero_of(ty: &str) -> &'static str {
    match ty {
        "boolean" => "false",
        "int" | "long" | "short" | "byte" => "0",
        "double" | "float" => "0",
        "char" => "'\\0'",
        _ => "null",
    }
}

/// The getters one declaration becomes, each on its own line at `indent` — a blank line between
/// them when `blank_line` (Code Style's *Blank line between members*).
fn getters(p: &Parsed, indent: &str, with_default: bool, blank_line: bool) -> String {
    let mut out = Vec::new();
    for (name, init) in &p.declarators {
        let spec = FieldSpec { name: getter_base(name), type_text: p.ty.clone(), is_static: false, is_final: false, owner: String::new() };
        let getter = accessor_name(&spec, Accessor::Get);
        let mut lines: Vec<String> = p.annotations.clone();
        if with_default {
            let value = init.clone().unwrap_or_else(|| zero_of(&p.ty).to_string());
            lines.push(format!("default {} {getter}() {{\n{indent}    return {value};\n{indent}}}", p.ty));
        } else {
            lines.push(format!("{} {getter}();", p.ty));
        }
        out.push(lines.join(&format!("\n{indent}")));
    }
    let gap = if blank_line { "\n\n" } else { "\n" };
    out.join(&format!("{gap}{indent}"))
}

/// The property a field's name says: a constant's `NUMERO_PLICO` is `numeroPlico`, a field's own name stays.
fn getter_base(name: &str) -> String {
    if name.chars().any(|c| c.is_ascii_lowercase()) {
        return name.to_string();
    }
    let mut out = String::new();
    for (i, part) in name.split('_').filter(|p| !p.is_empty()).enumerate() {
        let low = part.to_lowercase();
        if i == 0 {
            out.push_str(&low);
        } else {
            let mut c = low.chars();
            if let Some(f) = c.next() {
                out.extend(f.to_uppercase());
                out.push_str(c.as_str());
            }
        }
    }
    out
}

/// The interface around `offset` with its fields turned into getters: abstract ones, or — with
/// `with_default` — `default` ones returning what the field held. `None` when the caret is in no
/// interface, or the interface has no field.
///
/// `blank_line` is Code Style's *Blank line between members*: fields written on consecutive lines
/// become getters with a blank line between them. Whatever stood between two fields otherwise — a
/// comment, blank lines already there — stays as it was.
pub fn fields_to_getters(source: &str, offset: usize, with_default: bool, blank_line: bool) -> Option<Edit> {
    let m = masked(source);
    let (open, close) = interface_body(&m, offset.min(source.len()))?;
    let fields = field_decls(&m, open, close);
    let parsed: Vec<(FieldDecl, Parsed)> = fields.into_iter().filter_map(|f| parse(&source[f.start..f.end]).map(|p| (f, p))).collect();
    let (first, last) = (parsed.first()?.0.start, parsed.last()?.0.end);
    let mut out = String::new();
    let mut at = first;
    for (f, p) in &parsed {
        let gap = &source[at..f.start];
        if blank_line && at != first && gap.trim().is_empty() && gap.matches('\n').count() == 1 {
            out.push_str(if gap.contains("\r\n") { "\r\n" } else { "\n" });
        }
        out.push_str(gap);
        let line_start = source[..f.start].rfind('\n').map_or(0, |i| i + 1);
        let indent: String = source[line_start..f.start].chars().take_while(|c| c.is_whitespace()).collect();
        out.push_str(&getters(p, &indent, with_default, blank_line));
        at = f.end;
    }
    Some(Edit { start: first, end: last, replacement: out })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(src: &str, with_default: bool) -> Option<String> {
        apply_spaced(src, with_default, false)
    }

    fn apply_spaced(src: &str, with_default: bool, blank_line: bool) -> Option<String> {
        let at = src.find("CARET").unwrap_or(0);
        let src = src.replace("CARET", "");
        fields_to_getters(&src, at, with_default, blank_line)
            .map(|e| format!("{}{}{}", &src[..e.start], e.replacement, &src[e.end..]))
    }

    /// Code Style's blank line between members separates the getters; a comment between fields stays.
    #[test]
    fn a_blank_line_separates_the_getters_when_the_style_asks() {
        let src = "interface Plico {\n    CARETString nome;\n    // the date\n    int anno, mese;\n}\n";
        assert_eq!(
            apply_spaced(src, false, true).unwrap(),
            "interface Plico {\n    String getNome();\n    // the date\n    int getAnno();\n\n    int getMese();\n}\n"
        );
        let plain = "interface Plico {\n    CARETString nome;\n    String cognome;\n}\n";
        assert_eq!(
            apply_spaced(plain, false, true).unwrap(),
            "interface Plico {\n    String getNome();\n\n    String getCognome();\n}\n"
        );
    }

    #[test]
    fn fields_become_abstract_getters() {
        let src = "public interface Plico {\n    CARETInteger numeroPlico;\n    String codiceFiscale;\n    boolean urgente;\n}\n";
        assert_eq!(apply(src, false).unwrap(), "public interface Plico {\n    Integer getNumeroPlico();\n    String getCodiceFiscale();\n    boolean isUrgente();\n}\n");
    }

    #[test]
    fn with_default_they_return_what_the_field_held() {
        let src = "interface Limits {CARET\n    int MAX_RIGHE = 50;\n    String nome;\n}";
        assert_eq!(
            apply(src, true).unwrap(),
            "interface Limits {\n    default int getMaxRighe() {\n        return 50;\n    }\n    default String getNome() {\n        return null;\n    }\n}"
        );
    }

    #[test]
    fn methods_comments_annotations_and_modifiers() {
        let src = "interface Dto {\n    // the code\n    @NotNull public static final String code;\n    String describe(int level);\n    default int one() { return 1; }\n    List<Map<String, Integer>> rows, others;\n}CARET";
        let out = apply(&src.replace("}CARET", "CARET}"), false).unwrap();
        assert!(out.contains("// the code\n    @NotNull\n    String getCode();"), "{out}");
        assert!(out.contains("String describe(int level);"), "{out}");
        assert!(out.contains("default int one() { return 1; }"), "{out}");
        assert!(out.contains("List<Map<String, Integer>> getRows();\n    List<Map<String, Integer>> getOthers();"), "{out}");
    }

    #[test]
    fn only_the_interface_around_the_caret_and_never_a_class() {
        assert!(apply("class Plain { String a;CARET }", false).is_none());
        assert!(apply("@interface Marker { String value();CARET }", false).is_none());
        assert!(apply("interface Empty { void run();CARET }", false).is_none(), "no field: nothing to do");
        let src = "class Outer {\n    String kept;\n    interface Inner {\n        String nome;CARET\n    }\n}";
        let out = apply(src, false).unwrap();
        assert!(out.contains("String kept;") && out.contains("String getNome();"), "{out}");
    }

    #[test]
    fn a_literal_holding_braces_or_semicolons_is_text() {
        let src = "interface Q {CARET\n    String SQL = \"select 1; {x\", OTHER = \"a, b\";\n}";
        assert_eq!(
            apply(src, true).unwrap(),
            "interface Q {\n    default String getSql() {\n        return \"select 1; {x\";\n    }\n    default String getOther() {\n        return \"a, b\";\n    }\n}"
        );
    }
}
