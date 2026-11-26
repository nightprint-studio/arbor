//! `INSERT`, `UPDATE`, `DELETE` and `MERGE`.
//!
//! Their grammar nodes are flat — `UPDATE t SET a = 1 FROM … WHERE …` is one node with
//! keyword leaves and clause children side by side — so each walk is a small state
//! machine over the children: a clause child starts a line, the `SET` leaf opens the
//! assignment list, everything else is written inline.

use tree_sitter::Node;

use super::expr::CondLayout;
use super::list::ListSpec;
use crate::writer::{is_comment, kids, Writer};

fn is_assignment_part(n: Node) -> bool {
    is_comment(n) || n.kind() == "assignment" || (n.kind() == "," && !n.is_named())
}

impl Writer<'_> {
    /// Write the assignments that follow a `SET` leaf (`all[from..]`) as a list and
    /// return the index after them.
    fn assignments(&mut self, all: &[Node], from: usize, head_len: usize) -> usize {
        let mut end = from;
        while end < all.len() && is_assignment_part(all[end]) {
            end += 1;
        }
        let spec = ListSpec { base: self.base, head_len, layout: self.style.list_layout, anchor: false };
        self.list(&all[from..end], spec);
        end
    }

    pub(crate) fn dml(&mut self, n: Node) {
        let base = self.base;
        let all = kids(n);
        let mut i = 0;
        while i < all.len() {
            let k = all[i];
            i += 1;
            let keyword = !k.is_named();
            match k.kind() {
                _ if is_comment(k) => self.comment(k),
                "with_clause" => {
                    self.with_clause(k);
                    self.clause_break(base);
                }
                "on_conflict_clause" => self.on_conflict(k),
                "from_clause" | "where_clause" | "returning_clause" | "using_clause"
                | "values_clause" => self.clause(k),
                "select_statement" => {
                    self.clause_break(base);
                    self.child(k);
                }
                "SET" if keyword => {
                    self.clause_break(base);
                    self.leaf(k);
                    i = self.assignments(&all, i, 3);
                }
                "DEFAULT" if keyword => {
                    self.clause_break(base);
                    self.leaf(k);
                }
                _ => self.child(k),
            }
        }
    }

    fn on_conflict(&mut self, n: Node) {
        let base = self.base;
        self.clause_break(base);
        let all = kids(n);
        let mut seen_do = false;
        let mut i = 0;
        while i < all.len() {
            let k = all[i];
            i += 1;
            match (k.kind(), k.is_named()) {
                _ if is_comment(k) => self.comment(k),
                ("DO", false) => {
                    self.clause_break(base);
                    self.leaf(k);
                    seen_do = true;
                }
                ("SET", false) if seen_do => {
                    self.leaf(k);
                    // "DO UPDATE SET"
                    i = self.assignments(&all, i, 13);
                }
                ("where_clause", _) if seen_do => self.clause(k),
                _ => self.child(k),
            }
        }
    }

    pub(crate) fn merge(&mut self, n: Node) {
        let base = self.base;
        let all = kids(n);
        let mut i = 0;
        while i < all.len() {
            let k = all[i];
            i += 1;
            match (k.kind(), k.is_named()) {
                _ if is_comment(k) => self.comment(k),
                ("USING", false) => {
                    self.clause_break(base);
                    self.leaf(k);
                }
                ("ON", false) => {
                    self.clause_break(base);
                    self.leaf(k);
                    while i < all.len() && is_comment(all[i]) {
                        self.comment(all[i]);
                        i += 1;
                    }
                    if let Some(&cond) = all.get(i) {
                        let lay = CondLayout { base, body_col: base + 3, right_align: true };
                        self.condition(cond, lay, true);
                        i += 1;
                    }
                }
                ("merge_when_clause", _) => {
                    self.clause_break(base);
                    self.merge_when(k);
                }
                ("returning_clause", _) => self.clause(k),
                _ => self.child(k),
            }
        }
    }

    /// `WHEN [NOT] MATCHED … THEN` and, one level in, what to do about it.
    fn merge_when(&mut self, n: Node) {
        let outer = self.base;
        let inner = outer + self.style.unit();
        let all = kids(n);
        let mut i = 0;
        let mut after_then = false;
        while i < all.len() {
            let k = all[i];
            i += 1;
            match (k.kind(), k.is_named()) {
                _ if is_comment(k) => self.comment(k),
                ("THEN", false) => {
                    self.leaf(k);
                    self.clause_break(inner);
                    self.base = inner;
                    after_then = true;
                }
                ("SET", false) if after_then => {
                    self.leaf(k);
                    // "UPDATE SET"
                    i = self.assignments(&all, i, 10);
                }
                ("values_clause" | "where_clause", _) if after_then => self.clause(k),
                _ => self.child(k),
            }
        }
        self.base = outer;
    }
}
