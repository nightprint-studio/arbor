//! An exception caught and dropped: an empty `catch`, or one whose whole body is `e.printStackTrace()` (to the console,
//! not the log, and the method goes on as if nothing happened).
//!
//! An empty `catch` that says why — a comment inside it — is a decision, not a slip; so is one whose variable is named
//! for it (`ignored`, `expected`).

use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::engine::check_id::CheckId;


const INTENDED: &[&str] = &["ignored", "ignore", "expected", "ignoredException", "unused", "_"];

pub fn swallowed_exception_warnings_in(nodes: &[Node], source: &str) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    for catch in nodes.iter().copied().filter(|n| n.kind() == "catch_clause") {
        let Some(body) = catch.child_by_field_name("body") else { continue };
        let param = (0..catch.named_child_count()).filter_map(|i| catch.named_child(i)).find(|n| n.kind() == "catch_formal_parameter");
        let name = param.and_then(|p| p.child_by_field_name("name")).and_then(|n| n.utf8_text(bytes).ok()).unwrap_or("");
        if INTENDED.contains(&name) {
            continue;
        }
        let mut c = body.walk();
        let inside: Vec<Node> = body.children(&mut c).filter(|n| !matches!(n.kind(), "{" | "}")).collect();
        if inside.iter().any(|n| n.kind().ends_with("comment")) {
            continue;
        }
        let statements: Vec<&Node> = inside.iter().filter(|n| n.is_named()).collect();
        let message = match statements.as_slice() {
            [] => "the exception is caught and dropped: handle it, log it, or rethrow it (a comment inside says it is on purpose)",
            [only] if prints_stack_trace(**only, name, bytes) => "the exception only goes to the console and the method carries on: log it, or rethrow it",
            _ => continue,
        };
        let head_end = body.start_byte();
        out.push(CheckId::SwallowedException.span(catch.start_byte(), head_end, message));
    }
    out
}

fn prints_stack_trace(stmt: Node, name: &str, bytes: &[u8]) -> bool {
    stmt.kind() == "expression_statement" && stmt.utf8_text(bytes).is_ok_and(|t| t.split_whitespace().collect::<String>() == format!("{name}.printStackTrace();"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warnings(body: &str) -> Vec<String> {
        let src = format!("class C {{\n  void m() {{\n    {body}\n  }}\n}}\n");
        let tree = bennu_java::prelude::parse_java(&src).unwrap();
        swallowed_exception_warnings_in(&crate::engine::check::collect_nodes(tree.root_node()), &src).into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn caught_and_dropped() {
        assert_eq!(warnings("try { run(); } catch (Exception e) { }").len(), 1);
        assert_eq!(warnings("try { run(); } catch (Exception e) {\n      e.printStackTrace();\n    }").len(), 1);
        assert_eq!(warnings("try { run(); } catch (IllegalStateException | IllegalArgumentException e) {}").len(), 1, "a multi-catch");
    }

    #[test]
    fn what_is_on_purpose_or_handled() {
        assert!(warnings("try { run(); } catch (Exception e) { /* the file may not exist yet */ }").is_empty());
        assert!(warnings("try { run(); } catch (Exception e) {\n      // nothing to do: best effort\n    }").is_empty());
        assert!(warnings("try { run(); } catch (InterruptedException ignored) { }").is_empty());
        assert!(warnings("try { run(); } catch (Exception e) { log.error(\"x\", e); }").is_empty());
        assert!(warnings("try { run(); } catch (Exception e) { e.printStackTrace(); throw e; }").is_empty(), "printed and rethrown");
        assert!(warnings("try { run(); } catch (Exception e) { other.printStackTrace(); }").is_empty(), "another exception's trace: not this one dropped");
    }
}
