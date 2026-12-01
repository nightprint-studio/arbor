//! A `synchronized` block on something that is not a lock:
//!
//! - a string literal or a boxed value — interned and cached, so unrelated code anywhere may hold the same object;
//! - a field that is not `final` — reassigned, and two threads lock two different objects;
//! - `new Object()` written in place — a fresh object every time, which no other thread ever sees.

use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::engine::check_id::CheckId;


const SHARED_TYPES: &[&str] = &["String", "Integer", "Long", "Short", "Byte", "Character", "Boolean", "Double", "Float"];

pub fn sync_lock_warnings_in(nodes: &[Node], source: &str) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    for sync in nodes.iter().copied().filter(|n| n.kind() == "synchronized_statement") {
        let Some(lock) = (0..sync.named_child_count()).filter_map(|i| sync.named_child(i)).find(|n| n.kind() == "parenthesized_expression").and_then(|p| p.named_child(0)) else { continue };
        let why = match lock.kind() {
            "string_literal" => Some("a string literal is shared by all the code that writes the same text: another lock may be this one".to_string()),
            "object_creation_expression" => Some("a new object is made at every entry: no other thread ever locks it, so this excludes nothing".to_string()),
            "identifier" | "field_access" => {
                let name = if lock.kind() == "identifier" { lock.utf8_text(bytes).ok() } else { lock.child_by_field_name("field").and_then(|f| f.utf8_text(bytes).ok()) };
                name.and_then(|n| field_of(sync, n, bytes)).and_then(|(ty, is_final)| {
                    let simple = ty.rsplit('.').next().unwrap_or(&ty).to_string();
                    if SHARED_TYPES.contains(&simple.as_str()) {
                        Some(format!("a `{simple}` may be shared (interned, cached) with code that locks the same value: lock a `private final Object`"))
                    } else if !is_final {
                        Some("the field is not `final`: once it is reassigned two threads lock two different objects".to_string())
                    } else {
                        None
                    }
                })
            }
            _ => None,
        };
        if let Some(why) = why {
            out.push(CheckId::SuspiciousLock.at(lock, why));
        }
    }
    out
}

/// The field `name` of the class the block is in (when no local or parameter of that name hides it): its type and
/// whether it is `final`.
fn field_of(at: Node, name: &str, bytes: &[u8]) -> Option<(String, bool)> {
    let method = crate::flow::locals::enclosing_method(at)?;
    if crate::flow::locals::locals_of(method, bytes).contains(name) {
        return None;
    }
    let class_body = method.parent()?;
    let mut c = class_body.walk();
    for f in class_body.named_children(&mut c).filter(|n| n.kind() == "field_declaration") {
        let mut d = f.walk();
        let declares = f.named_children(&mut d).any(|v| v.kind() == "variable_declarator" && v.child_by_field_name("name").and_then(|x| x.utf8_text(bytes).ok()) == Some(name));
        if declares {
            let ty = f.child_by_field_name("type")?.utf8_text(bytes).ok()?.to_string();
            let mut m = f.walk();
            let is_final = f.named_children(&mut m).any(|x| x.kind() == "modifiers" && x.utf8_text(bytes).is_ok_and(|t| t.split_whitespace().any(|w| w == "final")));
            return Some((ty, is_final));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warnings(body: &str) -> Vec<String> {
        let src = format!("class C {{\n  private final Object lock = new Object();\n  private Object loose = new Object();\n  private final String name = \"x\";\n  private static final Integer COUNT = 1;\n  void m(Object given) {{\n    {body}\n  }}\n}}\n");
        let tree = bennu_java::prelude::parse_java(&src).unwrap();
        sync_lock_warnings_in(&crate::engine::check::collect_nodes(tree.root_node()), &src).into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn not_a_lock() {
        assert_eq!(warnings("synchronized (\"lock\") { }").len(), 1);
        assert_eq!(warnings("synchronized (new Object()) { }").len(), 1);
        assert_eq!(warnings("synchronized (loose) { }"), ["the field is not `final`: once it is reassigned two threads lock two different objects"]);
        assert_eq!(warnings("synchronized (name) { }").len(), 1, "a String field, final or not");
        assert_eq!(warnings("synchronized (this.COUNT) { }").len(), 1);
    }

    #[test]
    fn a_lock() {
        assert!(warnings("synchronized (lock) { }").is_empty());
        assert!(warnings("synchronized (this) { }").is_empty());
        assert!(warnings("synchronized (C.class) { }").is_empty());
        assert!(warnings("synchronized (given) { }").is_empty(), "a parameter: the caller decides");
        assert!(warnings("Object loose = lock;\n    synchronized (loose) { }").is_empty(), "a local hides the field");
    }
}
