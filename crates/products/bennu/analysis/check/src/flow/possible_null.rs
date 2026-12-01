//! A local that **may** be `null` where a member is reached on it — said only when the code itself says it can be:
//!
//! - **checked, then used on the path where it was null**: `if (order == null) { log.warn(…); } order.getId();` — the
//!   check's `null` case does not leave (no `return`, `throw`, `break`, `continue`) and does not assign it; or
//!   `if (order != null) { … }` with no `else`, then `order.getId()` after it;
//! - **`orElse(null)`**: `Order o = repo.findById(id).orElse(null); o.getId();` with no check in between;
//! - **a `@Nullable` parameter** reached on with no check of it anywhere in the method.
//!
//! Where any statement between the two lines checks it again (`!= null`, `requireNonNull`, `Optional.ofNullable`, …) or
//! assigns it, nothing is said: the reader can see the guard, and so can this.

use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use super::locals::{always_exits, assigns, dereferences, descendants, enclosing_method, unwrap_parens, LocalsMemo};
use crate::engine::check_id::CheckId;

pub fn possible_null_errors_in(nodes: &[Node], source: &str) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let memo = LocalsMemo::default();
    for n in nodes.iter().copied() {
        match n.kind() {
            "block" => statements(n, bytes, &memo, &mut out),
            "method_declaration" | "constructor_declaration" => nullable_parameters(n, bytes, &mut out),
            _ => {}
        }
    }
    out.sort_by_key(|d| d.start);
    out.dedup_by(|a, b| a.start == b.start);
    out
}

/// The statements of one block, in order: a null path left open by a check, or opened by `orElse(null)`.
fn statements(block: Node, bytes: &[u8], memo: &LocalsMemo, out: &mut Vec<Diagnostic>) {
    let mut c = block.walk();
    let stmts: Vec<Node> = block.named_children(&mut c).filter(|s| !s.kind().ends_with("comment")).collect();
    for (i, stmt) in stmts.iter().enumerate() {
        let opened = match stmt.kind() {
            "if_statement" => null_path_left_open(*stmt, bytes),
            "local_variable_declaration" => or_else_null(*stmt, bytes),
            _ => None,
        };
        let Some((name, why)) = opened else { continue };
        // only now: most blocks open no null path, and never pay for the method's locals
        let Some(method) = enclosing_method(block) else { return };
        if !memo.of(method, bytes).contains(&name) {
            continue;
        }
        for later in &stmts[i + 1..] {
            if assigns(*later, &name, bytes) || checks(*later, &name, bytes) {
                break;
            }
            if let Some(at) = dereferences(*later, &name, bytes) {
                out.push(CheckId::PossibleNullDereference.at(at, format!("`{name}` may be `null` here — {why} — so this may throw a NullPointerException")));
                break;
            }
        }
    }
}

/// `if (x == null) { …falls through… }` or `if (x != null) { … }` without an `else`: the local, and why it may be null.
fn null_path_left_open(stmt: Node, bytes: &[u8]) -> Option<(String, String)> {
    let cond = unwrap_parens(stmt.child_by_field_name("condition")?);
    let (name, is_null_check) = null_comparison(cond, bytes)?;
    let line = stmt.start_position().row + 1;
    let then = stmt.child_by_field_name("consequence")?;
    let other = stmt.child_by_field_name("alternative");
    // the branch where it is null: the `then` of `== null`, the `else` (or nothing) of `!= null`
    let null_branch = if is_null_check { Some(then) } else { other };
    match null_branch {
        Some(b) if always_exits(b) || assigns(b, &name, bytes) => None,
        _ => Some((name, format!("line {line} checks it for `null`, and that case reaches here"))),
    }
}

/// `T x = ….orElse(null);`
fn or_else_null(stmt: Node, bytes: &[u8]) -> Option<(String, String)> {
    let mut c = stmt.walk();
    let decl = stmt.named_children(&mut c).find(|n| n.kind() == "variable_declarator")?;
    let value = decl.child_by_field_name("value")?;
    if value.kind() != "method_invocation" || value.child_by_field_name("name")?.utf8_text(bytes).ok()? != "orElse" {
        return None;
    }
    let args = value.child_by_field_name("arguments")?;
    let only = args.named_child(0).filter(|_| args.named_child_count() == 1)?;
    (only.kind() == "null_literal").then(|| (decl.child_by_field_name("name").and_then(|n| n.utf8_text(bytes).ok()).unwrap_or("").to_string(), "it comes from `orElse(null)`".to_string()))
}

/// `x == null` (true) / `x != null` (false), either side.
fn null_comparison(cond: Node, bytes: &[u8]) -> Option<(String, bool)> {
    if cond.kind() != "binary_expression" {
        return None;
    }
    let op = cond.child_by_field_name("operator")?.utf8_text(bytes).ok()?;
    let (l, r) = (cond.child_by_field_name("left")?, cond.child_by_field_name("right")?);
    let name = match (l.kind(), r.kind()) {
        ("identifier", "null_literal") => l,
        ("null_literal", "identifier") => r,
        _ => return None,
    };
    let is_null = match op {
        "==" => true,
        "!=" => false,
        _ => return None,
    };
    Some((name.utf8_text(bytes).ok()?.to_string(), is_null))
}

/// Whether a statement checks `name` for null again (so a reader sees the guard).
fn checks(stmt: Node, name: &str, bytes: &[u8]) -> bool {
    let text: String = stmt.utf8_text(bytes).unwrap_or("").split_whitespace().collect();
    [format!("{name}!=null"), format!("{name}==null"), format!("null!={name}"), format!("null=={name}"), format!("requireNonNull({name}"), format!("nonNull({name}"), format!("isNull({name}"), format!("ofNullable({name}"), format!("{name}instanceof")]
        .iter()
        .any(|p| text.contains(p.as_str()))
}

/// A `@Nullable` parameter reached on, with no check of it anywhere in the method.
fn nullable_parameters(method: Node, bytes: &[u8], out: &mut Vec<Diagnostic>) {
    let (Some(params), Some(body)) = (method.child_by_field_name("parameters"), method.child_by_field_name("body")) else { return };
    let mut c = params.walk();
    for p in params.named_children(&mut c).filter(|p| p.kind() == "formal_parameter") {
        let nullable = descendants(p).iter().any(|d| matches!(d.kind(), "marker_annotation" | "annotation") && d.child_by_field_name("name").and_then(|n| n.utf8_text(bytes).ok()).is_some_and(|n| matches!(n.rsplit('.').next(), Some("Nullable" | "CheckForNull"))));
        let Some(name) = p.child_by_field_name("name").and_then(|n| n.utf8_text(bytes).ok()) else { continue };
        if !nullable || checks(body, name, bytes) || assigns(body, name, bytes) {
            continue;
        }
        if let Some(at) = dereferences(body, name, bytes) {
            out.push(CheckId::PossibleNullDereference.at(at, format!("`{name}` is `@Nullable` and nothing checks it before this — it may throw a NullPointerException")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diags(params: &str, body: &str) -> Vec<String> {
        let src = format!("class C {{\n    void m({params}) {{\n{body}\n    }}\n}}\n");
        let tree = bennu_java::prelude::parse_java(&src).expect("parse");
        possible_null_errors_in(&crate::engine::check::collect_nodes(tree.root_node()), &src).into_iter().map(|d| format!("{}: {}", d.code, d.message)).collect()
    }

    #[test]
    fn a_null_case_that_falls_through() {
        let d = diags("Order o", "        if (o == null) {\n            log(\"none\");\n        }\n        o.getId();");
        assert_eq!(d, ["possible-null-dereference: `o` may be `null` here — line 3 checks it for `null`, and that case reaches here — so this may throw a NullPointerException"]);
        let d = diags("Order o", "        if (o != null) {\n            log(\"some\");\n        }\n        o.getId();");
        assert_eq!(d.len(), 1, "{d:?}");
    }

    #[test]
    fn a_null_case_that_leaves_or_assigns_is_fine() {
        assert!(diags("Order o", "        if (o == null) {\n            return;\n        }\n        o.getId();").is_empty());
        assert!(diags("Order o", "        if (o == null) {\n            o = new Order();\n        }\n        o.getId();").is_empty());
        assert!(diags("Order o", "        if (o != null) { } else { throw new IllegalStateException(); }\n        o.getId();").is_empty());
        assert!(diags("Order o", "        if (o == null) { log(\"x\"); }\n        if (o != null) { o.getId(); }").is_empty(), "checked again");
    }

    #[test]
    fn or_else_null_then_used() {
        let d = diags("java.util.Optional<Order> found", "        Order o = found.orElse(null);\n        o.getId();");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].contains("orElse(null)"), "{d:?}");
        assert!(diags("java.util.Optional<Order> found", "        Order o = found.orElse(null);\n        if (o == null) return;\n        o.getId();").is_empty());
    }

    #[test]
    fn a_nullable_parameter_never_checked() {
        let d = diags("@Nullable Order o", "        o.getId();");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(diags("@Nullable Order o", "        if (o == null) return;\n        o.getId();").is_empty());
        assert!(diags("Order o", "        o.getId();").is_empty(), "no reason to think it null");
    }

    // ── edge cases ─────────────────────────────────────────────────────────────

    #[test]
    fn null_on_the_left_and_other_kinds_of_dereference() {
        assert_eq!(diags("Order o", "        if (null == o) { log(\"x\"); }\n        o.getId();").len(), 1);
        assert_eq!(diags("Order o", "        if (o == null) { log(\"x\"); }\n        int k = o.id;").len(), 1, "a field reached");
        assert_eq!(diags("int[] a", "        if (a == null) { log(\"x\"); }\n        int k = a[0];").len(), 1, "an element");
        assert_eq!(diags("java.util.List<String> l", "        if (l == null) { log(\"x\"); }\n        for (String s : l) { log(s); }").len(), 1, "a loop over it");
    }

    #[test]
    fn a_null_case_that_ends_in_other_ways() {
        assert!(diags("Order o", "        for (int i = 0; i < 3; i++) {\n            if (o == null) { continue; }\n            o.getId();\n        }").is_empty());
        assert!(diags("Order o", "        if (o == null) {\n            if (flag()) { return; } else { throw new IllegalStateException(); }\n        }\n        o.getId();").is_empty());
    }

    #[test]
    fn reassigned_or_checked_in_between() {
        assert!(diags("Order o", "        if (o == null) { log(\"x\"); }\n        o = load();\n        o.getId();").is_empty());
        assert!(diags("Order o", "        if (o == null) { log(\"x\"); }\n        java.util.Objects.requireNonNull(o);\n        o.getId();").is_empty());
    }

    #[test]
    fn what_is_never_judged() {
        assert!(diags("Order o", "        if (o == null || o.isEmpty()) { return; }\n        o.getId();").is_empty(), "a compound condition");
        assert!(diags("Order o", "        if (o == null) { log(\"x\"); }\n        Runnable r = () -> o.getId();").is_empty(), "a lambda runs later");
        assert!(diags("java.util.Optional<Order> f", "        Order o = f.orElse(fallback());\n        o.getId();").is_empty(), "orElse of something");
        assert!(diags("java.util.Optional<Order> f", "        Order o = f.orElseGet(() -> null);\n        o.getId();").is_empty(), "not modelled: silent");
    }

    #[test]
    fn a_field_checked_is_never_judged() {
        let src = "class C {\n    Order o;\n    void m() {\n        if (o == null) { log(\"x\"); }\n        o.getId();\n    }\n}\n";
        let tree = bennu_java::prelude::parse_java(src).expect("parse");
        assert!(possible_null_errors_in(&crate::engine::check::collect_nodes(tree.root_node()), src).is_empty(), "another method may set it");
    }

    #[test]
    fn nullable_by_any_name_it_goes_by() {
        assert_eq!(diags("@javax.annotation.Nullable Order o", "        o.getId();").len(), 1);
        assert_eq!(diags("@CheckForNull Order o", "        o.getId();").len(), 1);
        assert!(diags("@Nullable Order o", "        o = load();\n        o.getId();").is_empty(), "assigned first");
        assert!(diags("@Nullable Order o", "        java.util.Optional.ofNullable(o).ifPresent(x -> log(\"y\"));").is_empty());
    }
}
