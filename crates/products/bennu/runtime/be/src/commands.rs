//! `commands` domain — the short commands typed in the editor (`Alt+Shift+K`): code, a repository query, or an IDE action.
//!
//! The engine is `bennu-commands` (pure). This is what only the backend knows and feeds it:
//!
//! - **the templates**: every call the project already writes, read from its files once and then only from the files that
//!   changed ([`templates_for`]), and the shapes its declarations give; a command is read against them first;
//! - **the declarations** of the project, read from every `.java` file — the same pass that feeds full-line completion
//!   ([`add_file`] is called from `flc::count_everywhere`), or a pass of its own when completion is off — with the open buffer
//!   laid over its file, so a class written a minute ago and not saved is already known;
//! - **the habits**: how often each service method is called (in this file and in the project), how the project closes a
//!   stream, the names it gives its types (`flc_names`), and the answers the user chose — remembered on disk, per project,
//!   only the label of the option picked;
//! - **the IDE's actions** (palette entries, documentation pages, generators), sent by the editor once and kept here;
//! - **the generators**: a command that names one which only writes members into the class at the caret comes back as those
//!   members, to show as ghost text; any other opens the generator's dialog.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use bennu_commands::prelude::{answer_in, scope_at, ActionItem, Class, Code, Decls, Habits, Outcome, Placement, Reply, Site, Templates};
use bennu_core::prelude::BennuState;

use crate::commands_files::{refresh, Watched};
use serde::{Deserialize, Serialize};

/// What one file contributes.
#[derive(Default)]
struct FileFacts {
    hash: u64,
    classes: Vec<Class>,
    /// `Type.method` → calls on a field of that type, in this file.
    calls: HashMap<String, u32>,
    to_list: u32,
    collect: u32,
    /// `Owner.CONSTANT` → how often it is written in this file.
    constants: HashMap<String, u32>,
    /// The ways it makes values: `name` for a call by name, `new Type` for a constructor → how often.
    ways: HashMap<String, u32>,
    /// The classes its `import static` lines name (`lib.PredicateFilters`): where the factories it calls bare live.
    static_imports: Vec<String>,
}

#[derive(Default)]
struct Store {
    files: HashMap<String, FileFacts>,
    /// Bumped on every change: an assembled `Decls` older than this is rebuilt.
    generation: u64,
    assembled: HashMap<String, (DeclsKey, Arc<Decls>)>,
    scanned: HashSet<String>,
    actions: Vec<ActionItem>,
    /// Per project, its label files (`messages*.properties`): the words a constant is shown with.
    labels: HashMap<String, Option<Watched>>,
    /// Per project, its documentation and the terms it defines with a name of the code (`term = name` lines), with the
    /// declarations' generation they were read against.
    doc_terms: HashMap<String, (Option<Watched>, u64, Vec<String>)>,
}

/// What an assembled `Decls` was made from: the files' generation, the label files' version, the library types' (the
/// index's provider; `None` before the index is built).
type DeclsKey = (u64, u64, Option<usize>);

fn store() -> &'static Mutex<Store> {
    static S: OnceLock<Mutex<Store>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Store::default()))
}

fn hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// `name.method(` for every field of the file's classes: who calls what, by the field's type.
fn calls_in(text: &str, classes: &[Class]) -> HashMap<String, u32> {
    let mut out: HashMap<String, u32> = HashMap::new();
    for c in classes {
        for (ty, name) in &c.fields {
            let needle = format!("{name}.");
            let mut from = 0;
            while let Some(i) = text[from..].find(&needle) {
                let at = from + i;
                from = at + needle.len();
                // the field itself, not the tail of a longer name
                if text[..at].chars().next_back().is_some_and(|p| p.is_alphanumeric() || p == '_') {
                    continue;
                }
                let rest = &text[from..];
                let method: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                if !method.is_empty() && rest[method.len()..].trim_start().starts_with('(') {
                    *out.entry(format!("{ty}.{method}")).or_default() += 1;
                }
            }
        }
    }
    out
}

fn facts_of(key: &str, text: &str) -> FileFacts {
    let classes = bennu_commands::prelude::classes_in(key, text);
    FileFacts {
        hash: hash(text),
        calls: calls_in(text, &classes),
        classes,
        to_list: text.matches(").toList()").count() as u32,
        static_imports: static_imports_in(text),
        constants: constants_in(text),
        ways: ways_in(text),
        collect: text.matches(".collect(Collectors.toList())").count() as u32,
    }
}

/// A `.java` file was read (the scan, the watcher): its declarations and calls replace what it held before.
/// The constants a file writes qualified, `Owner.CONSTANT` (the owner's simple name), counted.
fn constants_in(text: &str) -> HashMap<String, u32> {
    let mut out: HashMap<String, u32> = HashMap::new();
    for w in text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')) {
        let mut parts = w.rsplit('.');
        let (Some(k), Some(owner)) = (parts.next(), parts.next()) else { continue };
        let constant = k.len() > 1 && k.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_') && k.chars().any(|c| c.is_ascii_uppercase());
        if constant && owner.starts_with(|c: char| c.is_ascii_uppercase()) {
            *out.entry(format!("{owner}.{k}")).or_default() += 1;
        }
    }
    out
}

/// How often a file calls each name (`exact_value(`) and builds each type (`new ExactFilter`).
fn ways_in(text: &str) -> HashMap<String, u32> {
    let mut out: HashMap<String, u32> = HashMap::new();
    let b = text.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut i = 0;
    while i < b.len() {
        if !ident(b[i]) || (i > 0 && ident(b[i - 1])) {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && ident(b[i]) {
            i += 1;
        }
        let word = &text[start..i];
        if word == "new" {
            let rest = text[i..].trim_start();
            let ty: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.').collect();
            if let Some(simple) = ty.rsplit('.').next().filter(|s| s.starts_with(|c: char| c.is_ascii_uppercase())) {
                *out.entry(format!("new {simple}")).or_default() += 1;
            }
        } else if text[i..].starts_with('(') && word.starts_with(|c: char| c.is_ascii_lowercase()) {
            // `Owner.name(` is kept apart from a bare `name(`: which of the two the project writes is its style
            let owner: String = text[..start].strip_suffix('.').map(|b| b.chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>().chars().rev().collect()).unwrap_or_default();
            let key = if owner.starts_with(|c: char| c.is_ascii_uppercase()) { format!("{owner}.{word}") } else if owner.is_empty() { word.to_string() } else { continue };
            *out.entry(key).or_default() += 1;
        }
    }
    out
}

/// The classes a file's `import static` lines name: `import static a.b.C.m;` and `import static a.b.C.*;` → `a.b.C`.
fn static_imports_in(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("import static "))
        .filter_map(|l| l.trim_end_matches(';').trim().rsplit_once('.').map(|(class, _)| class.to_string()))
        .collect()
}

pub(crate) fn add_file(key: &str, text: &str) {
    let h = hash(text);
    {
        let st = store().lock().unwrap_or_else(|p| p.into_inner());
        if st.files.get(key).is_some_and(|f| f.hash == h) {
            return;
        }
    }
    let facts = facts_of(key, text);
    let mut st = store().lock().unwrap_or_else(|p| p.into_inner());
    st.files.insert(key.to_string(), facts);
    st.generation += 1;
}

pub(crate) fn remove_file(key: &str) {
    let mut st = store().lock().unwrap_or_else(|p| p.into_inner());
    if st.files.remove(key).is_some() {
        st.generation += 1;
    }
}

/// Reads the project once, when completion has not (it is off, or still scanning): the commands need the declarations.
pub(crate) fn ensure_scanned(root: &str) {
    {
        let mut st = store().lock().unwrap_or_else(|p| p.into_inner());
        if !st.scanned.insert(root.to_string()) {
            return;
        }
        if st.files.keys().any(|k| Path::new(k).starts_with(root)) {
            return;
        }
    }
    let mut files = Vec::new();
    crate::flc::walk_java_files(Path::new(root), &mut files);
    for path in files {
        if std::fs::metadata(&path).map(|m| m.len() > 512 * 1024).unwrap_or(true) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        add_file(&path.to_string_lossy(), &String::from_utf8_lossy(&bytes));
    }
}

/// The project's declarations, assembled once per change: its sources, the library types they name, its label files.
pub(crate) fn decls_for(root: &str) -> Arc<Decls> {
    let library = crate::commands_library::version(root);
    let (mut d, key, labels, statics) = {
        let mut st = store().lock().unwrap_or_else(|p| p.into_inner());
        refresh(st.labels.entry(root.to_string()).or_default(), || label_files(root));
        let watched = st.labels.get(root).and_then(Option::as_ref);
        let key = (st.generation, watched.map_or(0, |w| w.version), library);
        if let Some((k, d)) = st.assembled.get(root) {
            if *k == key {
                return d.clone();
            }
        }
        let labels = watched.map(Watched::texts).unwrap_or_default();
        let mut d = Decls::default();
        let mut statics: Vec<String> = Vec::new();
        for f in st.files.iter().filter(|(k, _)| Path::new(k.as_str()).starts_with(root)).map(|(_, f)| f) {
            for c in &f.classes {
                d.add(c.clone());
            }
            statics.extend(f.static_imports.iter().cloned());
        }
        statics.sort();
        statics.dedup();
        (d, key, labels, statics)
    };
    // outside the lock: the first time, the index is asked about every type the project names
    for c in crate::commands_library::library_classes(root, &d, &statics) {
        d.add(c);
    }
    for text in &labels {
        d.add_labels(text);
    }
    let d = Arc::new(d);
    store().lock().unwrap_or_else(|p| p.into_inner()).assembled.insert(root.to_string(), (key, d.clone()));
    d
}

/// What the project's `Decls` is made from now (see [`DeclsKey`]); the default before the first assembly.
fn decls_key(root: &str) -> DeclsKey {
    store().lock().unwrap_or_else(|p| p.into_inner()).assembled.get(root).map(|(k, _)| *k).unwrap_or_default()
}

/// Directories no project text file of interest lives in.
fn skipped_dir(name: &str) -> bool {
    matches!(name, "target" | "build" | "node_modules" | ".git" | "out" | "bin" | ".idea")
}

/// The label files of a project: `messages*.properties` and `labels*.properties`, wherever they are (build output aside).
fn label_files(root: &str) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
        if depth > 12 || out.len() > 64 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if !skipped_dir(&name) {
                    walk(&path, out, depth + 1);
                }
            } else if name.ends_with(".properties") && (name.starts_with("messages") || name.starts_with("labels")) {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    if !root.is_empty() {
        walk(Path::new(root), &mut out, 0);
    }
    out
}

/// The documentation of a project: its `README*` and the `.md` files under `docs/`.
fn doc_files(root: &str) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().to_lowercase();
            if path.is_dir() && depth < 4 && !skipped_dir(&name) {
                walk(&path, out, depth + 1);
            } else if name.ends_with(".md") && out.len() < 60 {
                out.push(path);
            }
        }
    }
    let root_path = Path::new(root);
    let mut files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root_path) {
        files.extend(entries.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("readme"))));
    }
    walk(&root_path.join("docs"), &mut files, 0);
    files
}

/// The terms the project's documentation defines with a name of its code: a line `Pratica: la richiesta …` or `**Fascicolo**
/// — …` whose definition names a class or a constant gives `pratica = <name>`. Read again when a file or the code changes.
pub(crate) fn doc_terms(root: &str) -> Vec<String> {
    if root.is_empty() {
        return Vec::new();
    }
    let decls = decls_for(root);
    let generation = decls_key(root).0;
    let texts = {
        let mut st = store().lock().unwrap_or_else(|p| p.into_inner());
        let entry = st.doc_terms.entry(root.to_string()).or_insert_with(|| (None, u64::MAX, Vec::new()));
        let walked = refresh(&mut entry.0, || doc_files(root));
        if !walked && entry.1 == generation {
            return entry.2.clone();
        }
        entry.0.as_ref().map(Watched::texts).unwrap_or_default()
    };
    let terms: Vec<String> = texts.iter().flat_map(|t| terms_in(t, &decls)).collect();
    if let Some(entry) = store().lock().unwrap_or_else(|p| p.into_inner()).doc_terms.get_mut(root) {
        entry.1 = generation;
        entry.2 = terms.clone();
    }
    terms
}

/// `term = name` for every line of `text` that defines a term with a name of the code.
fn terms_in(text: &str, decls: &Decls) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.trim().trim_start_matches(['-', '*', '#', '>', ' ']);
        let Some(cut) = l.find([':', '—', '–']) else { continue };
        let term = l[..cut].trim().trim_matches(['*', '_', '`', ' ']).to_lowercase();
        if term.is_empty() || term.split_whitespace().count() > 3 || !term.chars().all(|c| c.is_alphabetic() || c == ' ') {
            continue;
        }
        let definition = &l[cut..];
        let named = definition
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .find(|w| w.len() > 2 && (decls.class(w).is_some() || decls.all().any(|c| c.constants.iter().any(|k| k == w))));
        if let Some(name) = named {
            out.push(format!("{term} = {}", name.to_lowercase().replace('_', "")));
        }
    }
    out
}

/// Where a user's file for the commands is: the project's (`<root>/.arbor/bennu/<name>`) or the profile's.
pub(crate) fn user_path(root: &str, project: bool, name: &str) -> PathBuf {
    if project {
        Path::new(root).join(".arbor").join("bennu").join(name)
    } else if cfg!(test) {
        std::env::temp_dir().join(format!("bennu-commands-test-{}", std::process::id())).join(name)
    } else {
        arbor_core::prelude::bennu_config_path("commands").join(name)
    }
}

/// The user's own files for the commands, the project's first: `<root>/.arbor/bennu/<name>`, then the profile's.
pub(crate) fn user_files(root: &str, name: &str) -> Vec<String> {
    let mut paths = Vec::new();
    if !root.is_empty() {
        paths.push(Path::new(root).join(".arbor").join("bennu").join(name));
    }
    if !cfg!(test) {
        paths.push(arbor_core::prelude::bennu_config_path("commands").join(name));
    }
    paths.into_iter().filter_map(|p| std::fs::read(p).ok()).map(|b| String::from_utf8_lossy(&b).to_string()).collect()
}

/// The declarations with the open buffer laid over its file: unchanged → the cached ones, as they are.
pub(crate) fn decls_with_buffer(root: &str, file: &str, source: &str) -> Arc<Decls> {
    let base = decls_for(root);
    let same = store().lock().unwrap_or_else(|p| p.into_inner()).files.get(file).is_some_and(|f| f.hash == hash(source));
    if same || !file.ends_with(".java") {
        return base;
    }
    let mut d = (*base).clone();
    for list in d.classes.values_mut() {
        list.retain(|c| c.file != file);
    }
    d.classes.retain(|_, v| !v.is_empty());
    d.add_source(file, source);
    Arc::new(d)
}

// ---- templates -----------------------------------------------------------------------------------------------------

/// A project's templates and what they were read from: the version of each file, and the declarations' generation the
/// declared shapes were made with.
#[derive(Default)]
struct Mined {
    templates: Arc<Templates>,
    versions: HashMap<String, u64>,
    /// The declarations' key the shapes were read with: new library types read every file again (a constant of a jar's enum
    /// is a slot of its own once the enum is known), a new generation only the declared shapes.
    key: Option<DeclsKey>,
}

fn mined() -> &'static Mutex<HashMap<String, Mined>> {
    static M: OnceLock<Mutex<HashMap<String, Mined>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The project's templates, brought up to date: the files changed since the last command read again, the ones gone taken
/// back, the declared shapes made again when the declarations changed. The first command of a project reads every file.
pub(crate) fn templates_for(root: &str, decls: &Decls) -> Arc<Templates> {
    let key = decls_key(root);
    let versions: HashMap<String, u64> = {
        let st = store().lock().unwrap_or_else(|p| p.into_inner());
        st.files.iter().filter(|(k, _)| Path::new(k.as_str()).starts_with(root)).map(|(k, f)| (k.clone(), f.hash)).collect()
    };
    // one reader at a time: a command waiting here gets the templates the other one just brought up to date
    let mut all = mined().lock().unwrap_or_else(|p| p.into_inner());
    let m = all.entry(root.to_string()).or_default();
    if m.key.is_some_and(|k| k.2 != key.2) {
        m.versions.clear();
        m.templates = Arc::default();
    }
    let changed: Vec<&String> = versions.iter().filter(|(k, v)| m.versions.get(*k) != Some(*v)).map(|(k, _)| k).collect();
    let gone: Vec<String> = m.versions.keys().filter(|k| !versions.contains_key(*k)).cloned().collect();
    if changed.is_empty() && gone.is_empty() && m.key == Some(key) {
        return m.templates.clone();
    }
    let t = Arc::make_mut(&mut m.templates);
    for f in &gone {
        t.remove_source(f);
    }
    for f in changed {
        t.remove_source(f);
        if let Ok(bytes) = std::fs::read(f) {
            t.add_source(decls, f, &String::from_utf8_lossy(&bytes));
        }
    }
    t.synthesize(decls);
    m.versions = versions;
    m.key = Some(key);
    m.templates.clone()
}

// ---- remembered answers --------------------------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Default)]
struct Choice {
    label: String,
    sticky: bool,
}

type Choices = HashMap<String, HashMap<String, Choice>>;

fn choices_path() -> PathBuf {
    if cfg!(test) {
        return std::env::temp_dir().join(format!("bennu-commands-test-{}", std::process::id())).join("choices.json");
    }
    arbor_core::prelude::bennu_config_path("commands").join("choices.json")
}

fn choices() -> &'static Mutex<Choices> {
    static C: OnceLock<Mutex<Choices>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(std::fs::read(choices_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()))
}

fn save_choices(all: &Choices) {
    let path = choices_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(all) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

// ---- habits --------------------------------------------------------------------------------------------------------

/// What the backend knows of the project's and the user's habits, for one command.
pub(crate) struct BeHabits<'a> {
    file: &'a str,
    source: &'a str,
    offset: usize,
    here: HashMap<String, u32>,
    all: HashMap<String, u32>,
    /// `Owner.CONSTANT` → how often the project writes it.
    constants: HashMap<String, u32>,
    /// A way of making a value → how often the project writes it.
    ways: HashMap<String, u32>,
    collect: bool,
    remembered: HashMap<String, Choice>,
    /// What the learner's counters of this project are filed under.
    project: String,
}

impl<'a> BeHabits<'a> {
    pub(crate) fn new(root: &'a str, file: &'a str, source: &'a str, offset: usize) -> Self {
        Self::without(root, file, source, offset, None)
    }

    /// The habits as if `skip` were not written: a measurement that hides a call must not let its own file suggest it.
    pub(crate) fn without(root: &'a str, file: &'a str, source: &'a str, offset: usize, skip: Option<&str>) -> Self {
        let st = store().lock().unwrap_or_else(|p| p.into_inner());
        let mut all: HashMap<String, u32> = HashMap::new();
        let mut constants: HashMap<String, u32> = HashMap::new();
        let mut ways: HashMap<String, u32> = HashMap::new();
        let (mut to_list, mut collect) = (0u32, 0u32);
        // the code under test counts its own calls, not the tests'
        let in_test = bennu_commands::prelude::is_test_path(file);
        for f in st.files.iter().filter(|(k, _)| Path::new(k.as_str()).starts_with(root) && (in_test || !bennu_commands::prelude::is_test_path(k)) && Some(k.as_str()) != skip).map(|(_, f)| f) {
            for (c, n) in &f.calls {
                *all.entry(c.clone()).or_default() += n;
            }
            for (c, n) in &f.constants {
                *constants.entry(c.clone()).or_default() += n;
            }
            for (w, n) in &f.ways {
                *ways.entry(w.clone()).or_default() += n;
            }
            to_list += f.to_list;
            collect += f.collect;
        }
        let here = if skip == Some(file) { HashMap::new() } else { st.files.get(file).map(|f| f.calls.clone()).unwrap_or_default() };
        drop(st);
        let remembered = choices().lock().unwrap_or_else(|p| p.into_inner()).get(root).cloned().unwrap_or_default();
        BeHabits { file, source, offset, here, all, constants, ways, collect: collect > to_list, remembered, project: project_tag(root) }
    }
}

impl Habits for BeHabits<'_> {
    fn choice(&self, key: &str) -> Option<(String, bool)> {
        self.remembered.get(key).map(|c| (c.label.clone(), c.sticky))
    }

    fn name_for(&self, ty: &str) -> Option<String> {
        crate::flc_names::name_for(self.file, self.source, self.offset, ty)
    }

    fn calls(&self, ty: &str, method: &str) -> (u32, u32) {
        let key = format!("{ty}.{method}");
        (self.here.get(&key).copied().unwrap_or(0), self.all.get(&key).copied().unwrap_or(0))
    }

    fn collects_to_list(&self) -> bool {
        self.collect
    }

    fn writes(&self, way: &str) -> u32 {
        self.ways.get(way).copied().unwrap_or(0)
    }

    fn uses(&self, owner: &str, name: &str) -> u32 {
        self.constants.get(&format!("{owner}.{name}")).copied().unwrap_or(0)
    }

    fn useful(&self, key: &str) -> Option<f32> {
        crate::learn::useful_rate("command", &format!("{}:{key}", self.project))
    }
}

// ---- handlers ------------------------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct ActionsArgs {
    pub actions: Vec<ActionItem>,
}

/// The IDE's actions a command can name: the palette's entries, the documentation pages, the generators.
#[arbor_rpc::handler]
fn bennu_command_actions(_ctx: &BennuState, args: ActionsArgs) -> Result<(), String> {
    store().lock().unwrap_or_else(|p| p.into_inner()).actions = args.actions;
    Ok(())
}

#[derive(Deserialize)]
pub struct RunArgs {
    pub root: String,
    pub file: String,
    pub source: String,
    /// UTF-8 byte offset of the caret.
    pub offset: usize,
    pub text: String,
}

/// A generator named by the command that only writes members here: those members, as code to show in ghost.
fn generator_ghost(args: &RunArgs, id: &str) -> Option<Code> {
    let gen_id = id.strip_prefix("generate-")?;
    let site = crate::code_generate::Site { root: args.root.clone(), file: Some(args.file.clone()), source: Some(args.source.clone()), offset: Some(args.offset), directory: None };
    let (text, imports) = crate::code_generate::members_only(&site, gen_id)?;
    let scope = scope_at(&args.source, args.offset);
    // the members come laid out for their class: one level in. The editor indents a member itself.
    let indent = text.lines().find(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start().len()).unwrap_or(0);
    let template = text.lines().map(|l| if l.len() >= indent { &l[indent..] } else { l.trim_start() }).collect::<Vec<_>>().join("\n").trim().to_string();
    let imports: Vec<String> = imports.into_iter().filter(|i| !scope.sees(i)).collect();
    Some(Code {
        template,
        asks: Vec::new(),
        placement: Placement::Member,
        member_at: scope.member_at,
        extra_member: None,
        extra_edits: Vec::new(),
        inject: None,
        inject_at: scope.field_at,
        imports,
        import_at: scope.import_at,
        danger: false,
        understood: format!("il generatore «{gen_id}» con le opzioni di default"),
        why: vec![bennu_commands::prelude::Reason { text: "opzioni di default del generatore: per cambiarle, apri il suo dialogo".into(), factor: 0.9 }],
        confidence: 0.9,
        learn_key: format!("generator:{gen_id}"),
    })
}

/// What the user wrote for the commands of `root`, in use from now on: templates, tuning, rules, glossary — the user's words
/// above what corrections taught, above what the documentation defines. Every handler that reads a command calls it, so
/// the *Why* reads it the way the editor does.
pub(crate) fn use_user_layers(root: &str) {
    // the manual, for the questions (`come rinomino un metodo?`): the assistant's index, given once
    if !bennu_commands::prelude::has_docs() {
        bennu_commands::prelude::use_docs(crate::assistant::doc_sections());
    }
    bennu_commands::prelude::Catalog::use_user(&user_files(root, "templates.java"));
    bennu_commands::prelude::use_tuning(crate::commands_admin::tuning_in_use(root));
    let rules = bennu_commands::prelude::use_rules(&user_files(root, "rules.txt"));
    let mut glossary = user_files(root, "glossary.txt");
    glossary.push(rules.glossary.join("\n"));
    glossary.extend(std::fs::read(learned_path(root)).ok().map(|b| String::from_utf8_lossy(&b).to_string()));
    glossary.push(doc_terms(root).join("\n"));
    bennu_commands::words::use_glossary(&glossary);
}

/// What a window outside the editor sends: its project (or repository), the command, the window's own actions.
#[derive(serde::Deserialize)]
pub struct AnywhereArgs {
    #[serde(default)]
    pub root: String,
    pub text: String,
    #[serde(default)]
    pub actions: Vec<bennu_commands::prelude::ActionItem>,
}

/// A command typed in the field any window opens (Corvus, Picus, …): everything but code — watches, sequences, questions
/// about the project and its history, git in words, the manual, that window's actions.
#[arbor_rpc::handler]
fn bennu_command_anywhere(_ctx: &BennuState, args: AnywhereArgs) -> Result<Option<Reply>, String> {
    if !args.root.is_empty() {
        ensure_scanned(&args.root);
    }
    use_user_layers(&args.root);
    let decls = decls_for(&args.root);
    let habits = BeHabits::new(&args.root, "", "", 0);
    Ok(bennu_commands::prelude::answer_outside(&decls, &args.text, &args.actions, &habits))
}

/// A command, read where it is typed.
#[arbor_rpc::handler]
fn bennu_command_run(_ctx: &BennuState, args: RunArgs) -> Result<Option<Reply>, String> {
    if !args.root.is_empty() {
        ensure_scanned(&args.root);
    }
    use_user_layers(&args.root);
    let offset = args.offset.min(args.source.len());
    let decls = decls_with_buffer(&args.root, &args.file, &args.source);
    let actions = store().lock().unwrap_or_else(|p| p.into_inner()).actions.clone();
    let habits = BeHabits::new(&args.root, &args.file, &args.source, offset);
    let base = decls_for(&args.root);
    let mut templates = templates_for(&args.root, &base);
    // a buffer not saved yet declares what the disk does not: its declared shapes too
    if !Arc::ptr_eq(&decls, &base) {
        Arc::make_mut(&mut templates).synthesize(&decls);
    }
    let site = Site::at(&args.file).styled(crate::templates_facts::java_style_of_file(&args.file));
    let Some(mut reply) = answer_in(&decls, &templates, &args.source, offset, &args.text, &actions, &habits, site) else { return Ok(None) };
    if let Outcome::Actions { hits, .. } = &reply.outcome {
        if hits.len() == 1 && hits[0].id.starts_with("generate-") && args.file.ends_with(".java") {
            if let Some(code) = generator_ghost(&args, &hits[0].id) {
                reply.outcome = Outcome::Code(code);
            }
        }
    }
    // what the user does with it is counted for this project only
    if let Outcome::Code(c) = &mut reply.outcome {
        c.learn_key = format!("{}:{}", project_tag(&args.root), c.learn_key);
        // read before it is written: a long chain one step per line, as the formatter will leave it
        c.template = bennu_commands::prelude::layout(&c.template);
    }
    if let Outcome::Silent(s) = &reply.outcome {
        unanswered(&args.root, &args.text, &s.why);
    }
    Ok(Some(reply))
}

// ---- what the field offers while it is typed in --------------------------------------------------------------------

#[derive(Serialize)]
pub struct Hints {
    /// The words that finish the one being typed.
    pub complete: Vec<bennu_commands::prelude::Hint>,
    /// With nothing typed: commands that fit the caret.
    pub suggest: Vec<bennu_commands::prelude::Hint>,
}

/// What the command field offers for `text` typed at `offset`: words to finish the last one, or — when it is empty —
/// commands that fit there.
#[arbor_rpc::handler]
fn bennu_command_hints(_ctx: &BennuState, args: RunArgs) -> Result<Hints, String> {
    let offset = args.offset.min(args.source.len());
    let decls = decls_with_buffer(&args.root, &args.file, &args.source);
    let scope = scope_at(&args.source, offset);
    Ok(if args.text.trim().is_empty() {
        Hints { complete: Vec::new(), suggest: bennu_commands::prelude::suggest(&decls, &scope) }
    } else {
        Hints { complete: bennu_commands::prelude::complete(&decls, &scope, &args.text), suggest: Vec::new() }
    })
}

/// A project's tag for what is learned in it: short, and the same for the same folder.
pub(crate) fn project_tag(root: &str) -> String {
    format!("{:06x}", hash(root) & 0xff_ffff)
}

// ---- what the corrections teach -----------------------------------------------------------------------------------

/// Where the words learned from corrections are kept for a project: in the profile, never in the project (a file there
/// would be committed).
pub(crate) fn learned_path(root: &str) -> PathBuf {
    let tag: String = hash(root).to_string();
    let dir = if cfg!(test) { std::env::temp_dir().join(format!("bennu-commands-test-{}", std::process::id())) } else { arbor_core::prelude::bennu_config_path("commands") };
    dir.join("learned").join(format!("{tag}.txt"))
}

#[derive(Deserialize)]
pub struct LearnWordArgs {
    pub root: String,
    /// The command's word (`bozza`).
    pub word: String,
    /// The constant the user put in place of the one the word gave (`SENT`).
    pub value: String,
}

/// The user changed the value a word of a command gave into another: next time, in this project, the word means that one.
#[arbor_rpc::handler]
fn bennu_command_learn_word(_ctx: &BennuState, args: LearnWordArgs) -> Result<(), String> {
    let word = args.word.trim().to_lowercase();
    let value = args.value.trim().to_lowercase().replace('_', "");
    if word.is_empty() || value.is_empty() || word.contains(['=', '\n']) || value.contains(['=', '\n']) || word == value {
        return Ok(());
    }
    let path = learned_path(&args.root);
    let old = std::fs::read(&path).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
    // the last correction of a word wins
    let mut lines: Vec<String> = old.lines().filter(|l| l.split_once('=').map(|(w, _)| w.trim()) != Some(word.as_str())).map(String::from).collect();
    lines.push(format!("{word} = {value}"));
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&path, lines.join("\n") + "\n").map_err(|e| e.to_string())
}

/// The commands that got no answer, most recent first: the text and why, per project (in memory, for the page that shows
/// them).
fn unanswered_list() -> &'static Mutex<Vec<(String, String, String)>> {
    static U: OnceLock<Mutex<Vec<(String, String, String)>>> = OnceLock::new();
    U.get_or_init(|| Mutex::new(Vec::new()))
}

fn unanswered(root: &str, text: &str, why: &str) {
    let mut u = unanswered_list().lock().unwrap_or_else(|p| p.into_inner());
    // the same command typed again is one entry, moved to the front
    u.retain(|(r, t, _)| !(r == root && t == text));
    u.insert(0, (root.to_string(), text.to_string(), why.to_string()));
    u.truncate(200);
}

#[derive(Deserialize)]
pub struct RootArgs {
    pub root: String,
}

#[derive(Serialize)]
pub struct Unanswered {
    pub text: String,
    pub why: String,
}

/// The commands typed in this project that got no answer, most recent first.
#[arbor_rpc::handler]
fn bennu_command_unanswered(_ctx: &BennuState, args: RootArgs) -> Result<Vec<Unanswered>, String> {
    let u = unanswered_list().lock().unwrap_or_else(|p| p.into_inner());
    Ok(u.iter().filter(|(r, _, _)| *r == args.root).map(|(_, t, w)| Unanswered { text: t.clone(), why: w.clone() }).collect())
}

#[derive(Deserialize)]
pub struct RememberArgs {
    pub root: String,
    pub key: String,
    pub label: String,
    /// Asked with «Ricorda»: applied without asking next time. Otherwise only offered first.
    #[serde(default)]
    pub sticky: bool,
}

/// The option the user picked for a question: offered first next time, or applied without asking when `sticky`.
#[arbor_rpc::handler]
fn bennu_command_remember(_ctx: &BennuState, args: RememberArgs) -> Result<(), String> {
    let mut all = choices().lock().unwrap_or_else(|p| p.into_inner());
    let entry = all.entry(args.root).or_default().entry(args.key).or_default();
    // a remembered answer stays remembered until another one is remembered in its place
    let sticky = args.sticky || (entry.sticky && entry.label == args.label);
    *entry = Choice { label: args.label, sticky };
    save_choices(&all);
    Ok(())
}

/// Forgets every remembered answer.
#[arbor_rpc::handler]
fn bennu_command_forget(_ctx: &BennuState) -> Result<(), String> {
    let mut all = choices().lock().unwrap_or_else(|p| p.into_inner());
    all.clear();
    save_choices(&all);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_are_counted_by_the_fields_type() {
        let src = "class A { private MessageService messages; private Other x; void f() { messages.list(a); messages.list(b); xmessages.count(c); messages .count(d); messages.size; } }";
        let classes = bennu_commands::prelude::classes_in("A.java", src);
        let calls = calls_in(src, &classes);
        assert_eq!(calls.get("MessageService.list"), Some(&2));
        assert_eq!(calls.get("MessageService.count"), None, "a longer name and a space before the dot are not this field");
        assert_eq!(calls.get("MessageService.size"), None, "not a call");
    }

    #[test]
    fn a_buffer_differing_from_disk_is_laid_over_its_file() {
        let root = "/tmp/bennu-commands-overlay";
        add_file("/tmp/bennu-commands-overlay/A.java", "package a; public class A { }");
        let d = decls_with_buffer(root, "/tmp/bennu-commands-overlay/A.java", "package a; public class A { } class B { }");
        assert!(d.class("B").is_some());
        assert!(d.class("A").is_some());
        let same = decls_with_buffer(root, "/tmp/bennu-commands-overlay/A.java", "package a; public class A { }");
        assert!(same.class("B").is_none());
        remove_file("/tmp/bennu-commands-overlay/A.java");
    }

    #[test]
    fn the_project_calls_are_templates_that_follow_its_files() {
        let dir = std::env::temp_dir().join(format!("bennu-commands-templates-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_string_lossy().to_string();
        let write = |name: &str, text: &str| {
            let path = dir.join(name);
            std::fs::write(&path, text).unwrap();
            add_file(&path.to_string_lossy(), text);
            path.to_string_lossy().to_string()
        };
        write("Priority.java", "package n;\npublic enum Priority { HIGH, LOW }");
        write("Notifier.java", "package n;\npublic interface Notifier { void send(String text, Priority priority); }");
        let uses = write("Uses.java", "package n;\npublic class Uses {\n  private Notifier notifier;\n  void a() { notifier.send(\"ciao\", Priority.HIGH); }\n}");
        let written = |t: &Templates| t.shapes.iter().any(|s| !s.synthetic && s.method == "send");
        let t = templates_for(&root, &decls_for(&root));
        assert!(written(&t), "the call the project writes is a template");
        assert!(t.shapes.iter().any(|s| s.synthetic && s.method == "send"), "and its declaration gives one too");
        // the command reads it, written where the caret is
        let here = "package n;\npublic class Screen {\n  private Notifier notifier;\n  void f() {\n    \n  }\n}";
        let offset = here.find("    \n  }").unwrap() + 4;
        let decls = decls_for(&root);
        let reply = answer_in(&decls, &t, here, offset, "send notifier text buongiorno priority alta", &[], &bennu_commands::prelude::NoHabits, Site::at("Screen.java")).unwrap();
        let Outcome::Code(c) = reply.outcome else { panic!("{:?}", reply.outcome) };
        assert!(c.template.contains("notifier.send(\"buongiorno\", Priority.HIGH)"), "{}", c.template);
        // the file changes: what it wrote goes
        write("Uses.java", "package n;\npublic class Uses {\n  private Notifier notifier;\n}");
        let t = templates_for(&root, &decls_for(&root));
        assert!(!written(&t), "a call no longer written is no longer a template");
        for f in ["Priority.java", "Notifier.java"] {
            remove_file(&dir.join(f).to_string_lossy());
        }
        remove_file(&uses);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_documentation_defines_terms_with_names_of_the_code() {
        let decls = Decls::from_sources([("Fascicolo.java", "package p; public class Fascicolo { }"), ("Stato.java", "package p; public enum Stato { SOSP_TEMP }")]);
        let md = "# Glossario\n- **Pratica**: una richiesta, nel codice `Fascicolo`.\n- Sospesa — lo stato SOSP_TEMP\nTesto qualunque: senza nomi del codice\n";
        assert_eq!(terms_in(md, &decls), ["pratica = fascicolo", "sospesa = sosptemp"]);
    }

    #[test]
    fn the_stream_closing_habit_follows_the_majority() {
        let root = "/tmp/bennu-commands-close";
        add_file("/tmp/bennu-commands-close/A.java", "class A { void f() { x.stream().collect(Collectors.toList()); y.stream().collect(Collectors.toList()); z.stream().map(f).toList(); } }");
        let h = BeHabits::new(root, "/tmp/bennu-commands-close/A.java", "", 0);
        assert!(h.collects_to_list());
        remove_file("/tmp/bennu-commands-close/A.java");
    }
}
