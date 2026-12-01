//! A change to many declarations at once, planned — the backend of the short command's bulk edits (`aggiungi
//! @Transactional ai metodi find dei service`, `passa da field injection a constructor injection`, `migra i test a JUnit
//! 5`, `sposta OrderMapper nel package mapper`).
//!
//! Nothing is written here. The plan comes back in the rename's wire shape ([`RenamePreview`]) so the window shows it with
//! the same per-file list and applies it through the same checked path — every edit carries the text it replaces, so a
//! file changed since the plan is refused rather than corrupted.

mod annotate;
mod injection;
mod junit;
mod move_package;

use std::collections::BTreeMap;
use std::sync::Arc;

use bennu_commands::prelude::{BulkEdit, Place};
use bennu_proto::prelude::{RenameEdit, RenameFileEdits, RenameFileMove, RenamePreview};
use serde::Deserialize;

use crate::code_lookup::model::{java_files, plays, JavaFile};

#[derive(Deserialize)]
pub struct BulkEditArgs {
    pub root: String,
    /// The file open in the editor: `in questo file`, `questa classe`.
    #[serde(default)]
    pub file: String,
    pub edit: BulkEdit,
}

/// The edits of a bulk change, with what the preview says of it.
#[derive(Default)]
pub(crate) struct Plan {
    files: BTreeMap<String, Vec<RenameEdit>>,
    /// What the change touched, said in the preview's head (`12 metodi`).
    label: String,
    /// Why it must not be applied, when it must not.
    blocked: Option<String>,
    file_rename: Option<RenameFileMove>,
}

impl Plan {
    /// Replace `start..end` of `file` (whose text is `source`) with `text`; `inferred` when a reading of the code decided
    /// it rather than its declarations.
    pub fn edit(&mut self, file: &str, source: &str, start: usize, end: usize, text: impl Into<String>, reason: &str, inferred: bool) {
        let old = source.get(start..end).unwrap_or_default().to_string();
        self.files.entry(file.to_string()).or_default().push(RenameEdit { file: file.to_string(), start, end, new_text: text.into(), old, reason: reason.into(), inferred });
    }

    fn preview(self, title: String) -> RenamePreview {
        let files: Vec<RenameFileEdits> = self
            .files
            .into_iter()
            .map(|(file, mut edits)| {
                edits.sort_by_key(|e| (e.start, e.end));
                edits.dedup_by(|a, b| a.start == b.start && a.end == b.end && a.new_text == b.new_text);
                RenameFileEdits { file, edits }
            })
            .collect();
        let total_edits = files.iter().map(|f| f.edits.len()).sum();
        let has_inferred = files.iter().flat_map(|f| &f.edits).any(|e| e.inferred);
        let target_label = if self.label.is_empty() { title.clone() } else { format!("{title} — {}", self.label) };
        RenamePreview { old_name: String::new(), new_name: String::new(), target_label, files, total_edits, has_inferred, blocked: self.blocked, file_rename: self.file_rename }
    }
}

/// The edits of a bulk change, planned against the files on disk.
#[arbor_rpc::handler]
fn bennu_bulk_edit_plan(_ctx: &bennu_core::prelude::BennuState, args: BulkEditArgs) -> Result<RenamePreview, String> {
    if args.root.is_empty() {
        return Err("open a project first".into());
    }
    let files = java_files(&args.root);
    let here = args.file.replace('\\', "/");
    let plan = match &args.edit {
        BulkEdit::Annotate { .. } => annotate::plan(&files, &here, &args.edit),
        BulkEdit::ConstructorInjection { place } => injection::plan(&files, &here, place.as_ref()),
        BulkEdit::Junit5 { place } => junit::plan(&files, &here, place.as_ref()),
        BulkEdit::MovePackage { class, package } => move_package::plan(&files, &here, class.as_deref(), package)?,
    };
    Ok(plan.preview(args.edit.title()))
}

/// Whether a file (and one of its types, when the place is about types) is inside the place said.
pub(crate) fn admits(place: Option<&Place>, here: &str, file: &JavaFile, ty: Option<&bennu_java::prelude::TypeDecl>) -> bool {
    let Some(place) = place else { return true };
    let folder = |p: &str| p.rsplit_once('/').map_or("", |(d, _)| d).to_string();
    match place {
        Place::Project => true,
        Place::ThisFile => file.path == here,
        Place::ThisPackage => folder(&file.path) == folder(here),
        Place::Folder { path } => file.path.contains(&format!("/{}/", path.trim_matches('/'))),
        Place::Tests => file.test,
        Place::Role { role } => ty.map_or_else(|| file.types().any(|t| plays(t, role)), |t| plays(t, role)),
        Place::Type { name } => ty.map_or_else(|| file.types().any(|t| t.name == *name), |t| t.name == *name),
    }
}

/// The whitespace a declaration starting at `at` is indented by.
pub(crate) fn indent_at(source: &str, at: usize) -> &str {
    let line_start = source[..at.min(source.len())].rfind('\n').map_or(0, |i| i + 1);
    let lead = &source[line_start..at];
    &lead[..lead.len() - lead.trim_start().len()]
}

/// Where an annotation ends with the space after it: on its own line, the line break and the next line's indentation
/// too, so taking it off leaves no blank line.
pub(crate) fn annotation_removal_end(source: &str, end: usize) -> usize {
    let bytes = source.as_bytes();
    let mut j = end;
    while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
        j += 1;
    }
    if j < bytes.len() && matches!(bytes[j], b'\r' | b'\n') {
        if bytes[j] == b'\r' {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b'\n' {
            j += 1;
        }
        while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
            j += 1;
        }
    }
    j
}

/// Where an import line ends for taking it off: its line break, and the blank line after it when one is also before it
/// (the last import of its block goes with its separator).
pub(crate) fn import_removal_end(source: &str, start: usize, end: usize) -> usize {
    let mut j = annotation_removal_end(source, end);
    let blank_before = source[..start].ends_with("\n\n") || source[..start].ends_with("\n\r\n");
    if blank_before {
        if source[j..].starts_with("\r\n") {
            j += 2;
        } else if source[j..].starts_with('\n') {
            j += 1;
        }
    }
    j
}

/// Where a new import goes and how it is written: after the last one, else after the `package`, else at the top.
pub(crate) fn import_insertion(file: &JavaFile, fqn: &str) -> Option<(usize, String)> {
    import_insertion_into(file, fqn, file.symbols.package.as_deref())
}

/// [`import_insertion`] for a file about to be in `own_package` — a class moving out of the package it imports from.
pub(crate) fn import_insertion_into(file: &JavaFile, fqn: &str, own_package: Option<&str>) -> Option<(usize, String)> {
    let symbols = &file.symbols;
    let simple = fqn.rsplit('.').next().unwrap_or(fqn);
    let package = fqn.rsplit_once('.').map_or("", |(p, _)| p);
    let already = symbols.imports.iter().any(|i| !i.static_ && ((!i.star && i.path == fqn) || (i.star && i.path == package) || i.simple_name() == Some(simple)));
    if already || package == "java.lang" || own_package == Some(package) || package.is_empty() {
        return None;
    }
    let newline = if file.source.contains("\r\n") { "\r\n" } else { "\n" };
    if let Some(end) = symbols.imports.iter().filter_map(|i| i.span).map(|s| s.end).max() {
        return Some((end, format!("{newline}import {fqn};")));
    }
    if let Some(s) = symbols.package_span {
        return Some((s.end, format!("{newline}{newline}import {fqn};")));
    }
    Some((0, format!("import {fqn};{newline}{newline}")))
}

/// The position of a word in `text` (from `from`), not inside a longer name.
pub(crate) fn find_word(text: &str, word: &str, from: usize) -> Option<usize> {
    let ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let mut at = from;
    while let Some(i) = text.get(at..)?.find(word) {
        let start = at + i;
        let end = start + word.len();
        let before = text[..start].chars().next_back().is_some_and(ident);
        let after = text[end..].chars().next().is_some_and(ident);
        if !before && !after {
            return Some(start);
        }
        at = end;
    }
    None
}

/// The project's Java files a test or a tool hands in, parsed.
#[cfg(test)]
pub(crate) fn parsed(files: &[(&str, &str)]) -> Vec<Arc<JavaFile>> {
    files.iter().map(|(p, s)| Arc::new(JavaFile::parse((*p).into(), (*s).into()))).collect()
}

/// The text of `source` with a plan's edits for `file` applied — what the tests read.
#[cfg(test)]
pub(crate) fn applied(plan: &Plan, file: &str, source: &str) -> String {
    let mut out = source.to_string();
    let mut edits: Vec<&RenameEdit> = plan.files.get(file).map(|v| v.iter().collect()).unwrap_or_default();
    edits.sort_by_key(|e| std::cmp::Reverse((e.start, e.end)));
    for e in edits {
        out.replace_range(e.start..e.end, &e.new_text);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_not_part_of_a_longer_name() {
        assert_eq!(find_word("OrderMapperImpl OrderMapper", "OrderMapper", 0), Some(16));
        assert_eq!(find_word("x.OrderMapper;", "OrderMapper", 0), Some(2));
        assert_eq!(find_word("Orders", "Order", 0), None);
    }

    #[test]
    fn an_annotation_on_its_own_line_leaves_no_blank_one() {
        let src = "    @Deprecated\n    void f() {}";
        let end = annotation_removal_end(src, 15);
        assert_eq!(format!("{}{}", &src[..4], &src[end..]), "    void f() {}");
        let inline = "@Deprecated void f() {}";
        assert_eq!(&inline[annotation_removal_end(inline, 11)..], "void f() {}");
    }
}
