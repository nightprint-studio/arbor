//! The proof the formatter owes before any of its output is used: the new text parses
//! with no error, and it is the old statement token for token and node for node.
//!
//! Formatting only changes whitespace and the case of words the grammar already knows
//! are case-insensitive, so the two [`Signature`]s are equal by construction. This check
//! is what keeps that true when a layout rule has a bug — a spacing decision that glues
//! two tokens, a break that lands inside something it should not — by refusing the whole
//! statement instead of writing it.

use tree_sitter::{Node, Parser};

/// The tokens (comments included) and the named-node shape of a parse.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Signature {
    tokens: Vec<String>,
    kinds: Vec<&'static str>,
}

/// Leaves whose text is data, copied verbatim and compared exactly. Everything else is
/// a keyword or an unquoted name, which SQL folds, so it is compared case-insensitively.
const EXACT: &[&str] = &[
    "string_literal",
    "escape_string",
    "unicode_string",
    "national_string",
    "bit_string",
    "q_string",
    "dollar_quoted_string",
    "quoted_identifier",
    "line_comment",
    "block_comment",
    "bind_parameter",
];

fn is_comment_kind(kind: &str) -> bool {
    matches!(kind, "line_comment" | "block_comment")
}

fn collect(n: Node, text: &str, sig: &mut Signature) {
    let kind = n.kind();
    if n.child_count() == 0 {
        let raw = &text[n.byte_range()];
        sig.tokens.push(if EXACT.contains(&kind) { raw.to_string() } else { raw.to_lowercase() });
    }
    if n.is_named() && !is_comment_kind(kind) {
        sig.kinds.push(kind);
    }
    for i in 0..n.child_count() {
        if let Some(c) = n.child(i) {
            collect(c, text, sig);
        }
    }
}

/// The signature of `text`, or `None` when it does not parse cleanly.
pub(crate) fn signature(parser: &mut Parser, text: &str) -> Option<Signature> {
    let tree = parser.parse(text, None)?;
    let root = tree.root_node();
    if root.has_error() {
        return None;
    }
    let mut sig = Signature { tokens: Vec::new(), kinds: Vec::new() };
    collect(root, text, &mut sig);
    Some(sig)
}
