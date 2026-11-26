//! Canonical entry point for `picus-format`'s public API.
//!
//! Workspace convention: call sites reach this crate through
//! `picus_format::prelude::...`.

pub use crate::document::{
    apply, format, format_to_string, Edit, FormatReport, SkipReason, Skipped,
};
pub use crate::style::{
    BlockLayout, ClauseBody, CommaPosition, ListLayout, LogicalOperator, SqlStyle, WindowLayout,
    WordCase,
};
