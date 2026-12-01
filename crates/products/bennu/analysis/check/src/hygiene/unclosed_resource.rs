//! A stream, a reader, a connection opened into a local and never closed: a file handle or a pooled connection that
//! leaks until the garbage collector — or never, for a JDBC connection taken from a pool.
//!
//! Said only when the method does nothing else with it that could close it: not in a try-with-resources, no
//! `close()` on it, not returned, not stored in a field, not handed to any call (a wrapper or a helper may own it then).

use bennu_proto::prelude::Diagnostic;
use tree_sitter::Node;

use crate::engine::check_id::CheckId;
use crate::flow::locals::{descendants, enclosing_method};

/// Types whose `new` opens something to close.
const OPENED_BY_NEW: &[&str] = &[
    "FileInputStream", "FileOutputStream", "FileReader", "FileWriter", "RandomAccessFile", "ZipFile", "JarFile", "Socket",
    "ServerSocket",
];

/// Calls that hand back something to close.
const OPENED_BY_CALL: &[&str] = &[
    "getConnection", "prepareStatement", "createStatement", "prepareCall", "executeQuery", "openStream", "openConnection",
    "newInputStream", "newOutputStream", "newBufferedReader", "newBufferedWriter", "lines", "list", "walk", "newDirectoryStream",
];

/// Receivers of the calls above that make them what they say: `Files.lines`, not `text.lines()`.
const CALL_OWNERS: &[(&str, &[&str])] = &[("Files", &["newInputStream", "newOutputStream", "newBufferedReader", "newBufferedWriter", "lines", "list", "walk", "newDirectoryStream"])];

pub fn unclosed_resource_warnings_in(nodes: &[Node], source: &str) -> Vec<Diagnostic> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    for decl in nodes.iter().copied().filter(|n| n.kind() == "local_variable_declaration") {
        let Some(method) = enclosing_method(decl) else { continue };
        let mut c = decl.walk();
        for var in decl.named_children(&mut c).filter(|n| n.kind() == "variable_declarator") {
            let (Some(name), Some(value)) = (var.child_by_field_name("name").and_then(|n| n.utf8_text(bytes).ok()), var.child_by_field_name("value")) else { continue };
            let Some(what) = opens(value, bytes) else { continue };
            if let Some(body) = method.child_by_field_name("body") {
                if !handled(body, name, bytes) {
                    out.push(CheckId::UnclosedResource.at(var, format!("`{name}` ({what}) is never closed — open it in a try-with-resources: `try ({}) {{ … }}`", var.utf8_text(bytes).unwrap_or(name))));
                }
            }
        }
    }
    out
}

/// What the initializer opens, when it opens something.
fn opens(value: Node, bytes: &[u8]) -> Option<String> {
    match value.kind() {
        "object_creation_expression" => {
            let ty = value.child_by_field_name("type")?.utf8_text(bytes).ok()?;
            let simple = ty.rsplit('.').next().unwrap_or(ty).split('<').next().unwrap_or(ty);
            OPENED_BY_NEW.contains(&simple).then(|| format!("a `{simple}`"))
        }
        "method_invocation" => {
            let name = value.child_by_field_name("name")?.utf8_text(bytes).ok()?;
            if !OPENED_BY_CALL.contains(&name) {
                return None;
            }
            let receiver = value.child_by_field_name("object").and_then(|o| o.utf8_text(bytes).ok()).unwrap_or("");
            // the `Files` calls only on `Files`; the JDBC ones on anything (a DataSource, a connection, a statement)
            let owned = CALL_OWNERS.iter().find(|(_, calls)| calls.contains(&name));
            match owned {
                Some((owner, _)) if receiver.rsplit('.').next() != Some(*owner) => None,
                _ => Some(format!("from `{name}(…)`")),
            }
        }
        _ => None,
    }
}

/// Whether the method does anything with `name` that could close it, or hands it to something that could.
fn handled(body: Node, name: &str, bytes: &[u8]) -> bool {
    let is_name = |n: Node| n.kind() == "identifier" && n.utf8_text(bytes).ok() == Some(name);
    // lambdas and nested classes count too: a use inside them may close it
    let mut stack = vec![body];
    while let Some(n) = stack.pop() {
        match n.kind() {
            "method_invocation" => {
                if n.child_by_field_name("object").is_some_and(is_name) && n.child_by_field_name("name").and_then(|m| m.utf8_text(bytes).ok()) == Some("close") {
                    return true;
                }
                if n.child_by_field_name("arguments").is_some_and(|a| has_direct(a, &is_name)) {
                    return true;
                }
            }
            "object_creation_expression" | "explicit_constructor_invocation" => {
                if n.child_by_field_name("arguments").is_some_and(|a| has_direct(a, &is_name)) {
                    return true;
                }
            }
            "return_statement" | "yield_statement" => {
                if descendants(n).into_iter().any(is_name) {
                    return true;
                }
            }
            "assignment_expression" => {
                if n.child_by_field_name("right").is_some_and(|r| descendants(r).into_iter().any(is_name)) {
                    return true;
                }
            }
            "resource" | "resource_specification" => {
                if descendants(n).into_iter().any(is_name) {
                    return true;
                }
            }
            "variable_declarator" => {
                // stored in another local (`Closeable c = in;`): followed no further
                if n.child_by_field_name("value").is_some_and(|v| is_name(v)) {
                    return true;
                }
            }
            _ => {}
        }
        let mut c = n.walk();
        stack.extend(n.named_children(&mut c));
    }
    false
}

/// Whether one of a call's arguments is the name itself.
fn has_direct(args: Node, is_name: &dyn Fn(Node) -> bool) -> bool {
    let mut c = args.walk();
    let found = args.named_children(&mut c).any(|a| is_name(a));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warnings(body: &str) -> Vec<String> {
        let src = format!("class C {{\n  java.io.Closeable kept;\n  Object m(javax.sql.DataSource ds, java.nio.file.Path p) throws Exception {{\n    {body}\n    return null;\n  }}\n}}\n");
        let tree = bennu_java::prelude::parse_java(&src).unwrap();
        unclosed_resource_warnings_in(&crate::engine::check::collect_nodes(tree.root_node()), &src).into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn opened_and_never_closed() {
        let d = warnings("FileInputStream in = new FileInputStream(\"a\");\n    in.read();");
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].starts_with("`in` (a `FileInputStream`) is never closed"), "{d:?}");
        assert_eq!(warnings("Connection c = ds.getConnection();\n    c.setAutoCommit(false);").len(), 1);
        assert_eq!(warnings("Stream<String> s = Files.lines(p);\n    s.count();").len(), 1);
    }

    #[test]
    fn closed_or_handed_on() {
        assert!(warnings("FileInputStream in = new FileInputStream(\"a\");\n    in.close();").is_empty());
        assert!(warnings("try (FileInputStream in = new FileInputStream(\"a\")) { in.read(); }").is_empty(), "a resource");
        assert!(warnings("FileInputStream in = new FileInputStream(\"a\");\n    try (FileInputStream r = in) { r.read(); }").is_empty(), "closed through another name");
        assert!(warnings("FileReader r = new FileReader(\"a\");\n    BufferedReader b = new BufferedReader(r);\n    b.close();").is_empty(), "wrapped: the wrapper closes it");
        assert!(warnings("FileInputStream in = new FileInputStream(\"a\");\n    IOUtils.closeQuietly(in);").is_empty(), "handed to a helper");
        assert!(warnings("FileInputStream in = new FileInputStream(\"a\");\n    kept = in;").is_empty(), "stored in a field");
        assert!(warnings("FileInputStream in = new FileInputStream(\"a\");\n    if (in != null) return in;").is_empty(), "returned");
    }

    #[test]
    fn not_a_resource() {
        assert!(warnings("Stream<String> s = text.lines();").is_empty(), "`String.lines` opens nothing");
        assert!(warnings("StringReader r = new StringReader(\"a\");\n    r.read();").is_empty());
        assert!(warnings("Scanner in = new Scanner(System.in);\n    in.next();").is_empty(), "System.in is not to be closed");
    }
}
