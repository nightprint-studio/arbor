//! The conditions a position in a JSP is under: which `<s:if>` / `<s:elseif>` / `<s:else>` (and
//! `<c:if>` / `<c:when>` / `<c:otherwise>`) it is written inside.
//!
//! A legacy page often declares the same helper in each branch of an `if`/`else`, and which one a
//! reference means depends on which branch is taken. Reading the conditions is how an editor can tell,
//! for a page whose action it knows, that one of those branches is **not taken at all** — its test is a
//! property that action does not have, or one it always answers `false`.
//!
//! A position is under a stack of [`Guard`]s, outermost first. A guard holds when its `test` is true
//! and every test in `earlier` — the branches of the same chain written before it — is false: an
//! `<s:else>` has no test of its own and is the complement of the chain above it.

use crate::jsp::{attr_value, masked_regions, region_covering, tag_close};
use crate::jsp_ognl::{qualified_name, struts_tag_prefixes};

/// One branch's condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guard {
    /// The tag's `test=`, as written (`%{showA}`, `${!empty list}`). Empty for an `else` / `otherwise`.
    pub test: String,
    /// The tests of the branches of the same chain written before this one.
    pub earlier: Vec<String>,
}

#[derive(Debug)]
struct Branch {
    guard: Guard,
    body_start: usize,
    body_end: usize,
}

/// What an open conditional element is: its branch, and — for a `choose` — the tests seen inside it.
#[derive(Debug)]
struct Open {
    qname: String,
    branch: Option<usize>,
    /// The tests of a `choose`'s `when`s so far.
    chain: Vec<String>,
}

/// The guards `offset` is under, outermost first.
pub fn guards_at(source: &str, offset: usize) -> Vec<Guard> {
    branches(source)
        .into_iter()
        .filter(|b| offset >= b.body_start && offset < b.body_end)
        .map(|b| b.guard)
        .collect()
}

/// The prefixes the page bound to the JSTL core library.
fn jstl_prefixes(source: &str) -> Vec<String> {
    crate::jsp::parse_jsp(source)
        .taglibs
        .into_iter()
        .filter(|t| {
            let uri = t.uri.to_ascii_lowercase();
            uri.ends_with("jstl/core") || uri.ends_with("jakarta.tags.core") || uri.ends_with("jstl/core_rt")
        })
        .map(|t| t.prefix)
        .collect()
}

fn branches(source: &str) -> Vec<Branch> {
    let struts = struts_tag_prefixes(source);
    let jstl = jstl_prefixes(source);
    if struts.is_empty() && jstl.is_empty() {
        return Vec::new();
    }
    let masked = masked_regions(source);
    let bytes = source.as_bytes();
    let mut out: Vec<Branch> = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    // For a Struts `if` chain: the tests of the chain that closed last at each depth, which an
    // `elseif` / `else` written next continues.
    let mut closed: Vec<(usize, Vec<String>)> = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(reg) = region_covering(&masked, i) {
            i = reg.1;
            continue;
        }
        if bytes[i] != b'<' || matches!(bytes.get(i + 1), Some(b'%') | Some(b'!')) {
            i += 1;
            continue;
        }
        let closing = bytes.get(i + 1) == Some(&b'/');
        let name_from = if closing { i + 2 } else { i + 1 };
        let Some(close) = tag_close(source, name_from) else { break };
        let Some(qname) = qualified_name(source, name_from, close) else {
            i = close + 1;
            continue;
        };
        let (prefix, local) = qname.split_once(':').unwrap_or(("", ""));
        let in_struts = struts.iter().any(|p| p.eq_ignore_ascii_case(prefix));
        let in_jstl = jstl.iter().any(|p| p.eq_ignore_ascii_case(prefix));
        let relevant = (in_struts && matches!(local, "if" | "elseif" | "else")) || (in_jstl && matches!(local, "if" | "choose" | "when" | "otherwise"));
        if !relevant {
            i = close + 1;
            continue;
        }

        if closing {
            if let Some(at) = open.iter().rposition(|o| o.qname == qname) {
                while open.len() > at {
                    let o = open.pop().expect("the position exists");
                    if let Some(b) = o.branch {
                        out[b].body_end = i;
                        // A Struts chain is continued by the `elseif` / `else` that follows it.
                        if in_struts {
                            let mut tests = out[b].guard.earlier.clone();
                            if !out[b].guard.test.is_empty() {
                                tests.push(out[b].guard.test.clone());
                            }
                            closed.retain(|(d, _)| *d != open.len());
                            closed.push((open.len(), tests));
                        }
                    }
                }
            }
            i = close + 1;
            continue;
        }

        let self_closing = bytes.get(close.wrapping_sub(1)) == Some(&b'/');
        let test = attr_value(source, name_from, close, "test").map(|(v, _, _)| v).unwrap_or_default();
        let depth = open.len();
        let earlier: Vec<String> = match local {
            // A chain continues the one that closed last at this depth.
            "elseif" | "else" if in_struts => closed.iter().find(|(d, _)| *d == depth).map(|(_, t)| t.clone()).unwrap_or_default(),
            // A `when` / `otherwise` continues the `choose` it is inside.
            "when" | "otherwise" => open.last().filter(|o| o.qname.ends_with(":choose")).map(|o| o.chain.clone()).unwrap_or_default(),
            _ => Vec::new(),
        };
        if local == "when" {
            if let Some(choose) = open.last_mut().filter(|o| o.qname.ends_with(":choose")) {
                choose.chain.push(test.clone());
            }
        }
        let branch = (local != "choose").then(|| {
            out.push(Branch {
                guard: Guard { test: if matches!(local, "else" | "otherwise") { String::new() } else { test }, earlier },
                body_start: close + 1,
                // Until the close is found: a page that never closes it means the rest of the file.
                body_end: source.len(),
            });
            out.len() - 1
        });
        if !self_closing {
            open.push(Open { qname, branch, chain: Vec::new() });
        } else if let (Some(b), true) = (branch, in_struts) {
            // `<s:if … />` has no body, and nothing is under it.
            out[b].body_end = out[b].body_start;
        }
        i = close + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "<%@ taglib prefix=\"s\" uri=\"/struts-tags\"%>\n<%@ taglib prefix=\"c\" uri=\"http://java.sun.com/jsp/jstl/core\"%>\n";

    fn at(page: &str, needle: &str) -> Vec<Guard> {
        guards_at(page, page.find(needle).expect("needle") + 1)
    }

    fn g(test: &str, earlier: &[&str]) -> Guard {
        Guard { test: test.into(), earlier: earlier.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn a_position_is_under_the_if_it_is_written_in_and_under_nothing_outside() {
        let page = format!("{HEAD}<s:if test=\"%{{showA}}\"><p id=\"in\"/></s:if><p id=\"out\"/>");
        assert_eq!(at(&page, "id=\"in\""), [g("%{showA}", &[])]);
        assert!(at(&page, "id=\"out\"").is_empty());
    }

    #[test]
    fn an_else_is_the_complement_of_the_chain_above_it() {
        let page = format!(
            "{HEAD}<s:if test=\"a\"><i id=\"1\"/></s:if>\n<s:elseif test=\"b\"><i id=\"2\"/></s:elseif>\n<s:else><i id=\"3\"/></s:else>"
        );
        assert_eq!(at(&page, "id=\"1\""), [g("a", &[])]);
        assert_eq!(at(&page, "id=\"2\""), [g("b", &["a"])]);
        assert_eq!(at(&page, "id=\"3\""), [g("", &["a", "b"])]);
    }

    #[test]
    fn nested_conditions_stack_outermost_first() {
        let page = format!("{HEAD}<s:if test=\"a\"><s:if test=\"b\"><i id=\"x\"/></s:if></s:if>");
        assert_eq!(at(&page, "id=\"x\""), [g("a", &[]), g("b", &[])]);
    }

    #[test]
    fn a_jstl_choose_chains_its_whens_and_an_if_stands_alone() {
        let page = format!(
            "{HEAD}<c:choose><c:when test=\"${{p}}\"><i id=\"1\"/></c:when><c:when test=\"${{q}}\"><i id=\"2\"/></c:when><c:otherwise><i id=\"3\"/></c:otherwise></c:choose><c:if test=\"${{r}}\"><i id=\"4\"/></c:if>"
        );
        assert_eq!(at(&page, "id=\"1\""), [g("${p}", &[])]);
        assert_eq!(at(&page, "id=\"2\""), [g("${q}", &["${p}"])]);
        assert_eq!(at(&page, "id=\"3\""), [g("", &["${p}", "${q}"])]);
        assert_eq!(at(&page, "id=\"4\""), [g("${r}", &[])]);
    }

    #[test]
    fn a_greater_than_inside_the_test_and_a_jsp_comment_are_not_part_of_the_structure() {
        let page = format!("{HEAD}<s:if test=\"n > 0\"><%-- <s:if test=\"no\"> --%><i id=\"x\"/></s:if>");
        assert_eq!(at(&page, "id=\"x\""), [g("n > 0", &[])]);
    }

    #[test]
    fn a_page_with_neither_library_has_no_conditions() {
        assert!(guards_at("<if test=\"a\"><i id=\"x\"/></if>", 20).is_empty());
    }
}
