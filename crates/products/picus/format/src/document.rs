//! The document-level entry point: find the statements, lay each out, and hand back byte
//! range edits.
//!
//! Nothing here re-prints the file. A statement the formatter changes becomes one
//! [`Edit`] over exactly the bytes of its body; the terminating `;`, the gaps between
//! statements, the comments outside any statement and every statement the formatter
//! declined stay byte-identical. The caller applies the edits in one transaction, which
//! is what makes "format" a single undo step.

use serde::Serialize;
use tree_sitter::{Node, Parser};

use crate::layout::format_body;
use crate::style::SqlStyle;
use crate::verify::signature;
use crate::writer::is_comment;

/// Replace `source[start..end]` with `text`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// Why a statement was left as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    /// The statement does not parse cleanly.
    SyntaxError,
    /// A shorthand the formatter must not touch (a Picus abbreviation).
    Verbatim,
    /// The formatted text failed the token-for-token check; a bug, never a guess.
    Unverified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Skipped {
    pub start: usize,
    pub end: usize,
    pub reason: SkipReason,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FormatReport {
    pub edits: Vec<Edit>,
    /// Statements that were laid out — whether or not their text changed.
    pub formatted: usize,
    pub skipped: Vec<Skipped>,
}

/// Format `source`. With a `selection` (byte offsets, `from <= to`), only statements the
/// selection touches are formatted; a statement is never formatted in part.
pub fn format(source: &str, style: &SqlStyle, selection: Option<(usize, usize)>) -> FormatReport {
    let mut report = FormatReport::default();
    let mut parser = Parser::new();
    if parser.set_language(&picus_parse::prelude::language()).is_err() {
        return report;
    }
    let Some(tree) = parser.parse(source, None) else { return report };
    let eol = if source.contains("\r\n") { "\r\n" } else { "\n" };

    let root = tree.root_node();
    for i in 0..root.child_count() {
        let Some(statement) = root.child(i).filter(|n| n.kind() == "statement") else { continue };
        if let Some((from, to)) = selection {
            if statement.start_byte() > to || statement.end_byte() < from {
                continue;
            }
        }
        let Some(body) = body_of(statement) else { continue };
        let span = (body.start_byte(), body.end_byte());
        if body.has_error() || statement.has_error() {
            if is_layout_kind(body) {
                report.skipped.push(Skipped { start: span.0, end: span.1, reason: SkipReason::SyntaxError });
            }
            continue;
        }
        if contains_abbreviation(body, source) {
            report.skipped.push(Skipped { start: span.0, end: span.1, reason: SkipReason::Verbatim });
            continue;
        }
        let (base, start_col) = line_position(source, body.start_byte(), style);
        let Some(text) = format_body(body, source, style, base, start_col, eol) else { continue };

        let original = &source[span.0..span.1];
        if !same_tokens(&mut parser, original, &text) {
            report.skipped.push(Skipped { start: span.0, end: span.1, reason: SkipReason::Unverified });
            continue;
        }
        report.formatted += 1;
        if text != original {
            report.edits.push(Edit { start: span.0, end: span.1, text });
        }
    }
    report
}

/// `source` with the formatter's edits applied — for tests, previews and callers that
/// want text rather than edits.
pub fn format_to_string(source: &str, style: &SqlStyle) -> String {
    apply(source, &format(source, style, None).edits)
}

/// Apply non-overlapping edits (ascending, as [`format`] produces them).
pub fn apply(source: &str, edits: &[Edit]) -> String {
    let mut out = String::with_capacity(source.len());
    let mut at = 0;
    for e in edits {
        out.push_str(&source[at..e.start]);
        out.push_str(&e.text);
        at = e.end;
    }
    out.push_str(&source[at..]);
    out
}

/// The statement body: the first named child that is not a comment.
fn body_of(statement: Node) -> Option<Node> {
    (0..statement.child_count())
        .filter_map(|i| statement.child(i))
        .find(|c| c.is_named() && !is_comment(*c))
}

/// Kinds the formatter lays out — the ones worth reporting when they cannot be.
fn is_layout_kind(body: Node) -> bool {
    matches!(
        body.kind(),
        "select_statement"
            | "insert_statement"
            | "update_statement"
            | "delete_statement"
            | "merge_statement"
    )
}

/// Indentation of the line the body starts on, and the column it starts at. A body that
/// follows other text on its line (`x; select …`) has no indentation of its own.
fn line_position(source: &str, at: usize, style: &SqlStyle) -> (usize, usize) {
    let line_start = source[..at].rfind('\n').map_or(0, |i| i + 1);
    let prefix = &source[line_start..at];
    if prefix.chars().all(|c| c == ' ' || c == '\t') {
        let cols: usize = prefix.chars().map(|c| if c == '\t' { style.unit() } else { 1 }).sum();
        (cols, cols)
    } else {
        (0, prefix.chars().count())
    }
}

/// Does the statement carry a Picus shorthand (`s#orders(id)[state='X']`)? Those are
/// expanded by the editor, never formatted: an unquoted name with a `#` before its last
/// character is the tell, since a trailing `#` is the only place a real name has one.
fn contains_abbreviation(n: Node, source: &str) -> bool {
    if n.child_count() == 0 {
        if n.kind() != "identifier" {
            return false;
        }
        let text = &source[n.byte_range()];
        return text.char_indices().any(|(i, c)| c == '#' && i + 1 < text.len());
    }
    (0..n.child_count()).filter_map(|i| n.child(i)).any(|c| contains_abbreviation(c, source))
}

fn same_tokens(parser: &mut Parser, original: &str, formatted: &str) -> bool {
    match (signature(parser, original), signature(parser, formatted)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}
