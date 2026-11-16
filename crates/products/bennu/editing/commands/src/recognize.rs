//! The catalog's templates read the other way: a statement of the project's code recognised as one of Bennu's constructs,
//! with what fills each `⦃name⦄` — so the project's own way of writing a construct (the exception it throws when a value is
//! missing, the guard it uses, how it closes a stream) can be learned from its methods, and a method described by what it does.
//!
//! No regular expressions: a template is literal text and placeholders; whitespace matches any whitespace; a placeholder
//! matches the shortest balanced piece of code (brackets closed, strings closed) after which the rest still matches, and a
//! name used twice must match the same text.

use std::collections::HashMap;

/// A part of a template.
#[derive(Debug, Clone, PartialEq)]
enum Part {
    Text(String),
    Slot(String),
}

fn parts(template: &str) -> Vec<Part> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some(at) = rest.find('⦃') {
        if at > 0 {
            out.push(Part::Text(rest[..at].to_string()));
        }
        let after = &rest[at + '⦃'.len_utf8()..];
        let Some(end) = after.find('⦄') else { break };
        out.push(Part::Slot(after[..end].to_string()));
        rest = &after[end + '⦄'.len_utf8()..];
    }
    if !rest.is_empty() {
        out.push(Part::Text(rest.to_string()));
    }
    out
}

/// Code with its whitespace collapsed to single spaces and trimmed, and no space next to punctuation — the form both the
/// template and the code are compared in.
pub fn normal(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut in_str: Option<char> = None;
    let mut space = false;
    for c in code.chars() {
        if let Some(q) = in_str {
            out.push(c);
            if c == q {
                in_str = None;
            }
            continue;
        }
        if c == '"' || c == '\'' {
            in_str = Some(c);
        }
        if c.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if space {
            let prev = out.chars().last().unwrap_or(' ');
            let word = |x: char| x.is_alphanumeric() || x == '_' || x == '"' || x == '\'';
            if word(prev) && word(c) {
                out.push(' ');
            }
            space = false;
        }
        out.push(c);
    }
    out
}

/// Whether `s` is a balanced piece of code: every bracket closed in order, every string closed.
fn balanced(s: &str) -> bool {
    let mut stack: Vec<char> = Vec::new();
    let mut in_str: Option<char> = None;
    let mut escaped = false;
    for c in s.chars() {
        if let Some(q) = in_str {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                in_str = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => in_str = Some(c),
            '(' | '[' | '{' => stack.push(c),
            ')' | ']' | '}' => {
                let open = match c {
                    ')' => '(',
                    ']' => '[',
                    _ => '{',
                };
                if stack.pop() != Some(open) {
                    return false;
                }
            }
            _ => {}
        }
    }
    stack.is_empty() && in_str.is_none()
}

/// What fills each placeholder when `code` is `template`, or `None`.
pub fn matches(template: &str, code: &str) -> Option<HashMap<String, String>> {
    let ps: Vec<Part> = parts(&normal(template)).into_iter().map(|p| match p {
        Part::Text(t) => Part::Text(t),
        s => s,
    }).collect();
    let code = normal(code);
    let mut bound = HashMap::new();
    if go(&ps, &code, &mut bound) { Some(bound) } else { None }
}

fn go(ps: &[Part], code: &str, bound: &mut HashMap<String, String>) -> bool {
    let Some((first, rest)) = ps.split_first() else { return code.is_empty() };
    match first {
        Part::Text(t) => code.strip_prefix(t.as_str()).is_some_and(|c| go(rest, c, bound)),
        Part::Slot(name) => {
            if let Some(v) = bound.get(name).cloned() {
                return code.strip_prefix(v.as_str()).is_some_and(|c| go(rest, c, bound));
            }
            // the shortest balanced filling after which the rest matches
            for (end, _) in code.char_indices().skip(1).chain(std::iter::once((code.len(), ' '))) {
                let piece = &code[..end];
                if piece.trim().is_empty() || !balanced(piece) {
                    continue;
                }
                bound.insert(name.clone(), piece.trim().to_string());
                if go(rest, &code[end..], bound) {
                    return true;
                }
                bound.remove(name);
            }
            false
        }
    }
}

/// A construct of the catalog recognised in a method: which one, where, and what filled its placeholders.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Use {
    /// `Class.method` it is written in.
    pub method: String,
    /// The catalog entry (`absent.throw`, `stream.filter`).
    pub id: String,
    pub fill: Vec<(String, String)>,
}

/// The catalog entries worth recognising: constructs, not the bare call or statement shapes everything matches.
fn recognisable(id: &str) -> bool {
    ["absent.", "guard.", "flow.throw", "stream.", "list.", "sort.in_place", "sort.stream", "flow.pages", "flow.batch", "flow.retry.call"]
        .iter()
        .any(|p| id.starts_with(p))
}

/// `name` replaced by `with` wherever it is a whole identifier, not a member (`x.name`) or part of a longer name.
pub(crate) fn replace_ident(code: &str, name: &str, with: &str) -> String {
    let mut out = String::new();
    let mut rest = code;
    while let Some(at) = rest.find(name) {
        let before = rest[..at].chars().last();
        let after = rest[at + name.len()..].chars().next();
        let ident = |c: char| c.is_alphanumeric() || c == '_';
        if before.is_some_and(|c| ident(c) || c == '.') || after.is_some_and(ident) {
            out.push_str(&rest[..at + name.len()]);
        } else {
            out.push_str(&rest[..at]);
            out.push_str(with);
        }
        rest = &rest[at + name.len()..];
    }
    out.push_str(rest);
    out
}

/// An entry that says which methods it is (`check=notnull|nonnull`) matches only a call to one of them: the last name of the
/// call, lowercased, holds one of the words, and the call is a plain name, not an expression.
fn names_its_check(e: &crate::catalog::Entry, m: &HashMap<String, String>) -> bool {
    let wanted = e.key("check");
    if wanted.is_empty() {
        return true;
    }
    let Some(check) = m.get("check") else { return false };
    if !check.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.') {
        return false;
    }
    let last = check.rsplit('.').next().unwrap_or(check).to_lowercase();
    wanted.split('|').any(|w| last.contains(w))
}

/// The longest literal piece of a template: a statement without it cannot be that template, and looking for it is cheap.
fn anchor(template: &str) -> String {
    parts(&normal(template)).into_iter().filter_map(|p| if let Part::Text(t) = p { Some(t) } else { None }).max_by_key(|t| t.len()).unwrap_or_default()
}

/// Every construct of the catalog written in `src`'s methods: each statement, and the value it computes (an initializer,
/// what it returns, the expression it is), read against the recognisable entries.
pub fn uses_in(src: &str) -> Vec<Use> {
    match bennu_java::prelude::parse_java(src) {
        Some(tree) => uses_in_tree(src, tree.root_node()),
        None => Vec::new(),
    }
}

/// [`uses_in`] on a tree already parsed.
pub fn uses_in_tree(src: &str, root: tree_sitter::Node) -> Vec<Use> {
    let entries: Vec<(&crate::catalog::Entry, String)> = crate::catalog::Catalog::bennu().entries().iter().filter(|e| recognisable(&e.id)).map(|e| (e, anchor(&e.text))).collect();
    let text = |n: &tree_sitter::Node| &src[n.start_byte()..n.end_byte()];
    let imports: Vec<String> = crate::decl::kids(&root)
        .into_iter()
        .filter(|n| n.kind() == "import_declaration" && !text(n).contains("static"))
        .map(|n| text(&n).trim_start_matches("import").trim().trim_end_matches(';').trim().to_string())
        .collect();
    let mut out = Vec::new();
    let mut stack = vec![(root, String::new(), String::new())];
    while let Some((n, class, method)) = stack.pop() {
        let class = if crate::decl::TYPE_KINDS.contains(&n.kind()) { n.child_by_field_name("name").map(|x| text(&x).to_string()).unwrap_or(class) } else { class };
        let method = if matches!(n.kind(), "method_declaration" | "constructor_declaration") { n.child_by_field_name("name").map(|x| text(&x).to_string()).unwrap_or(method) } else { method };
        if !method.is_empty() && matches!(n.kind(), "local_variable_declaration" | "expression_statement" | "return_statement" | "if_statement" | "throw_statement") {
            let mut pieces: Vec<String> = vec![text(&n).to_string()];
            let value = match n.kind() {
                "local_variable_declaration" => crate::decl::kids(&n).into_iter().find(|d| d.kind() == "variable_declarator").and_then(|d| d.child_by_field_name("value")),
                "return_statement" | "expression_statement" => n.named_child(0),
                _ => None,
            };
            if let Some(v) = value {
                pieces.push(text(&v).to_string());
            }
            for piece in pieces.iter().map(|p| normal(p)) {
                for (e, anchor) in &entries {
                    if !anchor.is_empty() && !piece.contains(anchor.as_str()) {
                        continue;
                    }
                    if let Some(m) = matches(&e.text, &piece) {
                        if !names_its_check(e, &m) {
                            continue;
                        }
                        // the class of a check method, as the file imports it, so the code that copies it can import it too
                        let import = m.get("check").and_then(|c| c.rsplit_once('.')).and_then(|(owner, _)| imports.iter().find(|i| i.rsplit('.').next() == Some(owner))).cloned();
                        let mut fill: Vec<(String, String)> = m.into_iter().collect();
                        if let Some(fq) = import {
                            fill.push(("check.import".into(), fq));
                        }
                        fill.sort();
                        out.push(Use { method: format!("{class}.{method}"), id: e.id.clone(), fill });
                    }
                }
            }
        }
        let mut c = n.walk();
        for k in n.children(&mut c) {
            stack.push((k, class.clone(), method.clone()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_statement_read_as_a_template() {
        let m = matches("⦃expr⦄.orElseThrow(() -> new ⦃exception⦄(⦃message⦄))", "orderRepo.findById(id)\n    .orElseThrow(() -> new OrderNotFoundException(\"Ordine \" + id + \" non trovato\"))").unwrap();
        assert_eq!(m["expr"], "orderRepo.findById(id)");
        assert_eq!(m["exception"], "OrderNotFoundException");
        assert_eq!(m["message"], "\"Ordine \"+id+\" non trovato\"");
    }

    #[test]
    fn a_name_used_twice_matches_the_same_text_and_brackets_stay_balanced() {
        assert!(matches("Objects.requireNonNull(⦃var⦄, \"⦃var⦄\");", "Objects.requireNonNull(order, \"order\");").is_some());
        assert!(matches("Objects.requireNonNull(⦃var⦄, \"⦃var⦄\");", "Objects.requireNonNull(order, \"customer\");").is_none());
        let m = matches("if (⦃var⦄.isEmpty()) {⦃body⦄}", "if (items.isEmpty()) { throw new IllegalArgumentException(\"vuota\"); }").unwrap();
        assert_eq!(m["var"], "items");
        assert!(matches("⦃a⦄.stream()", "foo(.stream()").is_none());
    }

    #[test]
    fn the_projects_own_null_guards() {
        let src = "package shop;\nimport org.springframework.util.Assert;\npublic class Desk {\n    void a(Order order, Long id) {\n        Assert.notNull(order, \"order is required\");\n        if (id == null) throw new BadInput(\"id\");\n        foo.bar(order, id);\n    }\n}\n";
        let uses = uses_in(src);
        let call = uses.iter().find(|u| u.id == "guard.null.call").expect("Assert.notNull recognised");
        assert!(call.fill.contains(&("check".to_string(), "Assert.notNull".to_string())));
        assert!(call.fill.contains(&("check.import".to_string(), "org.springframework.util.Assert".to_string())));
        let bare = uses.iter().find(|u| u.id == "guard.null.if.bare").expect("the bare if recognised");
        assert!(bare.fill.contains(&("exception".to_string(), "BadInput".to_string())));
        assert_eq!(uses.iter().filter(|u| u.id == "guard.null.call").count(), 1, "foo.bar is no check: {uses:?}");
    }

    #[test]
    fn the_constructs_of_a_method() {
        let src = "package shop;\npublic class OrderLookup {\n    Order get(Long id) {\n        Order o = repo.findById(id).orElseThrow(() -> new OrderMissingException(\"manca \" + id));\n        return o;\n    }\n}\n";
        let uses = uses_in(src);
        let throw = uses.iter().find(|u| u.id == "absent.throw").expect("orElseThrow recognised");
        assert_eq!(throw.method, "OrderLookup.get");
        assert!(throw.fill.contains(&("exception".to_string(), "OrderMissingException".to_string())));
    }
}
