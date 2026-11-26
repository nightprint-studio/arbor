//! `extends` / `implements` / `permits`, offered where a type declaration's header can take them.
//!
//! After `class Order ` the only things the language allows are those words (and `{`). The general
//! completion path answered a bare word with locals, members and every type on the classpath — none of
//! which can follow a type's name — so the one useful answer was missing and the useless ones were all
//! there was.
//!
//! The header is read from the TEXT, not from a parse: while it is being typed there is no body yet and
//! the tree around it is an error node. The text since the last `{`, `}` or `;` is the candidate header;
//! it counts as one only when its first word that is not a modifier or an annotation is `class`,
//! `interface`, `enum` or `record` — so a word in the middle of an expression is never mistaken for it.
//!
//! What is offered follows the language, not a list:
//! * a class: `extends`, then `implements` — and not `extends` once an `implements` is written (the
//!   order is fixed), nor either once its clause is there;
//! * an interface: `extends` once;
//! * an enum or a record: `implements` once, nothing else;
//! * `permits`, on a `sealed` class or interface, after its other clauses.
//!
//! After one of the words, or a comma, the caret is in a list of TYPES and this says nothing: the type
//! completion already answers that.

use bennu_complete::prelude::{MatchCase, Typed};
use bennu_proto::prelude::CompletionItem;

const MODIFIERS: &[&str] = &[
    "public", "protected", "private", "abstract", "final", "static", "sealed", "non-sealed", "strictfp",
];

/// What the header written so far already has, and what kind of type it is.
#[derive(Debug, Default, PartialEq, Eq)]
struct Header {
    kind: &'static str,
    sealed: bool,
    extends: bool,
    implements: bool,
    permits: bool,
}

/// The header words that may be written at `offset`, as completion rows, or `None` when the caret is not
/// where a header clause begins. `Some(empty)` is an answer too: the caret IS in a header and nothing
/// fits what was typed — the rest of the completion has nothing to add there either.
pub fn header_completions(source: &str, offset: usize, case: MatchCase) -> Option<Vec<CompletionItem>> {
    let mut at = offset.min(source.len());
    while at > 0 && !source.is_char_boundary(at) {
        at -= 1;
    }
    let word_start = source[..at].rfind(|c: char| !(c == '_' || c.is_alphanumeric())).map_or(0, |p| p + 1);
    let prefix = &source[word_start..at];
    // After a dot, an annotation's `@`, a bracket or a comma this is some other place.
    let before = source[..word_start].trim_end();
    if before.ends_with(['.', '@', ',', '<', '(']) {
        return None;
    }
    let header = read_header(before)?;
    let typed = Typed::new(prefix, case);
    Some(candidates(&header)
        .into_iter()
        .filter(|(word, _)| typed.matches(word))
        .enumerate()
        .map(|(rank, (word, detail))| CompletionItem {
            label: word.to_string(),
            kind: "keyword".to_string(),
            detail: Some(detail.to_string()),
            insert_text: Some(format!("{word} ")),
            sort_text: Some(format!("{rank:02}")),
            ..Default::default()
        })
        .collect())
}

fn candidates(h: &Header) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    match h.kind {
        "class" => {
            if !h.extends && !h.implements && !h.permits {
                out.push(("extends", "the superclass"));
            }
            if !h.implements && !h.permits {
                out.push(("implements", "the interfaces it implements"));
            }
        }
        "interface" => {
            if !h.extends && !h.permits {
                out.push(("extends", "the interfaces it extends"));
            }
        }
        "enum" | "record" => {
            if !h.implements {
                out.push(("implements", "the interfaces it implements"));
            }
        }
        _ => {}
    }
    if h.sealed && !h.permits && matches!(h.kind, "class" | "interface") {
        out.push(("permits", "the types allowed to extend it"));
    }
    out
}

/// The header being written, given everything before the word under the caret — or `None` when what
/// precedes is not a type header, or the caret is inside a clause's type list.
fn read_header(before: &str) -> Option<Header> {
    // From the last statement or block boundary: a type header cannot span one.
    let from = before.rfind(['{', '}', ';']).map_or(0, |p| p + 1);
    let tokens = tokens(&strip_comments(&before[from..]));
    // Leading annotations and modifiers, then the declaring word.
    let mut i = 0;
    let mut sealed = false;
    while i < tokens.len() {
        let t = tokens[i].as_str();
        if t.starts_with('@') {
            i += 1;
        } else if MODIFIERS.contains(&t) {
            sealed |= t == "sealed";
            i += 1;
        } else {
            break;
        }
    }
    let kind = match tokens.get(i)?.as_str() {
        "class" => "class",
        "interface" => "interface",
        "enum" => "enum",
        "record" => "record",
        _ => return None,
    };
    // The name, then optionally generics (one token, balanced) and, for a record, its component list.
    let name = tokens.get(i + 1)?;
    if !is_identifier(name) {
        return None;
    }
    let mut header = Header { kind, sealed, ..Header::default() };
    let mut j = i + 2;
    if tokens.get(j).is_some_and(|t| t.starts_with('<')) {
        j += 1;
    }
    if kind == "record" {
        // The component list is mandatory: without it the caret is still inside the header's start.
        if !tokens.get(j).is_some_and(|t| t.starts_with('(')) {
            return None;
        }
        j += 1;
    }
    // The clauses so far: each is a keyword followed by a list of types. The caret must come right
    // after a COMPLETE list (or straight after the name), never after a keyword or a comma.
    let mut last_was_separator = false;
    for t in &tokens[j..] {
        match t.as_str() {
            "extends" => { header.extends = true; last_was_separator = true; }
            "implements" => { header.implements = true; last_was_separator = true; }
            "permits" => { header.permits = true; last_was_separator = true; }
            "," => last_was_separator = true,
            _ => last_was_separator = false,
        }
    }
    if last_was_separator {
        return None;
    }
    Some(header)
}

fn is_identifier(t: &str) -> bool {
    let mut chars = t.chars();
    chars.next().is_some_and(|c| c == '_' || c == '$' || c.is_alphabetic())
        && chars.all(|c| c == '_' || c == '$' || c.is_alphanumeric())
}

/// `//` and `/* */` comments replaced by a space, so a note between the words does not read as one.
fn strip_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find(['/']) {
        out.push_str(&rest[..p]);
        let tail = &rest[p..];
        if tail.starts_with("//") {
            rest = tail.find('\n').map_or("", |n| &tail[n..]);
            out.push(' ');
        } else if tail.starts_with("/*") {
            rest = tail[2..].find("*/").map_or("", |n| &tail[2 + n + 2..]);
            out.push(' ');
        } else {
            out.push('/');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Words, commas, and each balanced `<…>` / `(…)` group as ONE token (it starts with its opener); an
/// annotation with its arguments is one token starting with `@`.
fn tokens(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == ',' {
            out.push(",".to_string());
            i += 1;
        } else if c == '<' || c == '(' {
            let (open, close) = if c == '<' { ('<', '>') } else { ('(', ')') };
            let (mut depth, mut j) = (0i32, i);
            while j < chars.len() {
                if chars[j] == open {
                    depth += 1;
                } else if chars[j] == close {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                j += 1;
            }
            out.push(chars[i..(j + 1).min(chars.len())].iter().collect());
            i = j + 1;
        } else {
            let start = i;
            while i < chars.len() && !chars[i].is_whitespace() && !matches!(chars[i], ',' | '<' | '(') {
                i += 1;
            }
            let mut word: String = chars[start..i].iter().collect();
            // An annotation's argument list belongs to it: `@Entity(name = "x")`.
            if word.starts_with('@') && chars.get(i) == Some(&'(') {
                let mut depth = 0i32;
                let mut j = i;
                while j < chars.len() {
                    if chars[j] == '(' {
                        depth += 1;
                    } else if chars[j] == ')' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    j += 1;
                }
                word.extend(chars[i..(j + 1).min(chars.len())].iter());
                i = j + 1;
            }
            out.push(word);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The labels offered with the caret at `|`.
    fn offered(src: &str) -> Vec<String> {
        let at = src.find('|').expect("a caret");
        let text = src.replace('|', "");
        header_completions(&text, at, MatchCase::Ignore).unwrap_or_default().into_iter().map(|i| i.label).collect()
    }

    #[test]
    fn a_class_after_its_name_offers_extends_and_implements() {
        assert_eq!(offered("public class Order |"), ["extends", "implements"]);
        assert_eq!(offered("class Order<T> |"), ["extends", "implements"]);
        assert_eq!(offered("package p;\n\n@Entity(name = \"o\")\npublic final class Order |"), ["extends", "implements"]);
    }

    #[test]
    fn what_is_typed_narrows_it() {
        assert_eq!(offered("class Order im|"), ["implements"]);
        assert_eq!(offered("class Order ex|"), ["extends"]);
        assert!(offered("class Order zz|").is_empty());
    }

    #[test]
    fn the_order_and_the_counts_of_the_clauses_are_respected() {
        assert_eq!(offered("class Order extends Base |"), ["implements"]);
        assert!(offered("class Order implements Auditable |").is_empty());
        assert_eq!(offered("class Order extends Base<String> |"), ["implements"]);
        assert_eq!(offered("class Order implements A, B |"), Vec::<String>::new());
    }

    #[test]
    fn an_interface_extends_and_an_enum_or_record_implements() {
        assert_eq!(offered("interface Repo |"), ["extends"]);
        assert!(offered("interface Repo extends Other |").is_empty());
        assert_eq!(offered("enum Kind |"), ["implements"]);
        assert_eq!(offered("record Point(int x, int y) |"), ["implements"]);
        assert_eq!(offered("record Pair<A, B>(A a, B b) |"), ["implements"]);
    }

    #[test]
    fn sealed_types_may_permit() {
        assert_eq!(offered("sealed class Shape |"), ["extends", "implements", "permits"]);
        assert_eq!(offered("public sealed interface Shape |"), ["extends", "permits"]);
        assert_eq!(offered("sealed class Shape implements Drawable |"), ["permits"]);
        assert!(offered("sealed class Shape permits Circle |").is_empty());
    }

    #[test]
    fn inside_a_list_of_types_it_says_nothing() {
        assert!(offered("class Order extends |").is_empty());
        assert!(offered("class Order implements |").is_empty());
        assert!(offered("class Order implements A, |").is_empty());
        assert!(offered("class Order implements Au|").is_empty() || offered("class Order implements Au|").iter().all(|w| w != "implements"));
    }

    #[test]
    fn it_is_not_offered_anywhere_else() {
        assert!(offered("class Order { int x = |").is_empty());
        assert!(offered("class Order { void run() { foo |").is_empty());
        assert!(offered("class Order { Order o = new Order() |").is_empty());
        assert!(offered("class Order {\n  |").is_empty());
        assert!(offered("class |").is_empty());
        assert!(offered("int count |").is_empty());
        // After a dot or an annotation's `@`.
        assert!(offered("class Order Foo.|").is_empty());
        assert!(offered("class Order @|").is_empty());
    }

    #[test]
    fn a_comment_between_the_words_does_not_hide_the_header() {
        assert_eq!(offered("class Order /* base */ |"), ["extends", "implements"]);
        assert_eq!(offered("class Order // note\n |"), ["extends", "implements"]);
    }
}
