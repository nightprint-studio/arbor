//! Expressions that have a layout of their own: `AND` / `OR` chains, `CASE`, windows.

use tree_sitter::Node;

use crate::style::{BlockLayout, LogicalOperator, WindowLayout};
use crate::writer::{is_comment, kids, Sep, Writer};

/// Where the pieces of a broken condition go.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CondLayout {
    /// Indent of the keyword the condition belongs to (`WHERE`, `ON`).
    pub base: usize,
    /// Column the first operand starts at.
    pub body_col: usize,
    /// Pull `AND` / `OR` left so their operands line up with the first one.
    pub right_align: bool,
}

impl CondLayout {
    pub(crate) fn for_clause(w: &Writer, base: usize, head_len: usize) -> Self {
        Self {
            base,
            body_col: w.body_col(base, head_len),
            right_align: w.body_beside_keyword(),
        }
    }

    fn operator_indent(&self, operator_len: usize) -> usize {
        if self.right_align {
            self.body_col.saturating_sub(operator_len + 1).max(self.base)
        } else {
            self.body_col
        }
    }
}

enum Item<'t> {
    Operand(Node<'t>),
    Operator(Node<'t>),
    Comment(Node<'t>),
}

fn is_logical(n: Node, src: &str) -> bool {
    n.kind() == "binary_expression"
        && n.child_by_field_name("operator").is_some_and(|op| {
            let text = &src[op.byte_range()];
            text.eq_ignore_ascii_case("and") || text.eq_ignore_ascii_case("or")
        })
}

/// The operands and operators of an unparenthesised `AND` / `OR` tree, in source order.
fn flatten<'t>(n: Node<'t>, src: &str, out: &mut Vec<Item<'t>>) {
    if !is_logical(n, src) {
        out.push(Item::Operand(n));
        return;
    }
    let operator = n.child_by_field_name("operator").map(|o| o.id());
    for k in kids(n) {
        if Some(k.id()) == operator {
            out.push(Item::Operator(k));
        } else if is_comment(k) {
            out.push(Item::Comment(k));
        } else {
            flatten(k, src, out);
        }
    }
}

impl Writer<'_> {
    /// A condition, with its top-level `AND` / `OR` chain broken per the style when
    /// `chain` is set.
    pub(crate) fn condition(&mut self, expr: Node, lay: CondLayout, chain: bool) {
        let style = self.style.logical_operator;
        if !chain || style == LogicalOperator::Inline || !is_logical(expr, self.src) {
            return self.child(expr);
        }
        let mut items = Vec::new();
        flatten(expr, self.src, &mut items);
        for item in items {
            match item {
                Item::Operand(n) => self.child(n),
                Item::Comment(c) => self.comment(c),
                Item::Operator(op) => match style {
                    LogicalOperator::LineStart => {
                        self.request(Sep::Break(lay.operator_indent(op.byte_range().len())));
                        self.leaf(op);
                        self.request(Sep::Space);
                    }
                    _ => {
                        self.leaf(op);
                        self.request(Sep::Break(lay.body_col));
                    }
                },
            }
        }
    }

    pub(crate) fn case_expression(&mut self, n: Node) {
        let expand = self.flat == 0
            && match self.style.case_layout {
                BlockLayout::Expanded => true,
                BlockLayout::Inline => false,
                BlockLayout::Compact => !self.fits(n),
            };
        if !expand {
            self.flat += 1;
            self.inline(n);
            self.flat -= 1;
            return;
        }
        let unit = self.style.unit();
        let mut anchor = self.line_indent;
        for k in kids(n) {
            if is_comment(k) {
                self.comment(k);
                continue;
            }
            match (k.kind(), k.is_named()) {
                ("CASE", false) => {
                    self.leaf(k);
                    anchor = self.line_indent;
                }
                ("when_clause", _) => {
                    self.request(Sep::Break(anchor + unit));
                    self.when_clause(k, anchor);
                }
                ("ELSE", false) => {
                    self.request(Sep::Break(anchor + unit));
                    self.leaf(k);
                }
                ("END", false) => {
                    self.request(Sep::Break(anchor));
                    self.leaf(k);
                }
                _ => self.child(k),
            }
        }
    }

    fn when_clause(&mut self, n: Node, anchor: usize) {
        for k in kids(n) {
            if k.kind() == "THEN" && !k.is_named() && self.style.case_then_on_new_line {
                self.request(Sep::Break(anchor + 2 * self.style.unit()));
            }
            self.child(k);
        }
    }

    pub(crate) fn window_definition(&mut self, n: Node) {
        if self.flat > 0 || self.style.window_layout == WindowLayout::Inline {
            return self.inline(n);
        }
        let mut anchor = self.line_indent;
        for k in kids(n) {
            match (k.kind(), k.is_named()) {
                _ if is_comment(k) => self.comment(k),
                ("(", false) => {
                    self.leaf(k);
                    anchor = self.line_indent;
                }
                (")", false) => {
                    self.request(Sep::Break(anchor));
                    self.leaf(k);
                }
                _ => {
                    self.request(Sep::Break(anchor + self.style.unit()));
                    self.child(k);
                }
            }
        }
    }
}
