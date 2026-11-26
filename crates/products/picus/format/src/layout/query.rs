//! Queries: `SELECT`, its clauses, joins, set operations, `WITH` and subqueries.

use tree_sitter::Node;

use super::expr::CondLayout;
use super::list::ListSpec;
use crate::style::{BlockLayout, ClauseBody};
use crate::writer::{is_comment, is_keyword, kids, Sep, Writer};

impl Writer<'_> {
    pub(crate) fn select_statement(&mut self, n: Node) {
        let base = self.base;
        let mut after_with = false;
        for k in kids(n) {
            match k.kind() {
                _ if is_comment(k) => self.comment(k),
                "with_clause" => {
                    self.with_clause(k);
                    after_with = true;
                }
                "order_by_clause" | "limit_clause" | "offset_clause" | "fetch_clause"
                | "for_update_clause" => self.clause(k),
                _ => {
                    if after_with {
                        self.clause_break(base);
                        after_with = false;
                    }
                    self.child(k);
                }
            }
        }
    }

    pub(crate) fn set_operation(&mut self, n: Node) {
        let base = self.base;
        let mut in_operator = false;
        for k in kids(n) {
            if is_comment(k) {
                self.comment(k);
            } else if k.child_count() == 0 {
                if !in_operator {
                    self.clause_break(base);
                    in_operator = true;
                }
                self.leaf(k);
            } else {
                if in_operator {
                    self.clause_break(base);
                    in_operator = false;
                }
                self.child(k);
            }
        }
    }

    pub(crate) fn select_core(&mut self, n: Node) {
        let base = self.base;
        for k in kids(n) {
            match k.kind() {
                "select_list" => {
                    let items = kids(k);
                    let spec = ListSpec { base, head_len: 6, layout: self.style.select_list, anchor: true };
                    self.list(&items, spec);
                }
                "into_clause" | "from_clause" | "where_clause" | "start_with_clause"
                | "connect_by_clause" | "group_by_clause" | "having_clause" | "window_clause" => {
                    self.clause(k)
                }
                _ => self.child(k),
            }
        }
    }

    /// A clause that starts its own line.
    pub(crate) fn clause(&mut self, n: Node) {
        self.clause_break(self.base);
        self.clause_inner(n);
    }

    /// A clause's keyword phrase and its body, wherever the keyword already is.
    pub(crate) fn clause_inner(&mut self, n: Node) {
        let base = self.base;
        let all = kids(n);
        let mut head_len = 0;
        let mut words = 0;
        let mut i = 0;
        while i < all.len() && (is_comment(all[i]) || (all[i].child_count() == 0 && is_keyword(all[i]))) {
            if !is_comment(all[i]) {
                head_len += all[i].byte_range().len() + usize::from(words > 0);
                words += 1;
            }
            self.child(all[i]);
            i += 1;
        }
        let rest = &all[i..];
        match n.kind() {
            "where_clause" | "having_clause" => {
                self.begin_body(base);
                let lay = CondLayout::for_clause(self, base, head_len);
                for &r in rest {
                    if r.is_named() && !is_comment(r) {
                        self.condition(r, lay, true);
                    } else {
                        self.child(r);
                    }
                }
            }
            "values_clause" => {
                let spec = ListSpec { base, head_len, layout: self.style.values_layout, anchor: false };
                self.list(rest, spec);
            }
            "from_clause" | "group_by_clause" | "order_by_clause" | "window_clause"
            | "into_clause" | "using_clause" | "returning_clause" => {
                let spec = ListSpec { base, head_len, layout: self.style.list_layout, anchor: false };
                self.list(rest, spec);
            }
            _ => {
                for &r in rest {
                    self.child(r);
                }
            }
        }
    }

    pub(crate) fn join_clause(&mut self, n: Node) {
        if n.parent().is_some_and(|p| p.kind() == "parenthesized_table") {
            return self.inline(n);
        }
        let unit = self.style.unit();
        let join_col = self.base + if self.style.join_indent { unit } else { 0 };
        let on_col = join_col + unit;
        let on_new_line = self.style.join_on_new_line;
        let all = kids(n);
        let (mut left_done, mut in_join_words) = (false, false);
        let mut i = 0;
        while i < all.len() {
            let k = all[i];
            i += 1;
            if is_comment(k) {
                self.comment(k);
            } else if !left_done {
                self.child(k);
                left_done = true;
            } else if k.child_count() == 0 && is_keyword(k) {
                match k.kind() {
                    "ON" | "USING" => {
                        if on_new_line {
                            self.request(Sep::Break(on_col));
                        }
                        self.leaf(k);
                        if k.kind() == "ON" {
                            while i < all.len() && is_comment(all[i]) {
                                self.comment(all[i]);
                                i += 1;
                            }
                            if let Some(&cond) = all.get(i) {
                                let lay = CondLayout { base: on_col, body_col: on_col + 3, right_align: true };
                                self.condition(cond, lay, on_new_line);
                                i += 1;
                            }
                        }
                    }
                    _ => {
                        if !in_join_words {
                            self.clause_break(join_col);
                            in_join_words = true;
                        }
                        self.leaf(k);
                    }
                }
            } else {
                self.child(k);
            }
        }
    }

    pub(crate) fn with_clause(&mut self, n: Node) {
        let base = self.base;
        let leading = self.style.comma_position == crate::style::CommaPosition::Leading;
        for k in kids(n) {
            if is_comment(k) {
                self.comment(k);
            } else if k.kind() == "," && !k.is_named() {
                if leading {
                    self.clause_break(base);
                    self.leaf(k);
                    self.request(Sep::Space);
                } else {
                    self.leaf(k);
                    self.clause_break(base);
                }
            } else if k.kind() == "common_table_expression" {
                self.cte(k);
            } else {
                self.child(k);
            }
        }
    }

    fn cte(&mut self, n: Node) {
        let base = self.base;
        let all = kids(n);
        let mut i = 0;
        while i < all.len() {
            if all[i].kind() == "(" && !all[i].is_named() {
                i = self.paren_group(&all, i, Some(base), true);
            } else {
                self.child(all[i]);
                i += 1;
            }
        }
    }

    pub(crate) fn subquery(&mut self, n: Node) {
        let expand = self.flat == 0
            && match self.style.subquery_layout {
                BlockLayout::Expanded => true,
                BlockLayout::Inline => false,
                BlockLayout::Compact => !self.fits(n),
            };
        let all = kids(n);
        let mut i = 0;
        while i < all.len() {
            if all[i].kind() == "(" && !all[i].is_named() {
                i = self.paren_group(&all, i, None, expand);
            } else {
                self.child(all[i]);
                i += 1;
            }
        }
    }

    /// `(` … `)` starting at `all[start]`. Expanded, the inside goes on its own lines one
    /// level in and the `)` returns to `anchor` (or, without one, to the indent of the
    /// line the `(` is on). Otherwise the group is written flat. Returns the index after
    /// the closing parenthesis.
    pub(crate) fn paren_group(
        &mut self,
        all: &[Node],
        start: usize,
        anchor: Option<usize>,
        expand: bool,
    ) -> usize {
        let expand = expand && self.flat == 0;
        self.child(all[start]);
        let unit = self.style.unit();
        let (inner, close) = match anchor {
            Some(b) => (b + unit, b),
            None => (self.line_indent + unit, self.line_indent),
        };
        let saved = self.base;
        if expand {
            self.base = inner;
            self.request(Sep::Break(inner));
        } else {
            self.flat += 1;
        }
        let mut i = start + 1;
        while i < all.len() {
            let k = all[i];
            i += 1;
            if k.kind() == ")" && !k.is_named() {
                self.base = saved;
                if expand {
                    self.request(Sep::Break(close));
                }
                self.child(k);
                break;
            }
            self.child(k);
        }
        if !expand {
            self.flat -= 1;
        }
        self.base = saved;
        i
    }

    /// `true` when the style puts a clause's first item beside its keyword.
    pub(crate) fn body_beside_keyword(&self) -> bool {
        self.style.clause_body == ClauseBody::SameLine
    }
}
