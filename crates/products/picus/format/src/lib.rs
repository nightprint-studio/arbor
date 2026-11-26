//! # picus-format
//!
//! The SQL formatter of Picus: a layout pass over the Tree-sitter tree of
//! [`picus_parse`], configured by one [`SqlStyle`](style::SqlStyle).
//!
//! ## What it will and will not do
//!
//! It changes **whitespace between tokens**, and — when the style asks — the **case of
//! keywords, function names and type names**. It never reorders, adds or removes a
//! token, never touches a string, a quoted identifier, a dollar-quoted body, a comment
//! or an unquoted table or column name, and never reformats the parts of a file that
//! are not statements. This is the same refusal as `picus-rewrite`: Picus does not
//! re-print a file; it hands back byte-range [`Edit`](document::Edit)s.
//!
//! Two guards make that a property and not a hope:
//!
//! * a statement with any error node is **not touched**, nor is one carrying a Picus
//!   abbreviation (`s#orders(id)[…]`);
//! * every statement's new text is **re-parsed and compared** with the old one — same
//!   tokens, same node shape — and a statement that fails the comparison is left as it
//!   was and reported as [`SkipReason::Unverified`](document::SkipReason::Unverified).
//!
//! Laid out: `SELECT` (with `WITH`, joins, set operations, subqueries, `CASE`, windows),
//! `INSERT` (with `ON CONFLICT` and `RETURNING`), `UPDATE`, `DELETE` and `MERGE`. DDL and
//! procedural blocks are left exactly as written. Oracle is best-effort: what the
//! grammar parses is formatted, what it does not is skipped.
//!
//! ## Public API: use the [`prelude`]

pub mod document;
mod layout;
pub mod prelude;
pub mod style;
mod verify;
mod writer;

#[cfg(test)]
mod tests;
