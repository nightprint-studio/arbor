//! `equals` without `hashCode`, or `hashCode` without `equals`, in one class: two objects that are equal land in
//! different buckets of a `HashMap` / `HashSet`, so a lookup misses what is there.
//!
//! Classes only — records, enums and interfaces are left out (the language or the type writes both) — and not a class
//! Lombok gives both (`@Data`, `@Value`, `@EqualsAndHashCode`). Read from the class's own syntax: the shared node list,
//! no second parse.

use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::engine::check_id::CheckId;

pub fn equals_hashcode_warnings_in(nodes: &[Node], source: &str) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    for class in nodes.iter().filter(|n| n.kind() == "class_declaration") {
        let modifiers = child_of_kind(*class, "modifiers").and_then(|m| m.utf8_text(bytes).ok()).unwrap_or("");
        if ["@Data", "@Value", "@EqualsAndHashCode", "@lombok.Data", "@lombok.Value", "@lombok.EqualsAndHashCode"].iter().any(|a| modifiers.split(|c: char| c.is_whitespace() || c == '(').any(|w| w == *a)) {
            continue;
        }
        let Some(body) = class.child_by_field_name("body") else { continue };
        let mut c = body.walk();
        let methods: Vec<Node> = body.named_children(&mut c).filter(|m| m.kind() == "method_declaration" && !is_static(*m, bytes)).collect();
        let named = |name: &str, params: usize| methods.iter().copied().find(|m| method_name(*m, bytes) == Some(name) && parameters(*m, bytes).len() == params);
        let equals = named("equals", 1).filter(|m| parameters(*m, bytes).first().is_some_and(|t| matches!(t.as_str(), "Object" | "java.lang.Object")));
        let hash = named("hashCode", 0);
        let (found, missing) = match (equals, hash) {
            (Some(e), None) => (e, "hashCode()"),
            (None, Some(h)) => (h, "equals(Object)"),
            _ => continue,
        };
        let (Some(name_node), Some(class_name)) = (found.child_by_field_name("name"), class.child_by_field_name("name").and_then(|n| n.utf8_text(bytes).ok())) else { continue };
        let name = name_node.utf8_text(bytes).unwrap_or("");
        out.push(CheckId::EqualsWithoutHashCode.at(name_node, format!("`{class_name}` overrides `{name}(…)` but not `{missing}`: equal objects can land in different buckets of a HashMap or HashSet")));
    }
    out
}

fn child_of_kind<'t>(n: Node<'t>, kind: &str) -> Option<Node<'t>> {
    let mut c = n.walk();
    let found = n.named_children(&mut c).find(|x| x.kind() == kind);
    found
}

fn method_name<'b>(m: Node, bytes: &'b [u8]) -> Option<&'b str> {
    m.child_by_field_name("name")?.utf8_text(bytes).ok()
}

fn is_static(m: Node, bytes: &[u8]) -> bool {
    child_of_kind(m, "modifiers").and_then(|x| x.utf8_text(bytes).ok()).is_some_and(|t| t.split_whitespace().any(|w| w == "static"))
}

/// The parameters' types as written.
fn parameters(m: Node, bytes: &[u8]) -> Vec<String> {
    let Some(params) = m.child_by_field_name("parameters") else { return Vec::new() };
    let mut c = params.walk();
    let types = params
        .named_children(&mut c)
        .filter(|p| matches!(p.kind(), "formal_parameter" | "spread_parameter"))
        .map(|p| p.child_by_field_name("type").and_then(|t| t.utf8_text(bytes).ok()).unwrap_or("").to_string())
        .collect();
    types
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warnings(src: &str) -> Vec<String> {
        let tree = bennu_java::prelude::parse_java(src).unwrap();
        equals_hashcode_warnings_in(&crate::engine::check::collect_nodes(tree.root_node()), src).into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn one_without_the_other() {
        assert_eq!(warnings("class A { public boolean equals(Object o) { return true; } }"), ["`A` overrides `equals(…)` but not `hashCode()`: equal objects can land in different buckets of a HashMap or HashSet"]);
        assert_eq!(warnings("class A { public int hashCode() { return 1; } }").len(), 1);
        assert_eq!(warnings("class A { @Override public final boolean equals(final java.lang.Object o) { return true; } }").len(), 1);
    }

    #[test]
    fn what_is_fine() {
        assert!(warnings("class A { public boolean equals(Object o) { return true; } public int hashCode() { return 1; } }").is_empty());
        assert!(warnings("class A { public boolean equals(A o) { return true; } }").is_empty(), "an overload, not the override");
        assert!(warnings("@lombok.Data class A { public boolean equals(Object o) { return true; } }").is_empty());
        assert!(warnings("@EqualsAndHashCode(callSuper = true) class A { public boolean equals(Object o) { return true; } }").is_empty());
        assert!(warnings("record R(int a) { public boolean equals(Object o) { return true; } }").is_empty());
        assert!(warnings("interface I { boolean equals(Object o); }").is_empty());
        assert!(warnings("class A { static int hashCode(int x) { return x; } }").is_empty(), "a static helper of the same name");
    }

    #[test]
    fn nested_classes_on_their_own() {
        let d = warnings("class A { public boolean equals(Object o) { return true; } public int hashCode() { return 1; }\n  static class B { public boolean equals(Object o) { return false; } } }");
        assert_eq!(d.len(), 1);
        assert!(d[0].starts_with("`B`"), "{d:?}");
    }
}
