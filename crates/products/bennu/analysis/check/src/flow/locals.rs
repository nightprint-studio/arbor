//! What the flow lints ask of a method's syntax: which names are its locals, where one is assigned, whether a stretch of
//! code can leave a loop, whether an expression only reads (no call, no field, no assignment), where a local is
//! dereferenced.
//!
//! **Locals only**, for the reason [`crate::flow::dataflow`] gives: nothing else can change one between two lines, so a
//! claim about a local is a claim about the code in front of the reader.

use std::collections::HashSet;

use tree_sitter::Node;

/// The method or constructor `node` is in.
pub(crate) fn enclosing_method(node: Node) -> Option<Node> {
    let mut n = node.parent();
    while let Some(p) = n {
        if matches!(p.kind(), "method_declaration" | "constructor_declaration") {
            return Some(p);
        }
        n = p.parent();
    }
    None
}

/// Kinds whose body is another piece of code that runs at another time: what happens inside does not happen here.
pub(crate) fn is_other_code(kind: &str) -> bool {
    matches!(kind, "lambda_expression" | "class_body" | "class_declaration" | "interface_declaration" | "enum_declaration" | "record_declaration")
}

/// Every node of the file — the walk a lint starts from (nested classes and lambdas included: each is judged in its own
/// method).
pub(crate) fn all_nodes<'t>(root: Node<'t>) -> Vec<Node<'t>> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        out.push(n);
        let mut c = n.walk();
        stack.extend(n.named_children(&mut c));
    }
    out
}

/// Every node under `node`, the bodies of lambdas and nested classes left out.
pub(crate) fn descendants<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut out = Vec::new();
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        out.push(n);
        let mut c = n.walk();
        for child in n.named_children(&mut c) {
            if !is_other_code(child.kind()) {
                stack.push(child);
            }
        }
    }
    out
}

/// [`locals_of`] once per method for a whole pass over a file: every `if`, loop and block of a method asks it, and a
/// method walked again for each of them would make a long method cost its length squared.
#[derive(Default)]
pub(crate) struct LocalsMemo {
    by_method: std::cell::RefCell<std::collections::HashMap<usize, std::rc::Rc<HashSet<String>>>>,
}

impl LocalsMemo {
    pub fn of(&self, method: Node, bytes: &[u8]) -> std::rc::Rc<HashSet<String>> {
        self.by_method.borrow_mut().entry(method.id()).or_insert_with(|| std::rc::Rc::new(locals_of(method, bytes))).clone()
    }
}

/// The names of a method's parameters and of the locals it declares.
pub(crate) fn locals_of(method: Node, bytes: &[u8]) -> HashSet<String> {
    let mut out = HashSet::new();
    for n in descendants(method) {
        let name = match n.kind() {
            "formal_parameter" | "catch_formal_parameter" | "enhanced_for_statement" | "resource" => n.child_by_field_name("name"),
            "variable_declarator" if n.parent().is_some_and(|p| p.kind() == "local_variable_declaration") => n.child_by_field_name("name"),
            _ => None,
        };
        if let Some(text) = name.and_then(|x| x.utf8_text(bytes).ok()) {
            out.insert(text.to_string());
        }
    }
    out
}

/// Whether `name` is assigned (`=`, `+=`, `++`, `--`) anywhere under `node`.
pub(crate) fn assigns(node: Node, name: &str, bytes: &[u8]) -> bool {
    descendants(node).into_iter().any(|n| {
        let target = match n.kind() {
            "assignment_expression" => n.child_by_field_name("left"),
            "update_expression" => n.named_child(0),
            _ => None,
        };
        target.is_some_and(|t| t.kind() == "identifier" && t.utf8_text(bytes).ok() == Some(name))
    })
}

/// The names an expression reads, when all it does is read locals and literals through operators; `None` when it calls,
/// reaches a field or an element, creates, assigns or captures.
pub(crate) fn pure_reads(expr: Node, bytes: &[u8]) -> Option<Vec<String>> {
    let mut found = descendants(expr);
    // in the order the code says them, so a message names them that way
    found.sort_by_key(|n| n.start_byte());
    let mut names = Vec::new();
    for n in found {
        match n.kind() {
            "identifier" => names.push(n.utf8_text(bytes).ok()?.to_string()),
            "parenthesized_expression" | "binary_expression" | "unary_expression" | "true" | "false" | "null_literal" | "decimal_integer_literal"
            | "hex_integer_literal" | "octal_integer_literal" | "binary_integer_literal" | "decimal_floating_point_literal" | "character_literal"
            | "string_literal" | "string_fragment" | "cast_expression" | "integral_type" | "floating_point_type" | "boolean_type" => {}
            _ => return None,
        }
    }
    Some(names)
}

/// Whether running `body` can leave `the_loop`: a `break` aimed at it (or at a statement around it), a `return`, a
/// `throw`, `System.exit`.
pub(crate) fn can_leave(the_loop: Node, body: Node, bytes: &[u8]) -> bool {
    descendants(body).into_iter().any(|n| match n.kind() {
        "return_statement" | "throw_statement" => true,
        "method_invocation" => n.utf8_text(bytes).is_ok_and(|t| t.starts_with("System.exit") || t.starts_with("Runtime.getRuntime().halt")),
        "break_statement" => match n.named_child(0).and_then(|l| l.utf8_text(bytes).ok()) {
            // a labelled break leaves this loop unless its label is on a statement inside it
            Some(label) => !labels_inside(body, bytes).contains(label),
            None => nearest_breakable(n).is_some_and(|b| b.id() == the_loop.id()),
        },
        _ => false,
    })
}

fn labels_inside(body: Node, bytes: &[u8]) -> HashSet<String> {
    descendants(body).into_iter().filter(|n| n.kind() == "labeled_statement").filter_map(|n| n.named_child(0)?.utf8_text(bytes).ok().map(str::to_string)).collect()
}

/// The loop or `switch` an unlabelled `break` leaves.
fn nearest_breakable(node: Node) -> Option<Node> {
    let mut n = node.parent();
    while let Some(p) = n {
        if matches!(p.kind(), "while_statement" | "for_statement" | "enhanced_for_statement" | "do_statement" | "switch_block" | "switch_expression" | "switch_statement") {
            return Some(p);
        }
        if is_other_code(p.kind()) {
            return None;
        }
        n = p.parent();
    }
    None
}

/// Where `name` is dereferenced under `node`: a member reached on it, an element of it, a loop over it.
pub(crate) fn dereferences<'t>(node: Node<'t>, name: &str, bytes: &[u8]) -> Option<Node<'t>> {
    let is_name = |n: Option<Node>| n.is_some_and(|n| n.kind() == "identifier" && n.utf8_text(bytes).ok() == Some(name));
    let mut found: Vec<Node> = descendants(node)
        .into_iter()
        .filter(|n| match n.kind() {
            "method_invocation" | "field_access" => is_name(n.child_by_field_name("object")),
            "array_access" => is_name(n.child_by_field_name("array")),
            "enhanced_for_statement" => is_name(n.child_by_field_name("value")),
            _ => false,
        })
        .collect();
    found.sort_by_key(|n| n.start_byte());
    found.into_iter().next()
}

/// The condition without its parentheses.
pub(crate) fn unwrap_parens(mut n: Node) -> Node {
    while n.kind() == "parenthesized_expression" {
        match n.named_child(0) {
            Some(inner) => n = inner,
            None => break,
        }
    }
    n
}

/// Whether a block (or a single statement) always ends abruptly: its last statement returns, throws, breaks or continues.
pub(crate) fn always_exits(stmt: Node) -> bool {
    let last = if stmt.kind() == "block" {
        let mut c = stmt.walk();
        let children: Vec<Node> = stmt.named_children(&mut c).filter(|n| n.kind() != "line_comment" && n.kind() != "block_comment").collect();
        match children.last() {
            Some(l) => *l,
            None => return false,
        }
    } else {
        stmt
    };
    match last.kind() {
        "return_statement" | "throw_statement" | "break_statement" | "continue_statement" => true,
        "block" => always_exits(last),
        "if_statement" => last.child_by_field_name("alternative").is_some_and(always_exits) && last.child_by_field_name("consequence").is_some_and(always_exits),
        _ => false,
    }
}
