//! Comma-separated lists: select items, `GROUP BY` keys, assignments, `VALUES` rows.

use tree_sitter::Node;

use crate::style::{ClauseBody, CommaPosition, ListLayout};
use crate::writer::{Sep, Writer};

/// What a list needs to know about the clause it belongs to.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ListSpec {
    /// Indent of the clause keyword.
    pub base: usize,
    /// Length of the clause's keyword phrase (`GROUP BY` = 8), for alignment under the
    /// first item.
    pub head_len: usize,
    pub layout: ListLayout,
    /// Treat the column the first item starts at as the indent of its line, so a `CASE` or a
    /// subquery inside it is laid out relative to the item and not to the keyword's line.
    pub anchor: bool,
}

/// One item with the comma that introduced it.
struct Group<'t> {
    comma: Option<Node<'t>>,
    nodes: Vec<Node<'t>>,
}

fn split_commas<'t>(nodes: &[Node<'t>]) -> Vec<Group<'t>> {
    let mut groups = vec![Group { comma: None, nodes: Vec::new() }];
    for &n in nodes {
        if n.kind() == "," && !n.is_named() {
            groups.push(Group { comma: Some(n), nodes: Vec::new() });
        } else if let Some(last) = groups.last_mut() {
            last.nodes.push(n);
        }
    }
    groups
}

impl Writer<'_> {
    /// Column at which the first item of a clause starts.
    pub(crate) fn body_col(&self, base: usize, head_len: usize) -> usize {
        match self.style.clause_body {
            ClauseBody::SameLine => base + head_len + 1,
            ClauseBody::NextLine => base + self.style.unit(),
        }
    }

    /// Request the separator between a clause keyword and its body.
    pub(crate) fn begin_body(&mut self, base: usize) {
        match self.style.clause_body {
            ClauseBody::SameLine => self.request(Sep::Space),
            ClauseBody::NextLine => self.clause_break(base + self.style.unit()),
        }
    }

    /// Write `nodes` (items, commas and comments) as a list.
    pub(crate) fn list(&mut self, nodes: &[Node], spec: ListSpec) {
        if !nodes.iter().any(|n| !crate::writer::is_comment(*n)) {
            for n in nodes {
                self.child(*n);
            }
            return;
        }
        let leading = self.style.comma_position == CommaPosition::Leading;
        let next_line = self.style.clause_body == ClauseBody::NextLine;
        let body = self.body_col(spec.base, spec.head_len);
        let comma_col = match (leading, next_line) {
            (true, false) => body.saturating_sub(2).max(spec.base),
            _ => body,
        };
        let item_col = if leading && next_line { body + 2 } else { body };
        let layout = if self.flat > 0 { ListLayout::SingleLine } else { spec.layout };
        let width = usize::from(self.style.line_width);

        for (i, group) in split_commas(nodes).iter().enumerate() {
            if i == 0 {
                if next_line {
                    self.clause_break(item_col);
                } else {
                    self.request(Sep::Space);
                    if spec.anchor {
                        self.line_indent = body;
                    }
                }
            } else if let Some(comma) = group.comma {
                let item_len = || self.flat_text(&group.nodes).map(|t| t.chars().count());
                let breaks = match layout {
                    ListLayout::OnePerLine => true,
                    ListLayout::SingleLine => false,
                    ListLayout::Fill => match item_len() {
                        // + comma, + space
                        Some(len) => width != 0 && self.col + 2 + len > width,
                        None => true,
                    },
                };
                if leading {
                    self.request(if breaks { Sep::Break(comma_col) } else { Sep::Space });
                    self.leaf(comma);
                    self.request(Sep::Space);
                } else {
                    self.leaf(comma);
                    self.request(if breaks { Sep::Break(item_col) } else { Sep::Space });
                }
            }
            for &n in &group.nodes {
                self.child(n);
            }
        }
    }
}
