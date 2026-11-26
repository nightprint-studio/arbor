//! `folds` domain — where an editor may collapse a SQL buffer.
//!
//! One handler over `picus-parse`'s fold reader. The ranges are read from the real parse tree, so
//! an `END` inside a string, a comment or a dollar-quoted body never closes anything, and a buffer
//! that is half typed folds nothing it cannot be sure of (see `picus_parse::fold`).
//!
//! Offsets are **bytes** of the text that was sent, the same convention the language-server fold
//! ranges use: the editor converts them against its own document. It must therefore send the text
//! the way the editor holds it (line breaks as `\n`), and apply the answer only while the document
//! is still that text.

use picus_core::prelude::PicusState;
use picus_parse::prelude::{FoldOptions, FoldRegion, SqlParser};

/// The collapsible regions of `sql`. `nested` also folds multi-line subqueries and CTE bodies.
#[arbor_rpc::handler]
fn picus_sql_folds(_state: &PicusState, sql: String, nested: bool) -> Result<Vec<FoldRegion>, String> {
    Ok(SqlParser::new().folds(&sql, FoldOptions { nested_queries: nested }))
}
