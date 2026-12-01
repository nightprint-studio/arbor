//! The rows of what the backend knows beside the Java symbols: endpoints and beans from its index and model of the
//! frameworks, files and folders from the file list.

use bennu_java::prelude::{FileSymbols, MethodDecl};

use super::decl::{kind_of, names};
use super::roles::roles_of;
use super::source::Lines;
use super::{simple, Measures, Row};
use crate::project_query::model::{Entity, Facet};

// ── endpoints, beans ────────────────────────────────────────────────────────────────────────────────────────────────


/// An endpoint as the backend's index knows it.
#[derive(Debug, Clone, Default)]
pub struct EndpointFacts {
    pub methods: Vec<String>,
    pub path: String,
    /// The controller's qualified name.
    pub class: String,
    pub handler: String,
    /// `(type, name)`.
    pub params: Vec<(String, String)>,
    pub returns: String,
    /// Absolute, forward slashes.
    pub file: String,
    pub line: Option<u32>,
}

/// An endpoint's row, with the annotations of its handler, its parameters and its class when the class's source is
/// given — the ones a question about security or validation asks about (`senza @PreAuthorize`, `senza @Valid`).
pub fn endpoint_row(e: EndpointFacts, java: Option<(&str, &FileSymbols)>) -> Row {
    let class = e.class.rsplit('.').next().unwrap_or(&e.class).to_string();
    let mut r = Row::new(Entity::Endpoints, e.handler.clone());
    r.owner = class.clone();
    r.package = e.class.rsplit_once('.').map(|(p, _)| p.to_string()).unwrap_or_default();
    r.file = e.file.clone();
    r.line = e.line;
    r.http = e.methods.iter().map(|m| m.to_uppercase()).collect();
    r.route = e.path.clone();
    r.type_text = e.returns.clone();
    r.measures.params = e.params.len() as u64;
    if let Some((source, symbols)) = java {
        if let Some(t) = symbols.types.iter().find(|t| t.name == class) {
            let lines = Lines::of(source);
            let handlers: Vec<&MethodDecl> = t.methods.iter().filter(|m| m.name == e.handler).collect();
            // of overloads, the one at the index's line
            let m = handlers.iter().copied().min_by_key(|m| m.span.map_or(u32::MAX, |s| lines.at(s.start).abs_diff(e.line.unwrap_or(0))));
            r.annotations = names(&t.annotations);
            if let Some(m) = m {
                r.annotations.extend(names(&m.annotations));
                r.annotations.extend(m.params.iter().flat_map(|p| names(&p.annotations)));
            }
            let supertypes: Vec<String> = t.extends.iter().chain(&t.implements).map(|s| simple(s).to_string()).collect();
            r.roles = roles_of(&t.name, &names(&t.annotations), &supertypes);
            r.kind = Some(kind_of(t.kind));
        }
    }
    r.params = e.params;
    r.annotations.dedup();
    let methods = if r.http.is_empty() { "ANY".to_string() } else { r.http.join("|") };
    let params: Vec<String> = r.params.iter().map(|(t, n)| format!("{} {n}", simple(t))).collect();
    r.label = format!("{methods} {}", e.path);
    r.detail = format!("{class}.{}({})", e.handler, params.join(", "));
    r
}

/// A bean as the backend's model of the frameworks (or a library's jar) knows it.
#[derive(Debug, Clone, Default)]
pub struct BeanFacts {
    pub name: String,
    /// The bean's class, qualified.
    pub type_name: String,
    /// How it is declared: `@Service`, `@Bean`, `xml`.
    pub how: String,
    pub scope: String,
    pub supertypes: Vec<String>,
    pub file: String,
    pub line: Option<u32>,
    /// Declared by a library (where, said in the detail).
    pub library: Option<String>,
}

pub fn bean_row(b: BeanFacts) -> Row {
    let ty = simple(&b.type_name).to_string();
    let mut r = Row::new(Entity::Beans, b.name.clone());
    r.type_text = ty.clone();
    r.package = b.type_name.rsplit_once('.').map(|(p, _)| p.to_string()).unwrap_or_default();
    r.implements = b.supertypes.iter().map(|s| simple(s).to_string()).collect();
    r.annotations = b.how.strip_prefix('@').map(|a| vec![a.to_string()]).unwrap_or_default();
    r.roles = roles_of(&ty, &r.annotations, &r.implements);
    r.file = b.file;
    r.line = b.line;
    r.library = b.library.is_some();
    let scope = if b.scope.is_empty() { String::new() } else { format!(" · {}", b.scope) };
    let from = b.library.map(|l| format!(" · {l}")).unwrap_or_default();
    r.detail = format!("{} · {ty}{scope}{from}", b.how);
    r
}

// ── files, folders ──────────────────────────────────────────────────────────────────────────────────────────────────

fn file_name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}

/// A file: its path (absolute, forward slashes), size in bytes, last modification (seconds since the epoch), and its
/// lines when they were counted.
pub fn file_row(path: &str, size: u64, modified: u64, lines: Option<u64>) -> Row {
    let name = file_name(path).to_string();
    let mut r = Row::new(Entity::Files, name.clone());
    r.ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    r.file = path.to_string();
    r.test = crate::templates::is_test_path(path);
    r.measures = Measures { size, modified, lines: lines.unwrap_or(0), ..Measures::default() };
    if size > 0 {
        r.has.push(Facet::Content);
    }
    r
}

/// A folder: its path, how many files and folders it holds directly, the files' size, the latest modification among
/// them. Empty is with neither.
pub fn folder_row(path: &str, files: u64, folders: u64, size: u64, modified: u64) -> Row {
    let mut r = Row::new(Entity::Folders, file_name(path));
    r.file = path.to_string();
    r.test = crate::templates::is_test_path(&format!("{path}/"));
    r.measures = Measures { files, size, modified, ..Measures::default() };
    if files + folders > 0 {
        r.has.push(Facet::Content);
    }
    r
}
