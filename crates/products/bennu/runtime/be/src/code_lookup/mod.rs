//! The answers to the short command's questions for the project's index ([`Lookup`]).
//!
//! - [`query`]: the generic questions about the project's structure — types, members, endpoints, beans, files,
//!   folders, packages, counted, listed, grouped, filtered — as rows for the one executor of `bennu-commands`, from
//!   [`model`] (the project's Java files parsed once per change), [`endpoints`] (the index every framework feeds), the
//!   beans of [`libraries`], the disk;
//! - [`forms`]: Struts `<form-bean>`s, `ActionForm` classes, JSP forms, by property or type;
//! - [`history`]: the commits of a file, a class or a method's own lines, handed to the window's git history;
//! - [`members`]: injections, scopes, TODOs;
//! - [`jpa`]: eager relations, native queries;
//! - [`struts`]: which JSPs submit a form, form properties no rule validates, actions with no forward;
//! - [`reaching`]: the endpoints whose handler reaches a class or a method through the classes it uses.

mod endpoints;
mod enum_columns;
mod forms;
mod history;
mod jars;
mod jpa;
mod libraries;
mod members;
pub(crate) mod model;
mod profile;
mod query;
mod reaching;
mod struts;

use std::path::{Path, PathBuf};

use bennu_commands::prelude::{Decls, FoundItem, Lookup, Outcome, Reason};

/// At most this many things listed: a question that matches more needs narrowing, and says so.
const MAX: usize = 60;

#[derive(serde::Deserialize)]
pub struct LookupArgs {
    pub root: String,
    /// The file open in the editor: a method named alone is looked for there first.
    #[serde(default)]
    pub file: String,
    pub lookup: Lookup,
    /// Asked while the command is typed: answered from what is parsed already, or not at all.
    #[serde(default)]
    pub preview: bool,
}

/// The questions read from the parsed code and the disk alone — not git, not the jars, not a recording.
fn previewable(lookup: &Lookup) -> bool {
    match lookup {
        Lookup::Query { query } => query.entity != bennu_commands::prelude::QueryEntity::Beans,
        other => !matches!(other, Lookup::History { .. } | Lookup::Introduced { .. } | Lookup::Properties { .. } | Lookup::Deprecated { .. } | Lookup::Profile { .. }),
    }
}

/// The answer to a question the short command read for the index — asked on ↵: it walks the project's files. Asked as a
/// `preview` while it is typed, only a question about the code is answered, and only once the files are parsed already.
#[arbor_rpc::handler]
fn bennu_command_lookup(_ctx: &bennu_core::prelude::BennuState, args: LookupArgs) -> Result<Outcome, String> {
    if args.root.is_empty() {
        return Err("open a project first".into());
    }
    if args.preview && !(previewable(&args.lookup) && model::warm(&args.root)) {
        return Err("not while typing".into());
    }
    crate::commands::ensure_scanned(&args.root);
    let decls = crate::commands::decls_for(&args.root);
    Ok(answer(&args.root, &decls, &args.file, &args.lookup))
}

fn answer(root: &str, decls: &Decls, current_file: &str, lookup: &Lookup) -> Outcome {
    match lookup {
        Lookup::Query { query } => query::answer(root, current_file, query),
        Lookup::Forms { property, of_type } => forms::answer(root, decls, property.as_deref(), of_type.as_deref()),
        Lookup::History { target, author, days } => history::answer(root, decls, current_file, target, &history::Filter { author: author.clone(), days: *days }),
        Lookup::Introduced { target } => history::introduced(root, decls, current_file, target),
        Lookup::Injected { .. } | Lookup::Scoped { .. } | Lookup::Todos => members::answer(root, lookup),
        Lookup::EagerRelations | Lookup::NativeQueries { .. } => jpa::answer(root, lookup),
        Lookup::StrutsJsps { .. } | Lookup::StrutsUnvalidated { .. } | Lookup::StrutsBareActions => struts::answer(root, lookup),
        Lookup::Reaching { target } => reaching::answer(root, target),
        Lookup::Properties { .. } | Lookup::Deprecated { .. } => libraries::answer(root, lookup),
        Lookup::Profile { focus } => profile::answer(root, *focus),
    }
}

pub(super) fn why(text: String) -> Vec<Reason> {
    vec![Reason { text, factor: 0.95 }]
}

/// A path under the project, absolute and with forward slashes.
pub(super) fn absolute(root: &str, file: &str) -> String {
    let p = Path::new(file);
    if p.is_absolute() { file.replace('\\', "/") } else { Path::new(root).join(p).to_string_lossy().replace('\\', "/") }
}

pub(super) fn found(title: String, mut items: Vec<FoundItem>, what: &str) -> Outcome {
    if items.is_empty() {
        return Outcome::Silent(bennu_commands::prelude::Silent::plain(format!("nessun {what} trovato")));
    }
    let total = items.len();
    items.truncate(MAX);
    let title = if total > MAX { format!("{title} — i primi {MAX} di {total}: restringi la domanda") } else { format!("{title} ({total})") };
    Outcome::Found { title, items, why: why(format!("dall’indice del progetto: {total} {what}")) }
}

/// The simple name of a type as written: `java.lang.Long` → `Long`, `List<Long>` → `List<Long>`.
pub(super) fn simple(t: &str) -> &str {
    let base = t.split('<').next().unwrap_or(t);
    let cut = base.rfind('.').map_or(0, |i| i + 1);
    &t[cut..]
}

pub(super) fn same_type(written: &str, asked: &str) -> bool {
    let (w, a) = (simple(written).to_lowercase(), simple(asked).to_lowercase());
    w == a || w.starts_with(&format!("{a}<")) || w.trim_end_matches("[]") == a
}

pub(super) fn contains(hay: &str, needle: &str) -> bool {
    hay.to_lowercase().contains(&needle.to_lowercase())
}

/// The folders no question about the project looks in: build output, dependencies, the tools' own.
pub(super) const SKIP: &[&str] = &["target", "build", "node_modules", ".git", ".idea", "out", "bin", ".gradle", ".arbor"];

/// The project's files with these extensions, build output and dependencies left out.
pub(super) fn files_with(root: &str, exts: &[&str]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::from(root)];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if !SKIP.contains(&name.as_str()) {
                    stack.push(path);
                }
            } else if path.extension().is_some_and(|e| exts.iter().any(|x| e.eq_ignore_ascii_case(x))) {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// The line declaring `name` in `file` (a field, a method): the first line where it stands as a declared name.
pub(super) fn line_of(file: &str, name: &str) -> Option<u32> {
    let text = std::fs::read_to_string(file).ok()?;
    text.lines().position(|l| declares(l, name)).map(|i| i as u32 + 1)
}

pub(super) fn declares(line: &str, name: &str) -> bool {
    let t = line.trim();
    if t.starts_with("//") || t.starts_with('*') || t.starts_with("return") {
        return false;
    }
    // every occurrence: the name can be inside another word first (`b` in `abstract void b()`)
    t.match_indices(name).any(|(at, _)| {
        let before = t[..at].trim_end();
        let after = t[at + name.len()..].trim_start();
        let bounded = t[..at].chars().last().is_none_or(|c| !c.is_alphanumeric() && c != '_') && t[at + name.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric() && c != '_');
        // a type (or modifiers) before it, and a declaration after it
        bounded && !before.is_empty() && !before.ends_with('.') && !before.ends_with('=') && !before.contains('(') && (after.starts_with('(') || after.starts_with(';') || after.starts_with('='))
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_compare_by_simple_name() {
        assert!(same_type("java.lang.Long", "Long"));
        assert!(same_type("List<Long>", "list"));
        assert!(!same_type("Long", "String"));
    }

    #[test]
    fn a_declaration_is_told_from_a_use() {
        assert!(declares("    private String codiceFiscale;", "codiceFiscale"));
        assert!(declares("    public BigDecimal calcolaTotale(List<Riga> righe) {", "calcolaTotale"));
        assert!(!declares("        return calcolaTotale(righe);", "calcolaTotale"));
        assert!(!declares("        x = service.calcolaTotale(righe);", "calcolaTotale"));
    }
}
