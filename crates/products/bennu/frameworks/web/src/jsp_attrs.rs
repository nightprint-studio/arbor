//! Where a page reads an **attribute the Java side put on the session** (or the request).
//!
//! `#session.currentUser.name` and `${sessionScope.cart.total}` name an object the page never
//! declares: some action wrote it with `session.put("currentUser", …)`, and what it *is* is a fact
//! about that Java, not about the page. This module only finds the reads — the key and where the
//! property chain after it begins. Who wrote the key, and as which class, is the backend's
//! question; it has the project.
//!
//! ## Three spellings of one read
//!
//! | Written | Language |
//! |---|---|
//! | `#session.user` | OGNL |
//! | `#session['user']`, `#session["user"]` | OGNL, key as a string |
//! | `sessionScope.user`, `sessionScope['user']` | JSTL EL |
//!
//! The request scope has the same three (`#request`, `requestScope`). A bare `${user}` is **not**
//! read here: EL looks it up in page, request, session and application in turn, so which of them
//! holds it is not something the page says — typing it from the session alone would be a guess.

use crate::jsp::{masked_regions, region_covering};

/// Which map an attribute lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AttrScope {
    Session,
    Request,
}

impl AttrScope {
    /// The word the page uses, and the one stored in a choice's key.
    pub fn as_str(self) -> &'static str {
        match self {
            AttrScope::Session => "session",
            AttrScope::Request => "request",
        }
    }
}

/// One read of a scoped attribute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttrRef {
    pub scope: AttrScope,
    /// The attribute's name — the string the Java wrote it under.
    pub key: String,
    /// First byte of the root word (`session` in `#session.user`, without the `#`).
    pub root_start: usize,
    /// Span of the key itself — what a go-to or a squiggle would select.
    pub key_start: usize,
    pub key_end: usize,
    /// Just past the key (and its `']`). The property chain, if any, continues from here.
    pub props_from: usize,
}

/// The roots a page can name a scope by, with whether a leading `#` is part of the spelling.
const ROOTS: &[(&str, AttrScope, bool)] = &[
    ("#session", AttrScope::Session, true),
    ("sessionScope", AttrScope::Session, false),
    ("#request", AttrScope::Request, true),
    ("requestScope", AttrScope::Request, false),
];

/// Every scoped-attribute read in `source`, in document order.
///
/// Comments and scriptlets are skipped (their text is not the page's). The scan is by text and not
/// by expression: a Struts attribute is OGNL with no `%{}` around it (`value="#session.user"`), and
/// requiring a delimiter would miss the most common way these are written.
pub fn attr_refs(source: &str) -> Vec<AttrRef> {
    let masked = masked_regions(source);
    let mut out: Vec<AttrRef> = Vec::new();
    for &(word, scope, hash) in ROOTS {
        for (at, _) in source.match_indices(word) {
            if region_covering(&masked, at).is_some() {
                continue;
            }
            // `mysessionScope` and `x.sessionScope` are somebody else's name.
            let root_start = if hash { at + 1 } else { at };
            if !hash && source[..at].chars().next_back().is_some_and(|c| is_ident(c) || c == '.') {
                continue;
            }
            let after_root = at + word.len();
            if source[after_root..].chars().next().is_some_and(is_ident) {
                continue; // `#sessionTimeout`
            }
            if let Some((key, key_start, key_end, props_from)) = key_after(source, after_root) {
                out.push(AttrRef { scope, key, root_start, key_start, key_end, props_from });
            }
        }
    }
    out.sort_by_key(|r| r.root_start);
    out
}

/// The key written right after a scope word: `.user` or `['user']` / `["user"]`.
fn key_after(source: &str, from: usize) -> Option<(String, usize, usize, usize)> {
    let rest = &source[from..];
    if let Some(tail) = rest.strip_prefix('.') {
        let len = tail.find(|c: char| !is_ident(c)).unwrap_or(tail.len());
        if len == 0 {
            return None;
        }
        let start = from + 1;
        return Some((tail[..len].to_string(), start, start + len, start + len));
    }
    let tail = rest.strip_prefix('[')?;
    let quote = tail.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let inner = &tail[1..];
    let len = inner.find(quote)?;
    let key = &inner[..len];
    // `['a.b']` and `['a-b']` are legal keys, but nothing downstream can walk from them as a
    // property name — a Java attribute named like that is typed by the same lookup, so only a
    // blank key is refused.
    if key.trim().is_empty() {
        return None;
    }
    let start = from + 2;
    let closing = inner[len + 1..].strip_prefix(']').map_or(start + len + 1, |_| start + len + 2);
    Some((key.to_string(), start, start + len, closing))
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(src: &str) -> Vec<(AttrScope, String)> {
        attr_refs(src).into_iter().map(|r| (r.scope, r.key)).collect()
    }

    #[test]
    fn the_three_spellings_name_the_same_key() {
        let src = r##"<s:property value="#session.user.name"/> ${sessionScope.cart.total} %{#session['order'].id} ${requestScope["msg"]}"##;
        assert_eq!(
            keys(src),
            [
                (AttrScope::Session, "user".to_string()),
                (AttrScope::Session, "cart".to_string()),
                (AttrScope::Session, "order".to_string()),
                (AttrScope::Request, "msg".to_string()),
            ]
        );
    }

    #[test]
    fn the_key_span_selects_the_key_and_the_chain_starts_after_it() {
        let src = "%{#session.user.name}";
        let r = &attr_refs(src)[0];
        assert_eq!(&src[r.key_start..r.key_end], "user");
        assert_eq!(&src[r.root_start..r.root_start + 7], "session");
        assert_eq!(&src[r.props_from..], ".name}");
        let bracket = "%{#session['user'].name}";
        let r = &attr_refs(bracket)[0];
        assert_eq!(&bracket[r.key_start..r.key_end], "user");
        assert_eq!(&bracket[r.props_from..], ".name}");
    }

    #[test]
    fn a_longer_name_and_a_commented_read_are_not_reads() {
        assert!(keys("${mysessionScope.user} ${x.sessionScope.user} #sessionTimeout.x").is_empty());
        assert!(keys("<%-- ${sessionScope.ghost} --%> <% String s = \"#session.ghost\"; %>").is_empty());
        // A bare name is not read at all: EL searches four scopes.
        assert!(keys("${user.name}").is_empty());
    }
}
