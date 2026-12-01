//! The project's Java files, parsed: each file's declarations (types, methods with their annotations, fields), kept
//! until the file changes on disk — a question asked twice parses only what was edited in between.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use bennu_commands::prelude::{java_rows, role_named, type_plays, QueryRow};
use bennu_java::prelude::{extract_symbols, Annotation, FileSymbols, TypeDecl, Visibility};

use super::files_with;

pub(crate) struct JavaFile {
    pub path: String,
    pub source: String,
    pub symbols: FileSymbols,
    /// Under a test source root (`src/test/…`).
    pub test: bool,
    /// What the generic questions count in it, made the first time one asks and kept as long as the file is.
    rows: OnceLock<Vec<QueryRow>>,
}

impl JavaFile {
    pub fn parse(path: String, source: String) -> Self {
        let symbols = extract_symbols(&source);
        let test = path.replace('\\', "/").contains("/src/test/");
        Self { path, source, symbols, test, rows: OnceLock::new() }
    }

    /// Its types and their members, as rows of the generic questions about the project.
    pub fn query_rows(&self) -> &[QueryRow] {
        self.rows.get_or_init(|| java_rows(&self.path, &self.source, &self.symbols))
    }

    /// The 1-based line of a byte offset.
    pub fn line_at(&self, offset: usize) -> u32 {
        self.source.as_bytes()[..offset.min(self.source.len())].iter().filter(|b| **b == b'\n').count() as u32 + 1
    }

    /// The types it declares that someone named (no anonymous bodies), nested ones included.
    pub fn types(&self) -> impl Iterator<Item = &TypeDecl> {
        self.symbols.types.iter().filter(|t| !t.is_anonymous)
    }

    /// The text of a declaration's span.
    pub fn text(&self, start: usize, end: usize) -> &str {
        self.source.get(start..end).unwrap_or("")
    }
}

/// Every Java file of the project, parsed.
type Cache = Mutex<HashMap<PathBuf, (SystemTime, Arc<JavaFile>)>>;

fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Whether the project's files were parsed already — a question asked while it is typed is answered only then, so typing
/// never waits on a first parse of the whole project.
pub(crate) fn warm(root: &str) -> bool {
    let root = Path::new(root);
    cache().lock().unwrap_or_else(|p| p.into_inner()).keys().any(|k| k.starts_with(root))
}

pub(crate) fn java_files(root: &str) -> Vec<Arc<JavaFile>> {
    let cache = cache();
    files_with(root, &["java"])
        .into_iter()
        .filter_map(|path| {
            let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
            if let Some((when, file)) = cache.lock().unwrap_or_else(|p| p.into_inner()).get(&path) {
                if *when == modified {
                    return Some(file.clone());
                }
            }
            let source = std::fs::read_to_string(&path).ok()?;
            let file = Arc::new(JavaFile::parse(path.to_string_lossy().replace('\\', "/"), source));
            cache.lock().unwrap_or_else(|p| p.into_inner()).insert(path, (modified, file.clone()));
            Some(file)
        })
        .collect()
}

pub(crate) fn visibility_word(v: Visibility) -> &'static str {
    match v {
        Visibility::Public => "public",
        Visibility::Protected => "protected",
        Visibility::Private => "private",
        Visibility::Package => "package",
    }
}

/// Whether any of `annotations` is `@name` (by simple name, `@` optional).
pub(crate) fn carries(annotations: &[Annotation], name: &str) -> bool {
    let name = name.trim_start_matches('@');
    annotations.iter().any(|a| a.name.eq_ignore_ascii_case(name))
}

/// Whether a type plays a role (`service`, `controller`, …): its stereotype annotation, a name that says it, what it
/// extends — the one definition the short command's questions use too. A role no one defined is a name's ending.
pub(crate) fn plays(t: &TypeDecl, role: &str) -> bool {
    let Some(role) = role_named(role) else { return t.name.to_lowercase().ends_with(&role.to_lowercase()) };
    let annotations: Vec<String> = t.annotations.iter().map(|a| a.name.clone()).collect();
    let supertypes: Vec<String> = t.extends.iter().chain(&t.implements).cloned().collect();
    type_plays(&t.name, &annotations, &supertypes, role)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVICE: &str = "package it.app;\n\n@Service\npublic class OrdineService {\n    @Autowired\n    private OrdineRepository repo;\n\n    @Transactional\n    private void salva(Ordine o) {\n        repo.save(o);\n    }\n}\n";

    #[test]
    fn a_file_says_its_types_lines_and_roles() {
        let f = JavaFile::parse("C:/p/src/main/java/it/app/OrdineService.java".into(), SERVICE.into());
        let t = f.types().next().unwrap();
        assert!(plays(t, "service"));
        assert!(!plays(t, "controller"));
        let m = &t.methods[0];
        assert!(carries(&m.annotations, "@Transactional"));
        assert_eq!(visibility_word(m.visibility), "private");
        assert_eq!(f.line_at(m.span.unwrap().start), 8, "a method's span starts at its annotations");
        assert!(!f.test);
        assert!(JavaFile::parse("C:/p/src/test/java/X.java".into(), "class X {}".into()).test);
    }
}
