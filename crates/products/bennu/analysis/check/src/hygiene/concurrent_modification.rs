//! A collection changed while a for-each walks it — `for (Order o : orders) { if (…) orders.remove(o); }` — which throws
//! `ConcurrentModificationException` on the next step (or, worse, sometimes does not, when it was the second-to-last).
//!
//! Not said when the change is followed by leaving the loop (`break`, `return`, `throw`: no next step), nor for a
//! collection declared as a concurrent one (`CopyOnWriteArrayList`, `ConcurrentHashMap`…), nor inside a lambda or a
//! nested class (it may run elsewhere). A map walked through `keySet()` / `values()` / `entrySet()` counts as the map.

use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::engine::check_id::CheckId;
use crate::flow::locals::{can_leave, descendants};

/// The calls that change a collection's structure.
const CHANGES: &[&str] = &["add", "addAll", "remove", "removeAll", "retainAll", "removeIf", "clear", "put", "putAll", "addFirst", "addLast", "removeFirst", "removeLast", "push", "pop", "offer", "poll"];

pub fn concurrent_modification_warnings_in(nodes: &[Node], source: &str) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    for each in nodes.iter().copied().filter(|n| n.kind() == "enhanced_for_statement") {
        let (Some(value), Some(body)) = (each.child_by_field_name("value"), each.child_by_field_name("body")) else { continue };
        let Some(walked) = walked_name(value, bytes) else { continue };
        let changed = descendants(body).into_iter().find(|n| {
            n.kind() == "method_invocation"
                && n.child_by_field_name("object").is_some_and(|o| o.kind() == "identifier" && o.utf8_text(bytes).ok() == Some(walked.as_str()))
                && n.child_by_field_name("name").and_then(|m| m.utf8_text(bytes).ok()).is_some_and(|m| CHANGES.contains(&m))
        });
        // the cheap question first: most loops change nothing, and never pay for a declaration lookup
        if let Some(call) = changed.filter(|_| !can_leave(each, body, bytes) && !declared_concurrent(nodes, &walked, bytes)) {
            let what = call.child_by_field_name("name").and_then(|m| m.utf8_text(bytes).ok()).unwrap_or("");
            out.push(CheckId::ConcurrentModification.at(call, format!("`{walked}` is changed (`{what}`) while the for-each walks it: the next step throws ConcurrentModificationException — use an `Iterator` and its `remove()`, or `removeIf`")));
        }
    }
    out
}

/// The collection a for-each walks: `orders`, or `map` of `map.keySet()` / `values()` / `entrySet()`.
fn walked_name(value: Node, bytes: &[u8]) -> Option<String> {
    match value.kind() {
        "identifier" => value.utf8_text(bytes).ok().map(str::to_string),
        "field_access" if value.child_by_field_name("object").is_some_and(|o| o.kind() == "this") => value.child_by_field_name("field")?.utf8_text(bytes).ok().map(str::to_string),
        "method_invocation" => {
            let name = value.child_by_field_name("name")?.utf8_text(bytes).ok()?;
            let object = value.child_by_field_name("object").filter(|o| o.kind() == "identifier")?;
            matches!(name, "keySet" | "values" | "entrySet").then(|| object.utf8_text(bytes).ok().map(str::to_string)).flatten()
        }
        _ => None,
    }
}

/// Whether `name` is declared (a local, a parameter or a field of the file) as a concurrent collection, which a change
/// while it is walked does not break. (`Collections.synchronizedList` does break: it is not one.)
fn declared_concurrent(nodes: &[Node], name: &str, bytes: &[u8]) -> bool {
    let concurrent = |text: &str| text.contains("CopyOnWrite") || text.contains("Concurrent") || text.contains("BlockingQueue") || text.contains("BlockingDeque");
    nodes.iter().copied().any(|n| {
        let declares = match n.kind() {
            "variable_declarator" => n.child_by_field_name("name").and_then(|x| x.utf8_text(bytes).ok()) == Some(name),
            "formal_parameter" => n.child_by_field_name("name").and_then(|x| x.utf8_text(bytes).ok()) == Some(name),
            _ => false,
        };
        declares && n.parent().map_or(n, |p| if n.kind() == "variable_declarator" { p } else { n }).utf8_text(bytes).is_ok_and(concurrent)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warnings(body: &str) -> Vec<String> {
        let src = format!("class C {{\n  java.util.List<String> names;\n  java.util.concurrent.CopyOnWriteArrayList<String> safe = new java.util.concurrent.CopyOnWriteArrayList<>();\n  void m(java.util.List<String> l, java.util.Map<String, Integer> map) {{\n    {body}\n  }}\n}}\n");
        let tree = bennu_java::prelude::parse_java(&src).unwrap();
        concurrent_modification_warnings_in(&crate::engine::check::collect_nodes(tree.root_node()), &src).into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn changed_while_walked() {
        assert_eq!(warnings("for (String s : l) { if (s.isEmpty()) l.remove(s); }").len(), 1);
        assert_eq!(warnings("for (String k : map.keySet()) { map.remove(k); }").len(), 1, "a map through its keys");
        assert_eq!(warnings("for (String s : names) { names.add(s + \"!\"); }").len(), 1, "a field");
        assert_eq!(warnings("for (String s : this.names) { names.clear(); }").len(), 1);
    }

    #[test]
    fn what_is_fine() {
        assert!(warnings("for (String s : l) { if (s.isEmpty()) { l.remove(s); break; } }").is_empty(), "no next step");
        assert!(warnings("for (String s : l) { if (s.isEmpty()) { l.remove(s); return; } }").is_empty());
        assert!(warnings("for (String s : safe) { safe.remove(s); }").is_empty(), "a concurrent collection");
        assert!(warnings("java.util.List<String> copy = new java.util.ArrayList<>(l);\n    for (String s : copy) { l.remove(s); }").is_empty(), "a copy is walked");
        assert!(warnings("for (String s : l) { other.add(s); }").is_empty(), "another collection");
        assert!(warnings("for (String s : l) { Runnable r = () -> l.remove(s); }").is_empty(), "a lambda runs later");
        assert!(warnings("for (String s : l) { map.put(s, 1); }").is_empty());
    }
}
