//! `format` domain — the SQL formatter's settings and the calls that run it.
//!
//! The layout itself is `picus-format`; the persistence (global style in the profile, a
//! project's sparse override beside its Picus files) is `picus-core`'s `format_style`.
//! What lives here is only the seam: reading every layer for the settings page, saving one
//! of them, and formatting text with the style in force.
//!
//! Formatting is **pure over the text it is handed** — the buffer the user is looking at,
//! not a re-read of the file — and answers with byte-range edits. The interface applies
//! them in one transaction, so a format is a single undo step and never a whole-document
//! replace.

use picus_core::prelude::{
    load_global_format, load_project_format, resolve_format, save_global_format,
    save_project_format, PicusState,
};
use picus_format::prelude::{format, format_to_string, FormatReport, SqlStyle};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Every layer of the style, for the settings page.
#[derive(Debug, Serialize)]
pub struct FormatSettings {
    pub defaults: Map<String, Value>,
    pub global: Map<String, Value>,
    /// The project's sparse override; `None` when it has none.
    pub project: Option<Value>,
    /// What actually formats a file of the project: global with the override on top.
    pub effective: Map<String, Value>,
}

/// The style in all its layers; the global one alone when no project is open.
#[arbor_rpc::handler]
fn picus_format_settings(
    _state: &PicusState,
    root: Option<String>,
) -> Result<FormatSettings, String> {
    let root = root.as_deref().filter(|r| !r.is_empty());
    Ok(FormatSettings {
        defaults: SqlStyle::default().to_map(),
        global: load_global_format().to_map(),
        project: root.and_then(load_project_format),
        effective: resolve_format(root).to_map(),
    })
}

/// Replace the global style.
#[arbor_rpc::handler]
fn picus_format_set_global(_state: &PicusState, style: SqlStyle) -> Result<(), String> {
    save_global_format(&style)
}

/// Replace — or, with `None`, clear — the project's override.
#[arbor_rpc::handler]
fn picus_format_set_project(
    _state: &PicusState,
    root: String,
    overrides: Option<Value>,
) -> Result<(), String> {
    save_project_format(&root, overrides.as_ref())
}

/// `source` formatted with `style` — for the live preview. Pure and fast.
#[arbor_rpc::handler]
fn picus_format_preview(
    _state: &PicusState,
    style: SqlStyle,
    source: String,
) -> Result<String, String> {
    Ok(format_to_string(&source, &style))
}

/// A part of the buffer, in UTF-8 byte offsets.
#[derive(Debug, Deserialize)]
pub struct ByteSelection {
    pub start: usize,
    pub end: usize,
}

/// What formatting a buffer would change: byte-range edits, plus the statements it left
/// alone and why. An empty edit list means the buffer is already formatted.
///
/// With a `selection` only the statements it touches are formatted — a statement is never
/// formatted in part.
#[arbor_rpc::handler]
fn picus_format_document(
    _state: &PicusState,
    source: String,
    root: Option<String>,
    selection: Option<ByteSelection>,
) -> Result<FormatReport, String> {
    let style = resolve_format(root.as_deref());
    let selection = selection.map(|s| (s.start.min(s.end), s.start.max(s.end)));
    Ok(format(&source, &style, selection))
}
