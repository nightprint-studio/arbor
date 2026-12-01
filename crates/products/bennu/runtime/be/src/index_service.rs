//! The per-project **index lifecycle**: build the symbol index off the IPC thread,
//! cache the resulting native provider, and serve completion from it.
//!
//! On `bennu_open_project` the be layer calls [`IndexService::open`], which spawns a
//! **background std thread** to walk the project's `.java` sources, persist the
//! fst+rkyv index under `bennu_data_dir()`, and build a [`NativeJavaProvider`] over it
//! + the resolved JDK. The IPC dispatcher never blocks on the build (the CLAUDE.md
//! gotcha: framed-IPC work that can stall must not run on the dispatcher / a tokio
//! worker — a plain background thread is the cleanest fit here, since the build does no
//! reverse-channel round-trips). While the build runs, `bennu_completion` serves the
//! **empty** provider (the FE shows nothing gracefully); the moment the build lands,
//! the cached provider is swapped in and completion goes live.
//!
//! The background build reads each `.java` **once** and shares the text between the symbol
//! index and the semantic engine (no second disk pass), parses in parallel, and overlaps the
//! config-graph build with the rename-engine walk. It emits `arbor://bennu/index-progress`
//! events per phase so the FE can show a live "Indexing…" status. The class-navigator
//! entries fall out of the same parse and are cached on the slot (Go-to-Class is instant).
//!
//! A single-file edit re-extracts **just that file** and applies its records to the live
//! provider's in-memory overlay ([`IndexService::patch_file`]) — NO disk write, NO
//! provider rebuild, NO JDK re-resolve, NO whole-project re-walk on a keystroke. The
//! persisted `symbols.blob` / `names.fst` (which the provider **memory-maps** for its
//! lifetime) are only rewritten on a full build / reindex, and each such build persists
//! into a fresh **generation** subdir (`<base>/g<NNN>/`) then swaps the provider `Arc`, so
//! it never overwrites a file a live mmap still holds (Windows os error 1224).

use std::collections::HashMap;
use std::collections::BTreeMap;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

/// Coalescing window for the config-graph rebuild after a `.xml` edit: the worker waits this long
/// (absorbing the rest of a typing burst) before running the O(whole-project) rebuild, so a run of
/// keystrokes collapses into one rebuild instead of one per debounced change.
const CONFIG_REBUILD_COALESCE_MS: u64 = 300;

use arbor_feedback::prelude::{JobSpec, JobStatus};
use arbor_ipc::prelude::{EventSink, HostCaller};
use bennu_index::prelude::Symbol;
use bennu_java::prelude::FileSymbols;

use crate::edit_order::EditOrder;
use crate::jobs::JobHandle;
use crate::task::{Task, TaskSpec};
use bennu_complete::prelude::MatchCase;
use bennu_proto::prelude::SourceEdit;
use bennu_intel::prelude::{
    build_project_index_from_sources, collect_annotation_beans, file_records_from_symbols,
    ingest_config_graph, read_java_sources, ActionVerdict, AnnotationBean, CompletionItem,
    CompletionOptions, ConfigResolver,
    DeclarationLocation, HoverInfo as IntelHoverInfo, IntelProvider, NativeJavaProvider,
    NonCompliantSource, Position, ProjectSources, ReferencesResult, RenamePlan, SemanticEngine,
};
use bennu_query::prelude::InheritedMember as IntelInheritedMember;
use bennu_project::prelude::source_encoding_label;
use bennu_proto::prelude::{
    ClassEntry, DeclarationTarget, EncodingIssue, FileDiagnostics, FileValidationStat, HoverInfo,
    IndexEntry, IndexStats, InheritedMember, InheritedSource, JdkStatus, UsageHit,
    ValidationContext,
};
use bennu_web::prelude::{file_stamp, IncludeGraph, IncludeGraphCache};
use serde_json::json;

use crate::web_discovery::{discover_jsp_files, discover_web_inputs};

/// The BE→FE index-progress topic. Payload:
/// `{ "root": <string>, "phase": <string>, "state": "start" | "end" }`, where `phase` is
/// one of `"project"`, `"references"`, `"config"` (start before / end after each build
/// phase) plus a terminal `{ "phase": "ready", "state": "end" }` once completion is live.
const EVT_INDEX_PROGRESS: &str = "arbor://bennu/index-progress";

/// Emitted when a "Download sources" fetch finishes. Payload `{ "path": <decompiled-tab path>,
/// "ok": <bool> }` — the FE clears the tab's download spinner and, on `ok`, reloads it from disk
/// (its content flipped from stub to real source).
const EVT_SOURCES_READY: &str = "arbor://bennu/sources-ready";

/// Emit a single index-progress event (`start` / `end` of a phase) for `root`.
fn emit_progress(sink: &Arc<dyn EventSink>, root: &str, phase: &str, state: &str) {
    // An isolated copy of an assistant conversation reports to its conversation, not to the editor.
    if crate::hidden_projects::relay_progress(sink, root, phase, state) {
        return;
    }
    sink.emit(EVT_INDEX_PROGRESS, json!({ "root": root, "phase": phase, "state": state }));
}

/// Guarantees the indexing card is closed however the build thread leaves.
///
/// The terminal `ready` event used to be the build's last line, so every other way out left the
/// frontend spinning **for ever**: the three `superseded` bails, and any panic on the way. And there
/// is no timeout on the other side to rescue it — the poll gives up only for a backend that emitted
/// nothing at all, deliberately, because a live event stream is exactly how it knows a reference
/// walk that takes minutes is still working. A card whose end is owned by the happy path hangs on
/// every unhappy one.
///
/// Silent when a **newer generation** owns the project: a rebuild has already re-armed the card and
/// will emit its own terminal event, so speaking here would finish a card that belongs to somebody
/// else's build. That is the one case where saying nothing is right, and it is why this cannot be a
/// plain "always emit on drop".
struct BuildCard {
    svc: &'static IndexService,
    sink: Arc<dyn EventSink>,
    root: PathBuf,
    root_str: String,
    my_gen: u64,
    /// Set once the build has emitted the terminal event itself, on its own happy path.
    closed: bool,
    /// The build as a row in the Jobs panel. It ends where the card does — and, like the card, on every way out.
    task: Option<Task>,
}

impl BuildCard {
    /// The build reached the end and said `ready` itself — nothing left for the guard to do.
    fn closed(&mut self) {
        self.closed = true;
        if let Some(task) = self.task.take() {
            task.ok();
        }
    }

    /// A line in the build's job output.
    fn say(&self, text: &str) {
        if let Some(task) = &self.task {
            task.line(text);
        }
    }
}

impl Drop for BuildCard {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            // A newer build owns the project: this one did not fail, it was replaced.
            if self.svc.superseded(&self.root, self.my_gen) {
                task.line("Superseded by a newer build.");
                task.ok();
            } else {
                task.fail("The index build ended before it was ready.");
            }
        }
        if self.closed || self.svc.superseded(&self.root, self.my_gen) {
            return;
        }
        eprintln!(
            "bennu-be: build gen {} for {} ended without reaching ready — closing its card",
            self.my_gen,
            self.root.display()
        );
        emit_progress(&self.sink, &self.root_str, "ready", "end");
    }
}

/// The stable per-root **base** directory: `bennu_data_dir()/index/<hash-of-root>/`. The
/// actual index files live in a per-build **generation** subdir under this (see
/// [`gen_dir`]) so a rebuild never overwrites a file the live provider still has mmapped
/// (Windows os error 1224 — "user-mapped section open").
fn index_base_for(root: &str) -> PathBuf {
    // A stable, filesystem-safe per-root directory name. A simple FNV-1a hash of the
    // absolute root keeps it short and collision-resistant enough for a local cache.
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in root.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    arbor_core::prelude::bennu_data_dir().join("index").join(format!("{hash:016x}"))
}

/// Where a decompiled-from-bytecode stub for `binary` is cached: `bennu_data_dir()/decompiled/<pkg
/// dirs>/<Simple>.java`. Laying it out by package + simple name (not the raw binary) keeps the file
/// stem matching the declared type, so the editor opens it as a normal `.java` (no name-mismatch
/// noise). `$`-nested types collapse to their innermost simple name (a rare cosmetic case).
/// Whether `file` is a view of something that lives inside a jar rather than in the project: a
/// decompiled-from-bytecode stub (`bennu_data_dir()/decompiled/`) or a resource extracted from a
/// dependency (`bennu_data_dir()/library/`, written by [`crate::library_search`]).
///
/// Both are read-only and neither is ever validated — a diagnostic on a copy of someone else's
/// `web.xml` is noise about a file you cannot fix. `Path::starts_with` matches component-wise, so
/// a forward-slashed FE path and the native data dir still compare correctly.
fn is_decompiled_stub(file: &str) -> bool {
    let data = arbor_core::prelude::bennu_data_dir();
    let path = Path::new(file);
    path.starts_with(data.join("decompiled")) || path.starts_with(data.join("library"))
}

/// What a file Bennu opened from a dependency is, for the status bar: the artifact a resource was
/// extracted from (`library/<jar>/…`), or `"decompiled"` for a stub decompiled from bytecode. `None` for
/// a file of the project (or of anywhere else).
pub(crate) fn library_view_of(file: &str) -> Option<String> {
    let data = arbor_core::prelude::bennu_data_dir();
    let path = Path::new(file);
    if path.starts_with(data.join("decompiled")) {
        return Some("decompiled".to_string());
    }
    let rest = path.strip_prefix(data.join("library")).ok()?;
    let jar = rest.components().next()?.as_os_str().to_string_lossy().into_owned();
    Some(jar)
}

fn decompiled_cache_path(binary: &str) -> PathBuf {
    let simple = binary.rsplit(['/', '$']).next().unwrap_or(binary);
    let mut path = arbor_core::prelude::bennu_data_dir().join("decompiled");
    if let Some((pkg, _)) = binary.rsplit_once('/') {
        for seg in pkg.split('/').filter(|s| !s.is_empty()) {
            path = path.join(seg);
        }
    }
    path.join(format!("{simple}.java"))
}

/// The OUTER (enclosing) binary name for a source view — `java/util/Map$Entry` → `java/util/Map`.
/// Real source lives in the enclosing compilation unit, so the cached file is named after the type
/// that declares it (not the inner class). A no-`$` name is returned unchanged.
fn outer_binary(binary: &str) -> String {
    binary.split('$').next().unwrap_or(binary).to_string()
}

/// Write a source view's `text` to its cache file (named after `file_binary`), rewriting only when
/// missing/changed (a warm view opens instantly and keeps a stable mtime). Returns the
/// forward-slashed path, or `None` on an I/O failure.
pub(crate) fn write_view(file_binary: &str, text: &str) -> Option<String> {
    let path = decompiled_cache_path(file_binary);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok()?;
    }
    let fresh = std::fs::read_to_string(&path).map(|c| c == text).unwrap_or(false);
    if !fresh {
        std::fs::write(&path, text).ok()?;
    }
    Some(path.to_string_lossy().replace('\\', "/"))
}

/// The byte offset to land on in a served source `text`: the member declaration's name token (for a
/// member access), else the type declaration's name, else the top of the file. `file_binary` names
/// the owning type. Member-precise landing is best-effort — an inherited member not declared in
/// `text` (declared in a supertype) falls back to the type declaration.
/// A library type's parameter names, by `(method name, parameter count)`.
type ParamNameMap = HashMap<(String, usize), Vec<String>>;

/// What a library type's **source** says that its bytecode cannot.
///
/// Two questions, one read. A class file carries neither parameter names (`-parameters` is off by
/// default and almost no published jar turns it on) nor comments, so both answers live in the
/// `-sources.jar` or the JDK's `src.zip` — the same archive, the same entry, the same parse. Asking
/// them separately meant opening and parsing a Spring source file twice, once for a hint and once
/// for a tooltip, and two memos that could disagree about whether the type had source at all.
struct LibraryFacts {
    /// Parameter names by `(method name, parameter count)`.
    params: ParamNameMap,
    /// Every `/** … */` in the file, keyed by what it documents.
    docs: bennu_java::prelude::FileDocs,
}

/// Why a project is being re-indexed — the one thing [`IndexService::reindex`] and
/// [`IndexService::refresh_after_compile`] differ in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rebuild {
    /// The user asked: every cache is suspect, the dependency jar list included.
    Distrust,
    /// A compile moved `target/classes`: re-read, and keep everything still true.
    Refresh,
}

/// [`bennu_query::prelude::LibraryParamNames`] over a project's source archives.
///
/// The rule is one line and it is the whole feature: **only real source counts.** A decompiled stub
/// names its parameters `arg0`, `arg1` — placeholders invented by the decompiler — and drawing one
/// as an inlay hint would state something the code does not say, which is the one thing a hint must
/// never do. So a stub answers `None`, and no hint is drawn.
struct SourceParamNames<'a> {
    svc: &'a IndexService,
    root: String,
    provider: Arc<NativeJavaProvider>,
}

impl bennu_query::prelude::LibraryParamNames for SourceParamNames<'_> {
    fn names_for(&self, owner_binary: &str, method: &str, arity: usize) -> Option<Vec<String>> {
        let facts = self.svc.source_facts(&self.provider, &self.root, owner_binary)?;
        facts.params.get(&(method.to_string(), arity)).cloned()
    }
}

/// Every method declaration in a Java source, as `(name, parameter count) -> parameter names`.
///
/// Overloads that agree on arity are **dropped**, not merged: with `of(String)` and `of(int)` both
/// present there is no way to tell from here which one the call bound to, and a name from the wrong
/// overload is a wrong hint. The arity is part of the key precisely so the common case — overloads
/// that differ in how many arguments they take — still answers.
fn param_names_in(text: &str) -> ParamNameMap {
    let mut out: ParamNameMap = HashMap::new();
    let mut ambiguous: HashSet<(String, usize)> = HashSet::new();
    let Some(tree) = bennu_java::prelude::parse_java(text) else { return out };
    let bytes = text.as_bytes();
    let mut stack = vec![tree.root_node()];
    while let Some(n) = stack.pop() {
        let mut c = n.walk();
        for ch in n.named_children(&mut c) {
            stack.push(ch);
        }
        if !matches!(n.kind(), "method_declaration" | "constructor_declaration") {
            continue;
        }
        let name = match n.kind() {
            // A constructor is `<init>` in the member model, whatever the class is called.
            "constructor_declaration" => "<init>".to_string(),
            _ => match n.child_by_field_name("name").and_then(|x| x.utf8_text(bytes).ok()) {
                Some(t) => t.to_string(),
                None => continue,
            },
        };
        let Some(params) = n.child_by_field_name("parameters") else { continue };
        let mut pc = params.walk();
        let names: Vec<String> = params
            .named_children(&mut pc)
            .filter(|p| matches!(p.kind(), "formal_parameter" | "spread_parameter"))
            .filter_map(|p| {
                let mut named = p.child_by_field_name("name");
                if named.is_none() {
                    // `Object... args` — a `spread_parameter` carries no `name` field: the grammar
                    // puts its name inside a `variable_declarator`, the same shape a field uses.
                    let mut c = p.walk();
                    for ch in p.named_children(&mut c) {
                        if ch.kind() == "variable_declarator" {
                            named = ch.child_by_field_name("name");
                            break;
                        }
                    }
                }
                named.and_then(|x| x.utf8_text(bytes).ok()).map(str::to_string)
            })
            .collect();
        let key = (name, names.len());
        if ambiguous.contains(&key) {
            continue;
        }
        if out.insert(key.clone(), names).is_some() {
            // Two overloads of the same arity — neither can be told from the other here.
            out.remove(&key);
            ambiguous.insert(key);
        }
    }
    out
}

/// Whether the word the caret was on names a MEMBER of the type it resolved to, rather than the
/// type itself.
///
/// The only signal available at this point is the word, and it is enough: a go-to that resolved
/// `HandlerFunctions` from the word `HandlerFunctions` was asking for the type, and one that
/// resolved the same type from the word `http` was asking for `http`.
fn args_name_is_member(binary: &str, word: &str) -> bool {
    let simple = binary.rsplit(['/', '$']).next().unwrap_or(binary);
    let last = word.rsplit('.').next().unwrap_or(word);
    !last.is_empty() && last != simple
}

/// Where a library view opens for `member`: its declaration, the type's, or byte zero.
///
/// `binary` is the type the member was resolved on — a nested one as itself (`RestClient$UriSpec`),
/// not the file it is served in — so the declaration is looked for inside THAT type. `text` is the
/// served file, which for a nested type is its outer type's.
///
/// `overload` is the parameter list of the method a call binds to, when the caller could tell —
/// what picks `uri(Function)` over `uri(URI)` when the file declares both. Without it the first
/// declaration of the name is the answer.
fn member_jump_offset(
    text: &str,
    binary: &str,
    member: Option<&bennu_intel::prelude::LibraryMember>,
    overload: Option<&[bennu_java::prelude::TypeRef]>,
) -> usize {
    use bennu_intel::prelude::{find_overload_name_span, DeclKey};
    use bennu_java::prelude::find_binary_type_name_span;
    if let Some(m) = member {
        // Both kinds, preferred kind first. A caller that knows says so, but one that only has a
        // word under a caret — `http` in a static import — cannot know whether it names a method or
        // a constant, and guessing wrong should not cost the jump.
        let owner = binary.to_string();
        let method = DeclKey::Method { owner: owner.clone(), name: m.name.clone() };
        let field = DeclKey::Field { owner, name: m.name.clone() };
        let (first, second) = if m.is_field { (field, method) } else { (method, field) };
        for key in [first, second] {
            if let Some((start, _)) = find_overload_name_span(text, &key, overload) {
                return start;
            }
        }
        // The owner-scoped search insists the declaration sits inside the owner type, which is right
        // for a rename — editing a same-named member of an unrelated class would be a bug. It finds
        // a nested type's member when the caller names the nested type. Here the stakes are the
        // opposite way round, though: this is one file, opened *because* it declares the thing, and a
        // caller holding only a word — a static import's `http` resolved to the outer type, when the
        // factory lives on an inner interface, or an enum constant's body — names a type the member
        // is not directly declared in. Missing meant landing on the class header, which is the
        // answer the user reads as "it did not work".
        if let Some(start) = any_declaration_named(text, &m.name, m.is_field, overload) {
            return start;
        }
    }
    // The type itself — a nested one inside its own outer — else the served file's type, for a view
    // (a stub) that does not spell the nested declaration out.
    find_binary_type_name_span(text, binary)
        .or_else(|| find_binary_type_name_span(text, &outer_binary(binary)))
        .map(|(s, _)| s)
        .unwrap_or(0)
}

/// The first declaration of `name` anywhere in `text`, whatever type encloses it.
///
/// The last resort of [`member_jump_offset`], and only ever compared against landing on the class
/// header. One file, one name: a wrong guess here puts the caret on a member that is at least
/// called what was asked for, in the file that was asked for.
///
/// It is also where a member is found when the caller's type is not the one that declares it —
/// `http` resolved to `HandlerFunctions` but written on its nested `Factory` — so it has to honour
/// `overload` too: among several methods of the name, the one the call binds to, not the first in
/// the file.
fn any_declaration_named(
    text: &str,
    name: &str,
    prefer_field: bool,
    overload: Option<&[bennu_java::prelude::TypeRef]>,
) -> Option<usize> {
    let tree = bennu_java::prelude::parse_java(text)?;
    let bytes = text.as_bytes();
    let mut methods: Vec<(usize, usize)> = Vec::new();
    let mut field_hit: Option<usize> = None;
    let mut stack = vec![tree.root_node()];
    while let Some(n) = stack.pop() {
        let mut c = n.walk();
        for ch in n.named_children(&mut c) {
            stack.push(ch);
        }
        let is_method = match n.kind() {
            "method_declaration" | "annotation_type_element_declaration" => true,
            "variable_declarator"
                if n.parent().is_some_and(|p| {
                    matches!(p.kind(), "field_declaration" | "constant_declaration")
                }) =>
            {
                false
            }
            "enum_constant" => false,
            _ => continue,
        };
        let Some(node) = n.child_by_field_name("name") else { continue };
        if node.utf8_text(bytes).ok() != Some(name) {
            continue;
        }
        if is_method {
            methods.push((node.start_byte(), node.end_byte()));
        } else if field_hit.is_none_or(|cur: usize| node.start_byte() < cur) {
            // The walk is a stack and arrives in no useful order — keep the EARLIEST, which reads as
            // the first declaration in the file.
            field_hit = Some(node.start_byte());
        }
    }
    methods.sort_unstable();
    let method_hit = match (methods.as_slice(), overload) {
        ([], _) => None,
        ([first, ..], None) | ([first], Some(_)) => Some(first.0),
        (_, Some(params)) => {
            Some(bennu_intel::prelude::choose_overload_span(text, &methods, params).0)
        }
    };
    let (first, second) = if prefer_field { (field_hit, method_hit) } else { (method_hit, field_hit) };
    first.or(second)
}

/// The byte offset where 1-based `line` starts in `text`. `None` when the text has fewer lines —
/// which is the answer that matters: it is how a caller learns the line number it was given does
/// not describe this file, and falls back to something that does.
fn line_start_offset(text: &str, line: u32) -> Option<usize> {
    if line <= 1 {
        return Some(0);
    }
    let mut togo = line - 1;
    for (i, c) in text.char_indices() {
        if c == '\n' {
            togo -= 1;
            if togo == 0 {
                return Some(i + 1);
            }
        }
    }
    None
}

/// The result of resolving a library/JDK type to an on-disk source view (real source or a decompiled
/// stub) — the wire shape behind go-to-into-a-library-class and the "Download sources" banner.
#[derive(Debug, Clone)]
pub struct DecompiledView {
    /// Absolute (forward-slashed) path of the cached `.java` view.
    pub file: String,
    /// Byte offset to jump to (currently the top of the file).
    pub offset: usize,
    /// `true` when a signatures-only stub was served for a third-party dependency — the FE then
    /// offers "Download sources". `false` for real source (JDK / already-downloaded dep) or a JDK
    /// stub (no downloadable artifact).
    pub can_download: bool,
}

/// The serialized-schema version of the persisted JDK member index. **Bump this whenever the shape
/// of the decoded `ClassMembers`/`Member` changes** (a new field like `throws` or `type_params`, a
/// renamed field, …). It's part of the cache filename, so a bump makes every project re-decode the
/// JDK from bytecode instead of loading a stale memo whose new fields would `serde(default)` to empty
/// — the reason, e.g., method `throws` clauses went missing from decompiled stubs after `throws` was
/// added without invalidating the old cache.
///   v2: added `Member::throws` + `ClassMembers::type_params`.
const JDK_INDEX_SCHEMA: u32 = 2;

/// The **shared, cross-session** JDK member-index path for `jdk_version`:
/// `bennu_data_dir()/jdk-index/v<schema>-<major>-<hash-of-home>.json`. Keyed by the schema version +
/// the RESOLVED JDK (home + major) — not the requested version — so every project that resolves to
/// the same JDK reuses one memo, two different JDKs never share, and a schema change invalidates old
/// memos. `None` when no JDK resolves (the index then stays in-memory, re-parsing as today).
/// The project's dependency jars as one block per jar under `bennu_data_dir()/jar-index`, shared by every project that depends on
/// the same jar — what one project decoded of a library the next reads back.
///
/// The combined source is dropped first: it holds every jar open, and a second set beside it is what ran a 150-jar project out of
/// file descriptors. With nothing to open as a block the combined source is kept, as it was.
///
/// One set of jars for the whole reactor, opened once (and shared in memory with any other open project
/// that names the same jar); `modules` says which of them each module's files may see.
fn shared_dep_input(
    jars: &[String],
    modules: &[crate::dep_classpath::ModuleClasspath],
    source: Box<dyn bennu_classpath::prelude::ClassSource>,
    memo_path: PathBuf,
) -> bennu_query::prelude::DepInput {
    use bennu_query::prelude::{DepInput, JarBlocks};
    if jars.is_empty() {
        return DepInput::Source(source, memo_path);
    }
    drop(source);
    let paths: Vec<PathBuf> = jars.iter().map(PathBuf::from).collect();
    let scopes: Vec<(String, Vec<usize>)> = modules.iter().map(|m| (m.id.clone(), m.jars.clone())).collect();
    DepInput::Blocks(JarBlocks::open_scoped(&paths, &arbor_core::prelude::bennu_data_dir().join("jar-index"), &scopes))
}

/// Which modules each module's sources may use the classes of, from the resolved build. `None` when
/// the build did not say (a single module, or a resolver that cannot tell).
fn module_graph(modules: &[crate::dep_classpath::ModuleClasspath]) -> Option<Arc<bennu_query::prelude::ModuleGraph>> {
    (modules.len() > 1).then(|| {
        Arc::new(bennu_query::prelude::ModuleGraph::new(modules.iter().map(|m| (m.id.clone(), m.sees.clone()))))
    })
}

fn jdk_index_path(jdk_version: &str) -> Option<PathBuf> {
    let status = bennu_classpath::prelude::jdk_status(jdk_version);
    let home = status.resolved_home?;
    let major = status.resolved_major.unwrap_or(0);
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in home.to_string_lossy().as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    Some(
        arbor_core::prelude::bennu_data_dir()
            .join("jdk-index")
            .join(format!("v{JDK_INDEX_SCHEMA}-{major}-{hash:016x}.json")),
    )
}

/// A stable, filesystem-safe FNV-1a hash of an absolute root — the per-root cache dir name.
fn root_hash(root: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in root.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// The on-disk include-graph cache file for `root`:
/// `bennu_data_dir()/include-graph/<hash-of-root>.json`. A small JSON (per-file edge lists) that
/// warm-starts the form analysis across app restarts — a corrupt/missing file just means a cold
/// (full) rebuild, never an error.
fn include_cache_path(root: &str) -> PathBuf {
    arbor_core::prelude::bennu_data_dir()
        .join("include-graph")
        .join(format!("{}.json", root_hash(root)))
}

/// Load the persisted include-graph cache for `root`, rebuilding its derived graph. `None` on a
/// missing / unreadable / stale-format file (→ the caller starts cold).
fn load_include_cache(root: &str) -> Option<IncludeGraphCache> {
    let bytes = std::fs::read(include_cache_path(root)).ok()?;
    let mut cache: IncludeGraphCache = serde_json::from_slice(&bytes).ok()?;
    cache.rebuild_after_load();
    Some(cache)
}

/// Persist the include-graph cache for `root` (best-effort — a write failure is non-fatal, the
/// in-memory cache still serves this session).
fn save_include_cache(root: &str, cache: &IncludeGraphCache) {
    let path = include_cache_path(root);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(bytes) = serde_json::to_vec(cache) {
        let _ = std::fs::write(path, bytes);
    }
}

/// The current JSP set of `root` as `(path, mtime, size)` triples (a full discovery walk + stat).
fn jsp_stamps(root: &str) -> Vec<(PathBuf, u64, u64)> {
    discover_jsp_files(Path::new(root))
        .into_iter()
        .map(|p| {
            let (m, s) = file_stamp(&p);
            (p, m, s)
        })
        .collect()
}

/// The generation subdir `<base>/g<NNN>` (zero-padded) that build number `gen` persists
/// into. A fresh `gen` per full build means the new `symbols.blob` / `names.fst` are
/// written to files NO live provider has mapped — the swap-then-drop-old ordering releases
/// the previous mmap before those old files are (best-effort) deleted.
fn gen_dir(base: &Path, gen: u64) -> PathBuf {
    base.join(format!("g{gen:03}"))
}

/// The `g<NNN>` gen number of an existing gen subdir name, if it parses. Used to pick the
/// next free number on open and to GC stale gens.
fn parse_gen(name: &str) -> Option<u64> {
    name.strip_prefix('g').and_then(|d| d.parse::<u64>().ok())
}

/// The next free generation number under `base`: one past the highest existing `g<NNN>`
/// (0 when none / the base doesn't exist yet). Keeps the counter monotonic across a
/// process restart, since a prior run's mapped files may still be on disk.
fn next_gen(base: &Path) -> u64 {
    let mut max: Option<u64> = None;
    if let Ok(rd) = std::fs::read_dir(base) {
        for e in rd.flatten() {
            if let Some(n) = e.file_name().to_str().and_then(parse_gen) {
                max = Some(max.map_or(n, |m| m.max(n)));
            }
        }
    }
    max.map_or(0, |m| m + 1)
}

/// Best-effort delete every gen subdir under `base` **strictly older** than `keep`. Newer gens
/// (`>= keep`) are left alone: gen numbers are monotonic, so a higher one is a CONCURRENT open's
/// in-progress build — deleting it would pull the directory out from under that build's persist
/// (the reported `os error 3`). A delete that fails because the OS still has the file mapped
/// (another live provider, or a not-yet-dropped `Arc`) is non-fatal — the dir is left for the next
/// open's GC.
fn gc_old_gens(base: &Path, keep: u64) {
    let Ok(rd) = std::fs::read_dir(base) else { return };
    for e in rd.flatten() {
        let name = e.file_name();
        let Some(n) = name.to_str().and_then(parse_gen) else { continue };
        if n >= keep {
            continue; // the current gen, or a newer concurrent build's — never GC it
        }
        let p = e.path();
        if std::fs::remove_dir_all(&p).is_err() {
            // Still mapped elsewhere (expected on Windows for the just-swapped-out gen if
            // its Arc lingers) — leave it; the next open cleans it up.
        }
    }
}

/// The Java level of the MODULE `file` belongs to, or `None` when no pom above it declares one.
///
/// Walks up from the file's directory to `root`, taking the first pom that declares a level — which
/// is Maven's own inheritance read in the direction a file makes available. A reactor mid-migration
/// with one module on 21 and another still on 8 is an ordinary state, and it is the only part of
/// "which Java is this" that can be answered per file honestly: the index and the classpath are one
/// JDK by construction, but whether a syntax exists yet is a question about the file in front of you.
///
/// Memoized per directory against the pom's mtime, because validation runs on every idle and this
/// would otherwise be a handful of file reads per keystroke burst.
pub fn module_jdk(root: &Path, file: &Path) -> Option<ModuleJdk> {
    type Cached = (Option<std::time::SystemTime>, Option<bennu_proto::prelude::JdkInfo>);
    static CACHE: std::sync::LazyLock<Mutex<HashMap<PathBuf, Cached>>> =
        std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

    let mut dir = file.parent()?;
    loop {
        let pom = dir.join("pom.xml");
        if pom.is_file() {
            let stamp = std::fs::metadata(&pom).and_then(|m| m.modified()).ok();
            let hit = {
                let cache = CACHE.lock().unwrap_or_else(|p| p.into_inner());
                cache.get(dir).cloned()
            };
            let declared = match hit {
                Some((cached_stamp, info)) if cached_stamp == stamp => info,
                _ => {
                    let info = bennu_project::prelude::module_level(dir);
                    let mut cache = CACHE.lock().unwrap_or_else(|p| p.into_inner());
                    cache.insert(dir.to_path_buf(), (stamp, info.clone()));
                    info
                }
            };
            if let Some(info) = declared.filter(|i| major_of(&i.version).is_some()) {
                return Some(ModuleJdk {
                    module: dir
                        .strip_prefix(root)
                        .ok()
                        .map(|rel| rel.display().to_string())
                        .filter(|rel| !rel.is_empty())
                        .unwrap_or_else(|| ".".to_string()),
                    major: major_of(&info.version),
                    version: info.version,
                    source: info.source,
                });
            }
            // A pom that declares nothing inherits from the one above it — keep walking.
        } else if let Some(info) = gradle_module_level(dir).filter(|i| major_of(&i.version).is_some()) {
            return Some(ModuleJdk {
                module: dir
                    .strip_prefix(root)
                    .ok()
                    .map(|rel| rel.display().to_string())
                    .filter(|rel| !rel.is_empty())
                    .unwrap_or_else(|| ".".to_string()),
                major: major_of(&info.version),
                version: info.version,
                source: info.source,
            });
        }
        if dir == root {
            return None;
        }
        dir = dir.parent()?;
    }
}

/// The Java level a Gradle build script in `dir` declares (`java { toolchain … }`, `sourceCompatibility`,
/// `options.release`), the way a pom's is read for a Maven module. `None` without a script or a level.
fn gradle_module_level(dir: &Path) -> Option<bennu_proto::prelude::JdkInfo> {
    let script = ["build.gradle", "build.gradle.kts"].iter().map(|f| dir.join(f)).find(|p| p.is_file())?;
    let text = std::fs::read(&script).map(|b| String::from_utf8_lossy(&b).into_owned()).ok()?;
    let none = std::collections::BTreeMap::new();
    let info = bennu_gradle::prelude::BuildInfo::parse(
        &text,
        &bennu_gradle::prelude::Env { properties: &none, inherited: &none, catalogs: &[] },
    );
    info.java.map(|level| bennu_proto::prelude::JdkInfo { version: level.version, source: format!("gradle {}", level.source) })
}

/// The language level `file` is compiled at: the one its folder pins (`src/main/java24` → 24), else its
/// module's (pom or Gradle script), else the project's.
///
/// A multi-release module keeps the code for each newer Java in its own `javaNN` folder, and those files
/// are compiled at that level whatever the module targets — see [`bennu_check::prelude::source_set_level`].
fn file_level(root: &Path, file: &Path, project: Option<u32>) -> Option<u32> {
    bennu_check::prelude::source_set_level(file)
        .or_else(|| module_jdk(root, file).and_then(|m| m.major))
        .or(project)
}

/// The level in force for a build-unit DIRECTORY, asked without an owning project.
///
/// The sidebar describes rows before (and without) an index: a project whose build is still
/// starting still draws its modules. So the walk stops at the filesystem root rather than at a
/// slot's root — a pom that declares a level is the answer wherever it is found, and there is
/// nothing above a reactor that would wrongly claim one.
pub fn module_jdk_for(dir: &Path) -> Option<ModuleJdk> {
    // A path under the directory, since the walk starts from a file's parent.
    module_jdk(Path::new("/"), &dir.join("pom.xml"))
}

/// The level of the module a file belongs to — see [`module_jdk`].
#[derive(Debug, Clone)]
pub struct ModuleJdk {
    /// The module's directory relative to the project root (`"."` for the root itself).
    pub module: String,
    /// The level as declared (`"1.8"`, `"21"`).
    pub version: String,
    /// Which key declared it, for the tooltip.
    pub source: String,
    /// The level as a number, for the checks.
    pub major: Option<u32>,
}

/// `"1.8"` → 8, `"21"` → 21. `None` for anything that is not a number — a `${...}` never expanded,
/// or the `"toolchains"` placeholder, neither of which names a level.
fn major_of(version: &str) -> Option<u32> {
    version.strip_prefix("1.").unwrap_or(version).trim().parse().ok()
}

/// The level in force for `file`: its module's when its pom declares one, else the project's — the same
/// answer the status bar and the version-gated checks give.
fn level_of_file(slot: &ProjectSlot, file: &str) -> Option<u32> {
    file_level(&slot.root, Path::new(file), major_of(&slot.jdk_version))
}

/// A postfix site in a Java buffer and what deciding a template there needs — see
/// [`IndexService::postfix_site`].
pub struct PostfixAt {
    pub site: bennu_intel::prelude::PostfixSite,
    /// The resolver the site was typed on, for a template that asks about the value's supertypes.
    pub resolver: Arc<dyn bennu_java::prelude::TypeResolver + Send + Sync>,
    /// The Java level of the file's module — the legacy level when it is not known.
    pub level: u32,
}

/// Which provider a slot holds — what [`IndexStats::provider_stage`] reports.
///
/// `ready` alone cannot say it: a build that failed before its first provider went live never sets
/// `ready`, and the placeholder provider it leaves answers nothing, so "still building" and "built
/// nothing, for good" looked the same from every surface.
mod stage {
    /// The placeholder: the build has not installed a provider yet.
    pub const BUILDING: u8 = 0;
    /// The build ended without installing any provider — only syntax checks will run.
    pub const FAILED: u8 = 1;
    /// JDK + project types are live; the dependency tier is not (yet).
    pub const PROJECT: u8 = 2;
    /// The dependency tier is live too.
    pub const DEPENDENCIES: u8 = 3;

    /// The wire name of a stage.
    pub fn label(stage: u8) -> &'static str {
        match stage {
            FAILED => "failed",
            PROJECT => "project",
            DEPENDENCIES => "dependencies",
            _ => "building",
        }
    }
}

/// One project's slot in the cache: the paths + JDK level it was opened with, plus the
/// hot-swappable provider the completion query reads.
struct ProjectSlot {
    root: PathBuf,
    /// The stable per-root base dir; each full build persists into a fresh `g<NNN>` subdir
    /// of this (never overwriting a mapped file — Windows os error 1224).
    index_base: PathBuf,
    /// The **current** generation dir the live provider/semantic engine mmap from
    /// (`<index_base>/g<NNN>`). Updated on each full build; a per-keystroke patch does NOT
    /// touch disk (it updates the in-memory overlay), so this only moves on a full build.
    index_dir: RwLock<PathBuf>,
    jdk_version: String,
    /// The project's declared source encoding (Maven `sourceEncoding`, else the config
    /// default) — every source is decoded in this for indexing, and a file whose bytes don't
    /// fit lands in `non_compliant`. Held so `reindex` re-uses it.
    encoding_label: String,
    /// Source files whose bytes weren't valid in `encoding_label` (recovered + indexed, but
    /// flagged) — captured on each full build, served by `bennu_encoding_report` for a future
    /// "non-compliant files" UI.
    non_compliant: RwLock<Vec<EncodingIssue>>,
    /// simple name → binary name for the project's own declared types (seeds the
    /// resolver so bare project-type names resolve). Rebuilt on patch.
    simple_names: Mutex<BTreeMap<String, String>>,
    /// How often each type is imported across this project — the completion ranking term, counted
    /// during the index build. On the slot and not only on the provider because the provider is
    /// built twice per build (JDK-only, then with the dependency tier) and the census is a fact
    /// about the project's sources that neither of those two stages produces.
    imports: RwLock<Arc<bennu_intel::prelude::ImportCensus>>,
    /// What the project calls and what it calls after what — the completion ranking's habit
    /// signals, counted in the same build. On the slot for the import census's reason: the
    /// fallback provider rebuild reads it back from here.
    usage: RwLock<Arc<bennu_intel::prelude::UsageCensus>>,
    /// The "Go to Class" navigator entries, captured during the full build (same parse as
    /// the symbol index — no separate whole-project scan). Served by `bennu_class_index`
    /// instantly after the first index. Empty until the build lands; refreshed best-effort
    /// on patch.
    classes: RwLock<Vec<ClassEntry>>,
    /// The live provider. `Arc<NativeJavaProvider::new()>` (empty) until the first
    /// build completes, then swapped for the index-backed one.
    provider: RwLock<Arc<NativeJavaProvider>>,
    /// The config-graph resolver (Struts/Spring/Tiles), built off-thread on open when
    /// the project has web config. `None` until built (or for a project with no config).
    /// Drives `bennu_definition` (JSP action → class/view) + the JSP action-existence
    /// diagnostic.
    config: RwLock<Option<Arc<ConfigResolver>>>,
    /// The project's semantic model (whole-project reference index + resolver + source sets),
    /// built off-thread on open alongside the provider. `None` until built. Every whole-project
    /// question answers from it: rename, find-usages, go-to, hover, inherited members, the
    /// hierarchies. Reach it through [`ProjectSlot::semantics`], never by taking the lock by hand.
    semantics: RwLock<Option<Arc<SemanticEngine>>>,
    /// The dependency jars the resolver actually loaded for this project (absolute paths,
    /// forward slashes) — the index's own dependency tier, NOT the Build's `target/` artifact.
    /// Set on each build when Maven dep resolution succeeds (empty for a dep-less project or a
    /// failed resolve). Read by the index inspector's Jars stat/list so the count reflects what
    /// completion/validation resolve against, independent of whether `mvn` re-ran this session.
    dep_jars: RwLock<Vec<String>>,
    /// Bumped every time the project's **provider** is swapped — the JDK+project stage, then the
    /// dependency tier when it lands.
    ///
    /// It is part of the diagnostic cache's key. Without it that key is the build generation, which
    /// does not move when a provider is replaced *within* a build — so a file validated against the
    /// JDK-only stage kept its "Cannot resolve import `org.springframework…`" for every library type
    /// in it, and kept it for good: the cache had no reason to think anything had changed.
    resolver_epoch: AtomicU64,
    /// Cached project-symbol counts from the last full build (0 until the build lands),
    /// surfaced by `bennu_index_stats` without re-walking the project.
    types: AtomicUsize,
    members: AtomicUsize,
    /// Distinct type names the built provider can complete — see [`IndexStats::type_names`].
    type_names: AtomicUsize,
    /// Whether the last build FULLY completed — provider + reference walk + config graph all
    /// swapped in. Set only at the end of the build thread (NOT when completion first goes
    /// live), so `index_stats.ready` — which the FE's "Indexing" card finishes on — stays
    /// false through the O(N) reference walk and the References-index step remains visible.
    ready: AtomicBool,
    /// Which provider is installed — one of the [`stage`] constants.
    provider_stage: AtomicU8,
    /// Content hash of every `.java` file **as the index currently understands it**, keyed by the
    /// normalized (forward-slash) path — the same key [`IndexService::patch_file`] uses.
    ///
    /// The index learns a file's text in exactly two places: the full build, and a patch. Both
    /// record here. That makes it possible to answer "has this file changed behind our back?"
    /// without a rebuild — which is what a validation needs, because it reads the sources fresh off
    /// disk but resolves them against the index, and an edit made OUTSIDE the editor (a
    /// `git checkout`, another IDE, a code generator) leaves the two disagreeing: the file's own
    /// diagnostics update while every type it declares still resolves to its old members, so the
    /// errors don't move until a manual "Rebuild index".
    ///
    /// A content hash rather than an mtime/size stamp: the text is already in hand at all three
    /// sites, so hashing is free, and it can't be fooled by a copy that preserves timestamps.
    indexed_hashes: Mutex<HashMap<String, u64>>,
    /// Coalescing coordinator for the config-graph rebuild triggered by a `.xml` edit. A config
    /// rebuild is O(whole project) — it walks the tree, parses every config XML, and (the first
    /// time after a Java change) re-decodes every source to re-collect annotation beans — so it
    /// must NOT run once per keystroke. This gates it to at most one running + one pending
    /// rebuild per slot, off the request thread. See [`IndexService::schedule_config_rebuild`].
    config_rebuild: ConfigRebuild,
    /// Held for the duration of a WHOLE-PROJECT validation sweep, so only one runs per project.
    ///
    /// Two sweeps used to race on every open. The build thread marks the project `ready` and then
    /// starts the background warm-up; the FE (or a user pressing Validate) reacts to `ready` and
    /// starts its own. Neither could see the other's cache — the warm-up saves at the END — so both
    /// validated every file, competing for the same cores, and whichever finished last overwrote
    /// the other's work. Measured on a 748-file project: 593 ms of duplicated work with **0 of 748
    /// files served from the cache**, where the same call one moment later takes 6 ms.
    ///
    /// Serializing them makes the second one a cache read instead of a second pass. It waits rather
    /// than being refused, because a refused Validate is a click the user has to repeat, and the
    /// wait is bounded by work that was going to happen anyway.
    ///
    /// Shared across the slots of one project: a rebuild makes a NEW slot, and a lock of its own let the
    /// analysis it starts run beside the one still going on the old slot — two passes over the same files, and
    /// two "Analyzing project" rows. [`Self::open`] hands the previous slot's lock on to its successor.
    sweep: Arc<Mutex<()>>,
    /// Set when a newer slot has replaced this one: the sweep running on it is for a build that no longer
    /// counts, so it stops and its results are dropped, and the newer slot's sweep takes the lock.
    sweep_stop: AtomicBool,
    /// `.java` edits that arrived while the build was still running — the last text of each file.
    ///
    /// The build reads the sources once, at its start, and installs a provider and a reference engine
    /// built from THAT text; a patch landing in between went to the empty placeholder (a no-op) or to
    /// a provider about to be replaced. Typing during a first open, or during *Rebuild index*, was
    /// therefore forgotten until the file was edited again. Held here and replayed once the build is
    /// in place.
    held_patches: Mutex<HashMap<PathBuf, Option<String>>>,
}

impl ProjectSlot {
    /// This project's semantic engine, or `None` while the index is still building.
    ///
    /// The one place the lock is taken. Every query used to open-code the same three lines, and
    /// three lines repeated eleven times is eleven chances for one of them to hold the guard a
    /// little longer than the others — which on a `RwLock` a whole-project rebuild is waiting to
    /// write to is not a style question. Cloning the `Arc` out and dropping the guard immediately
    /// is the invariant; here it is one function, not a habit.
    fn semantics(&self) -> Option<Arc<SemanticEngine>> {
        let guard = self.semantics.read().unwrap_or_else(|p| p.into_inner());
        guard.as_ref().map(Arc::clone)
    }
}

/// Coalescing state for a slot's config-graph rebuild — see [`ProjectSlot::config_rebuild`].
#[derive(Default)]
struct ConfigRebuild {
    /// Bumped on every `.xml` edit: the newest logical version a rebuild must catch up to.
    requested: AtomicU64,
    /// Whether a worker thread is currently active (so a keystroke coalesces into it instead of
    /// spawning a second whole-project rebuild).
    running: AtomicBool,
    /// Cached annotation beans + the Java-edit generation (`patch_counts.total`) they were
    /// computed at. A config-only edit (no Java changed since) reuses these instead of
    /// re-reading + re-decoding every source in the project — the dominant cost of a rebuild.
    beans: Mutex<Option<(u64, Arc<Vec<AnnotationBean>>)>>,
}

/// One file's incremental-validation state. The cache is locked for the length of a run, so validations of the
/// same file queue up in order and each reuses what the one before it learned; `latest` numbers the requests so a
/// live one can tell, once it gets its turn, that a newer one is already waiting.
#[derive(Default)]
struct IncrementalSlot {
    cache: Mutex<bennu_check::prelude::IncrementalCache>,
    latest: std::sync::atomic::AtomicU64,
}

/// Whose validation this is — it decides which cache slot is used and whether the run may be skipped.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ValidateMode {
    /// A caller that wants an answer for exactly the text it sent.
    Editor,
    /// The editor's live request: skipped when a newer one for the file is already waiting.
    EditorLive,
    /// A buffer that exists only to be judged (a suggestion written into it): its own cache slot.
    Scratch,
}

/// The process-wide index service (one per `bennu-be`).
pub struct IndexService {
    slots: Mutex<HashMap<PathBuf, Arc<ProjectSlot>>>,
    /// What a **library's source** says about a type — its parameter names and its Javadoc — per
    /// `(project root, type)`.
    ///
    /// Inlay hints run over the whole buffer on every validation, and a hover fires on every pointer
    /// rest; each would otherwise re-open the archive, re-read the entry and re-parse it. `None` is
    /// memoised as firmly as a hit: "this type has no downloaded source" is the answer for most
    /// types in most projects, and it is the one that must not cost an archive read each time.
    library_facts: Mutex<HashMap<(String, String), Option<Arc<LibraryFacts>>>>,
    /// Per-project include-graph cache (keyed by forward-slashed root) for the form analysis —
    /// avoids re-parsing every JSP on each tab switch. Loaded from disk on first use, refreshed
    /// incrementally, persisted back. Behind an inner `Mutex` so a build holds the lock without
    /// blocking OTHER projects' caches.
    include_caches: Mutex<HashMap<String, Arc<Mutex<IncludeGraphCache>>>>,
    /// Roots that already got a full include-graph freshness pass THIS process run — the first
    /// analysis per root does a full sync (a warm disk cache may be stale after external edits),
    /// subsequent ones only refresh the focus file.
    include_synced: Mutex<HashSet<String>>,
    /// Monotonic per-root **build generation** for SUPERSESSION. Each [`open`](Self::open) bumps the
    /// root's counter and hands the build thread its own gen; a thread that finds a NEWER gen has
    /// started for the same root bails — it stops the (expensive) remaining work AND suppresses its
    /// terminal `ready` event. Without this, a rebuild launched while a prior build is still warming
    /// up lets the OLD thread's stale `ready` close the NEW build's progress card early, leaving the
    /// new warm-up running unnotified ("card done but CPU still at ~70%"). Separate from the on-disk
    /// `g<NNN>` gen dir counter (which is filesystem-collision-safe across process restarts).
    build_gen: Mutex<HashMap<PathBuf, u64>>,
    /// Per-file **out-of-code-block** validation cache (keyed by the FE file path): the diagnostics of
    /// each method / constructor body, so re-validating the live buffer after an edit re-runs only the
    /// body that changed. Threaded through [`IndexService::validate_java`] (the resolved tier); the
    /// whole-project run doesn't use it. Taken out for the duration of a validation and put back after,
    /// so concurrent validations of the SAME file simply fall back to a full run (never a wrong result).
    incremental: Mutex<HashMap<PathBuf, Arc<IncrementalSlot>>>,
    /// Buffer-edit counters that make an incremental cache safe across files: `total` bumps on every
    /// Java `patch_file`, and `per_file[f]` counts f's own patches. A file A's "resolver revision" is
    /// `build_gen[root]` combined with `total − per_file[A]` = the number of edits to OTHER files since
    /// A was last edited — so editing A never invalidates A's own cache (its structure is captured
    /// separately), but editing another file A depends on does.
    patch_counts: Mutex<PatchCounts>,
    /// The reverse channel back to the shell, set from a handler's [`BennuState`] on project open
    /// (bennu is one window per backend, so a single host is stable). Used by the background analysis
    /// warm-up to register itself as a tracked JOB in the shell's registry (→ the bennu Jobs overlay).
    /// `None` until the first open, or in the (unused) in-process path — the warm-up then runs
    /// untracked.
    host: RwLock<Option<Arc<dyn HostCaller>>>,
    /// Per-project pool of opened dependency `-sources.jar`s (keyed by forward-slashed root), for the
    /// decompiled-tab "go to source" — consulted for REAL library source before falling back to a
    /// stub. Built lazily on first library go-to (only the sources jars already on disk), and cleared
    /// after a "Download sources" fetch so the freshly-downloaded jar is picked up without a reindex.
    /// Per root: how many sources jars were on disk when the pool was built, and the pool. The count is
    /// what notices sources downloaded by anything but this window (the IDE, `mvn dependency:sources`,
    /// Gradle) — a pool kept until something *this process* did cleared it never saw them.
    dep_sources: Mutex<HashMap<String, (usize, Arc<Vec<bennu_classpath::prelude::JavaSourceZip>>)>>,
    /// The last event sink a handler brought in, so background work with no request behind it —
    /// the classpath watcher — can still emit. One window per backend, so the latest is the
    /// right one. `None` until the first open.
    sink: RwLock<Option<Arc<dyn EventSink>>>,
}

/// Buffer-edit bookkeeping for [`IndexService::patch_counts`] — see that field.
#[derive(Default)]
struct PatchCounts {
    total: u64,
    per_file: HashMap<PathBuf, u64>,
}

/// Resolve the source encoding label to index a project at `root` in: a per-project config
/// override wins, else the pom's declared `sourceEncoding`, else the config default. Shared by
/// project-open and the fresh-scan handlers (`bennu_class_index` / `bennu_main_classes`) so a
/// legacy tree is decoded identically everywhere.
pub fn resolve_index_encoding(root: &str) -> String {
    encoding_plan(root).default_label().to_string()
}

/// How every file under `root` is decoded for indexing — the project's declared label plus the
/// per-file overrides.
///
/// Resolved once and carried, for two reasons that pull in opposite directions unless you do it
/// this way. Deriving the project label loads the bennu config and parses `pom.xml`, so asking per
/// file is a thousand file opens for one constant answer. But the answer is NOT constant: the
/// interactive read (`bennu_read_file`) honours a per-file override, and for a long time the index
/// did not — so a file the user had reloaded in another encoding was decoded one way for the editor
/// and another for validation. Two texts of different lengths mean every byte offset in that file
/// disagreed, which is a diagnostic on the wrong range, a go-to that lands beside the name, and a
/// rename edit that moves the wrong bytes.
pub fn encoding_plan(root: &str) -> bennu_project::prelude::EncodingPlan {
    let cfg = bennu_core::config::load();
    let project = cfg
        .encoding_overrides
        .get(root)
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| source_encoding_label(Path::new(root), &cfg.default_encoding));
    // Everything else in the map is keyed by FILE — the root's own entry is the project override
    // already folded in above.
    let per_file = cfg
        .encoding_overrides
        .iter()
        .filter(|(k, v)| k.as_str() != root && !v.is_empty())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    bennu_project::prelude::EncodingPlan::new(project, per_file)
}

static SERVICE: OnceLock<IndexService> = OnceLock::new();

impl IndexService {
    /// The global service, created on first use.
    pub fn global() -> &'static IndexService {
        SERVICE.get_or_init(|| IndexService {
            slots: Mutex::new(HashMap::new()),
            library_facts: Mutex::new(HashMap::new()),
            include_caches: Mutex::new(HashMap::new()),
            include_synced: Mutex::new(HashSet::new()),
            build_gen: Mutex::new(HashMap::new()),
            incremental: Mutex::new(HashMap::new()),
            patch_counts: Mutex::new(PatchCounts::default()),
            host: RwLock::new(None),
            dep_sources: Mutex::new(HashMap::new()),
            sink: RwLock::new(None),
        })
    }

    /// The last sink seen, for background work that has no request of its own.
    pub fn sink(&self) -> Option<Arc<dyn EventSink>> {
        self.sink.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Every FULLY-BUILT project, as `(root, jdk version, dependency jars)`.
    ///
    /// Only ready slots: a project mid-build is about to recompute all of this anyway, and
    /// stamping a classpath while it is being resolved would record a half-written answer as
    /// the baseline.
    ///
    /// The root comes back in the form the slot map is **keyed** by, separators and all —
    /// not forward-slashed for looks. The caller's next move is to hand it straight back to
    /// [`reload_changed_classpath`](Self::reload_changed_classpath), and a tidied path would
    /// not find the slot it just came from.
    pub fn classpath_snapshot(&self) -> Vec<(String, String, Vec<String>)> {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots
            .iter()
            .filter(|(_, s)| s.ready.load(Ordering::Relaxed))
            .map(|(root, s)| {
                (
                    root.to_string_lossy().to_string(),
                    s.jdk_version.clone(),
                    s.dep_jars.read().unwrap_or_else(|p| p.into_inner()).clone(),
                )
            })
            .collect()
    }

    /// Rebuild `root`'s index because its **dependency jars changed on disk** — the same
    /// artifacts, rewritten.
    ///
    /// Deliberately NOT [`reindex`](Self::reindex): that one also drops the persisted
    /// dependency-jar list so Maven re-runs, which is right for a user pressing the button
    /// after their classpath came out wrong, and pure waste here. The jar *set* has not
    /// changed — the same paths hold new bytes — so the list is still correct and re-running
    /// Maven would cost seconds to arrive at the answer already in hand.
    ///
    /// The diagnostic cache needs no explicit drop: it is keyed by the classpath epoch, which
    /// is what just changed.
    pub fn reload_changed_classpath(&'static self, root: &str, sink: Arc<dyn EventSink>) {
        let opened_with = {
            let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            slots
                .get(&PathBuf::from(root))
                .map(|s| (s.jdk_version.clone(), s.encoding_label.clone()))
        };
        if let Some((jdk, encoding_label)) = opened_with {
            // The opened `-sources.jar` pool is per-root and holds file handles into jars that
            // have just been replaced — drop it so the next library go-to reopens them.
            self.dep_sources.lock().unwrap_or_else(|p| p.into_inner()).remove(root);
            self.open(root, &jdk, &encoding_label, sink);
        }
    }

    /// Attach (or refresh) the reverse channel back to the shell, so the background analysis warm-up
    /// can register itself as a tracked job. Called from the open / reindex handlers, which hold the
    /// [`BennuState`]. Cheap and idempotent — bennu is one window per backend.
    pub fn set_host(&self, host: Option<Arc<dyn HostCaller>>) {
        *self.host.write().unwrap_or_else(|p| p.into_inner()) = host;
    }

    /// A clone of the reverse channel, if wired. `None` before the first open / in-process.
    fn host(&self) -> Option<Arc<dyn HostCaller>> {
        self.host.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// The include graph for the project at `root`, served from the incremental cache. Cheap on
    /// the common per-tab path: the cache is built once (a full walk on the FIRST call per root
    /// this run, warm-started from disk), then only `focus`'s edges are refreshed on later calls.
    /// `force_full` (the Refresh button) triggers a full freshness pass — the way a newly-added
    /// file or a newly-added parent include is picked up. Returns a snapshot clone (so the
    /// analysis reads files without holding the cache lock).
    pub fn include_graph(&self, root: &str, focus: &str, force_full: bool) -> IncludeGraph {
        let cell = {
            let mut caches = self.include_caches.lock().unwrap();
            caches
                .entry(root.to_string())
                .or_insert_with(|| {
                    // Warm-start from the persisted cache if present, else start cold.
                    Arc::new(Mutex::new(load_include_cache(root).unwrap_or_default()))
                })
                .clone()
        };

        // First analysis for this root this run → force a full sync even off a warm disk cache
        // (the project may have changed externally since it was written).
        let first_this_run = self.include_synced.lock().unwrap().insert(root.to_string());
        let want_full = force_full || first_this_run;

        let mut cache = cell.lock().unwrap();
        let mut changed = false;
        if want_full || cache.is_empty() {
            changed = cache.sync(&jsp_stamps(root));
        } else {
            let (m, s) = file_stamp(Path::new(focus));
            if cache.refresh_file(Path::new(focus), m, s) {
                cache.commit();
                changed = true;
            }
        }
        let graph = cache.graph().clone();
        if changed {
            save_include_cache(root, &cache);
        }
        graph
    }

    /// Kick off (or restart) the index build for `root` at JDK `jdk_version`, decoding sources
    /// in `encoding_label` (the project's Maven `sourceEncoding`), on a background thread.
    /// Returns immediately; the provider goes live when the build finishes. Idempotent per
    /// root — a re-open rebuilds. `sink` is the BE→FE event egress the background build emits
    /// `index-progress` events on.
    pub fn open(
        &'static self,
        root: &str,
        jdk_version: &str,
        encoding_label: &str,
        sink: Arc<dyn EventSink>,
    ) {
        // Pick up a config edited outside the app. The save handler pushes this too, so the toggle
        // is immediate; this is the other way it can have changed.
        refresh_import_census_setting();
        crate::completion_tuning::refresh_completion_tuning_setting();
        crate::flc::refresh_flc_settings();
        // Keep the background-work sink current: the classpath watcher has no request of its
        // own to take one from.
        *self.sink.write().unwrap_or_else(|p| p.into_inner()) = Some(Arc::clone(&sink));
        crate::classpath_watch::ensure_running();

        let root_path = PathBuf::from(root);
        let index_base = index_base_for(root);
        // A fresh generation dir for THIS build so its files are never the ones a prior
        // live provider still has mmapped (Windows os error 1224 on overwrite/truncate).
        let gen = next_gen(&index_base);
        let index_dir = gen_dir(&index_base, gen);
        // The slot this one replaces (a rebuild, a re-open): its sweep must not go on beside the new one's. It is told
        // to stop, and the lock is passed on so the new sweep waits for it to let go rather than racing it.
        let sweep = match self.slots.lock().unwrap_or_else(|p| p.into_inner()).get(&root_path) {
            Some(previous) => {
                previous.sweep_stop.store(true, Ordering::Release);
                Arc::clone(&previous.sweep)
            }
            None => Arc::new(Mutex::new(())),
        };
        let slot = Arc::new(ProjectSlot {
            root: root_path.clone(),
            index_base: index_base.clone(),
            index_dir: RwLock::new(index_dir.clone()),
            jdk_version: jdk_version.to_string(),
            encoding_label: encoding_label.to_string(),
            non_compliant: RwLock::new(Vec::new()),
            simple_names: Mutex::new(BTreeMap::new()),
            imports: RwLock::new(Arc::default()),
            usage: RwLock::new(Arc::default()),
            classes: RwLock::new(Vec::new()),
            provider: RwLock::new(Arc::new(NativeJavaProvider::new())),
            config: RwLock::new(None),
            semantics: RwLock::new(None),
            dep_jars: RwLock::new(Vec::new()),
            resolver_epoch: AtomicU64::new(0),
            types: AtomicUsize::new(0),
            members: AtomicUsize::new(0),
            type_names: AtomicUsize::new(0),
            ready: AtomicBool::new(false),
            provider_stage: AtomicU8::new(stage::BUILDING),
            indexed_hashes: Mutex::new(HashMap::new()),
            config_rebuild: ConfigRebuild::default(),
            sweep,
            sweep_stop: AtomicBool::new(false),
            held_patches: Mutex::new(HashMap::new()),
        });
        self.slots.lock().unwrap_or_else(|p| p.into_inner()).insert(root_path.clone(), slot.clone());

        // A reactor that lists a module the disk no longer has loses every type in it, and the build
        // below cannot say so — it indexes what is there. Checked on every build (a rebuild included)
        // and off this thread, since it reads a pom per module; announced once per episode.
        {
            let root = root.to_string();
            let sink = Arc::clone(&sink);
            std::thread::spawn(move || crate::project_health::announce_missing_modules(&root, &sink));
        }

        // Claim a fresh build generation for this root: a later `open` (a rebuild, or a re-open)
        // bumps it again, and THIS thread bails the moment it sees a newer gen — so a superseded
        // build never burns CPU behind the newer one nor emits a stale terminal `ready`.
        let my_gen = {
            let mut g = self.build_gen.lock().unwrap_or_else(|p| p.into_inner());
            let n = g.entry(root_path.clone()).or_insert(0);
            *n += 1;
            *n
        };

        let svc: &'static IndexService = self;
        let jdk_version = jdk_version.to_string();
        let encoding_label = encoding_label.to_string();
        let root_str = root.to_string();
        // The reverse channel for the analysis warm-up's tracked job (registered inside the thread).
        let host = self.host();
        // Kept outside the build so a panic inside it can still be reported to the user.
        let (panic_slot, panic_sink) = (Arc::clone(&slot), Arc::clone(&sink));
        std::thread::spawn(move || {
            let build = move || {
            // Armed before anything can fail: from here on, every way out of this thread closes the
            // indexing card — the early `return` two lines down included. See [`BuildCard`].
            let mut card = BuildCard {
                svc,
                sink: Arc::clone(&sink),
                root: root_path.clone(),
                root_str: root_str.clone(),
                my_gen,
                closed: false,
                task: Some(Task::start(
                    host.as_ref(),
                    &sink,
                    TaskSpec::new(
                        format!("Indexing {}", root_str.rsplit(['/', '\\']).next().unwrap_or(&root_str)),
                        root_str.as_str(),
                    )
                    .category("system")
                    .system(),
                )),
            };
            // The CPU budget for every background sweep this build sets off — the parse, and the
            // reference walk that follows it — and the directories the walk refuses to enter. Both
            // read here rather than once at startup so a change in Settings applies to the next
            // index instead of to the next launch, and both set before the first sweep because
            // `read_java_sources` is already one.
            let cfg = bennu_core::config::load();
            bennu_intel::prelude::set_background_workers(cfg.index_threads);
            bennu_intel::prelude::set_excluded_dirs(cfg.excluded_dirs.clone());
            if let Err(e) = std::fs::create_dir_all(&index_dir) {
                eprintln!("bennu-be: index dir {}: {e}", index_dir.display());
                report_build_failure(&slot, &sink, &format!("its index directory could not be created ({e})"));
                return;
            }

            // ── phase "project": read every `.java` ONCE, then build + persist the symbol
            // index (parsing in parallel). The sources are shared with the semantic engine
            // below — no second disk pass, and the class navigator + type map fall out of
            // the same parse (no separate whole-project scan).
            emit_progress(&sink, &root_str, "project", "start");
            let ProjectSources { sources, non_compliant } =
                read_java_sources(&root_path, &encoding_plan(&root_str));
            // Record the files that weren't valid in the declared encoding (recovered, not
            // dropped) for the encoding report — visible, never a silent skip.
            if !non_compliant.is_empty() {
                eprintln!(
                    "bennu-be: {} source file(s) not valid in declared encoding {} for {}",
                    non_compliant.len(),
                    encoding_label,
                    root_path.display()
                );
            }
            *slot.non_compliant.write().unwrap_or_else(|p| p.into_inner()) =
                non_compliant.iter().map(encoding_issue_of).collect();
            // What the index is about to be built from — the baseline every later "has this file
            // changed behind our back?" check compares against. See `ProjectSlot::indexed_hashes`.
            //
            // Hashed ONCE, in parallel, and shared with the warm-up stamp below: the same FNV pass over
            // every byte of the project used to run serially three times in this thread.
            let source_hashes = hash_sources(&sources);
            record_indexed_hashes(&slot, &source_hashes);
            // One copy of the text for every consumer that outlives this statement (the config thread
            // below), instead of a clone of the whole project's source for it.
            let sources = Arc::new(sources);
            let built = build_project_index_from_sources(&sources, &index_dir);
            if let Err(e) = built.builder.persist() {
                // A persist failure is logged ONCE and the build thread exits cleanly,
                // leaving the previous good provider (on the prior slot/gen) in place — no
                // retry loop, no corrupted slot.
                eprintln!("bennu-be: index persist failed: {e}");
                report_build_failure(&slot, &sink, &format!("the symbol index could not be written ({e})"));
                emit_progress(&sink, &root_str, "project", "end");
                return;
            }
            let (types, members) = (built.type_count, built.member_count);
            slot.types.store(types, Ordering::Relaxed);
            slot.members.store(members, Ordering::Relaxed);
            // Cache the class navigator entries (Go-to-Class is instant after this).
            *slot.classes.write().unwrap_or_else(|p| p.into_inner()) =
                built.classes.iter().map(class_entry_of).collect();
            // Seed the project's own simple names for the resolver.
            let simple = built.type_map;
            let pairs: Vec<(String, String)> =
                simple.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            *slot.simple_names.lock().unwrap_or_else(|p| p.into_inner()) = simple;
            let census = Arc::new(built.imports);
            *slot.imports.write().unwrap_or_else(|p| p.into_inner()) = Arc::clone(&census);
            let usage = Arc::new(built.usage);
            *slot.usage.write().unwrap_or_else(|p| p.into_inner()) = Arc::clone(&usage);
            eprintln!(
                "bennu-be: index built for {} ({types} types, {members} members)",
                root_path.display()
            );
            emit_progress(&sink, &root_str, "project", "end");
            card.say(&format!("Symbol index built: {types} types, {members} members."));

            // A newer build (a rebuild / re-open) already superseded this one → stop NOW: skip the
            // Maven resolve, the provider build, the O(N) reference walk, and the warm-up entirely,
            // so a stale thread never burns CPU behind the newer build nor emits the terminal `ready`
            // that would close the new build's progress card early.
            if svc.superseded(&root_path, my_gen) {
                eprintln!(
                    "bennu-be: build gen {my_gen} for {} superseded — bailing after project phase",
                    root_path.display()
                );
                return;
            }

            // ── stage 1 of the provider: JDK + project, with NO dependency tier.
            //
            // Everything below this point used to queue behind the Maven resolve, because the
            // provider was built once, from its result. That put go-to-declaration, hover and
            // find-usages — none of which need a dependency jar — behind a child process that can
            // take minutes on a first resolve and used to be able to hang for ever. The symptom was
            // navigation silently not working while the class list kept answering, because the class
            // list is filled in the phase ABOVE this one.
            //
            // So the cheap half goes in now, and the dependency tier is resolved on its own thread
            // and swapped in when it lands (stage 2). The cost of building the provider twice is one
            // extra enumeration of the JDK class names; what it buys is navigation in seconds
            // instead of navigation when Maven feels like finishing.
            match NativeJavaProvider::for_project(
                &index_dir,
                &jdk_version,
                &pairs,
                jdk_index_path(&jdk_version),
                None,
            )
            .map(|p| p.with_imports(Arc::clone(&census)).with_usage(Arc::clone(&usage)))
            {
                Ok(p) => {
                    slot.type_names.store(p.class_name_count(), Ordering::Relaxed);
                    *slot.provider.write().unwrap_or_else(|p| p.into_inner()) = Arc::new(p);
                    slot.resolver_epoch.fetch_add(1, Ordering::Relaxed);
                    slot.provider_stage.store(stage::PROJECT, Ordering::Relaxed);
                    eprintln!(
                        "bennu-be: provider live (JDK + project) for {} — dependency tier resolving",
                        root_path.display()
                    );
                }
                Err(e) => {
                    eprintln!("bennu-be: JDK-only provider build failed ({}): {e}", root_path.display());
                    // Told, not only logged: without this provider the project keeps the empty
                    // placeholder, and every semantic check quietly reports nothing. The dependency
                    // stage may still build one from scratch, in which case the stage moves on.
                    report_build_failure(
                        &slot,
                        &sink,
                        &format!("the JDK {jdk_version} + project resolver could not be built ({e})"),
                    );
                }
            }

            // ── stage 2, on its own thread: resolve the dependency jars and rebuild the provider
            // with them. Everything the main thread does from here on (the config graph, the O(N)
            // reference walk, the semantic engine) uses the JDK-only view, which is what it asked
            // for anyway — see `build_rename_engine`, which deliberately drops the dependency tier
            // from the walk.
            let dep_handle = {
                let root_path = root_path.clone();
                let index_dir = index_dir.clone();
                let jdk_version = jdk_version.clone();
                let pairs = pairs.clone();
                let slot = slot.clone();
                let sink = sink.clone();
                let root_str = root_str.clone();
                let host = host.clone();
                std::thread::spawn(move || {
                    build_dependency_tier(
                        &slot,
                        &root_path,
                        &index_dir,
                        &jdk_version,
                        &pairs,
                        &sink,
                        host.as_ref(),
                        &root_str,
                    );
                })
            };

            // The config-graph phase is independent of the semantic engine, so overlap them:
            // config on its own thread while the semantic engine's O(N) reference walk runs
            // here. Both are non-fatal.
            let config_handle = {
                let root_path = root_path.clone();
                let index_dir = index_dir.clone();
                let slot = slot.clone();
                let sink = sink.clone();
                let root_str = root_str.clone();
                // Share the already-read `.java` sources with the config build so the
                // annotation-bean collection reuses them (no third disk walk). Shared, not copied:
                // the rename-engine build below also borrows `sources` concurrently.
                let sources = Arc::clone(&sources);
                std::thread::spawn(move || {
                    build_config_graph(&slot, &root_path, &index_dir, &sources, &sink, &root_str);
                })
            };

            // ── phase "references": whole-project reference index + resolver + source sets
            // for find-usages / rename. Reuses the already-read `sources` (shares text with
            // the symbol build — no second disk read). The O(N) walk runs here so
            // `bennu_rename_plan` is cheap. Non-fatal.
            emit_progress(&sink, &root_str, "references", "start");
            build_rename_engine(&slot, &root_path, &index_dir, &jdk_version, &pairs, &sources, &sink, &root_str);
            emit_progress(&sink, &root_str, "references", "end");

            // A panic on either thread used to vanish into the ignored join result: the config graph
            // or the dependency tier simply never arrived, with nothing anywhere saying why.
            if config_handle.join().is_err() {
                notify(&sink, "Config graph not built", "Building the Struts/Spring config graph crashed — see the backend log. Config navigation and checks are off until the project is re-indexed.", "warning");
            }
            // The dependency tier is the last thing outstanding. Joining here (rather than not at
            // all) keeps `ready` meaning what it says — completion over library types is part of
            // being ready — while everything a reader touches has been live since the walk landed.
            if dep_handle.join().is_err() {
                notify(&sink, "Dependency index not built", "Resolving the dependency tier crashed — see the backend log. Library types will read as unresolved until the project is re-indexed.", "warning");
            }
            // Whichever of the two threads finished second installs the full-classpath policy on the
            // engine: the walk may have landed before the jars did, in which case the engine is
            // holding a provisional policy and rename / safe delete are refusing until now.
            install_full_policy(&slot);

            // Everything for this gen is now swapped in (provider + rename + config all
            // point at `index_dir`). Best-effort GC of older gens: the previous gen's
            // files are only deletable once their provider/rename `Arc`s have dropped; a
            // still-mapped dir is left for the next open's GC (non-fatal on Windows).
            gc_old_gens(&index_base, gen);

            // A rebuild landed during the reference walk → this gen is stale; the newer build owns
            // the progress card and will emit its own `ready`. Bail before marking ready.
            if svc.superseded(&root_path, my_gen) {
                eprintln!(
                    "bennu-be: build gen {my_gen} for {} superseded — bailing before ready",
                    root_path.display()
                );
                return;
            }

            // Index + engines are swapped in and completion / navigation are ALREADY live → mark the
            // project READY NOW, BEFORE the (minutes-long on a big project) whole-project validation
            // warm-up. The editor must be usable immediately; project-wide validation is a background
            // citizen that catches up after, exactly like IntelliJ's daemon (editor first, analysis
            // streams in). Gating `ready` on the warm-up made a 1.3k-file project feel like a 2-minute
            // boot for zero interactive benefit — completion / go-to don't depend on it, and per-file
            // diagnostics on open are served from (or lazily fill) the same cache regardless.
            slot.ready.store(true, Ordering::Relaxed);
            // What was typed while this build ran is laid back on top of it — see `held_patches`.
            // After `ready`, so the replay is not held again.
            let held: Vec<(PathBuf, Option<String>)> =
                std::mem::take(&mut *slot.held_patches.lock().unwrap_or_else(|p| p.into_inner())).into_iter().collect();
            if !held.is_empty() {
                eprintln!("bennu-be: replaying {} edit(s) made while {} was indexing", held.len(), root_path.display());
                let batch: Vec<(PathBuf, Option<&str>)> = held.iter().map(|(p, t)| (p.clone(), t.as_deref())).collect();
                svc.patch_java_files(&slot, &batch);
            }
            emit_progress(&sink, &root_str, "ready", "end");
            card.closed();

            // Whole-project VALIDATION warm-up (opt-in `validate_on_open`, default on) — now a pure
            // BACKGROUND pass AFTER `ready`, on this same build thread. It pre-fills the persisted
            // diagnostic cache (so opening a file + the explicit "Validate" are instant) and warms the
            // persistent JDK / dependency member cache as a side effect. Skipped when the project is
            // byte-for-byte unchanged since the last warm-up (the persisted cache is still valid) or
            // when a rebuild has already superseded this gen. Cancellable: a rebuild bumps the gen and
            // this thread stops. Leaves ~2 cores free. The `validation` progress phase is still emitted
            // but is harmless — the FE has already latched `ready` and drops non-`ready` events — and
            // is the hook for a future non-blocking "analyzing project…" chip.
            if bennu_core::config::load().validate_on_open
                && !svc.superseded(&root_path, my_gen)
                && !svc.warmup_up_to_date(&root_str, &source_hashes)
            {
                // Track the warm-up as a JOB in the shell registry so it shows in the bennu Jobs
                // overlay (a background citizen, self-purged shortly after it completes). `None` when
                // no reverse channel is wired — the warm-up still runs, just untracked.
                let task = analysis_task(host.as_ref(), &sink, &root_str);
                emit_progress(&sink, &root_str, "validation", "start");
                warm_up_validation_cache(&root_str, &sources, &task, &sink);
                // Only stamp "up to date" when this gen is still current — a warm-up superseded
                // mid-run must not record a marker the winning build would trust and then skip its
                // own warm-up over possibly-different sources.
                // Nor one the person cancelled: a pass that stopped part-way has not warmed everything.
                let cancelled = task.is_cancelled();
                if !svc.superseded(&root_path, my_gen) && !cancelled {
                    svc.record_warmup_stamp(&root_str, &source_hashes);
                }
                emit_progress(&sink, &root_str, "validation", "end");
                if svc.superseded(&root_path, my_gen) {
                    task.line("Stopped: the index was rebuilt, and the analysis of the new one takes over.");
                }
                // Ends as cancelled when the person cancelled it: the task knows.
                task.ok();
            }

            // Diagnostic (idle-CPU investigation): confirms the build thread reaches its end and
            // exits. If bennu-be still burns CPU after this line logs, the spinner is NOT this thread.
            eprintln!("bennu-be: index build thread exiting for {}", root_path.display());
            };
            // A panic in the build (a damaged cache, an odd source file) used to end this thread in
            // silence: the card closed, but the user was never told the project had no index. The
            // panic hook has already logged the stack by the time we get here.
            if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(build)) {
                report_build_failure(
                    &panic_slot,
                    &panic_sink,
                    &format!("the build crashed ({}) — try Rebuild index", panic_message(panic.as_ref())),
                );
            }
        });
    }

    /// Whether a NEWER build has been started for `root` since the caller's build began (`my_gen`) —
    /// the bail signal for a superseded build thread. Bailing stops the remaining (expensive) work
    /// and, crucially, suppresses the terminal `ready` event, so an old thread finishing after a
    /// rebuild can't close the new build's progress card (leaving its warm-up running unnotified).
    ///
    /// A root with **no** generation counts as superseded too. The only way to lose one is for the
    /// project to have been closed ([`IndexService::forget`]) while its build was still running, and
    /// a build that carried on after that would hold the whole slot alive until it finished — the
    /// memory the close was meant to give back — and then announce `ready` for a project nobody has
    /// open.
    fn superseded(&self, root: &Path, my_gen: u64) -> bool {
        self.build_gen
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(root)
            .is_none_or(|&g| g != my_gen)
    }

    /// Rebuild the index for an already-open project (by root), detecting its JDK level and
    /// encoding again. Errs when no slot owns `root` — a rebuild of a project that is not open
    /// does nothing, and saying nothing about it is how a "Rebuild" that never ran looks like one
    /// that found nothing to fix. Returns immediately; the rebuild runs on the same background
    /// thread `open` uses.
    pub fn reindex(&'static self, root: &str, sink: Arc<dyn EventSink>) -> Result<(), String> {
        if self.rebuild(root, sink, Rebuild::Distrust) {
            Ok(())
        } else {
            Err(format!("{root} is not an open project — open it before rebuilding its index"))
        }
    }

    /// Re-index after a successful compile — the sources are re-read, and **nothing remembered
    /// about the project is thrown away**.
    ///
    /// A compile and a manual rebuild used to share [`Self::reindex`], and it is the right call for
    /// only one of them. The button means "I no longer trust what you know", so it drops every
    /// cache, the dependency jar list included, and Maven runs again. A compile means
    /// "`target/classes` moved": no pom changed, the jar list is keyed on pom mtimes and is still
    /// true, and the incremental caches exist precisely so an unchanged file is not walked twice.
    /// Sharing the entry point made every ordinary build re-resolve the whole dependency tree —
    /// seconds of Maven per launch, on the path whose entire design is not to pay Maven when it
    /// does not have to.
    pub fn refresh_after_compile(&'static self, root: &str, sink: Arc<dyn EventSink>) {
        // What a compile can change under an index that is already right is its OUTPUT: sources an
        // annotation processor writes (`target/generated-sources`), and — only when it also moved a
        // dependency jar — what is resolved against the classpath. Re-reading every file of the
        // project to find that out was the whole cost of an ordinary build.
        if self.sync_after_compile(root, &sink) {
            return;
        }
        // A compile of a project with no index (a Cargo root, a member never activated) has nothing
        // to refresh, and that is not worth reporting.
        let _ = self.rebuild(root, sink, Rebuild::Refresh);
    }

    /// The incremental half of [`refresh_after_compile`](Self::refresh_after_compile): compare the
    /// project's sources with what the index holds, by content, and patch only what differs. `true`
    /// when that was enough.
    ///
    /// Not enough — and so left to the full refresh — when the project is still building (the build
    /// reads the disk itself, and may have read a file before the change), and when a dependency jar
    /// moved: the library tier is resolved against the classpath, which a source patch does not
    /// touch.
    fn sync_after_compile(&self, root: &str, sink: &Arc<dyn EventSink>) -> bool {
        let Some(slot) = self.slots.lock().unwrap_or_else(|p| p.into_inner()).get(&PathBuf::from(root)).cloned() else {
            return false;
        };
        if !slot.ready.load(Ordering::Relaxed) {
            return false;
        }
        let jars = slot.dep_jars.read().unwrap_or_else(|p| p.into_inner()).clone();
        if crate::classpath_watch::jars_moved(root, &slot.jdk_version, &jars) {
            return false;
        }
        let outcome = self.sync_slot_from_disk(&slot, vec![PathBuf::from(root)]);
        if !outcome.deferred.is_empty() {
            return false;
        }
        // Editors keep what they asked of the index until told it moved; a patched file is a move.
        if outcome.patched > 0 {
            emit_progress(sink, root, "ready", "end");
        }
        true
    }

    /// The one reopen both entry points above go through; `how` is the only thing they differ in.
    /// `false` when no slot owns `root`, so there was nothing to rebuild.
    fn rebuild(&'static self, root: &str, sink: Arc<dyn EventSink>, how: Rebuild) -> bool {
        let opened_with = {
            let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            slots
                .get(&PathBuf::from(root))
                .map(|s| (s.jdk_version.clone(), s.encoding_label.clone()))
        };
        let Some((mut jdk, mut encoding_label)) = opened_with else { return false };
        if how == Rebuild::Distrust {
            // The level and the encoding are read from the poms, and the poms are exactly what a
            // user who reaches for this button may have just changed — a module renamed, a
            // `maven.compiler.release` bumped. Reusing what the slot was opened with rebuilt the
            // index at the old answer until the project was closed and opened again.
            jdk = crate::project::detect_index_jdk(root);
            encoding_label = resolve_index_encoding(root);
            // A manual rebuild is authoritative: drop the incremental reference cache so the
            // reopen re-walks every file from scratch (not just the changed ones), the
            // diagnostic cache so a fresh full validation runs, and the persisted dependency
            // jar LIST so Maven is re-run. That last one is the point of the button for a user
            // whose library types aren't resolving: the list is keyed on pom mtimes, so without
            // dropping it here a rebuild would faithfully re-serve the same wrong classpath
            // forever.
            let base = index_base_for(root);
            bennu_intel::prelude::clear_ref_cache(&bennu_intel::prelude::ref_cache_path(&base));
            bennu_intel::prelude::clear_diag_cache(&bennu_intel::prelude::diag_cache_path(&base));
            crate::dep_classpath::clear_list_cache(Path::new(root));
            // The jar pool opened for "Go to source" and the facts read out of library classes were
            // both derived from the jar list just dropped — kept, they would answer for the old one.
            self.refresh_dep_sources(root);
            self.forget_library_facts(root);
        }
        self.open(root, &jdk, &encoding_label, sink);
        true
    }

    /// The cached "Go to Class" navigator entries for the project rooted at `root`, or
    /// `None` when no slot owns `root` or its build hasn't captured them yet (the caller
    /// then falls back to a fresh scan). Instant after the first index — no re-parse.
    pub fn class_index(&self, root: &str) -> Option<Vec<ClassEntry>> {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        let slot = slots.get(&PathBuf::from(root))?;
        let cache = slot.classes.read().unwrap_or_else(|p| p.into_inner());
        if cache.is_empty() {
            return None; // build not landed yet → let the caller do a fresh scan
        }
        Some(cache.clone())
    }

    /// Every declared project type across ALL open projects (each slot's class-navigator cache),
    /// concatenated. Used by cross-file resolution (JSP → action class chain) so an action class
    /// indexed under a DIFFERENT open project/module than the JSP it's referenced from still resolves
    /// — the JSP (webapp) and the action (a Java module) can live under separate roots. Empty until a
    /// build lands.
    pub fn all_project_classes(&self) -> Vec<ClassEntry> {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        let mut out = Vec::new();
        for slot in slots.values() {
            // A hidden copy's classes would show up twice in the user's own searches.
            if crate::hidden_projects::is_hidden(&slot.root.to_string_lossy()) {
                continue;
            }
            out.extend(slot.classes.read().unwrap_or_else(|p| p.into_inner()).iter().cloned());
        }
        out
    }

    /// Delete the index files kept on disk for `root`: an isolated copy's index has no reason to outlive it.
    pub fn discard_index_files(&self, root: &str) {
        let _ = std::fs::remove_dir_all(index_base_for(root));
    }

    /// The source files that weren't valid in the project's declared encoding (recovered +
    /// indexed, but flagged) for the project rooted at `root`. Empty when no slot owns `root`,
    /// the build hasn't landed, or every file was compliant. Served by `bennu_encoding_report`.
    pub fn encoding_issues(&self, root: &str) -> Vec<EncodingIssue> {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        let Some(slot) = slots.get(&PathBuf::from(root)) else {
            return Vec::new();
        };
        // Bind to a local so the RwLockReadGuard temporary drops here (`;`), before `slots`
        // does — otherwise the guard would outlive the borrow it holds into `slots`.
        let issues = slot.non_compliant.read().unwrap_or_else(|p| p.into_inner()).clone();
        issues
    }

    /// How the JDK resolved for the project at `root` — the exact-vs-fallback / none status
    /// the FE surfaces as a titlebar warning or a Problems entry. `None` when no slot owns
    /// `root`. The FS probe runs AFTER the slots lock is released (never holds it across IO).
    pub fn jdk_report(&self, root: &str) -> Option<JdkStatus> {
        let jdk_version = {
            let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            slots.get(&PathBuf::from(root)).map(|s| s.jdk_version.clone())
        }?;
        Some(jdk_status_of(bennu_classpath::prelude::jdk_status(&jdk_version)))
    }

    /// The Java language level the project at `root` was opened with — its explicit override,
    /// else what its pom declares, else the target stack's JDK 8 (the resolution in
    /// [`bennu_project::jdk::detect`], performed once at open time). `None` when no slot owns
    /// `root`.
    ///
    /// This is the single answer to "which Java is this project": the index, the titlebar badge
    /// and the build/test shell-out all read it here, so a project cannot be analysed at one
    /// level and compiled at another.
    /// The level of the module `file` belongs to — see [`module_jdk`]. `None` when no project owns
    /// the file, or when no pom above it declares a level (the project's own answer stands).
    pub fn module_jdk_of(&self, file: &str) -> Option<ModuleJdk> {
        let slot = self.slot_for_file(file)?;
        module_jdk(&slot.root, Path::new(file))
    }

    pub fn jdk_version_of(&self, root: &str) -> Option<String> {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        let v = slots.get(&PathBuf::from(root)).map(|s| s.jdk_version.clone());
        v
    }

    /// Serve completion at `file`:`offset` from the owning project's provider (matched
    /// by longest root prefix). Returns `[]` when no project owns the file, or its
    /// index is still building.
    ///
    /// `case` is the editor's "match case" setting, which travels with the REQUEST rather than
    /// being read from config here: it is a property of the popup that is open, the editor already
    /// holds it, and a second reader of the same setting is a second thing to keep in step.
    pub fn completion(
        &self,
        file: &str,
        offset: usize,
        source: Option<&str>,
        case: MatchCase,
    ) -> Vec<CompletionItem> {
        if !understands(file) {
            return Vec::new();
        }
        let Some(slot) = self.slot_for_file(file) else {
            return Vec::new();
        };
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        let _module = in_module_of(file);
        let prep = crate::perf::phase("completion", "level+naming");
        let level = level_of_file(&slot, file);
        let naming = crate::naming::declared_convention(file, bennu_naming::prelude::Target::Local);
        let style = crate::templates_facts::java_style_of_file(file);
        drop(prep);
        let at = Position { file: file.to_string(), offset };
        let provider_phase = crate::perf::phase_with("completion", "provider", || file.to_string());
        let mut items = provider
            .complete_at(
                &at,
                source,
                CompletionOptions { census: import_census_enabled(), case, level, naming, style },
            )
            .unwrap_or_default();
        drop(provider_phase);
        // the arguments this project always passes at this place (`.filter(Boolean.FALSE::equals)`) lead the list
        if let Some(src) = source {
            let _t = crate::perf::phase("completion", "habits+created+choices+rank");
            crate::flc_habits::popup_rows(file, src, offset, case, &mut items);
            // the type this project creates under the name being declared heads the list after `new`
            crate::flc_created::lift(src, offset, &mut items, &|widened, at_offset| {
                let naming = crate::naming::declared_convention(file, bennu_naming::prelude::Target::Local);
                provider
                    .complete_at(
                        &Position { file: file.to_string(), offset: at_offset },
                        Some(widened),
                        CompletionOptions { census: import_census_enabled(), case, level, naming, style },
                    )
                    .unwrap_or_default()
            });
            // what you picked most often in this place comes next, below a habit that leads
            crate::flc_choices::lift(file, src, offset, &mut items);
            // at a call argument the rows are reordered by the offline-fitted ranker (`flc_rank`), behind the same switch
            crate::flc_rank::rerank(self, file, src, offset, case, &mut items);
        }
        items
    }

    /// The postfix site at `offset` in a Java buffer — the expression before the dot, typed on the resolver
    /// completion runs on — with the level of the file's module. What the user's postfix templates are offered
    /// by, beside the built-ins the provider offers from the same site.
    ///
    /// `None` for a file that is not Java, one no project owns, an index still building, and a caret that is
    /// not after `expression.name` — each of which means "offer nothing".
    pub fn postfix_site(&self, file: &str, source: &str, offset: usize) -> Option<PostfixAt> {
        let java = Path::new(file).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("java"));
        if !java {
            return None;
        }
        let slot = self.slot_for_file(file)?;
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        let resolver = provider.shared_resolver()?;
        let naming = crate::naming::declared_convention(file, bennu_naming::prelude::Target::Local);
        let site = bennu_intel::prelude::postfix_site(source, offset, &*resolver, naming)?;
        let level = level_of_file(&slot, file).unwrap_or(bennu_intel::prelude::POSTFIX_LEGACY_LEVEL);
        Some(PostfixAt { site, resolver, level })
    }

    /// Every method the class enclosing `offset` in `source` could override — the
    /// "Implement / override methods" list.
    ///
    /// Runs on the project's FULL resolver (the one completion uses), because most of what a class
    /// overrides comes from outside the project: a servlet's `doGet`, an `AbstractList`, an
    /// interface from a jar. The project-only resolver the semantic engine carries would answer for
    /// a project supertype and go silent on every library one.
    ///
    /// `[]` when no project owns the file, the index is still building, or the caret is not inside
    /// a class — all benign.
    pub fn overridable_at(
        &self,
        file: &str,
        source: &str,
        offset: usize,
    ) -> Vec<bennu_query::prelude::Overridable> {
        if !understands(file) {
            return Vec::new();
        }
        let Some(slot) = self.slot_for_file(file) else {
            return Vec::new();
        };
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        let Some(resolver) = provider.shared_resolver() else {
            return Vec::new();
        };
        bennu_query::prelude::overridable_at(source, offset, &*resolver)
    }

    /// The resolver the caret-driven queries run on — the project's FULL one, the same completion
    /// uses. Factored out because three of them want exactly this and each was opening the slot,
    /// cloning the provider and unwrapping the resolver by hand.
    ///
    /// `None` when no project owns the file, the file is not one Bennu understands, or the index is
    /// still building — each of which means the caller answers "nothing", not "error".
    pub fn caret_resolver_for(&self, file: &str) -> Option<Arc<dyn bennu_java::prelude::TypeResolver + Send + Sync>> {
        if !understands(file) {
            return None;
        }
        let slot = self.slot_for_file(file)?;
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        provider.shared_resolver()
    }

    /// The ghost accessor at the caret of an interface that mirrors a class — the getter of the
    /// next field the class declares (see `bennu_intel::interface_getters`). `None` for every other
    /// caret, and while the index is still building.
    pub fn interface_getter_hint(&self, file: &str, source: &str, offset: usize) -> Option<bennu_intel::prelude::AccessorHint> {
        if !understands(file) {
            return None;
        }
        let engine = self.slot_for_file(file)?.semantics()?;
        bennu_intel::prelude::next_getter_hint(source, offset, |site| engine.interface_getter_candidates(site))
    }

    /// The signature of the call the caret is inside — the parameter-hint strip.
    ///
    /// `None` for every uncertainty (see [`bennu_query::prelude::signature_at`]): the strip not
    /// appearing is the right answer to "I cannot tell which method this is".
    pub fn signature_at(
        &self,
        file: &str,
        source: &str,
        offset: usize,
    ) -> Option<bennu_query::prelude::SignatureHelp> {
        let resolver = self.caret_resolver_for(file)?;
        bennu_query::prelude::signature_at(source, offset, &*resolver)
    }

    /// Every inlay hint for `source` — parameter names at call sites, inferred `var` types.
    pub fn inlay_hints(&self, file: &str, source: &str) -> Vec<bennu_query::prelude::InlayHint> {
        let Some(resolver) = self.caret_resolver_for(file) else {
            return Vec::new();
        };
        // Library parameter names, from the library's own source when it is on disk — the
        // `-sources.jar` behind "Download sources", or the JDK's `src.zip`. Absent, the hints are
        // exactly what they were: the project's own names and nothing else.
        let names = self.slot_for_file(file).map(|slot| SourceParamNames {
            svc: self,
            root: norm_path(&slot.root),
            provider: { Arc::clone(&slot.provider.read().unwrap_or_else(|p| p.into_inner())) },
        });
        bennu_query::prelude::inlay_hints_with(
            source,
            &*resolver,
            names.as_ref().map(|n| n as &dyn bennu_query::prelude::LibraryParamNames),
        )
    }

    /// What a library type's source says — parameter names and Javadoc — memoised per
    /// `(root, type)`, negatives included. See [`LibraryFacts`].
    ///
    /// `None` when the type has no **real** source: a decompiled stub is not one. Its `arg0` is the
    /// decompiler's invention and it carries no comments at all, so answering from it would put a
    /// made-up parameter name in a hint and an empty card behind a tooltip.
    fn source_facts(
        &self,
        provider: &NativeJavaProvider,
        root: &str,
        binary: &str,
    ) -> Option<Arc<LibraryFacts>> {
        let key = (root.to_string(), binary.to_string());
        if let Some(hit) = {
            let g = self.library_facts.lock().unwrap_or_else(|p| p.into_inner());
            g.get(&key).cloned()
        } {
            return hit;
        }
        let parsed = self
            .serve_source_view(provider, root, binary)
            .filter(|(_, _, is_stub)| !is_stub)
            .map(|(text, _, _)| {
                Arc::new(LibraryFacts {
                    params: param_names_in(&text),
                    docs: bennu_java::prelude::javadoc_declarations(&text),
                })
            });
        self.library_facts
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(key, parsed.clone());
        parsed
    }

    /// Drop the parsed library-source facts for `root`.
    ///
    /// Called when a `-sources.jar` lands: until then every type in that artifact answered "no
    /// source", and the memo would keep saying so for the rest of the session.
    pub fn forget_library_facts(&self, root: &str) {
        let mut g = self.library_facts.lock().unwrap_or_else(|p| p.into_inner());
        g.retain(|(r, _), _| r != root);
    }

    /// Release everything this service holds for `root` — the project was closed.
    ///
    /// Before this existed the slot map was only ever inserted into, so every project opened in a
    /// session stayed loaded until the backend exited: its sources as text, its reference index with
    /// a preview line per use site, its decoded classpath, its mapped symbol index. Switching between
    /// three large projects held all three, which is how a backend ends up reporting more than a
    /// gigabyte while showing one.
    ///
    /// The build generation is **removed**, not bumped: [`Self::superseded`] reads a missing one as
    /// superseded, so a build still running for this root stops at its next check instead of keeping
    /// the slot alive to the end and announcing `ready` for a project nobody has open.
    ///
    /// Maps keyed by file rather than by root are filtered by prefix. Nothing here touches disk: the
    /// index generations and the include cache stay where they are.
    pub fn forget(&self, root: &str) {
        let root_path = PathBuf::from(root);
        let slot = self.slots.lock().unwrap_or_else(|p| p.into_inner()).remove(&root_path);
        self.build_gen.lock().unwrap_or_else(|p| p.into_inner()).remove(&root_path);
        self.include_caches.lock().unwrap_or_else(|p| p.into_inner()).remove(root);
        self.include_synced.lock().unwrap_or_else(|p| p.into_inner()).remove(root);
        self.dep_sources.lock().unwrap_or_else(|p| p.into_inner()).remove(root);
        self.forget_library_facts(root);
        self.incremental
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|file, _| !file.starts_with(&root_path));
        self.patch_counts
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .per_file
            .retain(|file, _| !file.starts_with(&root_path));
        // Dropped last and outside every lock: this is usually the final `Arc` of the slot, and with
        // it go the provider, the reference index and the memory maps — seconds of deallocation on a
        // large project, which must not happen while holding a map another request is waiting on.
        drop(slot);
    }

    /// What this service holds, per open project and once for the process — its part of the
    /// backend's `__memory` answer.
    ///
    /// The slots are cloned out of the map and the lock released before anything is walked: the
    /// estimates take each engine's own read lock, and holding the slot map across that would stall
    /// every project's requests behind one breakdown.
    pub fn memory_report(&self) -> Vec<arbor_be::prelude::MemoryItem> {
        fn item(scope: &str, e: bennu_intel::prelude::MemoryEstimate, mapped: bool) -> arbor_be::prelude::MemoryItem {
            arbor_be::prelude::MemoryItem {
                scope: scope.to_string(),
                label: e.label.to_string(),
                bytes: e.bytes,
                count: e.count,
                exact: e.exact,
                mapped,
            }
        }
        use bennu_intel::prelude::MemoryEstimate;

        let slots: Vec<Arc<ProjectSlot>> =
            self.slots.lock().unwrap_or_else(|p| p.into_inner()).values().cloned().collect();
        let mut items = Vec::new();
        for slot in slots {
            let scope = slot.root.to_string_lossy().replace('\\', "/");
            let provider = Arc::clone(&*slot.provider.read().unwrap_or_else(|p| p.into_inner()));
            let semantics = slot.semantics.read().unwrap_or_else(|p| p.into_inner()).clone();
            items.extend(provider.memory_estimate().into_iter().map(|e| item(&scope, e, false)));
            if let Some(engine) = &semantics {
                items.extend(engine.memory_estimate().into_iter().map(|e| item(&scope, e, false)));
            }
            {
                let classes = slot.classes.read().unwrap_or_else(|p| p.into_inner());
                // Slots by the element type, not `size_of_val` of the vector — that is its 24-byte
                // header, and the first version of this reported every project's list as nearly empty.
                fn slots<T>(list: &[T], capacity: usize) -> usize {
                    let _ = list;
                    capacity * std::mem::size_of::<T>()
                }
                let bytes = slots(&classes[..], classes.capacity())
                    + classes.iter().map(|c| c.fqcn.capacity() + c.simple.capacity() + c.file.capacity() + c.kind.capacity()).sum::<usize>();
                items.push(item(&scope, MemoryEstimate::sized("Go to Class list", classes.len(), bytes), false));
            }
            let hashes = slot.indexed_hashes.lock().unwrap_or_else(|p| p.into_inner()).len();
            items.push(item(&scope, MemoryEstimate::counted("Files tracked for re-indexing", hashes), false));
            // The symbol index proper lives in memory-mapped files. Measured from disk, exact, and
            // flagged: the pages count towards resident memory, but the system can take them back.
            let dir = slot.index_dir.read().unwrap_or_else(|p| p.into_inner()).clone();
            let mapped_bytes: u64 = std::fs::read_dir(&dir)
                .map(|entries| {
                    entries.flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()
                })
                .unwrap_or(0);
            items.push(item(&scope, MemoryEstimate::text("Symbol index files (memory-mapped)", 1, mapped_bytes as usize), true));
        }

        let facts = self.library_facts.lock().unwrap_or_else(|p| p.into_inner()).len();
        let incremental = self.incremental.lock().unwrap_or_else(|p| p.into_inner()).len();
        let includes = self.include_caches.lock().unwrap_or_else(|p| p.into_inner()).len();
        items.push(item("process", MemoryEstimate::counted("Library source facts remembered", facts), false));
        items.push(item("process", MemoryEstimate::counted("Files with cached validation", incremental), false));
        items.push(item("process", MemoryEstimate::counted("JSP include graphs", includes), false));
        items
    }

    /// Validate a Java `file` over its owning project's provider (AST checks + the resolver-backed
    /// unknown-member check when the index is built). `source` is the live buffer. Falls back to the
    /// pure AST checks when no project owns the file / its index isn't built yet.
    ///
    /// `resolved` picks the tier: `false` runs ONLY the fast pure-AST checks (syntax / structure /
    /// unused imports — cheap, no type inference), `true` runs the full resolver-backed pass on top.
    /// The FE fires the fast tier on a short debounce and the full tier on a longer idle debounce, so
    /// a large file paints syntax squiggles immediately while the ~0.7s semantic pass catches up.
    pub fn validate_java(&self, file: &str, source: &str, resolved: bool) -> Vec<bennu_proto::prelude::Diagnostic> {
        self.validate_java_mode(file, source, resolved, ValidateMode::Editor, &mut false)
    }

    /// [`validate_java`](Self::validate_java) for the editor's own live requests: `None` when a NEWER request
    /// for the same file arrived while this one waited its turn, so the work is skipped instead of computed for a
    /// buffer the editor has already moved past. The caller reports that as an error the frontend ignores (it
    /// discards the answer to a superseded request anyway) — never as an empty list, which would read as "no
    /// problems".
    pub fn validate_java_live(
        &self,
        file: &str,
        source: &str,
        resolved: bool,
    ) -> Option<Vec<bennu_proto::prelude::Diagnostic>> {
        let mut superseded = false;
        let out = self.validate_java_mode(file, source, resolved, ValidateMode::EditorLive, &mut superseded);
        (!superseded).then_some(out)
    }

    /// Validate a HYPOTHETICAL buffer of `file` — the text with a suggestion written into it, say. Has its own
    /// per-file cache, so judging a guess neither borrows nor spoils the cache the editor's real validation reuses.
    pub fn validate_java_scratch(&self, file: &str, source: &str) -> Vec<bennu_proto::prelude::Diagnostic> {
        self.validate_java_mode(file, source, true, ValidateMode::Scratch, &mut false)
    }

    fn validate_java_mode(
        &self,
        file: &str,
        source: &str,
        resolved: bool,
        mode: ValidateMode,
        superseded: &mut bool,
    ) -> Vec<bennu_proto::prelude::Diagnostic> {
        // A decompiled-from-bytecode stub — a JDK / dependency class opened via Ctrl+B — is a
        // signature-only, body-less, read-only view. Running the validator on it only produces useless
        // noise (missing returns for body-less methods, unresolved references to types we didn't
        // decompile, …), so skip validation on it entirely.
        if is_decompiled_stub(file) {
            return Vec::new();
        }
        let path = Path::new(file);
        let file_stem = path.file_stem().and_then(|s| s.to_str()).map(str::to_string);
        // Expected package from the file's location under its source root (`src/main/java/...`).
        let expected_package = path.parent().and_then(bennu_java::prelude::infer_package);

        let Some(slot) = self.slot_for_file(file) else {
            // No owning project: still run every source-only check (no target version to gate on).
            let ctx = bennu_check::prelude::FileContext {
                file_stem,
                expected_package,
                java_major: None,
                jdk_major: None,
                classpath_complete: false,
            };
            let mut diags = bennu_check::prelude::check_file(source, &ctx);
            // Said once, at the top. Without it a file outside every project reads as a file whose
            // semantics were checked and found clean. Only on the no-slot path: a project that is
            // still building HAS a slot and goes through the branch below, so the brief window while
            // an index builds never shows this.
            if file.ends_with(".java") {
                diags.insert(0, not_indexed_diagnostic(source));
            }
            return diags;
        };
        let status = bennu_classpath::prelude::jdk_status(&slot.jdk_version);
        let ctx = bennu_check::prelude::FileContext {
            file_stem,
            expected_package,
            // The MODULE's level, when its own pom declares one. A reactor whose modules target
            // different levels is ordinary, and the version checks are the one thing that can be
            // answered per module honestly: the index and the classpath are one JDK by
            // construction, but "does this syntax exist yet" is a question about the file in front
            // of you. Reading the project's level for every file reported records as a syntax error
            // in the module that legitimately has them. Falls back to the project's.
            java_major: file_level(&slot.root, path, status.requested_major),
            // What the resolver actually reads: a file at a level above it may use a newer `java.*`.
            jdk_major: status.resolved_major,
            // Asked of the RESOLVER, not of the resolved-jar list. The two disagree for as long as
            // it takes to build the dependency tier — and for good when that build fails — and in
            // that window "complete" makes the unresolved-import check adjudicate every
            // `org.springframework.…` import against a resolver that cannot see one, so the whole
            // import block goes red on a project that compiles.
            classpath_complete: {
                let provider = { Arc::clone(&slot.provider.read().unwrap_or_else(|p| p.into_inner())) };
                provider.has_dependency_tier()
            },
        };
        // Fast tier: only the pure-AST checks — no provider / resolver / inference. This is the cheap
        // pass the FE fires on a short debounce for instant syntax squiggles on a big file.
        if !resolved {
            return bennu_check::prelude::check_file(source, &ctx);
        }
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        // Full tier: reuse the per-file out-of-code-block cache so a re-validation after typing inside
        // one method re-runs only that method's body. Take the cache out for the run and put it back
        // after — a concurrent validation of the SAME file just finds none and does a full run (still
        // correct). Keyed by the FE `file` string, exactly as `patch_file` counts edits.
        // Resolve as a file of ITS module: when two modules of the reactor declare the same type, the
        // one this file's own module declares is the one it sees, not whichever the index met first.
        let _module = bennu_query::prelude::enter_module(bennu_index::prelude::module_of(path));
        let file_key = PathBuf::from(file);
        let resolver_rev = self.resolver_rev_for(&slot.root, &file_key);
        // One cache slot per file, locked for the whole run: a second validation of the same file WAITS for the
        // first and then reuses what it learned. (It used to take the cache out of the map for the run, so an
        // overlapping request found none and re-checked every method from cold — exactly when the user is typing
        // fastest — and the two then raced to put theirs back.) A hypothetical buffer has a slot of its own.
        let cache_key = match mode {
            ValidateMode::Scratch => PathBuf::from(format!("{file}\u{0}scratch")),
            _ => file_key.clone(),
        };
        let slot_cache = {
            let mut g = self.incremental.lock().unwrap_or_else(|p| p.into_inner());
            Arc::clone(g.entry(cache_key).or_default())
        };
        let ticket = slot_cache.latest.fetch_add(1, Ordering::SeqCst) + 1;
        let waited = crate::perf::phase_with("validate", "wait for the previous run of this file", || file.to_string());
        let mut cache = slot_cache.cache.lock().unwrap_or_else(|p| p.into_inner());
        drop(waited);
        // A newer request for this file queued up behind us while we waited: the editor has already moved on, and
        // the newer one will run on the same cache. Skip the work.
        if mode == ValidateMode::EditorLive && slot_cache.latest.load(Ordering::SeqCst) != ticket {
            *superseded = true;
            return Vec::new();
        }
        let run = crate::perf::phase_with("validate", "incremental (parse+checks)", || file.to_string());
        // Contain a panic in any single resolver-backed check (e.g. an out-of-bounds byte slice on
        // some buffer content). Without this, the panic surfaces as an RPC error → the FE's full-pass
        // promise rejects → EVERY squiggle is wiped (syntax included) and live validation looks dead.
        // On a panic we discard the (possibly half-updated) incremental cache and fall back to the
        // pure-AST checks, so the editor keeps at least syntax/structure diagnostics. The default
        // panic hook still prints the offending location to stderr, so the real bug stays diagnosable.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            provider.validate_incremental(source, &ctx, status.any_installed, resolver_rev, &mut cache)
        }));
        drop(run);
        match result {
            Ok(out) => {
                crate::perf::note("validate", "reuse", || {
                    let s = cache.stats();
                    format!(
                        "{file}: bodies {} (reused {}, recomputed {}), cache usable {}, syntax error {}; parse {}µs, pure-AST {}µs, declaration pass {}µs, bodies {}µs, remainder {}µs",
                        s.bodies, s.reused, s.recomputed, s.cache_usable, s.syntax_error,
                        s.parse_us, s.pure_us, s.whole_file_us, s.bodies_us, s.remainder_us
                    )
                });
                out
            }
            Err(_) => {
                eprintln!("bennu-be: validation panicked for {file}; falling back to syntax-only checks");
                // Start the next validation of this file from a fresh cache: the panic may have left this one half-updated.
                *cache = bennu_check::prelude::IncrementalCache::default();
                bennu_check::prelude::check_file(source, &ctx)
            }
        }
    }

    /// The "resolver revision" for `file` — combined with the per-body text hash + the structural hash,
    /// it gates reuse of the out-of-code-block cache. It changes when the project index rebuilds
    /// (`build_gen`) OR when a file OTHER than `file` is edited (`total − per_file[file]`), so a cached
    /// body is never replayed against a type that has since moved. Editing `file` itself does NOT
    /// change it (that file's own structure is captured by the cache's structural hash).
    fn resolver_rev_for(&self, root: &Path, file: &Path) -> u64 {
        let build = self
            .build_gen
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(root)
            .copied()
            .unwrap_or(0);
        let cross = {
            let g = self.patch_counts.lock().unwrap_or_else(|p| p.into_inner());
            g.total.wrapping_sub(g.per_file.get(file).copied().unwrap_or(0))
        };
        // The provider can be replaced WITHIN a build generation — the dependency tier lands after
        // the JDK+project stage — and a body validated against the earlier one must not be replayed
        // against the later. See `ProjectSlot::resolver_epoch`.
        let epoch = {
            let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            slots.get(root).map(|s| s.resolver_epoch.load(Ordering::Relaxed)).unwrap_or(0)
        };
        build
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(cross)
            .wrapping_add(epoch.wrapping_mul(0xC2B2_AE3D_27D4_EB4F))
    }

    /// Validate every file in `files` (`(path, source)`) for a WHOLE-PROJECT run, in PARALLEL,
    /// consulting the read-only diagnostic `cache`. Each file is either served from the cache (its
    /// recorded project dependencies re-checked against the live resolver — own bytes unchanged,
    /// every project type it read still has the same members, every bare name still resolves the
    /// same, every absent name still absent) or re-validated while recording fresh dependencies.
    /// The caller folds the results back into the cache (`deps` is `Some` only for a re-validated
    /// file). Returns one [`BatchResult`] per input file, in input order.
    ///
    /// Parallel is safe here: the pass is read-only over the cache + the `Arc`-shared resolver
    /// (whose internals are `RwLock`-guarded) and dependency recording is thread-local, so each
    /// worker records its own file with no shared state. The work-stealing pool leaves ~2 cores
    /// free for the interactive path (completion / go-to), so a background warm-up never pegs the
    /// machine. When no resolver is built for the project, files are validated pure-AST and nothing
    /// is cached.
    pub fn validate_project_batch(
        &self,
        root: &str,
        files: &[(PathBuf, String)],
        cache: &bennu_intel::prelude::DiagCache,
        on_progress: &(dyn Fn(usize, usize) + Sync),
    ) -> Vec<BatchResult> {
        let slot = {
            let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            slots.get(&PathBuf::from(root)).map(Arc::clone)
        };
        let stop = slot.clone();
        let (provider, jdk_available, classpath_complete, requested_major, jdk_major) = match slot {
            Some(slot) => {
                let status = bennu_classpath::prelude::jdk_status(&slot.jdk_version);
                let provider = {
                    let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
                    Arc::clone(&g)
                };
                // Asked of the provider that is about to do the validating, for the reason the
                // single-file path documents: the jar list and the resolver's tier are written at
                // different moments, and believing the list marks every library import red.
                let complete = provider.has_dependency_tier();
                (provider, status.any_installed, complete, status.requested_major, status.resolved_major)
            }
            // No project owns this root — validate pure-AST over an empty provider, no caching.
            None => (Arc::new(NativeJavaProvider::new()), false, false, None, None),
        };
        let superseded = stop.as_ref().map(|s| &s.sweep_stop);
        validate_files_parallel(&provider, jdk_available, classpath_complete, requested_major, jdk_major, Path::new(root), files, cache, superseded, on_progress)
    }

    /// Request cancellation of the currently-running whole-project validation sweep (the FE's Cancel
    /// on the "Validating…" operation card). The parallel loop stops doing real work and drains the
    /// rest cheaply; the run then discards its partial results instead of persisting them. A no-op
    /// when nothing is validating (the next run clears the flag on start).
    pub fn request_cancel_validation(&self) {
        CANCEL_VALIDATION.store(true, Ordering::Release);
    }

    /// Whether a cancel was requested for the in-flight validation run — the caller checks this after
    /// the batch to skip persisting a partial result.
    pub fn validation_cancelled(&self) -> bool {
        CANCEL_VALIDATION.load(Ordering::Acquire)
    }

    /// Whether the project at `root` has a built resolver (so the diagnostic cache can check
    /// freshness). The background warm-up skips validation until this is true — validating pure-AST
    /// with nothing to cache would be wasted work on every open.
    /// Whether `root`'s SEMANTIC engine is built and answering.
    ///
    /// Separate from [`has_resolver`](Self::has_resolver): completion goes live as soon as the
    /// provider is swapped in, while the semantic engine waits for the O(N) reference walk behind
    /// it. In that window every rename plan comes back empty — which a caller must be able to tell
    /// apart from "this particular thing cannot be renamed", or it reports one refusal per name
    /// and blames the code instead of the clock.
    pub fn has_semantic_engine(&self, root: &str) -> bool {
        self.slot_for_root(root).and_then(|s| s.semantics()).is_some()
    }

    /// Whether a whole-project validation sweep is running for `root`.
    ///
    /// For the callers that must not QUEUE behind one. The explicit Validate waits — the user asked
    /// for it, and waiting is what turns its pass into a cache read. The silent on-save refresh must
    /// not: a warm-up over a big project runs for minutes, and a save every few seconds would park a
    /// worker thread apiece for all of it. Its documented degradation (leave the panel as it is)
    /// is the right answer, and the sweep it is waiting for is about to refresh the panel anyway.
    pub fn sweep_busy(&self, root: &str) -> bool {
        let Some(slot) = self.slot_for_root(root) else { return false };
        let busy = slot.sweep.try_lock().is_err();
        busy
    }

    /// The slot for a project root, if it is open.
    fn slot_for_root(&self, root: &str) -> Option<Arc<ProjectSlot>> {
        let slot = {
            let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            slots.get(&PathBuf::from(root)).map(Arc::clone)
        };
        // A question answered from the index is a use of the project — see `project_close`.
        if slot.is_some() {
            crate::project_close::touch(root);
        }
        slot
    }

    pub fn has_resolver(&self, root: &str) -> bool {
        let slot = {
            let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            slots.get(&PathBuf::from(root)).map(Arc::clone)
        };
        let Some(slot) = slot else { return false };
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        provider.project_view().is_some()
    }

    /// Run a whole-project validation for `root` (decoding sources in `label`): read every source,
    /// validate in parallel against the persisted diagnostic cache, refill + prune + persist the
    /// cache, and fold the per-file results into a [`RunOutcome`] (grouped diagnostics + per-file
    /// stats + aggregate counts, all UNcapped — the caller applies its own caps). `on_progress` is
    /// invoked with the running count as workers advance (a no-op for a silent run). The single
    /// place both the explicit "Validate (no compile)" and the silent on-save refresh share.
    pub fn validate_project_collect(
        &self,
        root: &str,
        encoding: &bennu_project::prelude::EncodingPlan,
        on_progress: &(dyn Fn(usize, usize) + Sync),
    ) -> RunOutcome {
        let sources = read_java_sources(Path::new(root), encoding).sources;
        // Sources come off disk; the types they mention resolve through the index. Reconcile the
        // two before validating, or a file edited outside the editor produces diagnostics computed
        // against its own new text but everyone else's OLD view of the types it declares.
        self.sync_external_changes(&sources);
        // One sweep at a time per project — see `ProjectSlot::sweep`. Taken BEFORE the cache is
        // loaded: a warm-up that is still running has not saved yet, and loading first is exactly
        // how both passes ended up validating everything.
        let slot = self.slot_for_root(root);
        let _sweep = match slot.as_ref().map(|s| acquire_sweep(s)) {
            Some(Sweep::Held(guard)) => Some(guard),
            Some(Sweep::TimedOut) => {
                eprintln!("bennu-be: gave up waiting for the analysis of {root} to finish");
                return RunOutcome { waited_out: true, ..RunOutcome::default() };
            }
            Some(Sweep::Cancelled) => return RunOutcome::default(),
            None => None,
        };
        let mut cache = self.diag_cache_load(root);
        let run = std::time::Instant::now();
        let results = self.validate_project_batch(root, &sources, &cache, on_progress);
        let wall_ms = run.elapsed().as_millis() as u64;

        // Cancelled mid-sweep → discard the partial batch: don't persist a partial cache, don't
        // report partial diagnostics. The FE already dismissed the card.
        if self.validation_cancelled() || slot.as_ref().is_some_and(|s| s.sweep_stop.load(Ordering::Acquire)) {
            return RunOutcome::default();
        }

        let validated = results.len();
        let mut diagnostics: Vec<FileDiagnostics> = Vec::new();
        let mut stats: Vec<FileValidationStat> = Vec::with_capacity(validated);
        let mut sum_ms = 0u64;
        let mut max_ms = 0u64;
        let mut max_file: Option<String> = None;
        let mut error_count = 0usize;
        let mut warning_count = 0usize;
        let mut cached_hits = 0usize;
        let mut seen: HashSet<String> = HashSet::with_capacity(validated);

        for r in results {
            seen.insert(r.file.clone());
            if r.hit {
                cached_hits += 1;
            }
            sum_ms += r.ms;
            if r.ms > max_ms {
                max_ms = r.ms;
                max_file = Some(r.file.clone());
            }
            let errors = r.diags.iter().filter(|d| d.severity == "error").count();
            let warnings = r.diags.iter().filter(|d| d.severity == "warning").count();
            error_count += errors;
            warning_count += warnings;
            stats.push(FileValidationStat { file: r.file.clone(), ms: r.ms, errors, warnings });
            if let Some(deps) = r.deps {
                cache.put(&r.file, deps, r.diags.clone());
            }
            if !r.diags.is_empty() {
                diagnostics.push(FileDiagnostics { file: r.file, diagnostics: r.diags });
            }
        }
        cache.files.retain(|k, _| seen.contains(k));
        self.diag_cache_save(root, &cache);

        RunOutcome {
            diagnostics,
            stats,
            wall_ms,
            sum_ms,
            error_count,
            warning_count,
            validated,
            cached_hits,
            max_ms,
            max_file,
            waited_out: false,
        }
    }

    /// Load the persisted diagnostic cache for the project at `root`, keyed to the current
    /// classpath/JDK epoch (a change drops it wholesale). Empty when none is on disk. The
    /// whole-project validation loads it once, serves + fills it, then
    /// [`diag_cache_save`](Self::diag_cache_save)s it.
    pub fn diag_cache_load(&self, root: &str) -> bennu_intel::prelude::DiagCache {
        let base = index_base_for(root);
        let epoch = self.diag_epoch(root);
        bennu_intel::prelude::DiagCache::load_or_new(
            &bennu_intel::prelude::diag_cache_path(&base),
            epoch,
        )
    }

    /// Persist the diagnostic `cache` for the project at `root` (best-effort).
    pub fn diag_cache_save(&self, root: &str, cache: &bennu_intel::prelude::DiagCache) {
        let base = index_base_for(root);
        bennu_intel::prelude::save_diag_cache(&bennu_intel::prelude::diag_cache_path(&base), cache);
    }

    /// A content stamp of the whole project's `.java` set for the warm-up short-circuit: the
    /// classpath/JDK epoch + a hash over every file's (path, content-hash). Two opens produce the
    /// SAME stamp iff nothing that could change a diagnostic changed — same files, same bytes, same
    /// classpath — so the warm-up can be skipped entirely (no re-validation, no progress card) rather
    /// than re-serving the persisted cache file-by-file on every startup. Any edit (content), added /
    /// removed file, or JDK/dependency change flips it, so a real change still re-warms.
    fn warmup_stamp(&self, root: &str, hashes: &[(String, u64)]) -> u64 {
        let mut entries: Vec<&(String, u64)> = hashes.iter().collect();
        entries.sort_unstable();
        let mut seed = format!("{}\0", self.diag_epoch(root));
        for (p, h) in entries {
            seed.push_str(p);
            seed.push('\0');
            seed.push_str(&h.to_string());
            seed.push('\0');
        }
        bennu_intel::prelude::source_hash(&seed)
    }

    /// The on-disk warm-up stamp path for `root` (stable, under the index base like the diag cache).
    fn warmup_stamp_path(&self, root: &str) -> PathBuf {
        index_base_for(root).join("warmup-stamp")
    }

    /// Whether the warm-up for `root` can be SKIPPED: the current project stamp equals the one
    /// recorded after the last successful warm-up. `false` (→ warm up) on any mismatch / missing
    /// stamp / read error.
    pub fn warmup_up_to_date(&self, root: &str, hashes: &[(String, u64)]) -> bool {
        let stamp = self.warmup_stamp(root, hashes);
        std::fs::read_to_string(self.warmup_stamp_path(root))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            == Some(stamp)
    }

    /// Record the current project stamp after a successful warm-up (best-effort), so the next open
    /// with an unchanged project skips the warm-up.
    pub fn record_warmup_stamp(&self, root: &str, hashes: &[(String, u64)]) {
        let path = self.warmup_stamp_path(root);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, self.warmup_stamp(root, hashes).to_string());
    }

    /// The classpath/JDK epoch for the project at `root` — a hash of the JDK level it was opened at
    /// plus the **resolved dependency jar set** (sorted, so order-independent). A JDK switch or a
    /// dependency-set change bumps it, dropping the diagnostic cache so nothing computed against the
    /// old classpath is ever served; an UNCHANGED project (same JDK + same jars) keeps the SAME epoch
    /// across sessions, so the persisted cache survives every restart and the warm-up is genuinely
    /// incremental (it re-validates only files whose own bytes / project deps changed, not the whole
    /// project on every open). Deriving the epoch from the actually-resolved jar set — cached across
    /// sessions by pom mtime — instead of a `target/bennu-classpath.txt` that a build could rewrite
    /// (or that may not exist) is what makes it stable: a volatile/absent file used to flip the epoch
    /// on some opens, dropping the whole cache and forcing a full cold re-warm every startup.
    fn diag_epoch(&self, root: &str) -> u64 {
        let (jdk, jars) = {
            let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            match slots.get(&PathBuf::from(root)) {
                Some(s) => (
                    s.jdk_version.clone(),
                    s.dep_jars.read().unwrap_or_else(|p| p.into_inner()).clone(),
                ),
                None => (String::new(), Vec::new()),
            }
        };
        // Through the shared stamp, which is what makes this notice a jar REWRITTEN IN
        // PLACE. Hashing the paths alone — which this did — moves on a dependency added or
        // removed but not on `mvn install` over an existing `-SNAPSHOT`: same path, same
        // set, different bytes. The cache then kept serving diagnostics computed against the
        // old classes, and the artifacts that happens to are the ones being actively edited.
        crate::classpath_stamp::classpath_epoch(&jdk, &jars)
    }

    /// Resolve a JSP form/link action reference to its go-to-definition target (the C1
    /// chain: the config fragment it's declared in + the resolved class FQCN + view JSP).
    /// `file` is any file inside the owning project (to pick the project's config).
    /// Returns `None` when no project owns the file, its config isn't built yet, or the
    /// action is unknown.
    pub fn definition_action(&self, file: &str, action_qname: &str) -> Option<ActionDefinition> {
        let cfg = self.config_for_file(file)?;
        let target = cfg.action_class_ref(action_qname)?;
        Some(ActionDefinition {
            config_file: target.config_file,
            config_offset: target.config_offset,
            class_fqcn: target.class_fqcn,
            view_jsp: target.view_jsp,
        })
    }

    /// Whether the project owning `file` has its config graph built — the signal that "I found no
    /// such thing" can be believed rather than meaning "the index is still loading".
    pub fn has_config(&self, file: &str) -> bool {
        self.config_for_file(file).is_some()
    }

    /// Resolve a Spring **bean id** (a struts `<action class="beanId">` / spring `<… ref>`)
    /// to its implementation class FQCN, over the owning project's config resolver — for
    /// go-to on a config XML. `None` when no project owns the file, its config isn't built,
    /// or the id names no known bean.
    pub fn bean_class(&self, file: &str, bean_id: &str) -> Option<String> {
        self.config_for_file(file)?.resolve_bean_class(bean_id)
    }

    /// Resolve a MyBatis mapper interface **method** to the `<select|insert|update|
    /// delete id=…>` statement with the matching id (go-to XML). `file` is any file inside
    /// the owning project (to pick the project's config); `interface_fqcn` is the mapper
    /// interface FQCN, `method` the invoked method name. Returns `None` when no project owns
    /// the file, its config isn't built yet, or the interface has no such statement.
    pub fn definition_mapper(
        &self,
        file: &str,
        interface_fqcn: &str,
        method: &str,
    ) -> Option<MapperDefinition> {
        let cfg = self.config_for_file(file)?;
        let target = cfg.statement_for_method(interface_fqcn, method)?;
        Some(MapperDefinition {
            config_file: target.file.to_string(),
            offset: target.offset,
            kind: target.kind.as_str().to_string(),
        })
    }

    /// The conservative "action inesistente" verdict for a JSP action reference.
    /// Returns `Inconclusive` (never `Missing`) whenever the config isn't built yet, so
    /// the FE never shows a false "missing" while the index is still loading.
    pub fn diagnose_action(&self, file: &str, action_qname: &str) -> ActionVerdict {
        match self.config_for_file(file) {
            Some(cfg) => cfg.diagnose_action(action_qname),
            None => ActionVerdict::Inconclusive { reason: "config not built".into() },
        }
    }

    /// Everything the "New validator" modal needs for a `<Action>-validation.xml`: the
    /// bound action class (by the file-name convention), that class's writable bean
    /// properties (the `<field name>` candidates), and the fields already validated in the
    /// file. Never errors — an unresolved action just yields empty lists.
    pub fn validation_context(&self, file: &str) -> ValidationContext {
        let (action_simple, _alias) =
            bennu_web::prelude::split_validation_filename(Path::new(file)).unwrap_or_default();

        // Fields already carrying a validator in this file (parsed off disk).
        let existing_fields = bennu_web::prelude::parse_validation(Path::new(file))
            .map(|r| r.fields.into_iter().map(|f| f.name).collect())
            .unwrap_or_default();

        // Resolve the action class via the owning project's class index (simple-name match).
        let entry = self.slot_for_file(file).and_then(|slot| {
            let root = slot.root.to_string_lossy().to_string();
            self.class_index(&root)?.into_iter().find(|c| c.simple == action_simple)
        });
        let (action_fqcn, action_file) = match entry {
            Some(c) => (Some(c.fqcn), Some(c.file)),
            None => (None, None),
        };

        // Writable bean properties = the `setXxx(` setters of the action source (a form
        // binds + validates writable properties). Name-only scan, so a lossy read is fine.
        let properties = action_file
            .as_deref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .map(|src| scan_setter_properties(&src))
            .unwrap_or_default();

        ValidationContext { action_simple, action_fqcn, properties, existing_fields }
    }

    /// The correlation context for ONE form action, for `bennu_form_analysis`: the resolved
    /// action class FQCN, the struts config fragment it's declared in, the class's **writable
    /// properties** (its `setXxx` setters — what a form binds), and the field names its
    /// validation ruleset covers. `file` is any file inside the owning project (to pick the
    /// project's config); `action` is the form's raw/normalized action reference.
    ///
    /// Every tuple element is best-effort: an unresolvable action yields
    /// `(None, None, [], [])` (the caller still lists the form, all fields unbound). Reuses
    /// the same private helpers as [`validation_context`](Self::validation_context)
    /// (`config_for_file` → `action_class_ref`, `class_index` + `scan_setter_properties`,
    /// `validations_for_class`) — no new parsing here.
    pub fn form_action_context(
        &self,
        file: &str,
        action: &str,
    ) -> (Option<String>, Option<String>, Vec<String>, Vec<String>) {
        let Some(cfg) = self.config_for_file(file) else {
            return (None, None, Vec::new(), Vec::new());
        };
        let Some(target) = cfg.action_class_ref(action) else {
            return (None, None, Vec::new(), Vec::new());
        };
        let class_fqcn = target.class_fqcn;
        let config_file = (!target.config_file.is_empty()).then(|| target.config_file.replace('\\', "/"));

        // Writable properties: find the action class source by simple name (from the FQCN)
        // via the class index, then scan its setters. Empty when the class isn't a project
        // source (dependency-jar action) or the index hasn't landed yet.
        let simple = class_fqcn.as_deref().and_then(|fqcn| fqcn.rsplit('.').next());
        let writable = simple
            .and_then(|simple| {
                let root = self.slot_for_file(file)?.root.to_string_lossy().to_string();
                let entry = self.class_index(&root)?.into_iter().find(|c| c.simple == simple)?;
                let src = std::fs::read_to_string(&entry.file).ok()?;
                Some(scan_setter_properties(&src))
            })
            .unwrap_or_default();

        // Validated fields: flatten the `<field name>`s across the action's validation
        // rulesets (bound to the class by its simple name).
        let validated = simple
            .map(|simple| {
                cfg.validations_for_class(simple)
                    .iter()
                    .flat_map(|v| v.fields.iter().map(|f| f.name.clone()))
                    .collect()
            })
            .unwrap_or_default();

        (class_fqcn, config_file, writable, validated)
    }

    /// Candidate Struts actions a JSP's OGNL binds to, for the action picker + linting. Two sources,
    /// unioned (deduped by action qname):
    ///   * **direct** — actions whose result view IS this JSP ([`ConfigResolver::actions_for_view`]);
    ///   * **inherited** — this JSP may be an included **fragment**; its effective action(s) are those
    ///     of the page(s) that include it (transitively), so we walk the include graph's REVERSE edges
    ///     and add each including page's actions. A child (`.jspf`) thus gets its parent view's action.
    /// Empty when no project/config owns `file`.
    pub fn jsp_action_candidates(&self, file: &str) -> Vec<(String, Option<String>)> {
        let Some(cfg) = self.config_for_file(file) else {
            return Vec::new();
        };
        let mut out: Vec<(String, Option<String>)> = Vec::new();
        merge_candidates(&mut out, cfg.actions_for_view(file));
        if let Some(root) = self.root_for_file(file) {
            let graph = self.include_graph(&root, file, false);
            let related = bennu_web::prelude::related_files(&graph, &file.replace('\\', "/"), 200);
            for rf in related.files {
                if matches!(rf.relation, bennu_web::prelude::IncludeRelation::IncludedBy) {
                    merge_candidates(&mut out, cfg.actions_for_view(&rf.file));
                }
            }
        }
        out
    }

    /// Find-usages for a Struts action: every JSP `action="…"` reference to `action_qname`
    /// across the project. `action_qname` is the **raw** attribute value the editor sends
    /// verbatim (with a possible `.action`/`.do` suffix, `?query`, or namespace-less bare
    /// name), so it's normalized to the scanner's key before matching — otherwise the needle
    /// never equals the stored refs (the bug where find-usages silently returned nothing).
    /// `[]` when no project owns the file. Glue over `bennu-web`'s tested `parse_jsp`;
    /// computed (`${…}`/`%{…}`) refs are excluded.
    pub fn action_usages(&self, file: &str, action_qname: &str) -> Vec<UsageHit> {
        // Normalize the caret token the same way the scanner normalizes the refs it stores.
        let Some(needle) = bennu_web::prelude::normalize_action_ref(action_qname) else {
            return Vec::new(); // computed / empty → nothing to find
        };
        let Some(slot) = self.slot_for_file(file) else {
            return Vec::new();
        };
        let sources: Vec<(String, String)> = crate::web_discovery::discover_jsp_files(&slot.root)
            .into_iter()
            .filter_map(|jsp| std::fs::read_to_string(&jsp).ok().map(|s| (norm_path(&jsp), s)))
            .collect();
        action_usage_hits(&sources, &needle)
    }

    /// Plan a rename for the symbol at `file`:`offset` → `new_name`, over the owning
    /// project's semantic engine (built off-thread on open). `source` is the current
    /// (possibly-unsaved) buffer. Returns `None` when no project owns the file, the engine
    /// is still building, or the caret isn't on a renameable identifier.
    pub fn plan_rename(
        &self,
        file: &str,
        source: &str,
        offset: usize,
        new_name: &str,
    ) -> Option<RenamePlan> {
        // The slot, not just the engine: the refusal below reaches for the slot's provider, and
        // taking the lock twice could land on two different builds.
        let slot = self.slot_for_file(file)?;
        let engine = slot.semantics()?;
        if let Some(mut plan) = engine.plan(file, source, offset, new_name) {
            // A field is also written in the project's queries (`o.customerName`): Java never says so.
            crate::rename_queries::extend_with_query_fields(&slot.root.to_string_lossy(), &engine, &mut plan, file, source);
            return Some(plan);
        }
        // The engine plans over PROJECT declarations, so a caret on a member the project does not
        // declare falls out of it as `None` — and `None` reaches the user as "the symbol under the
        // caret isn't renameable, or the index is still building", which names neither the symbol
        // nor the reason and reads like a bug in Bennu.
        //
        // It usually isn't. `codevento.name()` on a project enum is `java.lang.Enum.name()`: real,
        // resolvable, and simply not ours to rename. Say that instead of shrugging.
        self.foreign_member_refusal(&slot, source, offset, new_name)
    }

    /// Plan adding a parameter to the method at `file`:`offset`, over the owning project's engine —
    /// and the imports its type needs in every file whose declaration gained it.
    ///
    /// `known_imports` are fully-qualified names the caller already resolved (the quick fix read them
    /// off the argument's inferred type); the dialog passes none, and every capitalised name written in
    /// the type is resolved here when exactly one class answers to it — a wrong import compiles
    /// against the wrong type, so an ambiguous name gets none. `None` while the index is still
    /// building or when the caret is on no method this project declares.
    pub fn plan_add_parameter(
        &self,
        file: &str,
        source: &str,
        offset: usize,
        param: &bennu_intel::prelude::NewParameter,
        anchor: bennu_intel::prelude::Anchor,
        known_imports: &[String],
    ) -> Option<bennu_intel::prelude::AddParameterPlan> {
        use bennu_intel::prelude::{Edit, EditReason, FileEdits};
        let slot = self.slot_for_file(file)?;
        let _module = in_module_of(file);
        let mut plan = slot.semantics()?.add_parameter(file, source, offset, param, anchor)?;
        if plan.plan.blocked.is_some() {
            return Some(plan);
        }
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        let mut fqns: Vec<String> = known_imports.to_vec();
        for simple in crate::add_parameter::written_type_names(&param.type_text) {
            if fqns.iter().any(|f| f.rsplit('.').next() == Some(simple.as_str())) {
                continue;
            }
            if let [only] = provider.import_candidates(&simple).as_slice() {
                fqns.push(only.clone());
            }
        }
        let root = norm_path(&slot.root);
        for decl_file in plan.declaration_files.clone() {
            let text = if decl_file == file {
                Some(source.to_string())
            } else {
                read_project_source(&root, &decl_file)
            };
            let Some(text) = text else { continue };
            let found: Vec<(usize, usize, String)> =
                fqns.iter().filter_map(|fqn| crate::intentions::import_edit_for(&text, fqn)).collect();
            // Imports that land on the same spot are one insertion — two edits at one offset would
            // leave their order to whoever applies them.
            let same_spot = found.windows(2).all(|w| w[0].0 == w[1].0 && w[0].1 == w[1].1);
            let edits = match found.first() {
                Some(&(start, end, _)) if same_spot => {
                    vec![(start, end, found.iter().map(|f| f.2.as_str()).collect::<String>())]
                }
                _ => found,
            };
            for (start, end, new_text) in edits {
                let edit = Edit {
                    file: decl_file.clone(),
                    start,
                    end,
                    new_text,
                    old: text.get(start..end).unwrap_or("").to_string(),
                    reason: EditReason::Import,
                    inferred: false,
                };
                match plan.plan.files.iter_mut().find(|f| f.file == decl_file) {
                    Some(f) => {
                        f.edits.push(edit);
                        f.edits.sort_by_key(|e| e.start);
                    }
                    None => plan.plan.files.push(FileEdits { file: decl_file.clone(), edits: vec![edit] }),
                }
            }
        }
        Some(plan)
    }

    /// The plan that adds the parameter a call is already passing — the fix for *no overload takes N
    /// arguments*. The extra argument is the new parameter's value (so that call is left alone); its
    /// type is what the resolver says the argument is, its name the variable or property it reads,
    /// and every other call passes the type's default.
    ///
    /// `Err` carries the reason when the answer is no — the quick fix shows it, because a fix that
    /// silently does nothing teaches the user to stop pressing the key.
    pub fn add_parameter_for_call(
        &self,
        file: &str,
        source: &str,
        start: usize,
    ) -> Result<bennu_intel::prelude::AddParameterPlan, String> {
        use bennu_refactor::prelude::CallTypes;
        let tree = bennu_java::prelude::parse_java(source).ok_or("This file cannot be parsed.")?;
        let root = tree.root_node();
        let argument = crate::add_parameter::last_argument_of_call(root, start)
            .ok_or("There is no call here to read the new parameter from.")?;
        let resolver = self
            .caret_resolver_for(file)
            .ok_or("The project index is still building — try again in a moment.")?;
        let symbols = bennu_java::prelude::extract_symbols(source);
        let cache = bennu_java::prelude::InferCache::new();
        let types = bennu_intel::prelude::ResolverCallTypes::new(
            root,
            source,
            &symbols,
            &*resolver as &dyn bennu_java::prelude::TypeResolver,
            &cache,
        );
        let type_text = types.argument(&argument).unwrap_or_else(|| "Object".to_string());
        let written = source.get(argument.byte_range()).unwrap_or("");
        let param = bennu_intel::prelude::NewParameter {
            name: crate::add_parameter::parameter_name_for(written, &type_text),
            default_value: bennu_intel::prelude::default_value_for(&type_text),
            type_text,
            before: None,
            overload: None,
            final_modifier: crate::add_parameter::final_style(file),
        };
        let plan = self
            .plan_add_parameter(
                file,
                source,
                start,
                &param,
                bennu_intel::prelude::Anchor::ExtraArgument,
                &types.classes(),
            )
            .ok_or("This is not a method the project declares, so there is nowhere to add a parameter.")?;
        match &plan.plan.blocked {
            Some(why) => Err(why.clone()),
            None => Ok(plan),
        }
    }

    /// What a safe delete at `file`:`offset` would do, or why it will not.
    ///
    /// Through the slot's engine like the rename above, so the two ask the reference index the same
    /// question with the same resolvers. `None` while the index is still building, or when the
    /// caret is on nothing this project declares.
    pub fn plan_safe_delete(
        &self,
        file: &str,
        source: &str,
        offset: usize,
    ) -> Option<bennu_intel::prelude::SafeDelete> {
        let slot = self.slot_for_file(file)?;
        slot.semantics()?.safe_delete(file, source, offset)
    }

    /// How many places use every declaration in `source` — the counts drawn above a file's
    /// members. Empty while the index is still building, or when no project owns the file.
    pub fn usage_marks(&self, file: &str, source: &str) -> Vec<bennu_intel::prelude::UsageMark> {
        let Some(slot) = self.slot_for_file(file) else { return Vec::new() };
        let Some(engine) = slot.semantics() else { return Vec::new() };
        engine.usage_marks(source)
    }

    /// [`usage_marks`](Self::usage_marks) for a **library source view**: a file under no project, so
    /// `origin_file` (the project file it was opened from) picks the index — and, as in
    /// [`find_usages_from`](Self::find_usages_from), the only open project does when the origin cannot.
    pub fn usage_marks_from(
        &self,
        origin_file: &str,
        view_file: &str,
        source: &str,
    ) -> Vec<bennu_intel::prelude::UsageMark> {
        let Some(slot) = self.library_view_slot(origin_file) else {
            return Vec::new();
        };
        let _ = view_file;
        let Some(engine) = slot.semantics() else { return Vec::new() };
        engine.usage_marks(source)
    }

    /// A refusal naming the LIBRARY type that declares the member at the caret, for a member the
    /// project itself does not declare. `None` when the caret isn't on a resolvable member, or when
    /// the declaring type turns out to be project code after all (then the engine's silence is
    /// about something else and inventing a reason would be worse than saying nothing).
    fn foreign_member_refusal(
        &self,
        slot: &Arc<ProjectSlot>,
        source: &str,
        offset: usize,
        new_name: &str,
    ) -> Option<RenamePlan> {
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        let target = provider.library_target_at(source, offset)?;
        let member = target.member.clone()?;
        // Owning the TYPE is not owning every member reachable through it: an inherited one is
        // declared above, and that is the type the refusal has to name.
        let owner = if provider.owns_type(&target.binary) {
            declaring_supertype(&provider, &target)?
        } else {
            target.binary.clone()
        };
        if provider.owns_type(&owner) {
            return None;
        }
        let owner_label = owner.replace('/', ".");
        let kind = if member.is_field { "field" } else { "method" };
        Some(RenamePlan {
            old_name: member.name.clone(),
            new_name: new_name.to_string(),
            target_label: format!("{kind} {owner_label}.{}", member.name),
            files: Vec::new(),
            has_inferred: false,
            file_rename: None,
            blocked: Some(format!(
                "`{}` is declared by {owner_label}, which the project does not own — renaming it \
                 here would rewrite the call sites to a member that nothing declares.",
                member.name
            )),
        })
    }

    /// The binary name of the type declared at `file`:`offset`, if the caret is on one.
    ///
    /// A lookup, not a scan — the batch half of the bulk fix resolves every type it means to
    /// rename with this, then plans them together in one pass.
    pub fn classify_type(&self, file: &str, source: &str, offset: usize) -> Option<String> {
        let engine = self.semantics_for(file)?;
        engine.classify_type(file, source, offset)
    }

    /// Plan several **type** renames for the project at `root` in ONE pass over its sources.
    ///
    /// The batch twin of [`plan_rename`](Self::plan_rename), for the bulk naming fix. Planning a
    /// type rename costs a pass over every project file, so doing it one at a time costs that pass
    /// once per type — which on a legacy tree is minutes. Returns one bucket of edits per input
    /// rename, in order; an empty vec when no project is open at `root` or its engine is still
    /// building.
    pub fn plan_type_renames(
        &self,
        root: &str,
        renames: &[bennu_intel::prelude::TypeRename],
        on_file: &dyn Fn(usize, usize) -> bool,
    ) -> (Vec<Vec<bennu_intel::prelude::Edit>>, bool) {
        let engine = self.slot_for_root(root).and_then(|s| s.semantics());
        match engine {
            Some(engine) => engine.plan_types(renames, on_file),
            None => (Vec::new(), true),
        }
    }

    /// Find all usages of the symbol at `file`:`offset`, over the owning project's rename
    /// engine (which holds the whole-project reference index, built off-thread on open).
    /// `source` is the current (possibly-unsaved) buffer. Returns `None` when no project
    /// owns the file, the engine is still building, or the caret isn't on a referenceable
    /// symbol.
    /// Find-usages for a caret inside a **library source view** — a file under no project, so
    /// its own path cannot pick one. `origin_file` (the project file the view was opened from)
    /// does, and the rest is identical: the caret is classified against that project's index,
    /// which is where the use sites are.
    ///
    /// Separate from [`find_usages`](Self::find_usages) only in how the project is found. The
    /// classification itself needs no special case — a library buffer declares its own package,
    /// so the key it produces is the same one the walk indexed those uses under.
    pub fn find_usages_from(
        &self,
        origin_file: &str,
        view_file: &str,
        source: &str,
        offset: usize,
    ) -> Option<ReferencesResult> {
        // The origin normally names the project. When it doesn't — a tab restored from a
        // previous session carries the view but not the registration that recorded where it
        // came from — fall back to the only project open. Bennu is one window, and with a
        // single project there is no ambiguity to resolve: refusing to answer because the
        // frontend could not say *which* project, when there is only one, is a worse answer
        // than the obvious one.
        // Three distinct ways this comes back empty, and from the outside they look identical
        // — "find usages did nothing". Naming which one it was is the difference between
        // diagnosing this in one step and guessing at it.
        let Some(slot) = self.library_view_slot(origin_file) else {
            eprintln!("bennu-be: find-usages in a library view — no project for origin {origin_file}");
            return None;
        };
        let Some(engine) = slot.semantics() else {
            eprintln!("bennu-be: find-usages in a library view — the reference index is still building");
            return None;
        };
        let result = engine.find_usages(view_file, source, offset);
        if result.is_none() {
            eprintln!("bennu-be: find-usages in a library view — the caret at {offset} in {view_file} classified to nothing");
        }
        result
    }

    pub fn find_usages(&self, file: &str, source: &str, offset: usize) -> Option<ReferencesResult> {
        if !understands(file) {
            return None;
        }
        let engine = self.semantics_for(file)?;
        engine.find_usages(file, source, offset)
    }

    /// The root of a call (`calls`) or type hierarchy for the symbol at `file`:`offset`, over the
    /// owning project's engine. `[]` when no project owns the file, its index is still building, or
    /// the caret isn't on something a hierarchy can be built from. Mirrors
    /// [`find_usages`](Self::find_usages).
    pub fn prepare_hierarchy(
        &self,
        file: &str,
        source: &str,
        offset: usize,
        calls: bool,
    ) -> Vec<bennu_intel::prelude::HierarchyItem> {
        let Some(engine) = self.semantics_for(file) else {
            return Vec::new();
        };
        engine.prepare_hierarchy(file, source, offset, calls)
    }

    /// One level of a hierarchy, expanded from a node's handle. `scope` is any project path — the
    /// file the hierarchy was opened from — because a node can perfectly well live in a different
    /// file from the one the question was asked in.
    pub fn hierarchy_step(
        &self,
        scope: &str,
        handle: &bennu_intel::prelude::HierarchyHandle,
        direction: bennu_intel::prelude::HierarchyDirection,
    ) -> Vec<bennu_intel::prelude::HierarchyItem> {
        let Some(engine) = self.semantics_for(scope) else {
            return Vec::new();
        };
        engine.hierarchy_step(handle, direction)
    }

    /// Every MyBatis mapper of the project owning `file`, as `(namespace, mapper .xml)`. Empty when
    /// no project owns it or its config graph isn't built yet.
    pub fn mapper_files(&self, file: &str) -> Vec<(String, String)> {
        self.config_for_file(file).map(|cfg| cfg.mapper_files()).unwrap_or_default()
    }

    /// The statement ids the project's mapper XMLs declare for `namespace` (a mapper interface's
    /// dotted name — `Outer$Inner` and `Outer.Inner` are the same), or `None` when no indexed
    /// mapper declares that namespace. `None` is "cannot say" — the config graph may still be
    /// building, or the interface may be annotation-only — and a caller must not read it as "no
    /// statements".
    pub fn mapper_statement_ids(&self, file: &str, namespace: &str) -> Option<Vec<String>> {
        let wanted = namespace.replace('$', ".");
        let cfg = self.config_for_file(file)?;
        if !cfg.mapper_files().iter().any(|(ns, _)| ns.replace('$', ".") == wanted) {
            return None;
        }
        let ids = cfg
            .mapper_statement_ids_of(&wanted)
            .into_iter()
            .collect();
        Some(ids)
    }

    /// The `(owner binary name, method name)` the caret at `file`:`offset` is on or calls, or `None`
    /// when it isn't on a method (or no project engine is ready).
    pub fn method_at(&self, file: &str, source: &str, offset: usize) -> Option<(String, String)> {
        if !understands(file) {
            return None;
        }
        match self.semantics_for(file)?.key_at(file, source, offset)? {
            bennu_intel::prelude::DeclKey::Method { owner, name } => Some((owner, name)),
            _ => None,
        }
    }

    /// The declaration at `file`:`offset` and what implements / overrides it, over the owning
    /// project's engine. `None` when no project owns the file, its index is still building, or the
    /// caret classifies to nothing. Mirrors [`find_usages`](Self::find_usages).
    pub fn implementations(
        &self,
        file: &str,
        source: &str,
        offset: usize,
    ) -> Option<(bennu_intel::prelude::DeclKey, Vec<bennu_intel::prelude::HierarchyItem>)> {
        if !understands(file) {
            return None;
        }
        self.semantics_for(file)?.implementations(file, source, offset)
    }

    /// [`implementations`](Self::implementations) for a caret inside a **library source view**: the
    /// view is under no project, so `origin_file` picks the index the implementors are in — the same
    /// rule as [`find_usages_from`](Self::find_usages_from).
    pub fn implementations_from(
        &self,
        origin_file: &str,
        view_file: &str,
        source: &str,
        offset: usize,
    ) -> Option<(bennu_intel::prelude::DeclKey, Vec<bennu_intel::prelude::HierarchyItem>)> {
        let Some(engine) = self.library_view_slot(origin_file).and_then(|s| s.semantics()) else {
            eprintln!("bennu-be: implementations in a library view — no ready index for origin {origin_file}");
            return None;
        };
        engine.implementations(view_file, source, offset)
    }

    /// The project a library source view's question goes to: the one owning `origin_file` (the
    /// project file the view was opened from), else the only project open. A tab restored from a
    /// previous session — or a view opened from a find-in-files hit — carries no origin, and with a
    /// single project open there is no ambiguity to refuse over.
    fn library_view_slot(&self, origin_file: &str) -> Option<Arc<ProjectSlot>> {
        self.slot_for_file(origin_file).or_else(|| self.sole_slot())
    }

    /// The semantic engine of the project owning `file`, or `None` when no project owns it or its
    /// index is still building. The two-line form every whole-project query starts with.
    fn semantics_for(&self, file: &str) -> Option<Arc<SemanticEngine>> {
        self.slot_for_file(file)?.semantics()
    }

    /// Resolve the symbol at `file`:`offset` to its DECLARATION site (go-to-declaration),
    /// over the owning project's semantic engine (which shares the whole-project reference
    /// index + resolver + source sets, built off-thread on open). `source` is the current
    /// (possibly-unsaved) buffer. Returns `None` when no project owns the file, the engine
    /// is still building, the caret isn't on a resolvable symbol, or the declaration lives
    /// in a JDK / dep-jar (no project source to open). Mirrors [`find_usages`](Self::find_usages).
    pub fn declaration(&self, file: &str, source: &str, offset: usize) -> Option<DeclarationTarget> {
        if !understands(file) {
            return None;
        }
        let _module = in_module_of(file);
        let engine = self.semantics_for(file)?;
        // A `None` here is what sends the editor down its fallback chain, at the end of which sits
        // the decompiled view. Saying so — with the classification that produced it — is the
        // difference between diagnosing "go-to opened a stub" in one step and guessing at it.
        let timing = crate::perf::phase_with("go-to", "engine.declaration", || file.to_string());
        let found = engine.declaration(file, source, offset);
        drop(timing);
        if found.is_none() {
            nav_log(format_args!(
                "declaration: nothing resolved at {file}:{offset} — the editor will fall back"
            ));
        }
        found.map(declaration_target_of)
    }

    /// The inherited ("super") members of the type declared at `file`:(`type_name`,`line`),
    /// over the owning project's semantic engine (which shares the whole-project resolver +
    /// source sets, built off-thread on open). `line` is the 1-based declaration line, to
    /// disambiguate a nested / same-simple-named type. Returns `[]` when no project owns the
    /// file, the engine is still building, or the type can't be resolved. Mirrors
    /// [`declaration`](Self::declaration).
    pub fn inherited_members(&self, file: &str, type_name: &str, line: i64) -> Vec<InheritedMember> {
        let Some(engine) = self.semantics_for(file) else {
            return Vec::new();
        };
        engine.inherited_members(file, type_name, line).into_iter().map(inherited_member_of).collect()
    }

    /// Resolve the symbol at `file`:`offset` to a hover card, over the owning project's
    /// semantic engine (which shares the whole-project reference index + resolver, built
    /// off-thread on open). `source` is the current (possibly-unsaved) buffer. Returns
    /// `None` when no project owns the file, the engine is still building, or the caret
    /// isn't on a symbol we can classify. Mirrors [`find_usages`](Self::find_usages).
    pub fn hover(&self, file: &str, source: &str, offset: usize) -> Option<HoverInfo> {
        if !understands(file) {
            return None;
        }
        let slot = self.slot_for_file(file)?;
        let _module = in_module_of(file);
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        // 1. The reference-index classifier: fields / methods / types (with Javadoc).
        if let Some(engine) = slot.semantics() {
            if let Some(mut info) = engine.hover(file, source, offset) {
                // The engine reads the doc off PROJECT source, which it has. A library's is in its
                // `-sources.jar` (or the JDK's `src.zip`) — archives this layer owns, and the whole
                // reason `Optional.orElseThrow` used to hover as a bare signature with nothing under
                // it while the project's own methods came with their documentation.
                if info.doc.is_none() {
                    info.doc = self.library_doc(&provider, &norm_path(&slot.root), &info);
                }
                // Which dependency it came out of. One hash probe per jar against central
                // directories already in memory — cheaper than the doc lookup above, which reads
                // an archive off disk — so it is asked outright rather than deferred behind a
                // spinner the card would have to be rebuilt for.
                let artifact = info
                    .owner
                    .as_deref()
                    .and_then(|owner| provider.origin_jar(owner))
                    .and_then(|jar| artifact_of_jar(&jar));
                let mut wire = hover_info_of(info);
                wire.artifact = artifact;
                return Some(wire);
            }
        }
        // 2. Fallback: a local variable / parameter isn't keyed in the reference index — resolve its
        //    TYPE via the provider's full (JDK-aware) resolver, so hovering a `var`/`val` (or any
        //    local) shows what it is. Runs on the provider, not the semantic engine (which is
        //    project-only and can't type a JDK `var`).
        provider.var_hover(source, offset).map(hover_info_of)
    }

    /// Write the method a call on another object is asking for, into that object's own class.
    ///
    /// See [`crate::create_method_in`] for the whole shape. Returns edits addressed by file — the
    /// member, plus an import per parameter or return type the target file does not already have.
    /// Empty whenever the answer would be a guess.
    pub fn create_method_in(
        &self,
        file: &str,
        source: &str,
        start: usize,
        end: usize,
    ) -> Vec<SourceEdit> {
        let Some(slot) = self.slot_for_file(file) else {
            return Vec::new();
        };
        let _module = in_module_of(file);
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        let Some(tree) = bennu_java::prelude::parse_java(source) else {
            return Vec::new();
        };
        // The types of the arguments and of what the result is used as come from the resolver when
        // there is one — `order.bill(c.address())` asks for `bill(Address arg1)`, not for `Object`.
        // Without one (a cold index) the call is read from the text alone, as it always was.
        let root_node = tree.root_node();
        let symbols = bennu_java::prelude::extract_symbols(source);
        let cache = bennu_java::prelude::InferCache::new();
        let resolver = self.caret_resolver_for(file);
        let types = resolver.as_deref().map(|r| {
            bennu_intel::prelude::ResolverCallTypes::new(
                root_node,
                source,
                &symbols,
                r as &dyn bennu_java::prelude::TypeResolver,
                &cache,
            )
        });
        let call = match &types {
            Some(t) => bennu_refactor::prelude::foreign_call_at_with(root_node, source, start, end, t),
            None => bennu_refactor::prelude::foreign_call_at(root_node, source, start, end),
        };
        let Some(call) = call else {
            return Vec::new();
        };
        // The receiver's type. `start` is the called name's first byte, which is exactly one past
        // the `.` — the position the inference expects.
        let Some(binary) = provider.receiver_type_at(source, start) else {
            return Vec::new();
        };
        // A dependency's class has no source to write into, and a decompiled stub is not a file
        // anyone can edit.
        let Some(engine) = slot.semantics() else {
            return Vec::new();
        };
        let Some(target) = engine.file_declaring(&binary) else {
            return Vec::new();
        };
        let root = norm_path(&slot.root);
        let Some(target_source) = read_project_source(&root, &target) else {
            return Vec::new();
        };
        let simple = binary.rsplit(['/', '$']).next().unwrap_or(&binary);
        // Where in that file the member goes, what it says, and which imports it needs — a
        // function of two strings, and tested as one (`bennu_intel::create_in`). What is left
        // here is the three things a test cannot do: resolve, look up, and read.
        //
        // An unambiguous simple name only: one several packages declare would be a guess about
        // which the CALL SITE meant, and a wrong import compiles against the wrong type.
        let fqn_of = |written: &str| {
            let candidates = provider.import_candidates(written);
            (candidates.len() == 1).then(|| candidates[0].clone())
        };
        bennu_intel::prelude::foreign_member_edits(
            &target_source,
            simple,
            &call,
            &crate::templates_facts::java_style_of_file(&target),
            &fqn_of,
            &|source, fqn| crate::intentions::import_edit_for(source, fqn),
        )
        .into_iter()
        .map(|e| SourceEdit {
            file: target.clone(),
            start: e.start,
            end: e.end,
            new_text: e.text,
        })
        .collect()
    }

    /// The documentation card for a **completion candidate**, named directly rather than found
    /// under a caret — what `bennu_completion_doc` answers for the row the popup has highlighted.
    ///
    /// Deliberately the same path as [`Self::hover`] past the classifier: project Javadoc from the
    /// engine, the library's own from its `-sources.jar` / `src.zip`, and the artifact it came out
    /// of. A popup that documented a method differently from the tooltip on the same method would
    /// be two answers to one question, and the difference would be invisible until it mattered.
    ///
    /// `file` locates the project, not the symbol: the candidate may be declared anywhere on the
    /// classpath, but which project's index and dependencies to resolve it against is decided by
    /// the buffer the completion was asked from.
    pub fn completion_doc(
        &self,
        file: &str,
        owner: &str,
        member: Option<&str>,
        is_field: bool,
    ) -> Option<HoverInfo> {
        if !understands(file) {
            return None;
        }
        let slot = self.slot_for_file(file)?;
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        let engine = slot.semantics()?;
        let mut info = engine.member_card(owner, member, is_field)?;
        if info.doc.is_none() {
            info.doc = self.library_doc(&provider, &norm_path(&slot.root), &info);
        }
        let artifact = info
            .owner
            .as_deref()
            .and_then(|o| provider.origin_jar(o))
            .and_then(|jar| artifact_of_jar(&jar));
        let mut wire = hover_info_of(info);
        wire.artifact = artifact;
        Some(wire)
    }

    /// What the **library's own source** documents about what a hover card resolved to.
    ///
    /// `None` whenever there is nothing honest to say: the card is about a local rather than a
    /// declaration, the owning type has no downloaded source, the file documents nothing for that
    /// member, or the member's name is overloaded at an arity nothing narrows — in which case the
    /// doc of the wrong overload would be worse than an empty card.
    fn library_doc(
        &self,
        provider: &NativeJavaProvider,
        root: &str,
        info: &IntelHoverInfo,
    ) -> Option<String> {
        let owner = info.owner.as_deref()?;
        let facts = self.source_facts(provider, root, owner)?;
        let doc = match info.member.as_deref() {
            // A type: its own block, found by simple name — the served entry is the OUTER file, so a
            // nested type's documentation is in it under its own name.
            None => {
                let simple = owner.rsplit(['/', '$']).next().unwrap_or(owner);
                facts.docs.types.get(simple).or(facts.docs.type_doc.as_ref())
            }
            Some(name) if info.kind == "field" => facts.docs.fields.get(name),
            // The overload the call bound to, by its parameter types — the block above THAT
            // declaration, the one go-to opens; arity alone when the call did not settle it.
            Some(name) => facts.docs.method_overload(name, info.params.as_deref(), info.arity),
        };
        doc.cloned()
    }

    /// Resolve the library/JDK type `name` references in `source` to an on-disk **source view** for
    /// go-to, returning `(path, offset, can_download)`. The view is, best-first: the REAL `.java`
    /// from the JDK's `src.zip`, then a dependency's `-sources.jar` (if downloaded), else a
    /// signatures-only **decompiled stub** from the class's bytecode. Cached under the profile's data
    /// dir so a second go-to reuses it. `None` when `name` doesn't resolve, is a PROJECT type (real
    /// source exists), or its bytecode isn't decodable. `offset` is the top of the file (member-
    /// precise jumps are a follow-up). `can_download` is `true` when we served a STUB for a
    /// third-party dependency (the project has deps and it isn't a JDK type) — the FE then offers the
    /// "Download sources" banner.
    pub fn decompiled_stub(&self, file: &str, source: &str, name: &str) -> Option<DecompiledView> {
        let slot = self.slot_for_file(file)?;
        let root = norm_path(&slot.root);
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        // The last-resort library jump is the one place that can open a decompiled view of code the
        // user wrote, so it says out loud what it decided and why. Set `BENNU_GOTO_LOG=1` and grep
        // the backend console for `[bennu-goto]`: the name asked for, the binary it resolved to, and
        // whether the project was judged to own it — which is the verdict that keeps this from
        // opening a stub of somebody's own class.
        let binary = provider.library_binary(source, name);
        nav_log(format_args!(
            "decompiled_stub: name={name:?} -> binary={binary:?} (None means the project owns it)"
        ));
        let binary = binary?;
        let (text, file_binary, is_stub) = self.serve_source_view(&provider, &root, &binary)?;
        let path = write_view(&file_binary, &text)?;
        // Land on what was asked for. This used to be a flat `0`: every go-to into a library — a
        // type, and a member reached through a static import — opened at the top of the file, which
        // on a decompiled stub is a banner and on a real source is the licence header. The type's
        // own declaration is the honest landing for a type; a member's name is better still, and
        // `member_jump_offset` falls back to the type when the word is not one.
        //
        // The word is a member when it is not the type's own simple name — which is exactly the
        // static-import shape (`…HandlerFunctions.http`, caret on `http`).
        let member = args_name_is_member(&binary, name).then(|| bennu_intel::prelude::LibraryMember {
            name: name.rsplit('.').next().unwrap_or(name).to_string(),
            is_field: false,
        });
        Some(DecompiledView {
            file: path,
            offset: member_jump_offset(&text, &binary, member.as_ref(), None),
            can_download: self.can_download_sources(&slot, &binary, is_stub),
        })
    }

    /// The source view for a **stack-trace frame** naming a library / JDK class — the click
    /// target behind a frame in the Run, Build or Test console that this project does not
    /// declare (those resolve to a real file straight from the class index).
    ///
    /// Where it lands is decided by what the view IS, which is the whole reason this is not
    /// just "open the file at the line":
    ///
    /// * **real source** (the JDK's `src.zip`, a downloaded `-sources.jar`) — the frame's line
    ///   number is a fact about that exact artifact, so it is used. An inner class lives in
    ///   its outer's compilation unit, and the frame's line is a line of that same unit, so
    ///   this stays right for nested classes.
    /// * **a decompiled stub** — the line numbers are fiction: the stub is a synthesized list
    ///   of signatures, and line 118 of it means nothing. So it lands on the METHOD the frame
    ///   named, which is the most precise honest answer, and the tab offers "Download
    ///   sources" — after which the lines are real.
    ///
    /// `root` is the project's root (which is also a path under itself, so it picks the slot
    /// like any file would). `None` when nothing resolves — a project type, an undecodable
    /// class, or no open project.
    pub fn frame_source(
        &self,
        root: &str,
        class: &str,
        method: Option<&str>,
        line: Option<u32>,
    ) -> Option<DecompiledView> {
        let slot = self.slot_for_file(root)?;
        let root_path = norm_path(&slot.root);
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        // A frame names a binary class (`com.acme.Order$Line`), which the resolver takes as
        // written. A nested one whose own bytecode we cannot serve falls back to its outer
        // type — the file that declares it.
        let outer = arbor_logscan::prelude::outer_class(class);
        let served = [class, outer].into_iter().find_map(|name| {
            let binary = provider.library_binary("", name)?;
            let view = self.serve_source_view(&provider, &root_path, &binary)?;
            Some((binary, view))
        });
        let (binary, (text, file_binary, is_stub)) = served?;

        let member = method.map(|name| bennu_intel::prelude::LibraryMember {
            name: name.to_string(),
            is_field: false,
        });
        let by_member = || member_jump_offset(&text, &binary, member.as_ref(), None);
        let jump = if is_stub {
            by_member()
        } else {
            line.and_then(|n| line_start_offset(&text, n)).unwrap_or_else(by_member)
        };
        let path = write_view(&file_binary, &text)?;
        Some(DecompiledView {
            file: path,
            offset: jump,
            can_download: self.can_download_sources(&slot, &binary, is_stub),
        })
    }

    /// The **dotted** static type of the expression spanning `[start, end)` in `source`.
    ///
    /// The bridge structural search uses for a `$x: com.acme.Order$` constraint. `None` means the
    /// classpath does not reach far enough to say — which the caller must report as *undecided*,
    /// never as "no": a filter that quietly drops what it could not read produces a count that
    /// looks complete and is short by however much the project failed to resolve.
    pub fn expression_type(
        &self,
        file: &str,
        source: &str,
        start: usize,
        end: usize,
    ) -> Option<String> {
        let slot = self.slot_for_file(file).or_else(|| self.sole_slot())?;
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        provider.infer_type_binary(source, start, end).map(|b| b.replace('/', "."))
    }

    /// The AST of `source`, typed against the project `file` belongs to.
    ///
    /// Falls back to an **untyped** tree rather than to nothing when no project is open: the
    /// structure is the parse's, and only the type annotations need a classpath, so a file opened
    /// on its own still gets a complete tree.
    pub fn ast_of(&self, file: &str, source: &str) -> bennu_java::prelude::AstNode {
        let Some(slot) = self.slot_for_file(file).or_else(|| self.sole_slot()) else {
            return bennu_java::prelude::lower_ast(source, None);
        };
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        provider.ast_of(source)
    }

    /// The **dotted** name of the type that the text spanning `[start, end)` in `source` *names*,
    /// or `None` when it names none.
    ///
    /// The companion of [`Self::expression_type`], and the pair is what answers structural
    /// search's `@type` / `@value`: `Files.copy(a, b)` and `files.copy(a, b)` are the same shape,
    /// and only asking both questions tells them apart. `None` here means "nothing on the
    /// classpath answers to this name", which the caller must still report as *undecided* — the
    /// classpath may simply not reach that far.
    pub fn type_name_at(
        &self,
        file: &str,
        source: &str,
        start: usize,
        end: usize,
    ) -> Option<String> {
        let text = source.get(start..end)?;
        let slot = self.slot_for_file(file).or_else(|| self.sole_slot())?;
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        provider.type_named(source, text).map(|b| b.replace('/', "."))
    }

    /// What a type **looks like inside** — its declared members, resolved.
    ///
    /// `type_text` is a type as *written* (`QFormDto`, `ResponseEntity<Order>`, `List<Item>`) or a
    /// qualified name; `file` supplies the imports a bare name is resolved against. The wrapper is
    /// unwrapped first, because a handler returning `ResponseEntity<Order>` is a handler that
    /// returns an `Order` and the envelope is never what you wanted to look at.
    ///
    /// `None` when nothing resolves — a type parameter, a primitive, a class the classpath cannot
    /// reach. That is a normal answer and not an error: the caller offers no expansion rather than
    /// reporting a failure.
    pub fn type_shape(&self, file: &str, type_text: &str) -> Option<ResolvedType> {
        let element = element_type_of(type_text);
        if element.is_empty() {
            return None;
        }
        let slot = self.slot_for_file(file).or_else(|| self.sole_slot())?;
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        // Only a bare name needs the file's imports, and only then is it worth a read. A caller
        // drilling down sends the qualified name it was handed, which resolves on its own.
        let source = if element.contains('.') {
            String::new()
        } else {
            std::fs::read_to_string(file).unwrap_or_default()
        };
        let binary = provider.type_named(&source, &element)?;
        let members = provider.members_of(&binary)?;
        Some(ResolvedType { binary, members })
    }

    /// The live provider of the project at `root` once its index is built: what the short commands read the library types
    /// a project names with. Reloading the libraries or rebuilding the index puts a new one here, which is how they know to
    /// read those types again. `None` while the project is not open or still building.
    pub fn ready_provider(&self, root: &str) -> Option<Arc<NativeJavaProvider>> {
        let slot = self.slot_for_root(root).or_else(|| self.slot_owning(root))?;
        if !slot.ready.load(Ordering::Relaxed) {
            return None;
        }
        let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
        Some(Arc::clone(&g))
    }

    /// The member tables of the type `name` means in `file` — the type's own first, then its supertypes' in the
    /// order the full-line completion's header lists them — with the binary name it resolved to. `imports_source`
    /// only needs the `import` lines: the name is resolved against those, and a whole buffer would be parsed again
    /// for every name asked. At most [`HEADER_SUPERTYPES`] tables are read; `None` when nothing resolves.
    pub fn header_type(
        &self,
        file: &str,
        imports_source: &str,
        name: &str,
    ) -> Option<(String, Vec<Arc<bennu_java::prelude::ClassMembers>>)> {
        const HEADER_SUPERTYPES: usize = 8;
        let slot = self.slot_for_file(file).or_else(|| self.sole_slot())?;
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        let binary = provider.type_named(imports_source, name)?;
        let mut tables = Vec::new();
        let (mut seen, mut todo) = (Vec::<String>::new(), vec![binary.clone()]);
        while let Some(next) = todo.pop() {
            if seen.contains(&next) || next == "java/lang/Object" || tables.len() >= HEADER_SUPERTYPES {
                continue;
            }
            seen.push(next.clone());
            let Some(members) = provider.members_of(&next) else {
                if next == binary {
                    return None;
                }
                continue;
            };
            todo.extend(members.superclass.iter().chain(members.interfaces.iter()).map(|t| t.binary_name.clone()));
            tables.push(members);
        }
        Some((binary, tables))
    }

    /// The binary name of the type of the expression left of the `.` just before `offset`, typed on `file`'s own
    /// provider — the receiver a completion at `offset` is a member list of. `None` when no index covers the file or the
    /// receiver does not type.
    pub fn receiver_type_for(&self, file: &str, source: &str, offset: usize) -> Option<String> {
        let slot = self.slot_for_file(file).or_else(|| self.sole_slot())?;
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        provider.receiver_type_at(source, offset)
    }

    /// Whether a bare type name resolves from `file`'s own imports, package and `java.lang` — the buffer's text is
    /// what is asked about, so an import not yet saved still counts. `false` when no index covers the file.
    pub fn type_resolves(&self, file: &str, source: &str, name: &str) -> bool {
        let Some(slot) = self.slot_for_file(file).or_else(|| self.sole_slot()) else {
            return false;
        };
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        let _module = in_module_of(file);
        provider.type_named(source, name).is_some()
    }

    /// Whether `candidate` is `wanted` or a subtype of it — the `+` in a type constraint.
    ///
    /// Both may be written in either form; the provider normalises. `false` when the hierarchy
    /// cannot be read, for the reason spelled out on `NativeJavaProvider::is_subtype_of`.
    pub fn is_subtype_of(&self, root: &str, candidate: &str, wanted: &str) -> bool {
        let Some(slot) = self.slot_for_file(root).or_else(|| self.sole_slot()) else {
            return false;
        };
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        provider.is_subtype_of(candidate, wanted)
    }

    /// Every root this service holds an index for — projects that have been built (or are building)
    /// and are therefore in memory, as opposed to workspace members that were only *opened* in the
    /// background. What "open and indexed" means to the project switcher.
    pub fn indexed_roots(&self) -> Vec<String> {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots.keys().map(|p| p.to_string_lossy().into_owned()).collect()
    }

    /// The dependency jars resolved for `root`, or empty when no project is open there / Maven
    /// never resolved. The classpath as it actually is, which is what any per-artifact reading
    /// (the library-bean scan) has to walk.
    pub fn dep_jars_of(&self, root: &str) -> Vec<String> {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots
            .get(&PathBuf::from(root))
            .map(|s| s.dep_jars.read().unwrap_or_else(|p| p.into_inner()).clone())
            .unwrap_or_default()
    }

    /// Classpath type names matching `typed`, as dot-form FQNs — the "Import class" index, asked
    /// by name. Empty before the index exists, which is the same answer as "nothing matches" and
    /// is the right one either way: a completion cannot wait.
    pub fn type_name_matches(&self, root: &str, typed: &str, limit: usize) -> Vec<String> {
        let Some(slot) = self.slot_for_file(root) else { return Vec::new() };
        // Asked with a file by the editor, with the root by the Spring extension: a root's module is
        // nobody's, and every name is offered.
        let _module = in_module_of(root);
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        provider.type_name_matches(typed, limit)
    }

    /// What a classpath type **is** — `class` / `interface` / `enum` / `record` / `annotation`.
    ///
    /// Answered from the member index the project already has open, which is the point: the
    /// alternative is re-reading the class file, and on the JDK tier there is no jar to re-read it
    /// out of. `None` when nothing resolves the name, which a caller renders as a plain class
    /// rather than as a guess.
    pub fn type_kind(&self, root: &str, binary: &str) -> Option<String> {
        let slot = self.slot_for_file(root)?;
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        provider.type_kind(binary)
    }

    /// The on-disk **source view** for a library/JDK `binary`, best-first: the REAL `.java` from the
    /// JDK's `src.zip`, then a dependency's `-sources.jar` (if downloaded), else a signatures-only
    /// decompiled stub. Returns `(text, file_binary, is_stub)` — `file_binary` is the OUTER type for
    /// real source (an inner class lives in its enclosing compilation unit), so the cached file is
    /// named after the type it declares. Shared by [`decompiled_stub`](Self::decompiled_stub) (plain
    /// go-to) and [`library_declaration`](Self::library_declaration) (in-library nav).
    fn serve_source_view(
        &self,
        provider: &NativeJavaProvider,
        root: &str,
        binary: &str,
    ) -> Option<(String, String, bool)> {
        if let Some(t) = provider.jdk_source_text(binary) {
            Some((t, outer_binary(binary), false))
        } else if let Some((t, outer)) = self.dep_source_text(root, binary) {
            Some((t, outer, false))
        } else {
            Some((provider.stub_for(binary)?, binary.to_string(), true))
        }
    }

    /// Whether to offer the "Download sources" banner: only for a STUB of a third-party dependency (a
    /// JDK stub has no Maven artifact; a project with no resolved deps can't fetch anything).
    /// The **project source** a library-shaped navigation actually resolved to.
    ///
    /// Reached when the "library" jump lands on a type the project declares — see the caller. The
    /// answer is shaped like a source view because that is what the editor is expecting, but the
    /// path is a real file in the project, so the tab that opens is the user's own code.
    ///
    /// `None` when no project source declares the owner (it was a library after all) or the member
    /// cannot be located in it — either way the caller falls through to the real library view.
    fn project_member_view(
        &self,
        slot: &ProjectSlot,
        target: &bennu_intel::prelude::LibraryTarget,
        overload: Option<&[bennu_java::prelude::TypeRef]>,
    ) -> Option<DecompiledView> {
        let engine = slot.semantics()?;
        let file = engine.file_declaring(&target.binary)?;

        // Read it the way every offset in the product is measured: the project's declared encoding,
        // newlines normalised. A raw UTF-8 read would fail on a Cp1252 legacy source and would put
        // the caret one byte further along for every CRLF line before it.
        let bytes = std::fs::read(&file).ok()?;
        let encoding = resolve_index_encoding(&norm_path(&slot.root));
        let text = bennu_project::prelude::normalize_newlines(
            &bennu_project::prelude::decode_for_index(&bytes, &encoding).text,
        );

        let offset = match &target.member {
            Some(member) => {
                let key = if member.is_field {
                    bennu_intel::prelude::DeclKey::Field {
                        owner: target.binary.clone(),
                        name: member.name.clone(),
                    }
                } else {
                    bennu_intel::prelude::DeclKey::Method {
                        owner: target.binary.clone(),
                        name: member.name.clone(),
                    }
                };
                // A record's accessor has no `method_declaration`: it is written once, as the
                // component in the header, which the field key finds.
                bennu_intel::prelude::find_overload_name_span(&text, &key, overload)
                    .or_else(|| {
                        bennu_intel::prelude::find_member_name_span(
                            &text,
                            &bennu_intel::prelude::DeclKey::Field {
                                owner: target.binary.clone(),
                                name: member.name.clone(),
                            },
                        )
                    })
                    .map(|(start, _)| start)
            }
            None => bennu_java::prelude::find_binary_type_name_span(&text, &target.binary)
                .map(|(start, _)| start),
        }?;

        Some(DecompiledView { file, offset, can_download: false })
    }

    fn can_download_sources(&self, slot: &ProjectSlot, binary: &str, is_stub: bool) -> bool {
        let has_deps = !slot.dep_jars.read().unwrap_or_else(|p| p.into_inner()).is_empty();
        is_stub && has_deps && !crate::sources_download::is_jdk_package(binary)
    }

    /// Go-to-declaration from a caret INSIDE a library/JDK source view (`view_source` = the library
    /// tab's buffer, `offset` = the caret). Resolves the target against the ORIGIN project's classpath
    /// resolver (`origin_file` picks the project — a library file is under no project root, so its own
    /// path can't), serves the target type's source view, and lands **member-precise** on the method /
    /// field (or the type declaration for a plain type reference). Returns a [`DecompiledView`] the FE
    /// opens exactly like the initial go-to — so navigation chains library → library. `None` when the
    /// caret isn't a resolvable type / member access.
    pub fn library_declaration(
        &self,
        origin_file: &str,
        view_source: &str,
        offset: usize,
    ) -> Option<DecompiledView> {
        let slot = self.slot_for_file(origin_file)?;
        let root = norm_path(&slot.root);
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        let target = provider.library_target_at(view_source, offset)?;
        // Which overload the call under the caret binds to — what picks the declaration to land on
        // when the name is declared more than once (`uri(Function)` for `uri(b -> …)`, not the
        // `uri(URI)` declared above it). Asked of the full resolver, the one that can read a library
        // method's parameter types; `None` keeps the first declaration, as before.
        let overload = target.member.as_ref().filter(|m| !m.is_field).and_then(|_| {
            let resolver = provider.shared_resolver()?;
            bennu_java::prelude::call_overload_at(view_source, offset, &*resolver)
        });
        let overload = overload.as_ref().map(|m| m.params.as_slice());

        // This is the LIBRARY jump, and it must never serve code the project wrote. It can reach
        // one: the receiver's type is inferred with the full, JDK-aware resolver, which succeeds on
        // things the project-only semantic engine cannot type — a lambda parameter whose type comes
        // through `List.stream().map(…)`, say. Go-to therefore fails first and falls through to
        // here, and without this check the answer was a decompiled stub of the user's own record.
        //
        // Owning the type is not a reason to give up, though: the owner is known, the member is
        // known, and the project has real source for both. So the answer is the real file — which
        // the editor opens exactly as it would open any other target, with no change on that side.
        let mut target = target;
        if provider.owns_type(&target.binary) {
            nav_log(format_args!(
                "library_declaration: {} is project code — resolving it in source",
                target.binary
            ));
            if let Some(view) = self.project_member_view(&slot, &target, overload) {
                return Some(view);
            }
            // The project owns the TYPE but not this MEMBER — it is INHERITED. `EEventoCode.name()`
            // is `java.lang.Enum.name()`: there is nothing in the enum's own source to land on, and
            // stopping here left go-to with no answer at all. Re-aim at the supertype that actually
            // declares it, which is where the member is written.
            let owner = declaring_supertype(&provider, &target)?;
            nav_log(format_args!(
                "library_declaration: the member is inherited — re-aiming at {owner}"
            ));
            target = bennu_intel::prelude::LibraryTarget { binary: owner, member: target.member };
            if provider.owns_type(&target.binary) {
                return self.project_member_view(&slot, &target, overload);
            }
        }

        let (text, file_binary, is_stub) = self.serve_source_view(&provider, &root, &target.binary)?;
        let jump = member_jump_offset(&text, &target.binary, target.member.as_ref(), overload);
        let path = write_view(&file_binary, &text)?;
        Some(DecompiledView {
            file: path,
            offset: jump,
            can_download: self.can_download_sources(&slot, &target.binary, is_stub),
        })
    }

    /// Hover INSIDE a library/JDK source view — the local/`var`/parameter/expression type at the
    /// caret, via the ORIGIN project's full (JDK-aware) resolver on the library buffer. `None` when
    /// the caret isn't on a typeable local (type/member signature hover is a follow-up). Mirrors the
    /// project-file hover's `var_hover` fallback, routed through the origin project's provider.
    pub fn library_hover(&self, origin_file: &str, view_source: &str, offset: usize) -> Option<HoverInfo> {
        let slot = self.slot_for_file(origin_file)?;
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        provider.var_hover(view_source, offset).map(hover_info_of)
    }

    /// REAL library source for `binary` from an already-downloaded dependency `-sources.jar`, plus
    /// the OUTER binary name (for the cache filename). `None` when no dep sources jar on disk holds
    /// it. Lazily builds + caches the per-root pool of opened sources jars (only those present on
    /// disk); [`refresh_dep_sources`](Self::refresh_dep_sources) clears it after a download.
    fn dep_source_text(&self, root: &str, binary: &str) -> Option<(String, String)> {
        let pool = self.dep_sources_pool(root);
        for zip in pool.iter() {
            if let Some(text) = zip.source_text(binary) {
                return Some((text, outer_binary(binary)));
            }
        }
        None
    }

    /// The per-root pool of opened dependency `-sources.jar`s, built lazily from the slot's resolved
    /// dep jars (only the sources jars that already exist on disk).
    fn dep_sources_pool(
        &self,
        root: &str,
    ) -> Arc<Vec<bennu_classpath::prelude::JavaSourceZip>> {
        let dep_jars = {
            let slot = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            slot.get(&PathBuf::from(root))
                .map(|s| s.dep_jars.read().unwrap_or_else(|p| p.into_inner()).clone())
                .unwrap_or_default()
        };
        // One `stat` per dependency jar (a couple of hundred at most) is what it costs to know the pool
        // is still the whole truth: a go-to is a click, not a keystroke.
        let on_disk = crate::sources_download::available_sources(&dep_jars).len();
        {
            let cache = self.dep_sources.lock().unwrap_or_else(|p| p.into_inner());
            if let Some((seen, pool)) = cache.get(root) {
                if *seen == on_disk {
                    return Arc::clone(pool);
                }
            }
        }
        // Build outside the lock (opening zips does I/O). A racing second builder is harmless — the
        // last insert wins and both hand back an equivalent pool.
        let pool = Arc::new(crate::sources_download::open_dep_source_zips(&dep_jars));
        // An empty jar list means the dependency tier has not landed yet — the pool built from it says
        // nothing, and keeping it would turn "asked too early" into "no sources, ever".
        if !dep_jars.is_empty() {
            self.dep_sources
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(root.to_string(), (on_disk, Arc::clone(&pool)));
        }
        pool
    }

    /// Drop the cached dependency-sources pool for `root`, so the next go-to rebuilds it and picks up
    /// a freshly-downloaded `-sources.jar`. Called after a successful "Download sources" fetch —
    /// both the per-class one below and the project-wide one in the `maven` domain.
    pub(crate) fn refresh_dep_sources(&self, root: &str) {
        self.dep_sources.lock().unwrap_or_else(|p| p.into_inner()).remove(root);
    }

    /// Fetch the `-sources.jar` for the dependency that owns the library type `name` (resolved via
    /// `file`'s buffer `source`) and reload the decompiled tab at `view_path` with the real source.
    /// Runs `mvn dependency:get` in the project dir (so its configured repositories apply) as a
    /// **tracked job**, on a background thread — the potentially-slow owning-jar search + Maven run
    /// stay OFF the IPC dispatcher. On completion emits `arbor://bennu/sources-ready { path, ok }`;
    /// on success the tab reloads with the real source, on failure the FE just clears its spinner
    /// (a toast explains why). `Err` fast only when the type isn't a resolvable library type.
    pub fn download_sources(
        &'static self,
        file: &str,
        source: &str,
        name: &str,
        view_path: &str,
        host: Option<Arc<dyn HostCaller>>,
        sink: Arc<dyn EventSink>,
    ) -> Result<String, String> {
        let slot = self.slot_for_file(file).ok_or("no open project owns this file")?;
        let root = norm_path(&slot.root);
        let jdk_version = slot.jdk_version.clone();
        let root_path = slot.root.clone();
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        // Cheap (index lookup) — fast-fail here so the FE gets an immediate error.
        let binary = provider
            .library_binary(source, name)
            .ok_or("this type isn't a resolvable library type")?;
        let dep_jars = slot.dep_jars.read().unwrap_or_else(|p| p.into_inner()).clone();
        let host = host.ok_or("no reverse channel to register the download job")?;

        // Everything the background thread needs, owned. The owning-jar scan (opens each dep jar) and
        // the Maven run happen here, not on the dispatcher.
        let svc: &'static IndexService = self;
        let (file, source, name, view_path) =
            (file.to_string(), source.to_string(), name.to_string(), view_path.to_string());
        std::thread::spawn(move || {
            let fail = |sink: &Arc<dyn EventSink>, msg: &str| {
                sink.emit(EVT_SOURCES_READY, json!({ "path": &view_path, "ok": false }));
                notify(sink, "Download sources failed", msg, "error");
            };
            let Some(jar) = crate::sources_download::find_owning_jar(&dep_jars, &binary) else {
                return fail(&sink, "No resolved dependency jar contains this type.");
            };
            let Some(gav) = crate::sources_download::gav_from_m2_jar(&jar) else {
                return fail(&sink, "Couldn't determine the dependency's Maven coordinates.");
            };
            let task = Task::start(
                Some(&host),
                &sink,
                TaskSpec::new(
                    format!("Download sources: {}", crate::sources_download::artifact_label(&gav)),
                    crate::sources_download::sources_artifact(&gav),
                )
                .category("Download")
                .system(),
            );
            let mvn = crate::dep_classpath::find_mvn_launcher(&root_path);
            let jdk_home = bennu_classpath::prelude::find_jdk_home(&jdk_version);
            match crate::sources_download::run_mvn_get_sources(&root_path, &mvn, jdk_home.as_deref(), &gav)
            {
                Ok((true, _log)) => {
                    // Pick up the freshly-downloaded jar and rewrite the tab file as real source.
                    svc.refresh_dep_sources(&root);
                    // Until this moment every type in that artifact answered "no source", and the
                    // memo holds negatives as firmly as hits — so without this the parameter names
                    // that just became knowable stay unknown for the rest of the session.
                    svc.forget_library_facts(&root);
                    let _ = svc.decompiled_stub(&file, &source, &name);
                    sink.emit(EVT_SOURCES_READY, json!({ "path": &view_path, "ok": true }));
                    task.ok();
                    notify(
                        &sink,
                        "Sources downloaded",
                        &format!("{} sources attached", crate::sources_download::artifact_label(&gav)),
                        "success",
                    );
                }
                Ok((false, log)) => {
                    let msg = sources_failure_reason(&log);
                    sink.emit(EVT_SOURCES_READY, json!({ "path": &view_path, "ok": false }));
                    task.fail(msg.clone());
                    notify(&sink, "Download sources failed", &msg, "error");
                }
                Err(e) => {
                    sink.emit(EVT_SOURCES_READY, json!({ "path": &view_path, "ok": false }));
                    task.fail(e.clone());
                    notify(&sink, "Download sources failed", &e, "error");
                }
            }
        });
        Ok(String::new())
    }

    /// The static type of an expression in `file`, **written the way source writes it**, plus the
    /// imports it needs.
    ///
    /// What a refactoring asks before it writes a declaration: `var` is not an answer on a Java 8
    /// project, and a raw `List` where the code said `List<String>` is a warning the user did not
    /// have before. `None` when no project owns the file, the index is not built, or the expression
    /// cannot be typed — and each of those is a refusal at the call site rather than a guess.
    pub fn infer_type_source(
        &self,
        file: &str,
        source: &str,
        start: usize,
        end: usize,
    ) -> Option<(String, Vec<String>)> {
        let slot = self.slot_for_file(file)?;
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        provider.infer_type_source(source, start, end)
    }

    /// [`Self::infer_type_source`], keeping "nothing inferred" apart from "inferred and unwritable".
    ///
    /// A file no project owns is [`Declarable::Unknown`] for the same reason a provider without a
    /// resolver is: no opinion, rather than an opinion that cannot be written.
    pub fn infer_type_detail(
        &self,
        file: &str,
        source: &str,
        start: usize,
        end: usize,
    ) -> bennu_intel::prelude::Declarable {
        let Some(slot) = self.slot_for_file(file) else {
            return bennu_intel::prelude::Declarable::Unknown;
        };
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        provider.infer_type_detail(source, start, end)
    }

    /// Importable FQNs for a simple type `name` written in `source`, **nearest first**, from the
    /// owning project's class-name index (JDK + dependency + project types). Empty when no project
    /// owns `file` or its index isn't built. Powers the "Import class" intention's candidate list.
    pub fn import_choices(
        &self,
        file: &str,
        source: &str,
        name: &str,
    ) -> bennu_intel::prelude::ImportChoices {
        let Some(slot) = self.slot_for_file(file) else {
            return Default::default();
        };
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        let _module = in_module_of(file);
        provider.import_choices(source, name)
    }

    /// The "Import static" picker's candidates for the bare member `name` used in `source` — the
    /// classes declaring a public static field or method of that name, nearest first. Same slot and
    /// provider lookup as [`import_choices`](Self::import_choices); empty when no project owns `file`.
    pub fn static_import_choices(
        &self,
        file: &str,
        source: &str,
        name: &str,
        kind: bennu_intel::prelude::StaticKind,
    ) -> bennu_intel::prelude::ImportChoices {
        let Some(slot) = self.slot_for_file(file) else {
            return Default::default();
        };
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        let _module = in_module_of(file);
        provider.static_import_choices(source, name, kind)
    }

    /// How many files of the project owning `file` import `fqn` outright, from its import census.
    /// `0` when no project owns the file or the census has not been built — "not used here" is the
    /// safe reading of "not known yet" for a caller that only ranks with it.
    pub fn import_count(&self, file: &str, fqn: &str) -> u32 {
        let Some(slot) = self.slot_for_file(file) else { return 0 };
        let census = Arc::clone(&slot.imports.read().unwrap_or_else(|p| p.into_inner()));
        census.count(fqn)
    }

    /// A cheap snapshot of the index for the project rooted at `root` (the index
    /// inspector). Never errors: an unbuilt / unknown project reports zeros +
    /// `ready = false`. Symbol counts are read from the slot's cache (populated on the
    /// last full build) rather than re-walking the project; config counts come from the
    /// live [`ConfigResolver`] when built. `jar_count` is read cheaply from the cached
    /// `target/bennu-classpath.txt` (0 until a build/run has resolved the classpath — we
    /// never shell out to `mvn` here).
    pub fn index_stats(&self, root: &str) -> IndexStats {
        let root_path = PathBuf::from(root);
        let slot = {
            let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            slots.get(&root_path).map(Arc::clone)
        };
        let Some(slot) = slot else {
            // No project open at this root — an all-zero, not-ready snapshot.
            return IndexStats {
                types: 0,
                members: 0,
                jdk_version: String::new(),
                jar_count: 0,
                actions: 0,
                beans: 0,
                relations: 0,
                type_names: 0,
                ready: false,
                engine: String::new(),
                provider_stage: String::new(),
            };
        };

        let (actions, beans, relations) = {
            let g = slot.config.read().unwrap_or_else(|p| p.into_inner());
            match g.as_ref() {
                Some(cfg) => (cfg.action_count(), cfg.bean_count(), cfg.relation_count()),
                None => (0, 0, 0),
            }
        };

        IndexStats {
            types: slot.types.load(Ordering::Relaxed),
            members: slot.members.load(Ordering::Relaxed),
            jdk_version: slot.jdk_version.clone(),
            // The dependency jars the INDEX resolver loaded (its own tier) — reflects what
            // completion/validation resolve against, independent of whether `mvn` re-ran this
            // session. Falls back to the Build's cached `target/bennu-classpath.txt` when the index
            // has no dep tier yet (still building, or dep resolution off/failed) — never a shell-out.
            jar_count: {
                let n = slot.dep_jars.read().unwrap_or_else(|p| p.into_inner()).len();
                if n > 0 { n } else { cached_jar_count(&slot.root) }
            },
            actions,
            beans,
            relations,
            type_names: slot.type_names.load(Ordering::Relaxed),
            ready: slot.ready.load(Ordering::Relaxed),
            // Filled by the caller that knows the project kind — see `index_stats::for_agent`.
            // Not here, because this method is also the editor's own poll and the editor already
            // knows which project it opened.
            engine: String::new(),
            provider_stage: stage::label(slot.provider_stage.load(Ordering::Relaxed)).to_string(),
        }
    }

    /// The per-kind entry list for the index inspector, read off the already-built
    /// structures for the project rooted at `root` (no re-walk / re-parse). `kind` is one
    /// of `"members"` / `"jars"` / `"jdk"` / `"beans"` / `"actions"` / `"relations"`
    /// (`"types"` is served by `bennu_class_index`). Returns `[]` for an unknown root, an
    /// unrecognised kind, or a kind whose source isn't available yet (still building / no
    /// config) — the FE degrades gracefully.
    pub fn index_entries(&self, root: &str, kind: &str) -> Vec<IndexEntry> {
        let slot = {
            let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
            slots.get(&PathBuf::from(root)).map(Arc::clone)
        };
        let Some(slot) = slot else {
            return Vec::new();
        };
        match kind {
            "members" => self.member_entries(&slot),
            "jars" => {
                // The resolver's own dep jars when present, else the Build's `target/` classpath.
                let g = slot.dep_jars.read().unwrap_or_else(|p| p.into_inner());
                if g.is_empty() {
                    jar_entries(&slot.root)
                } else {
                    g.iter().filter_map(|e| jar_entry_of(e)).collect()
                }
            }
            "jdk" => jdk_entries(&slot),
            "beans" | "actions" | "relations" => config_entries(&slot, kind),
            _ => Vec::new(),
        }
    }

    /// The project's members (methods + fields) from the built index, one [`IndexEntry`]
    /// each: primary = simple name, secondary = owning FQCN (dotted) + signature, file =
    /// the declaring source, line = the declaring type's line (from the class cache — the
    /// index has no per-member line). `[]` while the index is still building.
    fn member_entries(&self, slot: &Arc<ProjectSlot>) -> Vec<IndexEntry> {
        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };
        // fqcn (dotted) → declaring type's 1-based line, from the class navigator cache.
        let line_of: HashMap<String, i64> = {
            let classes = slot.classes.read().unwrap_or_else(|p| p.into_inner());
            classes.iter().map(|c| (c.fqcn.clone(), c.line as i64)).collect()
        };
        provider
            .project_members()
            .into_iter()
            .map(|m| {
                let owner_dotted = m.owner_binary.replace('/', ".");
                let secondary = if m.signature.is_empty() {
                    owner_dotted.clone()
                } else {
                    format!("{owner_dotted} · {}", m.signature)
                };
                let file = (!m.file.is_empty()).then(|| m.file.clone());
                // Line only when we have an openable file AND a known declaring-type line.
                let line = file.as_ref().and(line_of.get(&owner_dotted).copied());
                // A member is a method or a field, and a list that draws the same mark for both
                // is a list you have to read the signature of to tell them apart.
                let kind = if m.signature.is_empty() { "field" } else { "method" };
                IndexEntry { primary: m.name, secondary, file, line, kind: kind.to_string() }
            })
            .collect()
    }

    /// The root (forward-slashed) of the OPEN project owning `file` (longest-prefix match),
    /// or `None` when no project is open at a prefix of `file`. Lets a handler that needs the
    /// project's JSP set (e.g. the include-aware form tree) reuse the exact root the index was
    /// opened at, rather than re-deriving it from the filesystem.
    pub fn root_for_file(&self, file: &str) -> Option<String> {
        self.slot_for_file(file).map(|s| norm_path(&s.root))
    }

    /// The open project owning `file` — its forward-slashed root and whether its build has finished —
    /// or `None` when no indexed project contains it.
    pub fn file_owner(&self, file: &str) -> Option<(String, bool)> {
        self.slot_for_file(file).map(|s| (norm_path(&s.root), s.ready.load(Ordering::Relaxed)))
    }

    /// Every open project's root, in the form the slot map is keyed by (built or still building).
    pub fn open_roots(&self) -> Vec<String> {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots.keys().map(|root| root.to_string_lossy().to_string()).collect()
    }

    /// The config resolver of the project rooted at `root`, if built.
    ///
    /// The by-root twin of [`config_for_file`](Self::config_for_file), for a PANEL rather than a
    /// caret: the endpoints catalog is a question about the project, and re-parsing the struts
    /// fragments to answer it would be a second copy of a graph this slot already holds
    /// resolved. `None` while the index is still building, which the caller reports as "not
    /// ready" rather than as "no endpoints".
    pub fn config_for_root(&self, root: &str) -> Option<Arc<ConfigResolver>> {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        let slot = slots.get(&PathBuf::from(root))?;
        let g = slot.config.read().unwrap_or_else(|p| p.into_inner());
        let cfg = g.as_ref().map(Arc::clone);
        cfg
    }

    /// The config resolver of the project owning `file`, if built.
    fn config_for_file(&self, file: &str) -> Option<Arc<ConfigResolver>> {
        let slot = self.slot_for_file(file)?;
        let g = slot.config.read().unwrap_or_else(|p| p.into_inner());
        g.as_ref().map(Arc::clone)
    }

    /// Incrementally patch one file after an edit: re-extract JUST that file and apply its
    /// records to the live provider's **in-memory overlay** — NO disk write, NO provider
    /// rebuild, NO JDK re-resolve. `source == None` means the file was deleted. Runs
    /// synchronously off the IPC read loop (the serve loop dispatches each request on its
    /// own thread), triggered by the debounced `bennu_did_change { file, text }` handler.
    ///
    /// Why memory-only: the persisted `symbols.blob` / `names.fst` are **memory-mapped** by
    /// the live provider for its whole lifetime. Overwriting/truncating them here — as a
    /// re-persist would — fails on Windows with os error 1224 ("user-mapped section open")
    /// on every keystroke, and re-resolving the JDK classpath (reopening rt.jar's ZIP dir)
    /// pegs the CPU. Instead the resolver keeps an interior-mutable overlay: this patch
    /// updates the edited file's types in that overlay so completion reflects the edit
    /// immediately, while the mmap'd files stay untouched until the next full build /
    /// reindex (which persists into a fresh generation dir and swaps in a new provider,
    /// clearing the overlay). The semantic engine is NOT rebuilt here (its O(N) reference
    /// walk stays a full-build cost) — an unsaved edit's find-usages/rename runs against
    /// the current buffer over the last engine, the documented preview-first behavior.
    pub fn patch_file(&self, file: &str, source: Option<&str>) {
        let Some(slot) = self.slot_for_file(file) else { return };

        // A config (`.xml`) edit changes the config graph, not the Java index → rebuild the
        // config resolver rather than mis-parsing XML as Java. This is O(whole project), so it
        // is COALESCED onto a background worker (never per-keystroke) — see the doc of
        // `schedule_config_rebuild`. That is why editing XML no longer thrashes the disk like a
        // Java edit's cheap in-memory overlay never did.
        if is_xml_config(file) {
            self.schedule_config_rebuild(&slot);
            return;
        }
        if !is_java(file) {
            return; // nothing to re-index for this file kind
        }
        self.patch_java_files(&slot, &[(PathBuf::from(file), source)]);
    }

    /// [`Self::patch_file`] for several files at once — a deleted folder, a restored delete — in ONE
    /// pass over the index. `None` text means the file is gone. Files of kinds other than Java are
    /// left to their own paths (config rebuild, nothing), exactly as `patch_file` does.
    /// The one door for a file that changed ON DISK (written, created, pasted, restored, renamed,
    /// deleted) as opposed to a buffer being typed in: besides the index, the framework models — Spring
    /// beans, JPA, validation, Jackson — read the project's files and are refreshed too (coalesced, so a
    /// batch costs one refresh). Every handler that writes a file goes through here.
    pub fn patch_files(&self, files: &[(String, Option<String>)]) {
        for (f, _) in files {
            crate::frameworks::FrameworkService::global().schedule_refresh(f);
        }
        self.patch_files_index_only(files);
    }

    /// [`Self::patch_files`] without the framework refresh — for a caller that schedules it itself.
    fn patch_files_index_only(&self, files: &[(String, Option<String>)]) {
        let java: Vec<(&str, Option<&str>)> =
            files.iter().filter(|(f, _)| is_java(f)).map(|(f, t)| (f.as_str(), t.as_deref())).collect();
        if let Some(slot) = java.first().and_then(|(f, _)| self.slot_for_file(f)) {
            let batch: Vec<(PathBuf, Option<&str>)> = java.iter().map(|(f, t)| (PathBuf::from(f), *t)).collect();
            self.patch_java_files(&slot, &batch);
        }
        // A config file in the batch rebuilds the config graph once, however many there are.
        if let Some((f, _)) = files.iter().find(|(f, _)| is_xml_config(f)) {
            if let Some(slot) = self.slot_for_file(f) {
                self.schedule_config_rebuild(&slot);
            }
        }
    }

    /// Apply a batch of `.java` patches to the live index in ONE pass — the shared body of both a
    /// single edited buffer ([`Self::patch_file`]) and a whole set of files that changed behind the
    /// editor's back ([`Self::sync_external_changes`]).
    ///
    /// Batched because the per-file work is not all per-file: snapshotting the project-wide
    /// simple→binary map and sweeping the class-navigator cache are each O(project), so doing them
    /// once per file turns a few hundred files into a quadratic stall. Here they happen once for
    /// the whole batch, which is what makes it safe to hand this everything a `git checkout` moved.
    fn patch_java_files(&self, slot: &Arc<ProjectSlot>, files: &[(PathBuf, Option<&str>)]) {
        if files.is_empty() {
            return;
        }
        // A build in flight will install state read from disk before these edits: keep them to
        // replay on top of it (see `held_patches`). Applied now as well, to whatever is live.
        if !slot.ready.load(Ordering::Relaxed) {
            let mut held = slot.held_patches.lock().unwrap_or_else(|p| p.into_inner());
            for (path, source) in files {
                held.insert(path.clone(), source.map(str::to_string));
            }
        }

        // Buffer-edit bookkeeping for the out-of-code-block cache: bump the global count + each
        // file's own count. A file A's resolver revision is `total − per_file[A]`, so editing A
        // leaves A's own cache valid (both counts rise together) while it invalidates every OTHER
        // file's cache that might depend on A's now-changed types.
        {
            let mut g = self.patch_counts.lock().unwrap_or_else(|p| p.into_inner());
            for (path, _) in files {
                g.total = g.total.wrapping_add(1);
                *g.per_file.entry(path.clone()).or_insert(0) += 1;
            }
        }

        // Each file is parsed and its symbols extracted ONCE; the type map, the provider overlay and
        // the class navigator below all read that one `FileSymbols` (they used to extract it again
        // apiece). A batch is extracted in parallel — `parallel_map` is serial for a handful of files,
        // so a single edited buffer pays no thread start-up.
        let extracted: Vec<Option<FileSymbols>> =
            bennu_intel::prelude::parallel_map(files, |(_, source)| source.map(bennu_java::prelude::extract_symbols));

        let provider = {
            let g = slot.provider.read().unwrap_or_else(|p| p.into_inner());
            Arc::clone(&g)
        };

        // Update the project-wide simple→binary map from the patched files' OWN type decls
        // (a renamed/added/removed type in one of them), without re-scanning the project.
        // Cross-file type references still resolve — every other file's types are already
        // in the map from the last full build.
        //
        // The map is read through the lock while the records are built, not cloned out of it: a
        // clone is O(every type in the project) per keystroke, and the lock has no other reader than
        // the build, which has long finished, and other patches, which this serializes harmlessly.
        //
        // Each file's records (its `Symbol`s carry the resolved members) are what the live provider's
        // in-memory overlay is patched with — no disk, no rebuild. A delete (`source == None`) applies
        // an empty record set, which drops the file's prior overlay entries.
        let patches: Vec<Vec<Symbol>> = {
            let mut simple = slot.simple_names.lock().unwrap_or_else(|p| p.into_inner());
            for fs in extracted.iter().flatten() {
                merge_symbol_types(&mut simple, fs);
            }
            let simple: &BTreeMap<String, String> = &simple;
            let work: Vec<(&PathBuf, Option<&FileSymbols>)> =
                files.iter().map(|(path, _)| path).zip(extracted.iter().map(Option::as_ref)).collect();
            bennu_intel::prelude::parallel_map(&work, |&(path, fs)| {
                // Resolve a wildcard-imported supertype/return/param to the exact package via the live
                // resolver's project view (the merged `simple` map is lossy on same-name collisions).
                // Built per call because `&dyn Fn` is not `Sync` and the workers share `provider`.
                let is_project = |b: &str| provider.is_project_type(b);
                fs.map(|fs| {
                    file_records_from_symbols(path, fs, simple, u32::MAX / 2, &is_project)
                        .into_iter()
                        .map(|r| r.symbol)
                        .collect()
                })
                .unwrap_or_default()
            })
        };
        // Keyed by the normalized path, which is also the FE `file` string, so the overlay's
        // per-file rename/remove bookkeeping matches on the next edit.
        for ((path, _), symbols) in files.iter().zip(&patches) {
            provider.apply_file_patch(&norm_path(path), symbols);
        }

        // Go-to-Class reflects a rename without a full rebuild — and so do completion and "Import
        // class": a type created, renamed or moved is offered (from its new package) at once, rather
        // than after the next rebuild. Only a change to the set of types costs anything here.
        let changes = refresh_class_cache_for_files(slot, files, &extracted);
        provider.update_project_types(&changes.removed, &changes.added);
        // The config graph's annotation beans (`@Service`, `@Component`, a Struts action's class) are
        // collected from the project's types: one created, renamed or deleted is a new graph — JSP
        // action → class, XML bean references and the Beans tab read it. Coalesced, and only when the
        // set of types moved, never on an edit inside one.
        if !changes.removed.is_empty() || !changes.added.is_empty() {
            self.schedule_config_rebuild(slot);
        }

        // Find-usages and rename reflect the edit too. Their reference index used to be a pure
        // build artefact — walked when the project opened and left alone until something rebuilt
        // it — so a method you had just written had no usages, and one you had just stopped calling
        // still had its old ones. Go-to kept working throughout, because it reads the live buffer
        // through the resolver, which is what made the disagreement so hard to place.
        //
        // Cheap by construction: withdrawing a file's edges visits only the buckets it is in, and
        // the files that resolve against it are re-walked only when its *declaration surface*
        // moved — a fingerprint over what it declares, blind to method bodies. Typing inside a
        // method is one file's parse, so this can sit on the same debounced edit as everything
        // else here. Runs AFTER the provider patch above, since the walk resolves through it.
        refresh_reference_index(slot, files);

        // The index now understands these files as given — record it, so a later validation can
        // tell an edit it already absorbed from one made behind its back.
        {
            let mut g = slot.indexed_hashes.lock().unwrap_or_else(|p| p.into_inner());
            for (path, source) in files {
                let key = norm_path(path);
                match source {
                    Some(src) => {
                        g.insert(key, bennu_intel::prelude::source_hash(src));
                    }
                    None => {
                        g.remove(&key);
                    }
                }
            }
        }
    }

    /// Bring the index back in line with the disk for every file that changed outside the editor,
    /// and return how many needed it.
    ///
    /// Validation reads its sources fresh off disk but *resolves* them against the index. When a
    /// file is edited elsewhere — a `git checkout`, another IDE, a code generator — the two
    /// disagree: the changed file's own diagnostics update, but every type it declares still
    /// resolves to the members it had at the last build, so errors in the files that USE it neither
    /// appear nor clear. The only way out was a manual "Rebuild index".
    ///
    /// The fix is the cheap path, not a rebuild: re-extract those files' symbols into the
    /// resolver's overlay. Nothing is re-read (the caller already holds the text) and nothing is
    /// re-persisted. It also makes the diagnostic cache do the right thing on its own — the patched
    /// types' member signatures change, so every file whose recorded dependencies name them
    /// re-validates instead of being served from cache.
    ///
    /// This runs at validation time; between validations the filesystem watcher feeds the same
    /// batch path ([`Self::sync_disk_changes`]), reference index included.
    fn sync_external_changes(&self, sources: &[(PathBuf, String)]) -> usize {
        let Some((first, _)) = sources.first() else { return 0 };
        let Some(slot) = self.slot_for_file(&norm_path(first)) else { return 0 };

        let stale: Vec<(PathBuf, Option<&str>)> = {
            let known = slot.indexed_hashes.lock().unwrap_or_else(|p| p.into_inner());
            sources
                .iter()
                .filter(|(path, text)| known.get(&norm_path(path)) != Some(&bennu_intel::prelude::source_hash(text)))
                // Normalized here so the overlay key matches the one a buffer edit would use for
                // the same file — the paths from the disk walk are the OS spelling.
                .map(|(path, text)| (PathBuf::from(norm_path(path)), Some(text.as_str())))
                .collect()
        };
        if stale.is_empty() {
            return 0;
        }
        eprintln!(
            "bennu-be: {} file(s) changed outside the editor — re-indexed before validating",
            stale.len()
        );
        self.patch_java_files(&slot, &stale);
        stale.len()
    }

    /// Bring the index in line with paths the filesystem watcher saw change behind the editor — a
    /// `git checkout`, another IDE, a code generator — in ONE batch, off the watcher thread (see
    /// [`crate::external_sync`], which debounces and calls this).
    ///
    /// Without it nothing fed such changes into the index between validations, so after a checkout
    /// completion and find-usages answered about the files as they were.
    ///
    /// Each path is either a `.java` file or a directory that appeared, vanished or moved (its files
    /// come with it). Only files whose content differs from what the index was last given are
    /// re-indexed, so the echo of the editor's own save is a no-op by content, and a file the editor
    /// edited moments ago is left alone entirely: the buffer is newer than the disk there.
    ///
    /// A project whose build is still running is handed back in `deferred`: the build reads the disk
    /// itself, but it may have read a file before the change, and the caller retries once it is ready.
    pub fn sync_disk_changes(&self, paths: Vec<PathBuf>) -> DiskSync {
        let mut by_slot: Vec<(Arc<ProjectSlot>, Vec<PathBuf>)> = Vec::new();
        for path in paths {
            let Some(slot) = self.slot_owning(&norm_path(&path)) else { continue };
            match by_slot.iter_mut().find(|(s, _)| Arc::ptr_eq(s, &slot)) {
                Some((_, group)) => group.push(path),
                None => by_slot.push((slot, vec![path])),
            }
        }
        let mut outcome = DiskSync::default();
        for (slot, group) in by_slot {
            let one = self.sync_slot_from_disk(&slot, group);
            outcome.patched += one.patched;
            outcome.deferred.extend(one.deferred);
        }
        outcome
    }

    /// [`sync_disk_changes`](Self::sync_disk_changes) for the paths of one project.
    fn sync_slot_from_disk(&self, slot: &Arc<ProjectSlot>, paths: Vec<PathBuf>) -> DiskSync {
        if !slot.ready.load(Ordering::Relaxed) {
            return DiskSync { patched: 0, deferred: paths };
        }
        let files = changed_java_files(slot, paths);
        if files.is_empty() {
            return DiskSync::default();
        }
        // A checkout that brings in, removes or changes a `@Service` changes the bean model too.
        // Coalesced: the burst costs one framework refresh.
        for path in &files {
            crate::frameworks::FrameworkService::global().schedule_refresh(&norm_path(path));
        }

        // Read the whole burst in parallel — a checkout can move hundreds of files — and decide
        // afterwards. Decoded exactly as the full build decodes, or a Cp1252 file would re-index
        // as mojibake and hash differently from the baseline.
        let plan = encoding_plan(&norm_path(&slot.root));
        let root = &slot.root;
        let echo = EditOrder::global();
        let read_at = Instant::now();
        let states = bennu_intel::prelude::parallel_map(&files, |path| {
            if echo.edited_within(&norm_path(path), read_at, crate::external_sync::EDITOR_ECHO_WINDOW) {
                return DiskState::Skip;
            }
            if !path.exists() {
                return DiskState::Gone;
            }
            if !path.is_file() || !bennu_intel::prelude::is_indexed_source(root, path) {
                return DiskState::Skip;
            }
            match bennu_intel::prelude::read_source_for_index(path, &plan) {
                Some(decoded) => DiskState::Text(decoded.text),
                None => DiskState::Skip,
            }
        });

        // Checked again now that the (slow) reads are done: an edit that arrived meanwhile makes the
        // text just read the OLDER one.
        let decided_at = Instant::now();
        let stale: Vec<(PathBuf, Option<String>)> = {
            let known = slot.indexed_hashes.lock().unwrap_or_else(|p| p.into_inner());
            files
                .iter()
                .zip(states)
                .filter_map(|(path, state)| {
                    let key = norm_path(path);
                    if echo.edited_within(&key, decided_at, crate::external_sync::EDITOR_ECHO_WINDOW) {
                        return None;
                    }
                    match state {
                        DiskState::Skip => None,
                        DiskState::Gone => known.contains_key(&key).then(|| (PathBuf::from(key), None)),
                        DiskState::Text(text) => (known.get(&key) != Some(&bennu_intel::prelude::source_hash(&text)))
                            .then(|| (PathBuf::from(key), Some(text))),
                    }
                })
                .collect()
        };
        if stale.is_empty() {
            return DiskSync::default();
        }
        eprintln!("bennu-be: {} file(s) changed on disk — re-indexing", stale.len());
        let batch: Vec<(PathBuf, Option<&str>)> =
            stale.iter().map(|(path, text)| (path.clone(), text.as_deref())).collect();
        self.patch_java_files(slot, &batch);
        DiskSync { patched: batch.len(), deferred: Vec::new() }
    }

    /// Schedule a coalesced, off-request-thread rebuild of the config graph after a `.xml` edit.
    ///
    /// A rebuild is O(whole project). Running it synchronously on every debounced keystroke (the
    /// old behavior) stacks N concurrent whole-project disk walks — that is what made XML editing
    /// "tremendously slow" while Java stayed smooth (Java takes a cheap in-memory overlay patch).
    /// This instead:
    ///   * bumps `requested` (the newest version a rebuild must reach), and
    ///   * ensures **exactly one** worker thread is active per slot; a keystroke arriving while a
    ///     rebuild runs just advances `requested`, and the worker re-runs once more at the end.
    /// So a burst of edits collapses into one rebuild + at most one trailing rebuild, never a
    /// pile-up. The short coalescing sleep batches a typing burst before the (slow) rebuild fires.
    fn schedule_config_rebuild(&self, slot: &Arc<ProjectSlot>) {
        let cr = &slot.config_rebuild;
        cr.requested.fetch_add(1, Ordering::SeqCst);
        // If a worker already owns the rebuild, it will observe this newer `requested` and re-run.
        if cr.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let slot = Arc::clone(slot);
        std::thread::spawn(move || {
            let svc = IndexService::global();
            let cr = &slot.config_rebuild;
            loop {
                // Absorb the rest of a typing burst before paying for the whole-project rebuild.
                std::thread::sleep(Duration::from_millis(CONFIG_REBUILD_COALESCE_MS));
                let target = cr.requested.load(Ordering::SeqCst);
                svc.rebuild_config(&slot);
                // Edits that landed DURING the (slow) rebuild advanced `requested` past `target`
                // → loop again to catch them; otherwise try to retire the worker.
                if cr.requested.load(Ordering::SeqCst) != target {
                    continue;
                }
                cr.running.store(false, Ordering::SeqCst);
                // Close the lost-wakeup race: an edit between the check above and this store bumps
                // `requested` then sees `running == true` and returns, trusting us. Re-check and
                // re-acquire ownership if so; if another edit already claimed it, let that one run.
                if cr.requested.load(Ordering::SeqCst) == target || cr.running.swap(true, Ordering::SeqCst) {
                    break;
                }
            }
        });
    }

    /// Re-parse + re-ingest the project's config graph (after a struts/spring/tiles XML edit),
    /// swapping the live [`ConfigResolver`] in. Non-fatal on failure. Runs on the coalescing
    /// worker (see [`schedule_config_rebuild`]), never directly on the keystroke path.
    fn rebuild_config(&self, slot: &Arc<ProjectSlot>) {
        let inputs = discover_web_inputs(&slot.root);
        // Same reasoning as the initial build: the beans come from Java, the guard is about XML.
        // Leaving it as it was here would have let a project's beans appear on the first index and
        // vanish on the first edit.
        let annotation_beans = self.annotation_beans_cached(slot);
        if inputs.struts_roots.is_empty()
            && inputs.spring_files.is_empty()
            && annotation_beans.is_empty()
        {
            return;
        }
        let (graph, _report) = bennu_web::prelude::build_web_graph(&inputs);
        // Config `config-*` files are read back into OWNED memory (no lingering mmap), so
        // re-ingesting into the current gen dir is safe to overwrite. Snapshot the path.
        let index_dir = slot.index_dir.read().unwrap_or_else(|p| p.into_inner()).clone();
        match ingest_config_graph(&graph, &index_dir, &annotation_beans) {
            Ok(cfg) => {
                *slot.config.write().unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(cfg));
            }
            Err(e) => eprintln!("bennu-be: config rebuild failed: {e}"),
        }
    }

    /// Annotation-declared beans (`@Service`/`@Component`/…) for the config resolver's fallback,
    /// cached per slot and keyed by the Java-edit generation (`patch_counts.total`). A config-only
    /// XML edit — the common case while typing in `struts.xml` — reuses the cache and skips the
    /// whole-project source re-read + re-decode entirely. The cache is recomputed once after any
    /// Java edit, so an added/removed `@Service` is still reflected on the next config rebuild.
    fn annotation_beans_cached(&self, slot: &Arc<ProjectSlot>) -> Arc<Vec<AnnotationBean>> {
        let java_gen = self.patch_counts.lock().unwrap_or_else(|p| p.into_inner()).total;
        {
            let g = slot.config_rebuild.beans.lock().unwrap_or_else(|p| p.into_inner());
            if let Some((gen, beans)) = g.as_ref() {
                if *gen == java_gen {
                    return Arc::clone(beans);
                }
            }
        }
        let ProjectSources { sources, .. } =
            read_java_sources(&slot.root, &encoding_plan(&norm_path(&slot.root)));
        let beans = Arc::new(collect_annotation_beans(&sources));
        *slot.config_rebuild.beans.lock().unwrap_or_else(|p| p.into_inner()) =
            Some((java_gen, Arc::clone(&beans)));
        beans
    }

    /// The slot whose root is the longest prefix of `file`.
    /// The open project, when there is exactly one. `None` with none or several — with
    /// several, picking one would be a guess, and a wrong project answers confidently with
    /// the wrong use sites.
    fn sole_slot(&self) -> Option<Arc<ProjectSlot>> {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        if slots.len() != 1 {
            return None;
        }
        slots.values().next().cloned()
    }

    fn slot_for_file(&self, file: &str) -> Option<Arc<ProjectSlot>> {
        let best = self.slot_owning(file);
        // A question about one of its files is a use of the project — see `project_close`.
        if let Some(slot) = &best {
            crate::project_close::touch(&slot.root.to_string_lossy());
        }
        best
    }

    /// The slot whose root is the longest prefix of `file`, WITHOUT counting as a use of the project:
    /// the filesystem watcher asks this about files nobody is looking at, and a `git checkout` in the
    /// background must not keep an idle project alive.
    fn slot_owning(&self, file: &str) -> Option<Arc<ProjectSlot>> {
        let slots = self.slots.lock().unwrap_or_else(|p| p.into_inner());
        let mut best: Option<&Arc<ProjectSlot>> = None;
        for slot in slots.values() {
            if Path::new(file).starts_with(&slot.root) {
                match best {
                    Some(b) if b.root.as_os_str().len() >= slot.root.as_os_str().len() => {}
                    _ => best = Some(slot),
                }
            }
        }
        best.cloned()
    }
}

/// One file's result from [`IndexService::validate_project_batch`] — the diagnostics to report
/// plus the cache bookkeeping the caller folds back in.
pub struct BatchResult {
    /// The forward-slashed file key.
    pub file: String,
    /// The diagnostics (served from the cache, or freshly computed).
    pub diags: Vec<bennu_proto::prelude::Diagnostic>,
    /// The recorded dependencies to STORE for this file — `Some` only when it was (re)validated;
    /// `None` on a cache hit (nothing to store) or when there's no resolver (uncacheable).
    pub deps: Option<bennu_intel::prelude::FileDeps>,
    /// Whether this file was served from the cache (no re-validation).
    pub hit: bool,
    /// The file's own validation time in ms (0 on a cache hit) — for the "slowest files" table.
    pub ms: u64,
}

/// The folded outcome of a whole-project validation ([`IndexService::validate_project_collect`]).
/// Everything is UNcapped — each handler applies its own payload caps (slowest-N stats, first-N
/// diagnostic files). `Default` = the empty outcome returned when a run is cancelled.
#[derive(Default)]
pub struct RunOutcome {
    /// Files that have diagnostics, in walk order (uncapped).
    pub diagnostics: Vec<FileDiagnostics>,
    /// Per-file timing stats, in walk order (uncapped; the handler sorts + caps for the table).
    pub stats: Vec<FileValidationStat>,
    /// Real wall-clock of the (parallel) run, in ms.
    pub wall_ms: u64,
    /// Sum of per-file processing times, in ms (for the mean-per-file metric).
    pub sum_ms: u64,
    pub error_count: usize,
    pub warning_count: usize,
    pub validated: usize,
    pub cached_hits: usize,
    pub max_ms: u64,
    pub max_file: Option<String>,
    /// The sweep never started: another one held the project for [`SWEEP_WAIT`] and did not let go.
    pub waited_out: bool,
}

/// Cooperative cancel flag for the whole-project validation sweep (warm-up + explicit "Validate").
/// Set via [`IndexService::request_cancel_validation`] (the FE's Cancel on the operation card); the
/// parallel worker loop checks it per file and drains the rest cheaply, and the caller then discards
/// the (partial) results instead of persisting them. Reset at the start of each run.
static CANCEL_VALIDATION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How long a validation waits for the sweep that already holds the project before it gives up.
///
/// Long enough for a warm-up over a large project to finish — it is minutes, not seconds — and finite, because the
/// alternative is the other end of the same lock: a sweep stuck on one file kept every build and validation of the
/// project waiting behind it for as long as the process lived, with nothing in the panel but "Compiling…".
const SWEEP_WAIT: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// What waiting for a project's sweep came to.
enum Sweep<'a> {
    Held(std::sync::MutexGuard<'a, ()>),
    /// The holder did not let go in time.
    TimedOut,
    /// The person cancelled while this waited: there is nothing left to wait for.
    Cancelled,
}

/// Take `slot`'s sweep lock, waiting at most [`SWEEP_WAIT`] and not at all once a cancel has been asked for.
fn acquire_sweep(slot: &ProjectSlot) -> Sweep<'_> {
    let began = std::time::Instant::now();
    loop {
        match slot.sweep.try_lock() {
            // A cancel left over from an earlier run is not for this one, which now owns the project.
            Ok(guard) => {
                CANCEL_VALIDATION.store(false, Ordering::Release);
                return Sweep::Held(guard);
            }
            Err(std::sync::TryLockError::Poisoned(p)) => {
                CANCEL_VALIDATION.store(false, Ordering::Release);
                return Sweep::Held(p.into_inner());
            }
            Err(std::sync::TryLockError::WouldBlock) => {}
        }
        // A cancel asked for while a sweep holds the project is for that sweep, which is about to let go.
        if CANCEL_VALIDATION.load(Ordering::Acquire) {
            return Sweep::Cancelled;
        }
        if began.elapsed() >= SWEEP_WAIT {
            return Sweep::TimedOut;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// How long one file may take to validate before the sweep says so. A real file takes milliseconds; a
/// file at this age is one that has stopped, and the sweep cannot finish without it.
const STALL_AFTER: std::time::Duration = std::time::Duration::from_secs(20);

type StallNote = Arc<dyn Fn(&str) + Send + Sync>;

/// Told, once per file, that a file has been validating for [`STALL_AFTER`]. Set by the warm-up for the
/// length of its pass, so the message lands in its job's output and as a toast instead of only on stderr.
static STALL_NOTE: Mutex<Option<StallNote>> = Mutex::new(None);

/// Clears [`STALL_NOTE`] when the pass that set it ends, however it ends.
struct StallNoteGuard;

impl StallNoteGuard {
    fn set(note: StallNote) -> Self {
        *STALL_NOTE.lock().unwrap_or_else(|p| p.into_inner()) = Some(note);
        StallNoteGuard
    }
}

impl Drop for StallNoteGuard {
    fn drop(&mut self) {
        *STALL_NOTE.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
}

/// Watches the files being validated and names the ones that have been at it for too long.
///
/// The sweep joins every worker, so a single file that never returns holds the whole analysis at its
/// last progress report — "97%" for as long as the process lives — and, through the sweep lock, anything
/// that waits for it. Nothing can stop a thread from outside, but the file can at least be named, which
/// is what turns "it hangs" into a bug that can be fixed.
fn watch_for_stalls(inflight: &Mutex<HashMap<String, (String, std::time::Instant)>>, finished: &AtomicBool) {
    let mut told: HashSet<String> = HashSet::new();
    while !finished.load(Ordering::Acquire) {
        for _ in 0..25 {
            if finished.load(Ordering::Acquire) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        let stuck: Vec<(String, u64)> = inflight
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .filter(|(_, since)| since.elapsed() >= STALL_AFTER)
            .map(|(file, since)| (file.clone(), since.elapsed().as_secs()))
            .collect();
        for (file, secs) in stuck {
            if !told.insert(file.clone()) {
                continue;
            }
            let message = format!("Still validating {file} after {secs}s — it looks stuck, and the analysis cannot finish without it.");
            eprintln!("bennu-be: {message}");
            let note = STALL_NOTE.lock().unwrap_or_else(|p| p.into_inner()).clone();
            if let Some(note) = note {
                note(&message);
            }
        }
    }
}

/// The worker cap for the whole-project validation sweep: the user's `validation_threads` setting when
/// set, else auto = roughly half the cores — so the sweep leaves ample headroom for the interactive
/// path (go-to / completion) and the UI shell and never pegs the machine. Distinct from the one-shot
/// index build, which keeps the faster `available_parallelism − 2` default.
fn validation_worker_cap() -> usize {
    let cfg = bennu_core::config::load().validation_threads;
    if cfg > 0 {
        return cfg;
    }
    let cores = std::thread::available_parallelism().map(|p| p.get()).unwrap_or(1);
    (cores / 2).max(1)
}

/// Validate `files` in parallel against `provider`, consulting the read-only `cache`. Pure/
/// read-only over the cache + the `Arc`-shared resolver (recording is thread-local per worker), so
/// it parallelizes safely; the pool is capped by [`validation_worker_cap`] (gentle by default) so it
/// stays a background citizen, and honours the [`CANCEL_VALIDATION`] flag. `on_progress` is called
/// (from a worker) with the running count every so often.
fn validate_files_parallel(
    provider: &NativeJavaProvider,
    jdk_available: bool,
    classpath_complete: bool,
    requested_major: Option<u32>,
    jdk_major: Option<u32>,
    root: &Path,
    files: &[(PathBuf, String)],
    cache: &bennu_intel::prelude::DiagCache,
    superseded: Option<&AtomicBool>,
    on_progress: &(dyn Fn(usize, usize) + Sync),
) -> Vec<BatchResult> {
    let total = files.len();
    let counter = AtomicUsize::new(0);
    // Fresh run → clear any stale cancel request from a previous sweep.
    CANCEL_VALIDATION.store(false, Ordering::Release);
    let inflight: Mutex<HashMap<String, (String, std::time::Instant)>> = Mutex::new(HashMap::new());
    let finished = AtomicBool::new(false);
    std::thread::scope(|scope| {
    scope.spawn(|| watch_for_stalls(&inflight, &finished));
    let results = bennu_intel::prelude::parallel_map_capped(files, validation_worker_cap(), |(path, source)| {
        // Cooperative cancel: once requested (FE Cancel on the operation card), workers stop doing
        // real work and drain the remaining files as cheap empty results; the caller then discards
        // the whole (partial) batch instead of persisting it.
        // Or its slot was replaced by a rebuild: what it would find is about the old build.
        if CANCEL_VALIDATION.load(Ordering::Acquire) || superseded.is_some_and(|s| s.load(Ordering::Acquire)) {
            return BatchResult { file: norm_path(path), diags: Vec::new(), deps: None, hit: false, ms: 0 };
        }
        let file = norm_path(path);
        // Entered before the cache lookup below: its freshness check reads the same module-scoped
        // signatures the validation records, so a file depending on a duplicated type can be a hit.
        let _module = bennu_query::prelude::enter_module(bennu_index::prelude::module_of(path));
        let ctx = bennu_check::prelude::FileContext {
            file_stem: path.file_stem().and_then(|s| s.to_str()).map(str::to_string),
            expected_package: path.parent().and_then(bennu_java::prelude::infer_package),
            // Per file, as the single-file path does: a module's own level, a `javaNN` folder's.
            java_major: file_level(root, path, requested_major),
            jdk_major,
            classpath_complete,
        };
        let own = bennu_intel::prelude::source_hash(source);
        // A still-fresh cached entry (the `view` borrow ends when the diags are cloned out).
        let cached = provider
            .project_view()
            .and_then(|view| cache.get_fresh(&file, own, view).map(<[_]>::to_vec));
        let result = match cached {
            Some(diags) => BatchResult { file, diags, deps: None, hit: true, ms: 0 },
            None => {
                let t = std::time::Instant::now();
                let worker = format!("{:?}", std::thread::current().id());
                inflight.lock().unwrap_or_else(|p| p.into_inner()).insert(worker.clone(), (file.clone(), t));
                let (diags, recorded) = provider.validate_recording(source, &ctx, jdk_available);
                inflight.lock().unwrap_or_else(|p| p.into_inner()).remove(&worker);
                let ms = t.elapsed().as_millis() as u64;
                // Store deps only when a resolver exists to check freshness against next time.
                let deps = provider
                    .project_view()
                    .is_some()
                    .then(|| bennu_intel::prelude::FileDeps::from_recorded(own, &recorded));
                BatchResult { file, diags, deps, hit: false, ms }
            }
        };
        let done = counter.fetch_add(1, Ordering::Relaxed) + 1;
        if done % 64 == 0 || done == total {
            on_progress(done, total);
        }
        result
    });
    finished.store(true, Ordering::Release);
    results
    })
}

/// Background warm-up of the whole-project validation cache after an index build (opt-in via
/// `validate_on_open`). Loads the persisted cache, validates every file in parallel to fill the
/// misses, prunes entries for deleted files, and persists it — so the first explicit "Validate
/// (no compile)" is a near-instant all-cache-hit. Skips silently when the project has no resolver
/// yet (nothing to cache against). Emits no FE events (a silent warm-up); logged for diagnostics.
/// Register a bennu background task as a tracked job in the shell registry and emit
/// `arbor://job-started`, so it appears in the bennu Jobs overlay. `None` when registration fails.
///
/// Routing: `target: "bennu"` — the FE `job-started` listener drops events not addressed to the
/// window (the bennu FeedbackHost accepts only `"bennu"`), so the target MUST be in the event
/// payload too, not just the registry spec. Category `"system"` marks a job the FE auto-dismisses on
/// successful completion (matching `is_system`, which purges the registry entry) — an ephemeral pass
/// visible only while it runs; any other category lingers as completed. `non_cancellable` because no
/// FE cancel is wired to these yet.
/// Whether the project's import census may order type-name completion.
///
/// A hot flag rather than a config read, because the reader is **completion**: `config::load()`
/// parses a TOML file, and doing that per keystroke to answer one boolean would be paying for the
/// switch on every character typed.
///
/// Refreshed where the setting can change — when the config is saved, and when a project opens, so
/// a file edited by hand outside the app is picked up too. Defaults to on, which is also what a
/// config written before the setting existed reads as.
static IMPORT_CENSUS: AtomicBool = AtomicBool::new(true);

/// Read the switch. Off means the counts are not consulted at all — see
/// `NativeJavaProvider::complete_at`.
pub(crate) fn import_census_enabled() -> bool {
    IMPORT_CENSUS.load(Ordering::Relaxed)
}

/// Re-read the switch from the config on disk. Called from the config-set handler and on open.
pub(crate) fn refresh_import_census_setting() {
    IMPORT_CENSUS.store(bennu_core::config::load().completion_import_census, Ordering::Relaxed);
}

/// The only way a job reaches the Jobs panel — through [`crate::task::Task`], which is what to use. A job the person can cancel
/// (`non_cancellable == false`) gets a Cancel button, and the task says what cancelling means with [`JobHandle::on_cancel`].
pub(crate) fn register_job(
    host: &Arc<dyn HostCaller>,
    sink: &Arc<dyn EventSink>,
    name: &str,
    command: &str,
    category: &str,
    is_system: bool,
    non_cancellable: bool,
) -> Option<JobHandle> {
    let job = JobHandle::register(
        Arc::clone(host),
        JobSpec {
            name: name.to_string(),
            plugin_name: "bennu".into(),
            command: command.to_string(),
            category: Some(category.to_string()),
            non_cancellable,
            hidden: false,
            is_system,
            target: Some("bennu".into()),
        },
    )
    .ok()?;
    sink.emit(
        "arbor://job-started",
        json!({
            "job_id": &job.id,
            "name": name,
            "plugin_name": "bennu",
            "command": command,
            "category": category,
            "target": "bennu",
        }),
    );
    Some(job)
}

/// Mark a bennu job done: set its terminal status in the registry and emit `arbor://job-done`. A
/// no-op when the job was never registered (no reverse channel).
pub(crate) fn finish_bennu_job(
    sink: &Arc<dyn EventSink>,
    job: Option<JobHandle>,
    success: bool,
    error: Option<String>,
) {
    let Some(job) = job else { return };
    // A job the person cancelled ends as cancelled, whatever the task makes of having been told to stop.
    let cancelled = job.is_cancelled();
    let success = success && !cancelled;
    let status = if cancelled {
        JobStatus::Cancelled
    } else if success {
        JobStatus::Completed { exit_code: 0 }
    } else {
        JobStatus::Failed { error: error.clone().unwrap_or_default() }
    };
    job.set_status(status);
    sink.emit(
        "arbor://job-done",
        json!({
            "job_id": job.id,
            "success": success,
            "exit_code": if success { 0i32 } else { -1i32 },
            "cancelled": cancelled,
            "error": error,
        }),
    );
}

/// Mark `slot`'s build as having installed no provider, and say so once. Only the placeholder is
/// marked failed: a stage that already went live keeps answering, so it is not a failure of the index.
/// The text of a caught panic payload (`&str` or `String`; anything else has no readable message).
fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "no message".to_string())
}

fn report_build_failure(slot: &Arc<ProjectSlot>, sink: &Arc<dyn EventSink>, what: &str) {
    let _ = slot.provider_stage.compare_exchange(stage::BUILDING, stage::FAILED, Ordering::Relaxed, Ordering::Relaxed);
    let name = slot.root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    notify(
        sink,
        "Index not built",
        &format!("{name}: {what}. Only syntax checks will run until the project is re-indexed."),
        "warning",
    );
}

/// Emit a toast notification to the bennu window (`plugin:notification`, re-emitted by the shell).
/// `target:"bennu"` is REQUIRED: the feedback router (`makeAccepts`) drops untagged notifications
/// for a non-main host, so without it the bennu window shows nothing at all.
pub(crate) fn notify(sink: &Arc<dyn EventSink>, title: &str, message: &str, level: &str) {
    sink.emit(
        "plugin:notification",
        json!({ "plugin": "bennu", "target": "bennu", "title": title, "message": message, "level": level }),
    );
}

/// A concise, user-facing reason for a failed `mvn dependency:get -…:sources` from its output — the
/// common case is that no repository publishes a sources jar for the artifact.
fn sources_failure_reason(log: &str) -> String {
    if log.contains("Could not find artifact") || log.contains("Could not resolve") {
        "No sources jar is published for this dependency in the configured repositories.".to_string()
    } else {
        "Maven couldn't download the sources jar (see the job output).".to_string()
    }
}

/// The whole-project analysis warm-up job (visible while it runs, self-clears when done — like
/// IntelliJ's background analysis). Supersession by a rebuild stops the pass.
fn analysis_task(host: Option<&Arc<dyn HostCaller>>, sink: &Arc<dyn EventSink>, root: &str) -> Task {
    let display = root.rsplit(['/', '\\']).next().unwrap_or(root);
    // Cancellable: stopping it stops the sweep, which is what lets a build or a validation queued behind it go ahead.
    let task = Task::start(
        host,
        sink,
        TaskSpec::new("Analyzing project", format!("→ {display}")).category("system").system().cancellable(),
    );
    task.on_cancel(|| IndexService::global().request_cancel_validation());
    task
}

fn warm_up_validation_cache(
    root: &str,
    sources: &[(PathBuf, String)],
    task: &Task,
    sink: &Arc<dyn EventSink>,
) {
    let svc = IndexService::global();
    if !svc.has_resolver(root) {
        return; // pre-index / no JDK — validating pure-AST with nothing to cache would be waste
    }
    let Some(slot) = svc.slot_for_root(root) else { return };
    let Sweep::Held(_sweep) = acquire_sweep(&slot) else { return };
    // A file that never finishes would leave this pass at its last percentage with nothing to say why.
    let _stall = {
        let (sink, log) = (Arc::clone(sink), task.log());
        StallNoteGuard::set(Arc::new(move |message: &str| {
            notify(&sink, "Analysis is stuck on a file", message, "warning");
            log.line(message);
        }))
    };
    let mut cache = svc.diag_cache_load(root);
    // One line per whole percentage point — the batch calls back per file, thousands of times, and the Task says each
    // percentage once.
    let results = svc.validate_project_batch(root, sources, &cache, &|done: usize, total: usize| {
        task.progress("Analyzing", done, total);
    });
    if svc.validation_cancelled() || slot.sweep_stop.load(Ordering::Acquire) {
        return; // cancelled, or replaced by a rebuild → don't stamp/persist a partial warm-up
    }
    let mut seen = HashSet::with_capacity(results.len());
    let mut filled = 0usize;
    for r in results {
        seen.insert(r.file.clone());
        if let Some(deps) = r.deps {
            cache.put(&r.file, deps, r.diags);
            filled += 1;
        }
    }
    cache.files.retain(|k, _| seen.contains(k));
    svc.diag_cache_save(root, &cache);
    // The closing line: a job whose output ends mid-percentage reads as one that died there.
    task.line(&format!("Analyzed {filled} files ({} cached)", seen.len()));
    eprintln!(
        "bennu-be: validation cache warmed for {root} ({filled} validated, {} total cached)",
        seen.len()
    );
}

/// Build + swap in the semantic engine for `slot`: reuse the already-read `.java` `sources`
/// (shared with the symbol-index build — no second disk pass) and read the Spring `.xml`
/// fragments (the only XML that can carry `<bean class=>`), then build the whole-project
/// Resolve the project's dependency jars and rebuild the provider with them — **stage 2** of the
/// two-stage provider (stage 1, JDK + project, went live before this thread started).
///
/// Runs on its own thread for one reason: it shells out to Maven, which is the slowest thing in an
/// open by an order of magnitude and the only one that can stall on a network. Nothing the reader
/// touches waits for it any more — go-to, hover and find-usages are answered by the walk resolver,
/// which is JDK-only by design. What does wait is completion over library types, and rename /
/// safe delete, which refuse until the full classpath is here rather than answer from half of one.
///
/// Non-fatal throughout: a project with no `pom.xml`, a missing `mvn` or a failed resolve simply
/// leaves stage 1's provider in place, which is exactly the JDK + project degradation that was
/// already the fallback.
fn build_dependency_tier(
    slot: &Arc<ProjectSlot>,
    root_path: &Path,
    index_dir: &Path,
    jdk_version: &str,
    pairs: &[(String, String)],
    sink: &Arc<dyn EventSink>,
    host: Option<&Arc<dyn HostCaller>>,
    root_str: &str,
) {
    // The longest part of opening a project, and the one that can stall on a network: a row of its own, so it is
    // never a spinner with nothing behind it. A failure keeps the row; a success clears it.
    let task = Task::start(host, sink, TaskSpec::new("Resolving dependencies", root_str).category("system").system());
    let mut verdict: Result<(), String> = Ok(());
    emit_progress(sink, root_str, "dependencies", "start");
    let deps = match crate::dep_classpath::resolve_dep_classpath(root_path, jdk_version) {
        crate::dep_classpath::DepOutcome::Resolved(d) => {
            eprintln!(
                "bennu-be: dependency classpath resolved for {} ({} jars)",
                root_path.display(),
                d.jars.len()
            );
            task.line(&format!("{} jar(s) on the classpath.", d.jars.len()));
            // A PARTIAL tier is told about too, and for the same reason a missing one is: the
            // visible symptom is identical — every type from an unresolved jar reads as "cannot
            // resolve" — and a warning that only fires on the all-or-nothing case leaves the
            // commoner half of the problem looking like a Bennu bug.
            if let Some(reason) = &d.partial {
                notify(sink, "Some dependencies not resolved", reason, "warning");
                task.line(reason);
            }
            // NOT recorded on the slot yet — see the swap below. The jar list is what
            // `classpath_complete` is derived from, and publishing it here would say "we can see the
            // whole classpath" while the resolver still cannot see any of it.
            let input = shared_dep_input(&d.jars, &d.modules, d.source, d.memo_path);
            Some((d.jars, input, module_graph(&d.modules)))
        }
        // A Maven project with no dependency tier is NOT a benign degradation: every library type in
        // it reads as "cannot resolve", which looks like thousands of unrelated errors. Say so once,
        // where the user is looking — the stderr line alone left them guessing.
        crate::dep_classpath::DepOutcome::Failed(reason) => {
            notify(
                sink,
                "Dependencies not resolved",
                &format!("{reason} Library types won't resolve until this is fixed."),
                "warning",
            );
            verdict = Err(reason);
            None
        }
        crate::dep_classpath::DepOutcome::NotApplicable => None,
    };
    emit_progress(sink, root_str, "dependencies", "end");

    // A project with no dependency tier keeps stage 1's provider: rebuilding an identical one would
    // cost a second JDK enumeration to arrive at the same object.
    if let Some((jars, input, graph)) = deps {
        // Derived from stage 1 wherever stage 1 exists: same decoded JDK, same enumeration, one
        // more tier. A full rebuild would open the JVM image and all 150 jars a second time while
        // the first set is still held — which is how this ran the process out of file descriptors.
        // The `for_project` fallback is for the case where stage 1 itself failed to build.
        let stage1 = { Arc::clone(&slot.provider.read().unwrap_or_else(|p| p.into_inner())) };
        let built = stage1
            .with_dependency_tier(index_dir, jdk_version, pairs, input)
            .unwrap_or_else(|| {
                eprintln!(
                    "bennu-be: no JDK tier to share for {} — building the dependency provider from \
                     scratch",
                    root_path.display()
                );
                NativeJavaProvider::for_project(
                    index_dir,
                    jdk_version,
                    pairs,
                    jdk_index_path(jdk_version),
                    None,
                )
                // The fallback rebuilds from the persisted index, which does not carry the census —
                // hence the slot's copy. Without this the dependency tier landing would silently
                // cost the project its import ranking for the rest of the session.
                .map(|p| {
                    let census =
                        Arc::clone(&slot.imports.read().unwrap_or_else(|e| e.into_inner()));
                    let usage = Arc::clone(&slot.usage.read().unwrap_or_else(|e| e.into_inner()));
                    p.with_imports(census).with_usage(usage)
                })
            });
        match built {
            Ok(p) => {
                slot.type_names.store(p.class_name_count(), Ordering::Relaxed);
                // Before it goes live: a module must not see another's classes for even one request.
                p.set_module_graph(graph);
                *slot.provider.write().unwrap_or_else(|p| p.into_inner()) = Arc::new(p);
                // Only NOW are the jars the project's, because only now can anything read them.
                // `classpath_complete` is this list being non-empty, and it is what lets the
                // unresolved-import check adjudicate a `org.springframework.…` import at all — so
                // publishing it a moment early marks every library import in the project red, and
                // the diagnostic cache then keeps those marks (see `resolver_epoch`).
                *slot.dep_jars.write().unwrap_or_else(|p| p.into_inner()) = jars;
                slot.resolver_epoch.fetch_add(1, Ordering::Relaxed);
                slot.provider_stage.store(stage::DEPENDENCIES, Ordering::Relaxed);
                eprintln!("bennu-be: dependency tier live for {}", root_path.display());
                // The tree is also where most capabilities are: nobody declares
                // `jakarta.validation-api`, it arrives through a starter. A framework registry built
                // before this moment saw only the poms, so it is asked again — and rebuilt only if
                // the answer moved.
                crate::frameworks::FrameworkService::global().reevaluate_capabilities(root_str);
            }
            Err(e) => {
                // Not an eprintln alone: the jars resolved, so from the outside everything looks
                // fine, and the only visible consequence is every library type reading as
                // unresolved — which reads as "Bennu is broken", not as "this step failed".
                eprintln!("bennu-be: dependency provider build failed ({}): {e}", root_path.display());
                verdict = Err(format!("The dependency jars resolved, but their index could not be built ({e})."));
                notify(
                    sink,
                    "Dependency index not built",
                    &format!(
                        "The dependency jars resolved, but their index could not be built ({e}). \
                         Library types will read as unresolved until the project is re-indexed."
                    ),
                    "warning",
                );
            }
        }
    }
    // The engine may already be live (the walk is quick on a small project) and holding a
    // provisional policy — hand it the full classpath now. When the walk has not landed yet this is
    // a no-op and the build's own call after the join does it.
    install_full_policy(slot);
    task.finish(verdict);
}

/// Hand the live semantic engine the **full-classpath** policy resolver, if both exist yet.
///
/// Called from both sides of the race — the dependency thread when it finishes, and the build
/// thread after the reference walk — because either can be the last to arrive. Idempotent, and
/// monotonic: the policy only ever goes from provisional to complete.
fn install_full_policy(slot: &Arc<ProjectSlot>) {
    let Some(engine) = slot.semantics() else { return };
    let provider = { Arc::clone(&slot.provider.read().unwrap_or_else(|p| p.into_inner())) };
    match provider.shared_resolver() {
        Some(full) => engine.upgrade_policy(full),
        // Nothing fuller to lend — the provider build failed. The engine's own view is then the only
        // one there is, and refusing rename for the rest of the session would be worse than the
        // behaviour this replaced.
        None => engine.upgrade_policy_to_own(),
    }
}

/// reference index + resolver. Non-fatal on failure (rename then just returns "still
/// building"). Runs on the index background thread.
#[allow(clippy::too_many_arguments)]
fn build_rename_engine(
    slot: &Arc<ProjectSlot>,
    root: &Path,
    index_dir: &Path,
    jdk_version: &str,
    simple_names: &[(String, String)],
    sources: &[(PathBuf, String)],
    sink: &Arc<dyn EventSink>,
    root_str: &str,
) {
    // Reuse the shared sources (path normalized to forward slashes to match FE file keys) —
    // this is the second consumer of the single disk read done in `open`.
    let java: Vec<(String, String)> =
        sources.iter().map(|(p, s)| (norm_path(p), s.clone())).collect();

    // Spring bean XML fragments (any `.xml` with a `<beans` root) — the class-rename
    // config-aware edit target set.
    eprintln!("bennu-be: semantic engine — gathering Spring XML for {}", root.display());
    let xml: Vec<(String, String)> = discover_web_inputs(root)
        .spring_files
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok().map(|s| (norm_path(p), s)))
        .collect();

    eprintln!(
        "bennu-be: semantic engine — building ({} java files, {} spring xml)",
        java.len(),
        xml.len()
    );
    // Surface the O(N) reference walk as live progress in the "Indexing" operation card:
    // emit a `references` progress event (files done / total) as the walk advances.
    //
    // Rate-limited, and by whether anyone is looking. The walk calls this once **per file** —
    // tens of thousands of times on a real project — and a progress bar needs about ten updates a
    // second to look alive, so the rest were always waste. They stopped being merely waste when
    // the window went to the background: the shell and its webview are power-throttled there and
    // this process is not, so every one of them queued up unread and the whole backlog was
    // delivered at once on the way back, which is the freeze this is part of fixing. Unfocused,
    // one every few seconds is enough to keep the card honest for whenever you return.
    //
    // The last one is never dropped: a bar that stops at 19 997 of 20 000 looks stuck.
    let gate = crate::progress_gate::ProgressGate::new();
    let on_progress = |done: usize, total: usize| {
        if !gate.allow(done, total) {
            return;
        }
        sink.emit(
            EVT_INDEX_PROGRESS,
            json!({ "root": root_str, "phase": "references", "state": "progress", "done": done, "total": total }),
        );
    };
    // Lend the engine the provider's JDK-ONLY view (see `NativeJavaProvider::walk_resolver`).
    //
    // The walk needs library types as conduits — a lambda parameter off `list.stream().map(…)` is
    // typed by substituting through `List`/`Stream`/`Function`, and without them a rename silently
    // misses every such call site. What it must NOT do is drag in the dependency tier: those
    // classes are decoded lazily into memory only, so a parallel walk through hundreds of jars
    // re-reads them every session — which made a large project's index crawl with every core busy,
    // and, since there is no semantic engine until the walk lands, made every name report "cannot be
    // renamed" in the meantime.
    //
    // `BENNU_RENAME_FULL_RESOLVER=1` opts back into the dependency tier, for a project whose
    // conduits run through a library generic and that can afford the walk.
    let provider = { Arc::clone(&slot.provider.read().unwrap_or_else(|p| p.into_inner())) };
    let shared = match std::env::var_os("BENNU_RENAME_FULL_RESOLVER") {
        Some(_) => provider.shared_resolver(),
        None => provider.walk_resolver(),
    };
    // The full view, lent for POLICY only. Cheap for the walk and complete for the refusal is not a
    // contradiction: the walk asks per reference per file, the refusal asks once per rename. The
    // interface a rename would break lives precisely in the tier the walk drops — measured on a real
    // project, THIRTEEN of thirteen methods implementing a dependency interface (jakarta
    // `ConstraintValidator`, Spring `Condition`, …) planned clean and would have stopped compiling.
    //
    // It is lent as PROVISIONAL, because at this point the dependency tier is very likely still
    // resolving on its own thread: whatever the provider holds now may be the JDK-only stage. The
    // engine goes live regardless — go-to, hover and find-usages do not consult the policy at all —
    // and `install_full_policy` upgrades it from whichever thread arrives last. Rename and safe
    // delete refuse in between, which is the same answer they gave a second earlier when there was
    // no engine at all, and the only honest one: half a classpath answers "overrides nothing in a
    // jar" with a confident and wrong no.
    let policy = provider.shared_resolver();
    match SemanticEngine::for_project(index_dir, jdk_version, simple_names, java, xml, shared, &on_progress) {
        Ok(engine) => {
            let engine = match policy {
                Some(view) => engine.with_provisional_policy(view),
                None => engine,
            };
            *slot.semantics.write().unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(engine));
            eprintln!(
                "bennu-be: semantic engine live for {} — navigation is up",
                root.display()
            );
        }
        Err(e) => eprintln!("bennu-be: semantic engine build failed ({}): {e}", root.display()),
    }
}

/// Build + ingest the project's config graph (Struts/Spring/Tiles) and swap the resolver
/// in, emitting the `config` progress phase around it. Non-fatal: a project with no config
/// (or a failed ingest) just gets no [`ConfigResolver`]. Runs on its own thread, overlapped
/// with the rename-engine build.
fn build_config_graph(
    slot: &Arc<ProjectSlot>,
    root: &Path,
    index_dir: &Path,
    sources: &[(PathBuf, String)],
    sink: &Arc<dyn EventSink>,
    root_str: &str,
) {
    emit_progress(sink, root_str, "config", "start");
    let inputs = discover_web_inputs(root);
    // Annotation-declared Spring beans (`@Service`/`@Component`/…) from the already-read Java
    // sources — the Option-B C1 fallback map. Reuses `sources` (no third disk walk).
    //
    // Collected BEFORE the guard, and that is the fix: these are a fact about the project's
    // **Java**, and the guard below is about its **XML**. A Spring Boot project has no
    // `struts.xml` and no `applicationContext.xml`, so it fell out here and got no
    // `ConfigResolver` at all — which is why the index inspector's Beans tab was empty on every
    // modern project and full only on a legacy one, and why resolving an `@Autowired` name found
    // nothing there either. The beans had been collected all along; nothing was keeping them.
    let annotation_beans = collect_annotation_beans(sources);
    if inputs.struts_roots.is_empty()
        && inputs.spring_files.is_empty()
        && inputs.mapper_files.is_empty()
        && annotation_beans.is_empty()
    {
        emit_progress(sink, root_str, "config", "end");
        return; // no web config and no beans — nothing to ingest
    }
    let (graph, report) = bennu_web::prelude::build_web_graph(&inputs);
    if !report.unresolved_includes.is_empty() {
        eprintln!(
            "bennu-be: {} unresolved config include(s) (jar-resident, non-fatal)",
            report.unresolved_includes.len()
        );
    }
    match ingest_config_graph(&graph, index_dir, &annotation_beans) {
        Ok(cfg) => {
            let (a, b, r) = (cfg.action_count(), cfg.bean_count(), cfg.relation_count());
            let (i, v) = (cfg.interceptor_count(), cfg.validation_count());
            let (m, s) = (cfg.mapper_count(), cfg.statement_count());
            let ab = cfg.annotation_bean_count();
            *slot.config.write().unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(cfg));
            eprintln!(
                "bennu-be: config graph live for {} ({a} actions, {b} beans, {ab} annotation beans, {i} interceptors, {v} validations, {m} mappers, {s} statements, {r} edges)",
                root.display()
            );
        }
        Err(e) => eprintln!("bennu-be: config ingest failed: {e}"),
    }
    emit_progress(sink, root_str, "config", "end");
}

/// Map an intel [`bennu_intel::prelude::ClassDecl`] onto the wire [`ClassEntry`].
fn class_entry_of(d: &bennu_intel::prelude::ClassDecl) -> ClassEntry {
    ClassEntry {
        fqcn: d.fqcn.clone(),
        simple: d.simple.clone(),
        file: d.file.clone(),
        line: d.line,
        kind: d.kind.clone(),
    }
}

/// Merge an edited file's OWN current type declarations into the project-wide
/// simple→binary `map`, so an added/renamed type in this file resolves immediately. Avoids
/// a whole-project re-scan on each keystroke — every OTHER file's types are already in the
/// map from the last full build. A removed type's stale simple→binary entry (rare) is
/// corrected on the next full reindex; the common add-member / rename-type edit is exact.
/// A deleted file has no symbols and so contributes nothing new.
fn merge_symbol_types(map: &mut BTreeMap<String, String>, symbols: &FileSymbols) {
    for td in &symbols.types {
        map.insert(td.name.clone(), td.fqn.replace('.', "/"));
    }
}

/// The nearest supertype of `target.binary` that actually DECLARES `target.member`, or `None` when
/// nothing above it does (or the target names no member).
///
/// Owning a type is not the same as owning every member reachable through it. A project enum's
/// `name()` is `java.lang.Enum.name()`; a project class implementing a library interface answers
/// for methods declared in the jar. Go-to has to land where the member is *written*, so when the
/// type's own source doesn't declare it, the answer is above.
///
/// Breadth-first, so the closest declaration wins over a more distant one that overrides it.
fn declaring_supertype(
    provider: &NativeJavaProvider,
    target: &bennu_intel::prelude::LibraryTarget,
) -> Option<String> {
    /// A hierarchy this deep is a cycle in a malformed index, not a real one.
    const MAX_STEPS: usize = 64;
    let member = target.member.as_ref()?;
    let mut queue: Vec<String> = vec![target.binary.clone()];
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(target.binary.clone());
    let mut steps = 0usize;

    while !queue.is_empty() && steps < MAX_STEPS {
        let mut next: Vec<String> = Vec::new();
        for binary in queue.drain(..) {
            steps += 1;
            let Some(cm) = provider.members_of(&binary) else { continue };
            let declares = if member.is_field {
                cm.fields.iter().any(|f| f.name == member.name)
            } else {
                cm.methods.iter().any(|m| m.name == member.name)
            };
            // Not the starting type: the caller already established its source has no such member.
            if declares && binary != target.binary {
                return Some(binary);
            }
            for s in cm.superclass.iter().chain(cm.interfaces.iter()) {
                if seen.insert(s.binary_name.clone()) {
                    next.push(s.binary_name.clone());
                }
            }
        }
        queue = next;
    }
    None
}

/// Record the content the index is being built from, replacing whatever was there — the baseline
/// [`IndexService::sync_external_changes`] compares against. See [`ProjectSlot::indexed_hashes`].
fn record_indexed_hashes(slot: &Arc<ProjectSlot>, hashes: &[(String, u64)]) {
    let mut g = slot.indexed_hashes.lock().unwrap_or_else(|p| p.into_inner());
    g.clear();
    g.extend(hashes.iter().cloned());
}

/// What [`IndexService::sync_disk_changes`] did with a batch.
#[derive(Debug, Default)]
pub struct DiskSync {
    /// How many files were re-indexed (changed, added or removed).
    pub patched: usize,
    /// Paths of a project whose build was still running — the caller offers them again later.
    pub deferred: Vec<PathBuf>,
}

/// What the disk says about one changed path.
enum DiskState {
    /// Not ours to index: edited in the editor moments ago, outside the indexed set, or unreadable.
    Skip,
    /// The file no longer exists.
    Gone,
    /// The file's current text, decoded as the build decodes it.
    Text(String),
}

/// The `.java` files a batch of changed paths stands for, without duplicates and in a stable order.
///
/// A path is a source file, or a directory the watcher saw come, go or move without listing what is
/// in it: one that still exists is walked, one that vanished stands for every file the index holds
/// under it.
fn changed_java_files(slot: &ProjectSlot, paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut files: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for path in paths {
        let key = norm_path(&path);
        if is_java(&key) {
            files.insert(key);
        } else if path.is_dir() {
            let mut found = Vec::new();
            bennu_intel::prelude::collect_java(&path, &mut found);
            files.extend(found.iter().map(|p| norm_path(p)));
        } else {
            let known = slot.indexed_hashes.lock().unwrap_or_else(|p| p.into_inner());
            files.extend(indexed_files_under(&key, known.keys()));
        }
    }
    files.into_iter().map(PathBuf::from).collect()
}

/// The indexed files that live under directory `dir` (both forward-slashed).
fn indexed_files_under<'a>(dir: &str, known: impl Iterator<Item = &'a String>) -> Vec<String> {
    let prefix = format!("{}/", dir.trim_end_matches('/'));
    known.filter(|file| file.starts_with(&prefix)).cloned().collect()
}

/// `(normalized path, content hash)` of every source — the one hashing pass over the project text,
/// run across the background worker budget. It feeds both the "changed behind our back?" baseline
/// ([`record_indexed_hashes`]) and the warm-up stamp, which each used to hash every file themselves.
fn hash_sources(sources: &[(PathBuf, String)]) -> Vec<(String, u64)> {
    bennu_intel::prelude::parallel_map(sources, |(path, text)| {
        (norm_path(path), bennu_intel::prelude::source_hash(text))
    })
}

/// Refresh the class-navigator cache for a batch of patched files: drop their prior entries and
/// re-add from the fresh parse (a rename/add/remove of a top-level type shows up in Go-to-Class
/// without a full rebuild). Best-effort; a parse miss just leaves the cache as-is for that file
/// until the next full index.
///
/// One sweep for the whole batch, not one per file: `retain` walks every entry in the project, so
/// doing it per file is quadratic once a batch is more than a handful.
///
/// `extracted` is the batch's symbols, parallel to `files` (see `patch_java_files`). The fresh
/// entries are built before any lock is taken, and the write lock only when they differ from what
/// is cached: typing inside a method body changes no declaration, so the common keystroke costs a
/// shared read-lock scan and no mutation.
fn refresh_class_cache_for_files(
    slot: &Arc<ProjectSlot>,
    files: &[(PathBuf, Option<&str>)],
    extracted: &[Option<FileSymbols>],
) -> TypeChanges {
    let keys: HashSet<String> = files.iter().map(|(p, _)| norm_path(p)).collect();
    let in_batch = batch_matcher(&keys);
    let mut fresh: Vec<ClassEntry> = Vec::new();
    for ((path, source), symbols) in files.iter().zip(extracted) {
        let (Some(src), Some(fs)) = (source, symbols) else { continue };
        fresh.extend(class_entries_of(&norm_path(path), src, fs));
    }
    {
        let cache = slot.classes.read().unwrap_or_else(|p| p.into_inner());
        if class_entries_unchanged(&cache, &in_batch, &fresh) {
            return TypeChanges::default();
        }
    }
    let mut cache = slot.classes.write().unwrap_or_else(|p| p.into_inner());
    let before: Vec<(String, String)> =
        cache.iter().filter(|c| in_batch(&c.file)).map(|c| (c.simple.clone(), c.fqcn.clone())).collect();
    let after: Vec<(String, String)> = fresh.iter().map(|c| (c.simple.clone(), c.fqcn.clone())).collect();
    cache.retain(|c| !in_batch(&c.file));
    cache.extend(fresh);
    TypeChanges::between(&before, &after)
}

/// The project types a batch of patched files took away and brought in — `(simple, dotted FQN)` —
/// what the completion provider's class-name index has to follow (`update_project_types`).
#[derive(Default, Debug, PartialEq)]
struct TypeChanges {
    removed: Vec<(String, String)>,
    added: Vec<(String, String)>,
}

impl TypeChanges {
    /// The difference between the types the batch's files declared before and after. A type that is
    /// on both sides (an edit inside it) is in neither list.
    fn between(before: &[(String, String)], after: &[(String, String)]) -> Self {
        Self {
            removed: before.iter().filter(|t| !after.contains(t)).cloned().collect(),
            added: after.iter().filter(|t| !before.contains(t)).cloned().collect(),
        }
    }
}

/// A membership test over a batch's file keys. One key — the per-keystroke case — is a plain string
/// comparison, not a hash of the path for each of the project's thousands of cached entries.
fn batch_matcher(keys: &HashSet<String>) -> impl Fn(&str) -> bool + '_ {
    let single = if keys.len() == 1 { keys.iter().next() } else { None };
    move |file: &str| match single {
        Some(only) => only == file,
        None => keys.contains(file),
    }
}

/// The navigator entries of one file's named types. An anonymous class is never offered by name,
/// matching what the full build puts in the cache.
fn class_entries_of(file_key: &str, source: &str, symbols: &FileSymbols) -> Vec<ClassEntry> {
    symbols
        .types
        .iter()
        .filter(|td| !td.is_anonymous)
        .map(|td| ClassEntry {
            fqcn: td.fqn.clone(),
            simple: td.name.clone(),
            file: file_key.to_string(),
            line: bennu_intel::prelude::type_decl_line(source, td),
            kind: td.kind.slug().to_string(),
        })
        .collect()
}

/// Whether the cached entries belonging to the batch (`in_batch`) are exactly `fresh`, in which case
/// the cache needs no write at all.
fn class_entries_unchanged(cache: &[ClassEntry], in_batch: &dyn Fn(&str) -> bool, fresh: &[ClassEntry]) -> bool {
    let mut cached = 0usize;
    for entry in cache.iter().filter(|c| in_batch(&c.file)) {
        cached += 1;
        if !fresh.contains(entry) {
            return false;
        }
    }
    cached == fresh.len()
}

/// Bring the slot's reference index up to date with a batch of edited (or deleted) files, so
/// find-usages, rename and hover answer about the project as it is rather than as it was when it
/// opened.
///
/// A no-op while the engine is still building: the build walks every file from source anyway, so
/// there is nothing an edit could tell it that it is not about to find out. Nothing here can fail
/// in a way worth reporting — a file the engine doesn't hold is simply skipped — so it returns
/// nothing and the caller doesn't branch on it.
fn refresh_reference_index(slot: &Arc<ProjectSlot>, files: &[(PathBuf, Option<&str>)]) {
    let Some(engine) = slot.semantics() else { return };
    for (path, source) in files {
        engine.refresh_file(&norm_path(path), *source);
    }
}

/// Count the dependency jars on the project's classpath **cheaply**, from the
/// `target/bennu-classpath.txt` file a prior `bennu_run` / build-classpath resolve wrote
/// (keyed by the Maven `-Dmdep.outputFile` the resolver uses). Only entries that exist on
/// disk and end in `.jar` are counted (unresolved / private-repo entries are excluded, like
/// [`bennu_classpath::prelude::MavenClasspath::resolved_count`]). Returns 0 when the file is
/// absent — we never shell out to `mvn` here (that would stall the inspector for seconds);
/// the real count materialises once the user has built/run the project.
fn cached_jar_count(root: &Path) -> usize {
    let cp_file = root.join("target").join("bennu-classpath.txt");
    let Ok(raw) = std::fs::read_to_string(&cp_file) else {
        return 0;
    };
    split_classpath_entries(&raw)
        .into_iter()
        .filter(|e| {
            let p = Path::new(e);
            e.to_ascii_lowercase().ends_with(".jar") && p.is_file()
        })
        .count()
}

/// Split an OS-separated classpath string into entries. Windows uses `;` (unambiguous); a
/// `:` list (Unix) must not split on a `<letter>:\`/`<letter>:/` drive-prefix colon. Mirrors
/// `bennu_classpath`'s internal splitter (kept local — that one isn't part of its prelude).
fn split_classpath_entries(raw: &str) -> Vec<String> {
    let raw = raw.trim();
    if raw.contains(';') {
        return raw.split(';').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    }
    let bytes = raw.as_bytes();
    let mut out = Vec::new();
    let mut start = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        if b != b':' {
            continue;
        }
        let prev_is_letter = i >= 1 && bytes[i - 1].is_ascii_alphabetic();
        let letter_at_entry_start = i == start + 1;
        let next_is_slash = i + 1 < bytes.len() && (bytes[i + 1] == b'\\' || bytes[i + 1] == b'/');
        if prev_is_letter && letter_at_entry_start && next_is_slash {
            continue; // drive letter, not a separator
        }
        let e = raw[start..i].trim();
        if !e.is_empty() {
            out.push(e.to_string());
        }
        start = i + 1;
    }
    let e = raw[start..].trim();
    if !e.is_empty() {
        out.push(e.to_string());
    }
    out
}

/// Map an intel [`IntelHoverInfo`] onto the wire [`HoverInfo`]. Kept in the be layer so the wire
/// mapping lives at the process boundary (like `references`).
///
/// The intel card also carries what it *resolved to* — the owning binary name, the member, its
/// arity. That is working state for this layer (it is how a library's documentation is found, see
/// [`IndexService::library_doc`]) and stops here: the editor draws a card, it does not resolve one.
fn hover_info_of(h: IntelHoverInfo) -> HoverInfo {
    HoverInfo { signature: h.signature, kind: h.kind, container: h.container, doc: h.doc, artifact: None, doc_format: Default::default() }
}

/// The local Maven repository, resolved once.
///
/// `LocalRepo::discover()` reads `settings.xml` and the environment, which is a handful of file
/// reads — right once, and wrong on every tooltip. What it produces is a root path that does not
/// move while the process runs.
static LOCAL_REPO: std::sync::OnceLock<bennu_maven::prelude::LocalRepo> = std::sync::OnceLock::new();

/// `groupId:artifactId:version` for a jar **inside the local repository**, or `None`.
///
/// The path IS the coordinate in Maven's layout, so this is string work over a path that was
/// already in hand. `None` for a jar somewhere else — a `system`-scoped dependency, a lib folder
/// — where the layout says nothing and a guess would be worse than silence.
fn artifact_of_jar(jar: &Path) -> Option<String> {
    let repo = LOCAL_REPO.get_or_init(bennu_maven::prelude::LocalRepo::discover);
    // A Gradle build keeps its jars in its own cache, whose layout names the coordinate just as well.
    let Some(coord) = repo.coord_at(jar) else {
        return bennu_gradle::prelude::cache_coord_of(jar).map(|(g, a, v)| format!("{g}:{a}:{v}"));
    };
    (!coord.group_id.is_empty() && !coord.artifact_id.is_empty()).then(|| {
        if coord.version.is_empty() {
            format!("{}:{}", coord.group_id, coord.artifact_id)
        } else {
            format!("{}:{}:{}", coord.group_id, coord.artifact_id, coord.version)
        }
    })
}

/// Map an intel [`DeclarationLocation`] onto the wire [`DeclarationTarget`] (field-for-field).
/// Kept in the be layer so the wire mapping lives at the process boundary (like `references`).
fn declaration_target_of(d: DeclarationLocation) -> DeclarationTarget {
    DeclarationTarget {
        file: d.file,
        start: d.start,
        end: d.end,
        line: d.line,
        col: d.col,
        label: d.label,
    }
}

/// Map an intel [`IntelInheritedMember`] onto the wire [`InheritedMember`] (field-for-field,
/// lifting the optional project source). Kept in the be layer so the wire mapping lives at
/// the process boundary (like `references` / `declaration`).
fn inherited_member_of(m: IntelInheritedMember) -> InheritedMember {
    InheritedMember {
        kind: m.kind,
        name: m.name,
        detail: m.detail,
        visibility: m.visibility,
        declaring_type: m.declaring_type,
        source: m.source.map(|s| InheritedSource { file_path: s.file, line: s.line }),
    }
}

/// Map the classpath [`bennu_classpath::prelude::JdkStatus`] onto the wire [`JdkStatus`]
/// (home path lossily stringified with forward slashes).
fn jdk_status_of(s: bennu_classpath::prelude::JdkStatus) -> JdkStatus {
    JdkStatus {
        requested_major: s.requested_major,
        resolved_home: s.resolved_home.map(|p| p.to_string_lossy().replace('\\', "/")),
        resolved_major: s.resolved_major,
        exact: s.exact,
        any_installed: s.any_installed,
    }
}

/// Map an intel [`NonCompliantSource`] onto the wire [`EncodingIssue`] (forward-slash path,
/// declared vs. recovered encoding), for the encoding report.
fn encoding_issue_of(s: &NonCompliantSource) -> EncodingIssue {
    EncodingIssue {
        file: norm_path(&s.file),
        declared_encoding: s.declared_encoding.clone(),
        decoded_as: s.decoded_as.clone(),
    }
}

/// Normalize a path to forward slashes (the FE keys files by forward-slash paths).
/// The one diagnostic a Java file outside every indexed project gets: informational, over the first
/// line, so the Problems row and the gutter both say why nothing semantic is being reported.
fn not_indexed_diagnostic(source: &str) -> bennu_proto::prelude::Diagnostic {
    let first_line = source.find('\n').unwrap_or(source.len());
    let end = if source[..first_line].ends_with('\r') { first_line - 1 } else { first_line };
    bennu_proto::prelude::Diagnostic {
        message: "This file is not under an indexed project — semantic checks are off".to_string(),
        severity: bennu_proto::prelude::severity::INFO.to_string(),
        code: "not-indexed".to_string(),
        start: 0,
        end,
    }
}

fn norm_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// Resolve as a file of `file`'s own module until the guard drops: a library only another reactor
/// module depends on is not resolved, completed or offered for import, and a type two modules declare
/// reads as this module's copy. What validation already does for itself, for the requests that ask
/// about one file at a caret.
fn in_module_of(file: &str) -> bennu_query::prelude::ModuleScope {
    bennu_query::prelude::enter_module(bennu_index::prelude::module_of(Path::new(file)))
}

/// Whether `file` is a `.java` source (re-indexed into the Java symbol index on edit).
fn is_java(file: &str) -> bool {
    Path::new(file).extension().and_then(|e| e.to_str()) == Some("java")
}

/// Whether the Java engine has anything to say about `file`.
///
/// The fall-through guard, and it is a guard rather than an optimisation. Every caret handler
/// ends here after the language-server route and the shader route have declined, and the
/// resolver behind it parses whatever it is given **as Java**. So a buffer in another language
/// that reaches this point does not fail: it answers, confidently, about the wrong language —
/// an identifier that happens to exist somewhere in the index becomes a go-to into an unrelated
/// file, and a hover card describes a method the user has never heard of.
///
/// Reaching this point used to be impossible for a `.rs`, because a served extension was routed
/// away whether or not its server was installed. Now that "not installed" falls through (see
/// `LspRegistry::is_lsp_file`), it is reachable — and this is what makes that safe.
///
/// The list is what the index actually holds: Java sources, the JSP family, and the XML /
/// properties configuration Bennu resolves symbols through.
pub(crate) fn understands(file: &str) -> bool {
    matches!(
        Path::new(file).extension().and_then(|e| e.to_str()),
        Some(
            "java"
                | "jsp"
                | "jspf"
                | "jspx"
                | "tag"
                | "tagf"
                | "tagx"
                | "tld"
                | "xml"
                | "properties"
        )
    )
}

/// Whether `file` is an `.xml` config fragment (a struts/spring/tiles edit → rebuild the
/// config graph on save rather than mis-parsing it as Java).
fn is_xml_config(file: &str) -> bool {
    Path::new(file).extension().and_then(|e| e.to_str()) == Some("xml")
}

/// The classpath jar entries for the index inspector, read cheaply from the cached
/// `target/bennu-classpath.txt` (the same file [`cached_jar_count`] counts). One
/// [`IndexEntry`] per existing `.jar`: primary = filename, secondary = its abs path
/// (forward slashes); no openable source site (a jar isn't a project file). `[]` when the
/// classpath file is absent (no build/run has resolved it yet).
fn jar_entries(root: &Path) -> Vec<IndexEntry> {
    let cp_file = root.join("target").join("bennu-classpath.txt");
    let Ok(raw) = std::fs::read_to_string(&cp_file) else {
        return Vec::new();
    };
    split_classpath_entries(&raw).into_iter().filter_map(|e| jar_entry_of(&e)).collect()
}

/// One inspector [`IndexEntry`] for a jar `path` — `Some` only for an existing `.jar` on disk.
/// Primary = filename, secondary = abs path (forward slashes); a jar has no openable project
/// source site. Shared by the resolver-jars list and the `target/`-classpath fallback.
fn jar_entry_of(path: &str) -> Option<IndexEntry> {
    let p = Path::new(path);
    if !path.to_ascii_lowercase().ends_with(".jar") || !p.is_file() {
        return None;
    }
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or(path).to_string();
    Some(IndexEntry {
        primary: name,
        secondary: path.replace('\\', "/"),
        file: None,
        line: None,
        kind: "jar".to_string(),
    })
}

/// The resolved-JDK summary for the index inspector: a single [`IndexEntry`] naming the
/// project's resolved Java language level. The index has no enumerable JDK module list
/// (the JDK is resolved live off rt.jar / jimage, never persisted), so this reports the
/// one cheap datum the slot holds — the language level the project was opened at. `[]`
/// when the slot carries no version.
fn jdk_entries(slot: &Arc<ProjectSlot>) -> Vec<IndexEntry> {
    if slot.jdk_version.is_empty() {
        return Vec::new();
    }
    vec![IndexEntry {
        primary: format!("Java {}", slot.jdk_version),
        secondary: "resolved language level".to_string(),
        file: None,
        line: None,
        kind: "module".to_string(),
    }]
}

/// The config-graph entries for `kind` (`"beans"` / `"actions"` / `"relations"`), read off
/// the slot's live [`ConfigResolver`]. `[]` when the project has no config graph (not built
/// / no web config).
fn config_entries(slot: &Arc<ProjectSlot>, kind: &str) -> Vec<IndexEntry> {
    let cfg = {
        let g = slot.config.read().unwrap_or_else(|p| p.into_inner());
        match g.as_ref() {
            Some(cfg) => Arc::clone(cfg),
            None => return Vec::new(),
        }
    };
    config_entries_of(&cfg, kind)
}

/// Map a [`ConfigResolver`]'s parsed graph onto the inspector entries for `kind` — the pure
/// core of [`config_entries`], factored out so it's unit-testable off a fixture graph.
fn config_entries_of(cfg: &ConfigResolver, kind: &str) -> Vec<IndexEntry> {
    let graph = cfg.graph();
    match kind {
        // Spring beans: primary = bean id, secondary = impl class FQCN, file = the config
        // fragment (the bean's declaration site). No per-bean line is parsed.
        // Spring beans: the XML `<bean>` declarations **and** the ones a stereotype annotation
        // declares. Only the first were listed, which is why a project whose beans are all
        // `@Service` and `@Component` — that is, a project written this century — saw an empty
        // tab. The resolver has had them all along; nothing was asking it.
        "beans" => {
            let mut out: Vec<IndexEntry> = graph
                .beans
                .iter()
                .map(|b| IndexEntry {
                    primary: b.id.clone(),
                    secondary: b.class.clone(),
                    file: config_site(&b.source_file),
                    line: None,
                    kind: "bean".to_string(),
                })
                .collect();
            // The class file, not a config fragment: an annotation bean IS its class, so the row
            // opens the thing it names rather than nothing at all.
            out.extend(cfg.annotation_beans().map(|b| IndexEntry {
                primary: b.name.clone(),
                secondary: b.fqcn.clone(),
                file: config_site(&b.source_file),
                line: None,
                kind: "bean".to_string(),
            }));
            out.sort_by(|a, b| a.primary.cmp(&b.primary));
            out
        }
        // Struts actions: primary = qualified name, secondary = resolved class FQCN (the C1
        // chain), file = the `<action>` config fragment. No per-action line is parsed.
        "actions" => graph
            .actions
            .iter()
            .map(|a| IndexEntry {
                primary: a.qualified_name.clone(),
                secondary: cfg.resolve_action_class(&a.qualified_name).unwrap_or_default(),
                file: config_site(&a.source_file),
                line: None,
                kind: "action".to_string(),
            })
            .collect(),
        // Config edges: primary = the edge label (`from → to`), secondary = the relation
        // kind. Edges carry no source site.
        "relations" => graph
            .relations
            .iter()
            .map(|r| IndexEntry {
                primary: format!("{} → {}", r.from, r.to),
                secondary: rel_kind_label(r.kind).to_string(),
                file: None,
                line: None,
                kind: "relation".to_string(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// A config fragment path → an openable, forward-slash source site, or `None` when the
/// record carries no source file.
fn config_site(source_file: &str) -> Option<String> {
    (!source_file.is_empty()).then(|| source_file.replace('\\', "/"))
}

/// Best-effort writable bean-property names from a Java source: each `setXxx(` setter's
/// property (JavaBeans convention). Writable properties are what a Struts form binds and
/// validates, so these are the `<field name>` candidates. A name-only text scan (no parse):
/// finds every `set` that begins an identifier `set<Upper>…` immediately followed by `(`.
fn scan_setter_properties(source: &str) -> Vec<String> {
    let bytes = source.as_bytes();
    let mut seen = std::collections::HashSet::new();
    let mut props = Vec::new();
    for (i, _) in source.match_indices("set") {
        // `set` must START an identifier (not the tail of `reset`, `offset`, …).
        if i > 0 {
            let p = bytes[i - 1];
            if p.is_ascii_alphanumeric() || p == b'_' || p == b'$' {
                continue;
            }
        }
        let rest = &source[i + 3..];
        let mut it = rest.char_indices();
        let Some((_, first)) = it.next() else { continue };
        if !first.is_ascii_uppercase() {
            continue; // `setUp` ok, `settings` (lowercase) is not a setter
        }
        let mut end = first.len_utf8();
        for (off, c) in it {
            if c.is_alphanumeric() || c == '_' || c == '$' {
                end = off + c.len_utf8();
            } else {
                break;
            }
        }
        // Must be `set<Name>(` — a method call, allowing whitespace before `(`.
        if !rest[end..].trim_start().starts_with('(') {
            continue;
        }
        let prop = bean_property_name(&rest[..end]);
        if seen.insert(prop.clone()) {
            props.push(prop);
        }
    }
    props.sort();
    props
}

/// Every JSP `action="…"` reference matching `needle` across `sources` (`(path, src)`
/// pairs), as [`UsageHit`]s. `needle` is already normalized (the scanner's key shape); each
/// scanned ref is compared with [`action_ref_matches`]. Pure over its inputs (no FS / slot),
/// so the matching is unit-testable off in-memory fixtures.
fn action_usage_hits(sources: &[(String, String)], needle: &str) -> Vec<UsageHit> {
    let mut out = Vec::new();
    for (path, src) in sources {
        for r in bennu_web::prelude::parse_jsp(src).action_refs {
            if r.computed || !action_ref_matches(&r.name, needle) {
                continue;
            }
            let (line, col, preview) = line_col_preview(src, r.start);
            out.push(UsageHit { file: path.clone(), start: r.start, end: r.end, line, col, preview, via: None });
        }
    }
    out
}

/// Does a scanned JSP action ref `ref_name` (already normalized by `parse_jsp`) refer to the
/// same action as the caret's normalized `needle`? An absolute needle must match exactly; a
/// bare needle (no namespace, e.g. `edit` — the caret sits on a namespace-less `action=`)
/// matches any ref whose trailing name segment is that name, so find-usages of a bare name
/// still surfaces the family rather than nothing.
fn action_ref_matches(ref_name: &str, needle: &str) -> bool {
    if ref_name == needle {
        return true;
    }
    if !needle.contains('/') {
        return ref_name.rsplit('/').next() == Some(needle);
    }
    false
}

/// 1-based line + column and the trimmed line text for a byte `off` in `src` (the
/// find-usages preview). Clamps `off` to a char boundary so a multi-byte source is safe.
/// `pub(crate)` so the JSP-nav handler ([`crate::jsp_nav`]) builds usage previews the same way.
pub(crate) fn line_col_preview(src: &str, off: usize) -> (usize, usize, String) {
    let mut off = off.min(src.len());
    while off > 0 && !src.is_char_boundary(off) {
        off -= 1;
    }
    let before = &src[..off];
    let line = before.bytes().filter(|&b| b == b'\n').count() + 1;
    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let col = off - line_start + 1;
    let line_end = src[off..].find('\n').map(|i| off + i).unwrap_or(src.len());
    (line, col, src[line_start..line_end].trim().to_string())
}

/// Append every `(qname, fqcn)` from `more` into `out`, skipping actions already present (dedup by
/// qname) — so the direct + inherited (include-graph) candidate sets union cleanly, in discovery order.
fn merge_candidates(
    out: &mut Vec<(String, Option<String>)>,
    more: Vec<(String, Option<String>)>,
) {
    for c in more {
        if !out.iter().any(|(q, _)| q == &c.0) {
            out.push(c);
        }
    }
}

/// The JavaBeans property name for an accessor suffix: lowercase the first letter, UNLESS
/// the first two letters are both upper-case (`setURL` → `URL`, not `uRL`).
pub(crate) fn bean_property_name(suffix: &str) -> String {
    let mut chars = suffix.chars();
    let Some(first) = chars.next() else { return String::new() };
    if suffix.chars().nth(1).is_some_and(|c| c.is_uppercase()) {
        return suffix.to_string();
    }
    first.to_lowercase().chain(chars).collect()
}

/// A human label for a config-graph relation kind (the inspector's `secondary`).
fn rel_kind_label(kind: bennu_web::prelude::RelKind) -> &'static str {
    use bennu_web::prelude::RelKind;
    match kind {
        RelKind::ActionToClass => "action-class",
        RelKind::ActionToResult => "action-result",
        RelKind::ResultToView => "result-view",
        RelKind::BeanIdToImpl => "bean-impl",
        RelKind::InterceptorRefToDef => "interceptor-ref",
        RelKind::InterceptorToClass => "interceptor-class",
        RelKind::MethodToStatement => "method-statement",
    }
}

/// A type name resolved to what it actually holds — see [`IndexService::type_shape`].
pub struct ResolvedType {
    /// The binary name it resolved to (`com/acme/QFormDto`).
    pub binary: String,
    /// Its declared members plus the links to its supertypes.
    pub members: Arc<bennu_java::prelude::ClassMembers>,
}

/// The type actually worth looking at inside a type as written.
///
/// A handler declared to return `ResponseEntity<QFormDto>` returns a `QFormDto`; the envelope is
/// never the thing you wanted to open. Same for `List<Order>`, `Optional<Order>`, `Order[]` and
/// the wrappers a reactive stack adds (`Mono`, `Flux`). Nesting is unwrapped repeatedly, so
/// `ResponseEntity<List<Order>>` still lands on `Order`.
///
/// Deliberately textual and deliberately small: it runs on the type as *written* in the source,
/// before anything has been resolved, and the alternative — resolving the wrapper and asking the
/// classpath for its type argument — needs an answer to a question the caller has not asked yet.
pub(crate) fn element_type_of(type_text: &str) -> String {
    /// Wrappers whose single type argument is the interesting type.
    const ENVELOPES: [&str; 10] = [
        "ResponseEntity", "Optional", "List", "Set", "Collection", "Iterable", "Mono", "Flux",
        "Callable", "CompletableFuture",
    ];
    let mut text = type_text.trim().trim_end_matches("[]").trim().to_string();
    // Bounded rather than `loop`: a malformed or adversarial type text must not spin, and no
    // real signature nests envelopes more than a few deep.
    for _ in 0..4 {
        let Some(open) = text.find('<') else { break };
        if !text.ends_with('>') {
            break;
        }
        let head = text[..open].trim();
        let simple = head.rsplit('.').next().unwrap_or(head);
        if !ENVELOPES.contains(&simple) {
            break;
        }
        let inner = text[open + 1..text.len() - 1].trim();
        // A two-argument envelope (`Map<K,V>`) has no single interesting type — stop rather than
        // guess which half was meant.
        if inner.contains(',') {
            break;
        }
        text = inner.trim_end_matches("[]").trim().to_string();
    }
    // Whatever is left keeps its own generics off: the members of `List<Order>` are `List`'s.
    match text.find('<') {
        Some(cut) => text[..cut].trim().to_string(),
        None => text,
    }
}

/// A resolved go-to-definition target for a JSP action reference (the be-layer view of
/// [`bennu_intel::prelude::ActionTarget`]).
#[derive(Debug, Clone)]
pub struct ActionDefinition {
    /// The struts config fragment the `<action>` is declared in.
    pub config_file: String,
    /// Byte offset of the `<action>` element in `config_file` (go-to lands on the declaration).
    pub config_offset: usize,
    /// The resolved implementation class FQCN (the C1 chain), if resolvable.
    pub class_fqcn: Option<String>,
    /// The resolved view JSP (the Tiles chain), if resolvable.
    pub view_jsp: Option<String>,
}

/// A resolved go-to-definition target for a MyBatis mapper method (the be-layer view of
/// [`bennu_intel::prelude::StatementTarget`]): the mapper XML the `<select|…>` statement
/// is declared in + the byte offset of its `id` attribute value + the statement kind.
#[derive(Debug, Clone)]
pub struct MapperDefinition {
    /// The mapper XML the statement is declared in.
    pub config_file: String,
    /// Byte offset of the `id` attribute value (the go-to target).
    pub offset: usize,
    /// The statement kind (`select` / `insert` / `update` / `delete`).
    pub kind: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ty(simple: &str, fqn: &str) -> (String, String) {
        (simple.to_string(), fqn.to_string())
    }

    #[test]
    fn a_move_or_rename_is_a_type_removed_and_one_added_and_a_body_edit_is_neither() {
        let before = [ty("Audit", "com.acme.old.Audit"), ty("Keep", "com.acme.Keep")];
        let after = [ty("Audit", "com.acme.ann.Audit"), ty("Keep", "com.acme.Keep")];
        let c = TypeChanges::between(&before, &after);
        assert_eq!(c.removed, vec![ty("Audit", "com.acme.old.Audit")]);
        assert_eq!(c.added, vec![ty("Audit", "com.acme.ann.Audit")]);
        assert_eq!(TypeChanges::between(&after, &after), TypeChanges::default());
        // A new file: everything added. A deleted one: everything removed.
        assert_eq!(TypeChanges::between(&[], &after).added.len(), 2);
        assert_eq!(TypeChanges::between(&before, &[]).removed.len(), 2);
    }

    #[test]
    fn the_java_engine_declines_every_language_that_is_not_its_own() {
        // The guard behind `understands`. Reaching the Java resolver with one of these is not
        // a missed answer, it is a wrong one: the resolver parses whatever it is handed as
        // Java, so a name that happens to exist in the index becomes a confident go-to into
        // an unrelated file. A `.rs` gets here for real whenever rust-analyzer is not
        // installed, which is the case this was written for.
        for foreign in [
            "/proj/src/main.rs",
            "/proj/assets/shaders/spiral.wgsl",
            "/proj/Cargo.toml",
            "/proj/script.py",
            "/proj/notes.md",
            "/proj/style.css",
        ] {
            assert!(!understands(foreign), "`{foreign}` must not reach the Java resolver");
        }
    }

    #[test]
    fn the_java_engine_still_owns_the_java_ecosystem() {
        for mine in [
            "/proj/src/main/java/com/acme/Order.java",
            "/proj/web/list.jsp",
            "/proj/web/parts.jspf",
            "/proj/WEB-INF/struts-config.xml",
            "/proj/messages.properties",
            "/proj/WEB-INF/acme.tld",
        ] {
            assert!(understands(mine), "`{mine}` is the Java engine's");
        }
    }

    #[test]
    fn scans_setter_properties_from_source() {
        let src = r#"
            package com.x;
            public class LoginAction extends BaseAction {
                private String username;
                public String getUsername() { return username; }
                public void setUsername(String u) { this.username = u; }
                public void setPassword(String p) {}
                public void setURL(String u) {}        // two-caps: property stays `URL`
                protected void setInternal(int i) {}
                public int reset() { return 0; }       // `reset` is NOT a setter
                public void notASetter() {}
            }
        "#;
        let props = scan_setter_properties(src);
        assert_eq!(props, vec!["URL", "internal", "password", "username"]);
    }

    #[test]
    fn bean_property_name_handles_caps() {
        assert_eq!(bean_property_name("Username"), "username");
        assert_eq!(bean_property_name("URL"), "URL");
        assert_eq!(bean_property_name("X"), "x");
    }

    #[test]
    fn a_line_number_becomes_the_offset_that_line_starts_at() {
        let text = "package a;\nclass Foo {\n  int x;\n}\n";
        assert_eq!(line_start_offset(text, 1), Some(0));
        assert_eq!(line_start_offset(text, 2), Some(11));
        assert_eq!(line_start_offset(text, 3), Some(23));
        assert!(text[23..].starts_with("  int x;"));
        // A line the file does not have is how a caller learns the number describes some
        // other artifact — a stub, say — and falls back to jumping by member.
        assert_eq!(line_start_offset(text, 99), None);
    }

    /// Go-to on a library MEMBER must land on the member, not at the top of the file — the shape a
    /// decompiled stub actually has, header comment and all.
    #[test]
    fn a_library_member_jump_lands_on_the_member() {
        let stub = "// Decompiled from bytecode — no source attached. Signatures only (method bodies\n\
                    // are not present in a .class file). Generated by Bennu.\n\n\
                    package org.acme.handler;\n\n\
                    public class HandlerFunctions {\n\
                    \x20   public static HandlerFunction<ServerResponse> http();\n\
                    \x20   public static HandlerFunction<ServerResponse> https(URI arg0);\n\
                    }\n";
        let at = member_jump_offset(
            stub,
            "org/acme/handler/HandlerFunctions",
            Some(&bennu_intel::prelude::LibraryMember { name: "http".into(), is_field: false }),
            None,
        );
        assert_eq!(&stub[at..at + 4], "http", "must land on the method's own name");

        // And with no member named, on the type's declaration rather than on byte zero — which on a
        // stub is the middle of the header comment.
        let at = member_jump_offset(stub, "org/acme/handler/HandlerFunctions", None, None);
        assert_eq!(&stub[at..at + 16], "HandlerFunctions");
    }

    /// An overloaded library member lands on the overload the call binds to, matched by the
    /// parameter types — not on whichever `uri` the file happens to declare first.
    ///
    /// Asked with the OUTER file's binary, which is what a nested library type is served as: the
    /// owner-scoped search misses a member of `UriSpec` when told `RestClient`, so this runs the
    /// whole-file fallback, where Spring's real case ends up.
    #[test]
    fn an_overloaded_library_member_lands_on_the_bound_overload() {
        use bennu_java::prelude::TypeRef;
        let src = "package org.springframework.web.client;\n\
                   public interface RestClient {\n\
                   \x20   interface UriSpec<S extends RequestHeadersSpec<?>> {\n\
                   \x20       S uri(URI uri);\n\
                   \x20       S uri(String uri, Object... uriVariables);\n\
                   \x20       S uri(String uri, Map<String, ?> uriVariables);\n\
                   \x20       S uri(String uriTemplate, Function<UriBuilder, URI> uriFunction);\n\
                   \x20       S uri(Function<UriBuilder, URI> uriFunction);\n\
                   \x20   }\n\
                   }\n";
        let uri = bennu_intel::prelude::LibraryMember { name: "uri".into(), is_field: false };
        let binary = "org/springframework/web/client/RestClient";
        let function = [TypeRef::simple("java/util/function/Function")];
        let at = member_jump_offset(src, binary, Some(&uri), Some(&function));
        assert!(src[at..].starts_with("uri(Function<"), "landed on {:?}", &src[at..at + 20]);

        let varargs = [
            TypeRef::simple("java/lang/String"),
            TypeRef { dims: 1, ..TypeRef::simple("java/lang/Object") },
        ];
        let at = member_jump_offset(src, binary, Some(&uri), Some(&varargs));
        assert!(src[at..].starts_with("uri(String uri, Object..."), "landed on {:?}", &src[at..at + 20]);

        // No overload known: the first declaration, as before.
        let at = member_jump_offset(src, binary, Some(&uri), None);
        assert!(src[at..].starts_with("uri(URI uri)"));
    }

    /// A member of a NESTED library type, asked with that type's own bytecode name, is looked for
    /// inside it — not in a sibling nested type declaring the same name earlier in the file — and a
    /// name it does not declare lands on the nested type, not on the file's header.
    #[test]
    fn a_nested_library_owner_scopes_the_jump_to_its_own_type() {
        let src = "package org.acme;\n\
                   public interface RestClient {\n\
                   \x20   interface RequestSpec {\n\
                   \x20       void uri(String other);\n\
                   \x20   }\n\
                   \x20   interface UriSpec {\n\
                   \x20       void uri(java.net.URI uri);\n\
                   \x20   }\n\
                   }\n";
        let binary = "org/acme/RestClient$UriSpec";
        let uri = bennu_intel::prelude::LibraryMember { name: "uri".into(), is_field: false };
        let at = member_jump_offset(src, binary, Some(&uri), None);
        assert!(src[at..].starts_with("uri(java.net.URI"), "landed on {:?}", &src[at..at + 16]);

        let nope = bennu_intel::prelude::LibraryMember { name: "nope".into(), is_field: false };
        let at = member_jump_offset(src, binary, Some(&nope), None);
        assert!(src[at..].starts_with("UriSpec {"), "landed on {:?}", &src[at..at + 16]);
    }

    /// Real source is not a stub: a static factory frequently lives on a NESTED type of the file,
    /// and the owner-scoped search — right for a rename — then finds nothing and the jump used to
    /// land on the class header. The file was opened because it declares the thing; landing on it
    /// beats landing on its first line.
    #[test]
    fn a_member_declared_in_a_nested_type_is_still_found() {
        let src = "package org.acme;\n\
                   public abstract class HandlerFunctions {\n\
                   \x20   public interface Factory {\n\
                   \x20       static HandlerFunction<ServerResponse> http() { return null; }\n\
                   \x20   }\n\
                   }\n";
        let at = member_jump_offset(
            src,
            "org/acme/HandlerFunctions",
            Some(&bennu_intel::prelude::LibraryMember { name: "http".into(), is_field: false }),
            None,
        );
        assert_eq!(&src[at..at + 4], "http", "the nested declaration is still the answer");
    }

    /// A name that is nowhere in the file still lands on the type, never on byte zero.
    #[test]
    fn an_unknown_member_lands_on_the_type_declaration() {
        let src = "package org.acme;\npublic class Foo {\n    void bar() {}\n}\n";
        let at = member_jump_offset(
            src,
            "org/acme/Foo",
            Some(&bennu_intel::prelude::LibraryMember { name: "nope".into(), is_field: false }),
            None,
        );
        assert_eq!(&src[at..at + 3], "Foo");
    }

    /// The names come out of real source, in declaration order, keyed by arity.
    #[test]
    fn parameter_names_are_read_from_a_librarys_source() {
        let map = param_names_in(
            "package a; public class C {\n  public C(String id) {}\n  public void put(String key, int value) {}\n  public void one(long only) {}\n}",
        );
        assert_eq!(
            map.get(&("put".to_string(), 2)),
            Some(&vec!["key".to_string(), "value".to_string()])
        );
        assert_eq!(map.get(&("one".to_string(), 1)), Some(&vec!["only".to_string()]));
        // A constructor is `<init>` in the member model, whatever the class is called.
        assert_eq!(map.get(&("<init>".to_string(), 1)), Some(&vec!["id".to_string()]));
    }

    /// Two overloads of the SAME arity cannot be told apart from the source alone, and a name from
    /// the wrong one is a wrong hint — so neither is offered. Overloads that differ in arity are
    /// not affected, which is the common case and the reason arity is part of the key.
    #[test]
    fn same_arity_overloads_are_dropped_rather_than_guessed() {
        let map = param_names_in(
            "class C {\n  void of(String text) {}\n  void of(int number) {}\n  void of(int a, int b) {}\n}",
        );
        assert_eq!(map.get(&("of".to_string(), 1)), None, "ambiguous — no answer");
        assert_eq!(
            map.get(&("of".to_string(), 2)),
            Some(&vec!["a".to_string(), "b".to_string()]),
            "a different arity is not ambiguous"
        );
    }

    /// A varargs parameter is one parameter and carries a name like any other.
    #[test]
    fn a_varargs_parameter_keeps_its_name() {
        let map = param_names_in("class C {\n  void log(String message, Object... args) {}\n}");
        assert_eq!(
            map.get(&("log".to_string(), 2)),
            Some(&vec!["message".to_string(), "args".to_string()])
        );
    }

    fn decompiled_stub_paths_are_recognised() {
        // A path under the decompiled cache dir is a stub (skip validation); a project path is not.
        let stub = decompiled_cache_path("javax/crypto/Cipher");
        assert!(is_decompiled_stub(&stub.to_string_lossy()), "{}", stub.display());
        assert!(!is_decompiled_stub("C:/proj/src/main/java/com/acme/Foo.java"));
        assert!(!is_decompiled_stub("/home/u/proj/src/main/java/Foo.java"));
    }

    #[test]
    fn a_file_opened_from_a_dependency_is_a_library_view_and_a_project_file_is_not() {
        let data = arbor_core::prelude::bennu_data_dir();
        let stub = decompiled_cache_path("javax/crypto/Cipher");
        assert_eq!(library_view_of(&stub.to_string_lossy()).as_deref(), Some("decompiled"));
        let extracted = data.join("library").join("spring-core-6.1.0.jar").join("org/springframework/Foo.java");
        assert_eq!(library_view_of(&extracted.to_string_lossy()).as_deref(), Some("spring-core-6.1.0.jar"));
        assert_eq!(library_view_of("/home/u/proj/src/main/java/Foo.java"), None);
    }

    /// A module on 17 with a `src/main/java22` folder: the folder's files are 22, the rest 17 — for a
    /// Maven module and a Gradle one alike, and the project's level only where nothing else says.
    #[test]
    fn a_file_is_at_its_source_folders_level_then_its_modules_then_the_projects() {
        let dir = std::env::temp_dir().join(format!("arbor-levels-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let maven = dir.join("maven-mod");
        let gradle = dir.join("gradle-mod");
        let bare = dir.join("bare");
        for d in [&maven, &gradle, &bare] {
            std::fs::create_dir_all(d.join("src/main/java/p")).unwrap();
            std::fs::create_dir_all(d.join("src/main/java22/p")).unwrap();
        }
        std::fs::write(
            maven.join("pom.xml"),
            "<project><properties><maven.compiler.release>17</maven.compiler.release></properties></project>",
        )
        .unwrap();
        std::fs::write(gradle.join("build.gradle"), "sourceCompatibility = '11'\n").unwrap();
        let level = |m: &Path, sub: &str| file_level(&dir, &m.join(sub), Some(21));
        assert_eq!(level(&maven, "src/main/java/p/A.java"), Some(17));
        assert_eq!(level(&maven, "src/main/java22/p/A.java"), Some(22));
        assert_eq!(level(&gradle, "src/main/java/p/A.java"), Some(11));
        assert_eq!(level(&gradle, "src/main/java22/p/A.java"), Some(22));
        // Nothing declared: the project's.
        assert_eq!(level(&bare, "src/main/java/p/A.java"), Some(21));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gen_dir_is_zero_padded_subdir_of_base() {
        let base = Path::new("/data/index/abc");
        assert_eq!(gen_dir(base, 0), base.join("g000"));
        assert_eq!(gen_dir(base, 7), base.join("g007"));
        assert_eq!(gen_dir(base, 42), base.join("g042"));
        // Above 3 digits still formats (no truncation) so the counter never collides.
        assert_eq!(gen_dir(base, 1234), base.join("g1234"));
    }

    #[test]
    fn parse_gen_round_trips_and_rejects_non_gen() {
        assert_eq!(parse_gen("g000"), Some(0));
        assert_eq!(parse_gen("g007"), Some(7));
        assert_eq!(parse_gen("g1234"), Some(1234));
        assert_eq!(parse_gen("gabc"), None);
        assert_eq!(parse_gen("000"), None); // no `g` prefix
        assert_eq!(parse_gen("symbols.blob"), None);
        assert_eq!(parse_gen(""), None);
    }

    #[test]
    fn next_gen_is_one_past_highest_existing() {
        let base = std::env::temp_dir()
            .join(format!("bennu-nextgen-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&base);
        // No base dir yet → gen 0.
        assert_eq!(next_gen(&base), 0);
        // Create g000 + g003 (+ a non-gen sibling that must be ignored) → next is 4.
        std::fs::create_dir_all(gen_dir(&base, 0)).unwrap();
        std::fs::create_dir_all(gen_dir(&base, 3)).unwrap();
        std::fs::create_dir_all(base.join("not-a-gen")).unwrap();
        assert_eq!(next_gen(&base), 4);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn gc_old_gens_keeps_current_and_removes_others() {
        let base = std::env::temp_dir()
            .join(format!("bennu-gcgen-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&base);
        for g in [0u64, 1, 2] {
            std::fs::create_dir_all(gen_dir(&base, g)).unwrap();
        }
        // A non-gen sibling must be left untouched (only `g<NNN>` dirs are GC candidates).
        std::fs::create_dir_all(base.join("keepme")).unwrap();
        gc_old_gens(&base, 2);
        assert!(!gen_dir(&base, 0).exists(), "g000 removed");
        assert!(!gen_dir(&base, 1).exists(), "g001 removed");
        assert!(gen_dir(&base, 2).exists(), "current gen kept");
        assert!(base.join("keepme").exists(), "non-gen sibling untouched");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn gc_old_gens_preserves_newer_concurrent_gen() {
        // A concurrent open holds a HIGHER gen (its build is in progress). GC'ing for the older
        // build must NOT delete it — else that build's persist hits `os error 3`.
        let base = std::env::temp_dir()
            .join(format!("bennu-gcnewer-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&base);
        for g in [3u64, 4, 5] {
            std::fs::create_dir_all(gen_dir(&base, g)).unwrap();
        }
        // The older build (gen 4) GCs: gen 3 goes, gen 4 (its own) stays, gen 5 (a newer
        // concurrent build) is preserved.
        gc_old_gens(&base, 4);
        assert!(!gen_dir(&base, 3).exists(), "strictly-older gen removed");
        assert!(gen_dir(&base, 4).exists(), "own gen kept");
        assert!(gen_dir(&base, 5).exists(), "newer concurrent gen preserved");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn splits_windows_classpath_keeping_drive_letters() {
        let raw = r"C:\a\x.jar;C:\b\y.jar";
        let e = split_classpath_entries(raw);
        assert_eq!(e, vec![r"C:\a\x.jar".to_string(), r"C:\b\y.jar".to_string()]);
    }

    #[test]
    fn splits_unix_classpath_and_drive_entries() {
        assert_eq!(split_classpath_entries("/m2/a.jar:/m2/b.jar").len(), 2);
        // A `:`-joined list of Windows drive entries must not split on the drive colon.
        let e = split_classpath_entries(r"C:\a\x.jar:C:\b\y.jar");
        assert_eq!(e.len(), 2);
        assert_eq!(e[0], r"C:\a\x.jar");
    }

    #[test]
    fn empty_and_blank_entries_dropped() {
        assert!(split_classpath_entries(";;  ;").is_empty());
        assert!(split_classpath_entries("   ").is_empty());
    }

    #[test]
    fn cached_jar_count_zero_when_file_absent() {
        let dir = std::env::temp_dir().join("bennu-no-classpath-xyz");
        assert_eq!(cached_jar_count(&dir), 0);
    }

    #[test]
    fn merge_symbol_types_adds_edited_files_types() {
        let mut map = BTreeMap::new();
        map.insert("Existing".to_string(), "p/Existing".to_string());
        let src = "package a;\npublic class Order { }\ninterface Repo { }\n";
        merge_symbol_types(&mut map, &bennu_java::prelude::extract_symbols(src));
        // The edited file's types are added; the pre-existing (other-file) entry is kept.
        assert_eq!(map.get("Order").map(String::as_str), Some("a/Order"));
        assert_eq!(map.get("Repo").map(String::as_str), Some("a/Repo"));
        assert_eq!(map.get("Existing").map(String::as_str), Some("p/Existing"));
    }

    #[test]
    fn merge_symbol_types_of_a_deleted_file_is_noop_addition() {
        let mut map = BTreeMap::new();
        map.insert("Keep".to_string(), "p/Keep".to_string());
        merge_symbol_types(&mut map, &FileSymbols::default());
        assert_eq!(map.len(), 1);
        assert_eq!(map.get("Keep").map(String::as_str), Some("p/Keep"));
    }

    fn class_entry(fqcn: &str, file: &str, line: usize) -> ClassEntry {
        ClassEntry {
            fqcn: fqcn.to_string(),
            simple: fqcn.rsplit('.').next().unwrap().to_string(),
            file: file.to_string(),
            line,
            kind: "class".to_string(),
        }
    }

    #[test]
    fn class_entries_of_locates_the_declaration_and_skips_anonymous_types() {
        let src = "package a;\n\npublic class Order {\n  Runnable r = new Runnable() { public void run() {} };\n}\n";
        let entries = class_entries_of("/p/Order.java", src, &bennu_java::prelude::extract_symbols(src));
        assert_eq!(entries, vec![class_entry("a.Order", "/p/Order.java", 3)]);
        // `Foo` must not be mistaken for `FooBar`'s declaration.
        let other = "class FooBar {}\n";
        let foo = class_entries_of("/p/F.java", other, &bennu_java::prelude::extract_symbols(other));
        assert_eq!(foo.len(), 1);
        assert_eq!(foo[0].simple, "FooBar");
    }

    #[test]
    fn an_unchanged_class_list_needs_no_cache_write() {
        let cache = vec![class_entry("a.A", "/p/A.java", 1), class_entry("b.B", "/p/B.java", 1)];
        let keys: HashSet<String> = ["/p/A.java".to_string()].into_iter().collect();
        let in_batch = batch_matcher(&keys);
        assert!(class_entries_unchanged(&cache, &in_batch, &[class_entry("a.A", "/p/A.java", 1)]));
        // A moved declaration, a renamed type, a new type and a vanished type are all changes.
        assert!(!class_entries_unchanged(&cache, &in_batch, &[class_entry("a.A", "/p/A.java", 4)]));
        assert!(!class_entries_unchanged(&cache, &in_batch, &[class_entry("a.Z", "/p/A.java", 1)]));
        assert!(!class_entries_unchanged(
            &cache,
            &in_batch,
            &[class_entry("a.A", "/p/A.java", 1), class_entry("a.A2", "/p/A.java", 9)],
        ));
        assert!(!class_entries_unchanged(&cache, &in_batch, &[]));
    }

    #[test]
    fn a_vanished_directory_stands_for_the_indexed_files_under_it() {
        let known: Vec<String> = ["/p/src/a/A.java", "/p/src/a/sub/B.java", "/p/src/ab/C.java", "/p/src/D.java"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut under = indexed_files_under("/p/src/a", known.iter());
        under.sort();
        // `ab` merely shares a prefix with `a`; it is not inside it.
        assert_eq!(under, vec!["/p/src/a/A.java".to_string(), "/p/src/a/sub/B.java".to_string()]);
        assert!(indexed_files_under("/p/other", known.iter()).is_empty());
    }

    #[test]
    fn the_batch_matcher_handles_one_key_and_many() {
        let one: HashSet<String> = ["/p/A.java".to_string()].into_iter().collect();
        let matches_one = batch_matcher(&one);
        assert!(matches_one("/p/A.java") && !matches_one("/p/B.java"));
        let two: HashSet<String> = ["/p/A.java".to_string(), "/p/B.java".to_string()].into_iter().collect();
        let matches_two = batch_matcher(&two);
        assert!(matches_two("/p/A.java") && matches_two("/p/B.java") && !matches_two("/p/C.java"));
    }

    /// Build a small Struts/Spring config graph, ingest it, and prove the beans / actions
    /// / relations inspector mappings (primary/secondary/file) over the resulting resolver.
    #[test]
    fn config_entries_map_beans_actions_relations() {
        use bennu_intel::prelude::ingest_config_graph;
        use bennu_web::prelude::{build_web_graph, WebInputs};

        let dir = std::env::temp_dir().join(format!(
            "bennu-cfgentries-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let struts = dir.join("s.xml");
        std::fs::write(
            &struts,
            r#"<struts><package name="p" namespace="/do/Cat" extends="japs-default">
                <action name="viewTree" class="categoryAction">
                  <result type="tiles">admin.Cat.viewTree</result>
                </action>
              </package></struts>"#,
        )
        .unwrap();
        let beans = dir.join("b.xml");
        std::fs::write(
            &beans,
            r#"<beans>
                <bean id="categoryAction" class="com.x.CategoryAction"/>
              </beans>"#,
        )
        .unwrap();

        let inputs = WebInputs {
            struts_roots: vec![struts.clone()],
            resource_roots: vec![],
            spring_files: vec![beans.clone()],
            tiles_files: vec![],
            validation_files: vec![],
            mapper_files: vec![],
        };
        let (graph, _report) = build_web_graph(&inputs);
        let cfg = ingest_config_graph(&graph, &dir, &[]).unwrap();

        // beans: primary = id, secondary = class FQCN, file = the config fragment.
        let beans_e = config_entries_of(&cfg, "beans");
        assert_eq!(beans_e.len(), 1);
        assert_eq!(beans_e[0].primary, "categoryAction");
        assert_eq!(beans_e[0].secondary, "com.x.CategoryAction");
        assert_eq!(beans_e[0].file.as_deref(), Some(beans.to_string_lossy().replace('\\', "/").as_str()));
        assert_eq!(beans_e[0].line, None);

        // actions: primary = qualified name, secondary = resolved class (C1 chain), file =
        // the <action> fragment.
        let actions_e = config_entries_of(&cfg, "actions");
        assert_eq!(actions_e.len(), 1);
        assert_eq!(actions_e[0].primary, "/do/Cat/viewTree");
        assert_eq!(actions_e[0].secondary, "com.x.CategoryAction");
        assert_eq!(
            actions_e[0].file.as_deref(),
            Some(struts.to_string_lossy().replace('\\', "/").as_str())
        );

        // relations: at least the action→class edge, labelled `from → to` + a kind.
        let rel_e = config_entries_of(&cfg, "relations");
        assert!(rel_e.iter().any(|r| r.primary == "/do/Cat/viewTree → categoryAction"
            && r.secondary == "action-class"
            && r.file.is_none()));

        // an unrecognised kind → empty.
        assert!(config_entries_of(&cfg, "nope").is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn jar_entries_lists_existing_jars_by_filename() {
        let root = std::env::temp_dir().join(format!(
            "bennu-jarentries-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let target = root.join("target");
        std::fs::create_dir_all(&target).unwrap();
        // Two real jar files + one non-existent path — only the existing `.jar`s count.
        let a = target.join("struts2-core-2.5.30.jar");
        let b = target.join("spring-beans-5.3.jar");
        std::fs::write(&a, b"jar").unwrap();
        std::fs::write(&b, b"jar").unwrap();
        let missing = target.join("gone.jar");
        let raw = format!("{};{};{}", a.display(), b.display(), missing.display());
        std::fs::write(target.join("bennu-classpath.txt"), raw).unwrap();

        let entries = jar_entries(&root);
        assert_eq!(entries.len(), 2, "only the two existing jars are listed");
        assert!(entries.iter().any(|e| e.primary == "struts2-core-2.5.30.jar"
            && e.secondary == a.to_string_lossy().replace('\\', "/")
            && e.file.is_none()));
        assert!(entries.iter().any(|e| e.primary == "spring-beans-5.3.jar"));

        // No classpath file → empty.
        let _ = std::fs::remove_dir_all(&root);
        assert!(jar_entries(&root).is_empty());
    }

    #[test]
    fn action_ref_matches_absolute_and_bare() {
        // Absolute needle → exact only.
        assert!(action_ref_matches("/do/Cat/viewTree", "/do/Cat/viewTree"));
        assert!(!action_ref_matches("/do/Other/viewTree", "/do/Cat/viewTree"));
        // Bare needle → trailing-segment match across namespaces.
        assert!(action_ref_matches("/do/Cat/viewTree", "viewTree"));
        assert!(action_ref_matches("viewTree", "viewTree"));
        assert!(!action_ref_matches("/do/Cat/viewTreeX", "viewTree"));
    }

    #[test]
    fn action_usage_hits_finds_refs_across_sources() {
        // Two JSPs reference the same action (one absolute, one with a `.action` suffix); a
        // third references a different action; a computed ref is never a hit.
        let a = (
            "proj/a.jsp".to_string(),
            "<s:url action=\"/do/Cat/viewTree\"/>\n<s:a action=\"/do/Cat/viewTree.action\">x</s:a>"
                .to_string(),
        );
        let b = ("proj/b.jsp".to_string(), "<s:form action=\"/do/Cat/other\">y</s:form>".to_string());
        let c = ("proj/c.jsp".to_string(), "<s:url action=\"%{bean.url}\"/>".to_string());
        let sources = vec![a, b, c];

        let hits = action_usage_hits(&sources, "/do/Cat/viewTree");
        assert_eq!(hits.len(), 2, "both refs in a.jsp match (raw suffix included): {hits:?}");
        assert!(hits.iter().all(|h| h.file == "proj/a.jsp"));
        // Preview carries the source line; line/col are 1-based.
        assert!(hits[0].line >= 1 && hits[0].col >= 1);
        assert!(hits.iter().any(|h| h.preview.contains("viewTree")));

        // A bare needle surfaces the family (trailing-segment match).
        assert_eq!(action_usage_hits(&sources, "viewTree").len(), 2);
        // No match → empty (not an error).
        assert!(action_usage_hits(&sources, "/do/Cat/ghost").is_empty());
    }

    #[test]
    fn class_entry_of_maps_fields() {
        let d = bennu_intel::prelude::ClassDecl {
            fqcn: "com.acme.Order".into(),
            simple: "Order".into(),
            file: "/proj/Order.java".into(),
            line: 7,
            kind: "class".into(),
        };
        let e = class_entry_of(&d);
        assert_eq!(e.fqcn, "com.acme.Order");
        assert_eq!(e.simple, "Order");
        assert_eq!(e.file, "/proj/Order.java");
        assert_eq!(e.line, 7);
    }
}

/// Whether the navigation diagnostic log is on (`BENNU_GOTO_LOG`).
fn nav_log_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("BENNU_GOTO_LOG").is_some())
}

/// One go-to diagnostic line on **stderr** (stdout is the RPC protocol channel). Shares the
/// `[bennu-goto]` prefix with the JSP→action log so one grep covers navigation.
fn nav_log(args: std::fmt::Arguments) {
    if nav_log_enabled() {
        eprintln!("[bennu-goto] {args}");
    }
}

/// Read a project source in the project's declared encoding — a legacy tree is frequently Cp1252,
/// and an edit computed against a mis-decoded buffer lands at the wrong offset.
fn read_project_source(root: &str, path: &str) -> Option<String> {
    let encoding = encoding_plan(root);
    bennu_intel::prelude::read_source_for_index(std::path::Path::new(path), &encoding)
        .map(|d| d.text)
}


