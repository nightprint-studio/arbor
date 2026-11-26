//! Where the SQL formatter's style lives: the global style in the active profile, and a
//! project's own sparse override beside its other Picus files.
//!
//! * **Global** — `arbor/profiles/<active>/picus/format.toml`, a full style. A file of its
//!   own rather than a section of `config.toml`: `set_picus_config` writes that file whole
//!   from what the settings modal holds, and a stale copy of the modal must not be able to
//!   overwrite the formatter's style with its own idea of it.
//! * **Project** — `<repo>/.arbor/picus/format.toml`, only the keys the project differs on.
//!   Committed with the repository, so a colleague formats the same way; the interface
//!   writes it on an explicit save, never as you type.
//!
//! Every read self-heals to defaults — a hand-edited typo must not take the formatter away —
//! and a project file is read as a sparse patch, never as a style, so a key the file does
//! not name keeps following the global one.

use std::path::{Path, PathBuf};

use picus_format::prelude::SqlStyle;
use serde_json::Value;

fn global_path() -> PathBuf {
    arbor_core::prelude::picus_config_path("format.toml")
}

fn project_path(root: &str) -> PathBuf {
    Path::new(root).join(".arbor").join("picus").join("format.toml")
}

/// A TOML document as the JSON object the rest of the stack passes around.
fn read_table(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    let table = text.parse::<toml::Table>().ok()?;
    serde_json::to_value(table).ok()
}

fn write_table(path: &Path, value: &Value) -> Result<(), String> {
    let table = toml::Value::try_from(value).map_err(|e| e.to_string())?;
    let text = toml::to_string_pretty(&table).map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, text).map_err(|e| e.to_string())
}

/// The global style (defaults for anything the file does not say).
pub fn load_global_format() -> SqlStyle {
    SqlStyle::layered(&SqlStyle::default(), read_table(&global_path()).as_ref())
}

/// Replace the global style, saved in full.
pub fn save_global_format(style: &SqlStyle) -> Result<(), String> {
    write_table(&global_path(), &Value::Object(style.to_map()))
}

/// The project's override: only the keys the file names, only those that are real options.
/// `None` when the project has none.
pub fn load_project_format(root: &str) -> Option<Value> {
    let patch = SqlStyle::sanitize_patch(&read_table(&project_path(root))?);
    (!patch.is_empty()).then_some(Value::Object(patch))
}

/// Replace the project's override. `None` — or an override that names nothing — removes the
/// file, so a project that no longer differs leaves nothing behind.
pub fn save_project_format(root: &str, overrides: Option<&Value>) -> Result<(), String> {
    let path = project_path(root);
    let kept = overrides.map(SqlStyle::sanitize_patch).filter(|m| !m.is_empty());
    match kept {
        Some(map) => write_table(&path, &Value::Object(map)),
        None => match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        },
    }
}

/// The style in force: the global one with the project's override laid over it.
pub fn resolve_format(root: Option<&str>) -> SqlStyle {
    let global = load_global_format();
    match root.filter(|r| !r.is_empty()).and_then(load_project_format) {
        Some(patch) => SqlStyle::layered(&global, Some(&patch)),
        None => global,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_file_round_trips_as_a_sparse_patch() {
        let dir = std::env::temp_dir().join(format!("picus-format-style-{}", std::process::id()));
        let root = dir.to_string_lossy().to_string();
        let patch = serde_json::json!({ "indent_width": 2, "keyword_case": "lower", "bogus": 1 });

        save_project_format(&root, Some(&patch)).unwrap();
        let read = load_project_format(&root).unwrap();
        assert_eq!(read, serde_json::json!({ "indent_width": 2, "keyword_case": "lower" }));

        save_project_format(&root, None).unwrap();
        assert!(load_project_format(&root).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
