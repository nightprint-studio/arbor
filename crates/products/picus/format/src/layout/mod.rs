//! Layout rules: which tokens start a line, how far each is indented, which constructs
//! are opened up and which stay on one line.
//!
//! The walk is recursive over the Tree-sitter tree. [`Writer::visit`] dispatches the node
//! kinds that have a layout of their own (a `SELECT`, a subquery, a `CASE`, a join …);
//! every other node falls through to [`Writer::inline`], which writes its children in
//! order and lets the default spacing of the writer do the rest. That fall-through is the
//! safety margin: a construct the formatter has no opinion about is written as one run of
//! tokens, never dropped and never reordered.

mod dml;
mod expr;
mod list;
mod query;

use tree_sitter::Node;

use crate::writer::{is_comment, kids, Writer};

impl Writer<'_> {
    /// One child of a node: a comment, a token, or a subtree.
    pub(crate) fn child(&mut self, n: Node) {
        if is_comment(n) {
            self.comment(n);
        } else if n.child_count() == 0 {
            self.leaf(n);
        } else {
            self.visit(n);
        }
    }

    /// A node written as the plain sequence of its children.
    pub(crate) fn inline(&mut self, n: Node) {
        for k in kids(n) {
            self.child(k);
        }
    }

    pub(crate) fn visit(&mut self, n: Node) {
        match n.kind() {
            "select_statement" => self.select_statement(n),
            "select_core" => self.select_core(n),
            "set_operation" => self.set_operation(n),
            "values_clause" => self.clause_inner(n),
            "subquery" => self.subquery(n),
            "join_clause" => self.join_clause(n),
            "case_expression" => self.case_expression(n),
            "window_definition" => self.window_definition(n),
            "insert_statement" | "update_statement" | "delete_statement" => self.dml(n),
            "merge_statement" => self.merge(n),
            _ => self.inline(n),
        }
    }

    /// What `nodes` would look like written on one line, or `None` when a comment makes
    /// that unsafe. Used to decide whether a list item or a block fits the right margin;
    /// it depends only on the tokens, so the decision is the same on a second pass.
    pub(crate) fn flat_text(&self, nodes: &[Node]) -> Option<String> {
        if nodes.iter().any(|n| crate::writer::has_comment(*n)) {
            return None;
        }
        let mut w = Writer::new(self.src, self.style, self.base, 0);
        w.flat = 1;
        for n in nodes {
            w.child(*n);
        }
        Some(w.out)
    }

    /// Does `node` written flat fit on the rest of the current line?
    pub(crate) fn fits(&self, node: Node) -> bool {
        let width = usize::from(self.style.line_width);
        match self.flat_text(&[node]) {
            Some(text) => width == 0 || self.col + 1 + text.chars().count() <= width,
            None => false,
        }
    }
}

/// Format one statement body. `None` for a kind this formatter does not lay out.
pub(crate) fn format_body(
    body: Node,
    src: &str,
    style: &crate::style::SqlStyle,
    base: usize,
    start_col: usize,
    eol: &'static str,
) -> Option<String> {
    match body.kind() {
        "select_statement" | "insert_statement" | "update_statement" | "delete_statement"
        | "merge_statement" => {}
        _ => return None,
    }
    let mut w = Writer::new(src, style, base, start_col).with_eol(eol);
    w.visit(body);
    Some(w.out)
}
