//! The output side of the formatter: a text buffer that is told, token by token, what
//! separates it from the previous one.
//!
//! The layout code never writes whitespace. It *requests* a separator ([`Sep`]) and then
//! emits a token; the writer resolves the request at the moment the token lands. A
//! request that was never made falls back to [`Writer::gap`], the table of default
//! spacing between two adjacent tokens (tight around `.` and `::`, a space around
//! operators, …). That split is what keeps the layout rules short: they only say where
//! lines break, and "does `(` touch the function name" lives in one place.
//!
//! Comments are the one input the layout rules do not see coming — an extra can sit
//! between any two tokens — so [`Writer::comment`] handles them here: a comment written
//! on its own line stays on its own line, one trailing a token stays trailing, and a
//! `--` comment always forces the next token onto a fresh line.

use tree_sitter::Node;

use crate::style::{SqlStyle, WordCase};

/// What goes between two tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sep {
    Tight,
    Space,
    /// A line break followed by this many columns of indentation.
    Break(usize),
}

impl Sep {
    fn strength(self) -> u8 {
        match self {
            Sep::Tight => 0,
            Sep::Space => 1,
            Sep::Break(_) => 2,
        }
    }
}

/// What the writer remembers about the previous token — enough for [`Writer::gap`].
#[derive(Debug, Clone)]
pub(crate) struct TokInfo {
    kind: String,
    parent: String,
    grand: String,
}

pub(crate) fn is_comment(n: Node) -> bool {
    matches!(n.kind(), "line_comment" | "block_comment")
}

/// Every child, comments included.
pub(crate) fn kids<'t>(n: Node<'t>) -> Vec<Node<'t>> {
    (0..n.child_count()).filter_map(|i| n.child(i)).collect()
}

pub(crate) fn has_comment(n: Node) -> bool {
    is_comment(n) || kids(n).into_iter().any(has_comment)
}

/// A keyword token: anonymous, and named by its upper-case spelling.
pub(crate) fn is_keyword(n: Node) -> bool {
    !n.is_named()
        && !n.kind().is_empty()
        && n.kind().chars().all(|c| c.is_ascii_uppercase() || c == '_')
}

fn apply_case(text: &str, case: WordCase) -> String {
    match case {
        WordCase::Upper => text.to_uppercase(),
        WordCase::Lower => text.to_lowercase(),
        WordCase::Preserve => text.to_string(),
    }
}

#[derive(Debug)]
pub(crate) struct Writer<'a> {
    pub(crate) src: &'a str,
    pub(crate) style: &'a SqlStyle,
    pub(crate) out: String,
    /// Column the next character would land in.
    pub(crate) col: usize,
    /// Indentation of the line being written.
    pub(crate) line_indent: usize,
    /// Indentation at which the clause keywords of the statement being written go.
    pub(crate) base: usize,
    /// Above zero, every requested line break becomes a space: the construct is being
    /// written on one line.
    pub(crate) flat: u32,
    pending: Option<Sep>,
    prev: Option<TokInfo>,
    /// Where, in the source, the last emitted token or comment ended.
    prev_end: usize,
    after_line_comment: bool,
    /// The line ending written for a break the formatter itself introduces.
    eol: &'static str,
}

impl<'a> Writer<'a> {
    pub(crate) fn new(src: &'a str, style: &'a SqlStyle, base: usize, start_col: usize) -> Self {
        Self {
            src,
            style,
            out: String::new(),
            col: start_col,
            line_indent: base,
            base,
            flat: 0,
            pending: None,
            prev: None,
            prev_end: 0,
            after_line_comment: false,
            eol: "\n",
        }
    }

    pub(crate) fn with_eol(mut self, eol: &'static str) -> Self {
        self.eol = eol;
        self
    }

    // ── Requests ─────────────────────────────────────────────────────────────

    /// Ask for at least `sep` before the next token. The stronger of this and any
    /// request already pending wins.
    pub(crate) fn request(&mut self, sep: Sep) {
        let sep = match sep {
            Sep::Break(_) if self.flat > 0 => Sep::Space,
            other => other,
        };
        self.pending = Some(match self.pending {
            Some(old) if old.strength() > sep.strength() => old,
            _ => sep,
        });
    }

    /// A clause starts here: on its own line, or after a space when the style keeps the
    /// statement on one line.
    pub(crate) fn clause_break(&mut self, indent: usize) {
        if self.style.clause_per_line {
            self.request(Sep::Break(indent));
        } else {
            self.request(Sep::Space);
        }
    }

    // ── Tokens ───────────────────────────────────────────────────────────────

    /// Emit one leaf of the tree, with its case rule applied.
    pub(crate) fn leaf(&mut self, n: Node) {
        let src: &'a str = self.src;
        let text = self.rendered(n, &src[n.byte_range()]);
        let parent = n.parent();
        let info = TokInfo {
            kind: n.kind().to_string(),
            parent: parent.map(|p| p.kind().to_string()).unwrap_or_default(),
            grand: parent
                .and_then(|p| p.parent())
                .map(|g| g.kind().to_string())
                .unwrap_or_default(),
        };
        self.emit(&text, info, n.end_byte());
    }

    /// The text a leaf is written as: keywords, function names and type names follow
    /// their own case settings; everything else — identifiers, literals, quoted names,
    /// operators — is copied verbatim.
    fn rendered(&self, n: Node, raw: &str) -> String {
        let in_type = |node: Node| {
            let p = node.parent();
            p.is_some_and(|p| p.kind() == "data_type")
                || p.and_then(|p| p.parent()).is_some_and(|g| {
                    p.is_some_and(|p| p.kind() == "object_name") && g.kind() == "data_type"
                })
        };
        if is_keyword(n) {
            let case = if in_type(n) && self.style.type_case != WordCase::Preserve {
                self.style.type_case
            } else {
                self.style.keyword_case
            };
            return apply_case(raw, case);
        }
        if n.kind() == "identifier" {
            if in_type(n) {
                return apply_case(raw, self.style.type_case);
            }
            if is_function_name(n) {
                return apply_case(raw, self.style.function_case);
            }
        }
        raw.to_string()
    }

    fn emit(&mut self, text: &str, info: TokInfo, src_end: usize) {
        let mut sep = match self.pending.take() {
            Some(sep) => sep,
            None => self.prev.as_ref().map_or(Sep::Tight, |p| self.gap(p, &info)),
        };
        if self.out.is_empty() {
            sep = Sep::Tight;
        }
        if self.after_line_comment && !matches!(sep, Sep::Break(_)) {
            sep = Sep::Break(self.line_indent);
        }
        match sep {
            Sep::Tight => {}
            Sep::Space => {
                self.out.push(' ');
                self.col += 1;
            }
            Sep::Break(indent) => {
                self.out.push_str(self.eol);
                self.out.push_str(&self.style.indent_string(indent));
                self.col = indent;
                self.line_indent = indent;
            }
        }
        self.out.push_str(text);
        self.col = match text.rfind('\n') {
            Some(i) => text[i + 1..].chars().count(),
            None => self.col + text.chars().count(),
        };
        self.prev = Some(info);
        self.prev_end = src_end;
        self.after_line_comment = false;
    }

    /// Emit a comment, keeping it where the author put it: on its own line, or trailing
    /// the token before it.
    pub(crate) fn comment(&mut self, n: Node) {
        let src: &'a str = self.src;
        let text = &src[n.byte_range()];
        let is_line = n.kind() == "line_comment";
        let saved = self.pending.take();
        let own_line = !self.out.is_empty()
            && self.src[self.prev_end.min(n.start_byte())..n.start_byte()].contains('\n');
        if !self.out.is_empty() {
            self.pending = Some(if own_line {
                match saved {
                    Some(Sep::Break(i)) if self.flat == 0 => Sep::Break(i),
                    _ if self.flat == 0 => Sep::Break(self.line_indent),
                    _ => Sep::Space,
                }
            } else {
                Sep::Space
            });
        }
        let info = TokInfo { kind: "comment".into(), parent: String::new(), grand: String::new() };
        self.emit(text, info, n.end_byte());
        self.pending = saved;
        self.after_line_comment = is_line;
    }

    // ── Default spacing ──────────────────────────────────────────────────────

    /// The separator between two tokens when the layout rules asked for nothing.
    fn gap(&self, prev: &TokInfo, cur: &TokInfo) -> Sep {
        let is_unary = |t: &TokInfo| {
            t.parent == "unary_expression" && matches!(t.kind.as_str(), "-" | "+" | "~")
        };
        let inside = if self.style.space_inside_parens { Sep::Space } else { Sep::Tight };

        match cur.kind.as_str() {
            ")" => return if prev.kind == "(" { Sep::Tight } else { inside },
            "," | ";" | "." | ".*" | "(+)" | "::" | "%TYPE" | "%ROWTYPE" | "@" | "]" | "[" => {
                return Sep::Tight
            }
            ":" if cur.parent == "subscript_expression" => return Sep::Tight,
            _ => {}
        }
        match prev.kind.as_str() {
            "(" => return inside,
            "." | "::" | "@" | "[" => return Sep::Tight,
            ":" if prev.parent == "subscript_expression" => return Sep::Tight,
            _ => {}
        }
        if is_unary(prev) {
            return if is_unary(cur) { Sep::Space } else { Sep::Tight };
        }
        if cur.kind == "(" {
            let tight_parent = matches!(
                cur.parent.as_str(),
                "function_call"
                    | "type_arguments"
                    | "rollup_clause"
                    | "cube_clause"
                    | "cast_expression"
                    | "extract_expression"
                    | "interval_qualifier"
            ) || (cur.parent == "subquery" && cur.grand == "array_constructor");
            if tight_parent {
                let spaced = cur.parent == "function_call" && self.style.space_before_call_paren;
                return if spaced { Sep::Space } else { Sep::Tight };
            }
        }
        Sep::Space
    }
}

/// Is this identifier the name of a function being called — the last part of the
/// `object_name` that is the first child of a `function_call`?
fn is_function_name(n: Node) -> bool {
    let Some(name) = n.parent().filter(|p| p.kind() == "object_name") else { return false };
    let Some(call) = name.parent().filter(|p| p.kind() == "function_call") else { return false };
    call.child(0).is_some_and(|c| c.id() == name.id())
        && name.named_child(name.named_child_count().saturating_sub(1)).is_some_and(|l| l.id() == n.id())
}
