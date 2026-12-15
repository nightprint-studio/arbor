//! `project` domain — `bennu_open_project` / `bennu_project_tree` / `bennu_read_file`.
//!
//! Thin wrappers over the leaf `bennu-project` crate: this module only marshals the
//! RPC args, reads the backend-owned config (default encoding + per-project/per-file
//! overrides), and forwards to `bennu_project::prelude`. The analysis logic lives in
//! the leaf; the be layer stays glue.
//!
//! The handler fn names ARE the wire method names (the `#[arbor_rpc::handler]`
//! contract), so they must read `bennu_open_project` / `bennu_project_tree` /
//! `bennu_read_file` exactly — the FE is built against them.

use std::path::Path;
use std::sync::{Mutex, OnceLock};

use bennu_core::prelude::BennuState;
use bennu_proto::prelude::{
    FileContents, FileStamp, ProjectInfo, SourceEdit, TreeNode, WriteResult,
};
use bennu_project::prelude::{
    build_tree, file_stamp, open_project, read_file, rename_path, write_file, OpenOptions,
};
use serde::{Deserialize, Serialize};

use crate::index_service::IndexService;
use crate::lsp_registry::SessionOrigin;

/// The JDK level used to resolve classpath sources when the project doesn't declare
/// (or we can't infer) one. JDK 8 is the target-stack default (Struts2/Entando).
const DEFAULT_JDK: &str = "1.8";

/// How deep the project tree is materialised. Legacy Java packages nest deep
/// (`src/main/java/<deep.pkg>/…`, easily 9+ levels), and the FE tree doesn't
/// lazy-fetch yet (and `TreeNode` has no "expandable" flag to distinguish a
/// truncated dir from an empty one), so a small depth cut off the `.java` leaves.
/// Materialise effectively the whole source tree in one shot — noise dirs
/// (`target`/`.git`/`node_modules`) are skipped in `bennu-project::tree`, so it stays
/// a fast single fs walk.
const TREE_DEPTH: usize = 64;

/// Args for [`bennu_open_project`].
#[derive(Deserialize, schemars::JsonSchema)]
pub struct OpenProjectArgs {
    /// Absolute path to the project root (the dir holding the root `pom.xml`).
    pub root: String,
    /// Whether this project is the one about to be **on screen**. Absent means yes.
    ///
    /// Only a workspace restore says otherwise, and it is the reason this field exists: it opens
    /// every member of the workspace to read its manifest and stash its session, and exactly one
    /// of them is then activated. Warm-starting a language server for each was a rust-analyzer
    /// per Cargo project — five projects, five indexing runs, several gigabytes — for four
    /// projects nobody was looking at.
    #[serde(default)]
    pub active: Option<bool>,
}

/// Open a project (Maven or Cargo — the leaf dispatches on the manifest): parse the
/// manifest, detect capabilities / JDK / encoding where they apply, and return the
/// [`ProjectInfo`]. The default encoding + per-project JDK override come from the
/// backend-owned config.
///
/// Two engines start here, and which one depends on the root:
///
/// * the Java **symbol index**, for a Maven root only. For a Cargo one there is nothing it
///   could index — the sources aren't Java and the classpath doesn't exist — so starting it
///   would spend a full tree walk to produce an empty index and light the FE's "Indexing…"
///   status for a result no feature reads.
/// * a **language server**, for any root carrying a manifest one of them claims (a
///   `Cargo.toml` → rust-analyzer). Warm-started rather than started on the first request,
///   because rust-analyzer needs tens of seconds to index and a user who opens a `.rs` file
///   and gets nothing reads that as "Bennu has no Rust support" rather than as "the server is
///   warming up". Starting at open moves the wait to before the first question.
///
/// Both are off-thread and neither blocks the other; a polyglot root gets both.
#[arbor_rpc::handler]
fn bennu_open_project(ctx: &BennuState, args: OpenProjectArgs) -> Result<ProjectInfo, String> {
    let warm = args.active.unwrap_or(true);
    if warm {
        set_active_root(&args.root);
    }
    open_and_start(ctx, &args.root, SessionOrigin::Window, warm)
}

// ── The project on screen ────────────────────────────────────────────────────────
//
// Kept here because this module owns both events that change it: opening a project as the
// active one, and switching to one already open. A plugin asking "what is open?" is asking
// this, and until now nothing in the backend could answer — the root travelled as an argument
// on every call and was never remembered.

static ACTIVE_ROOT: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn active_slot() -> &'static Mutex<Option<String>> {
    ACTIVE_ROOT.get_or_init(|| Mutex::new(None))
}

fn set_active_root(root: &str) {
    let previous = active_slot().lock().ok().and_then(|mut slot| slot.replace(root.to_string()));
    // The project being left starts its idle clock now, not from whenever it was last asked
    // something while it was on screen — see `project_close`.
    if let Some(previous) = previous.filter(|p| p != root) {
        crate::project_close::touch(&previous);
    }
}

/// The project currently on screen, or `None` before one is opened.
pub fn active_root() -> Option<String> {
    active_slot().lock().ok().and_then(|s| s.clone())
}

/// Args for [`bennu_activate_project`].
#[derive(Deserialize)]
pub struct ActivateProjectArgs {
    /// Absolute path to the project root now on screen.
    pub root: String,
}

/// Say that an already-open project is now the one on screen.
///
/// The other half of `active: false`. Opening a project and *looking at* one are two different
/// events, and only the second is a reason to spend a language server: a workspace restore does
/// the first for every member and the second for exactly one, and switching between members
/// afterwards does the second again with no re-open.
///
/// Goes through [`open_and_start`], warm, because being looked at is now what starts a project's
/// engines: a workspace member opened in the background has no index yet, and one released for
/// sitting idle has nothing at all. Idempotent for a project already running — the manifest is
/// re-read, a running index and a server already up are left alone.
#[arbor_rpc::handler]
fn bennu_activate_project(ctx: &BennuState, args: ActivateProjectArgs) -> Result<(), String> {
    set_active_root(&args.root);
    open_and_start(ctx, &args.root, SessionOrigin::Window, true).map(|_| ())
}

/// The projects that are *loaded*: those with a Java symbol index in memory, plus those with a
/// language server running (a Cargo root has no index, only a server).
///
/// A workspace restore opens every member but only starts the engines of the one on screen, so
/// "member of the workspace" and "ready to switch to without waiting" are different sets. This is
/// the second one — what the Ctrl+Tab overlay lists, so it shows places you can land instantly.
#[arbor_rpc::handler]
fn bennu_loaded_projects(_ctx: &BennuState) -> Result<Vec<String>, String> {
    let mut roots = crate::index_service::IndexService::global().indexed_roots();
    // The isolated copy of an assistant conversation is indexed but is not a project of the user's.
    roots.retain(|r| !crate::hidden_projects::is_hidden(r));
    // A language server counts only for a root that has no index to be judged by (a Cargo root),
    // and only while it is actually up. A Java member whose server was started in passing — a
    // request against one of its files, a failed or exited slot left in the registry — is not
    // "ready to land on", and listing it put a project in Ctrl+Tab that was never open.
    roots.extend(
        crate::lsp_registry::LspRegistry::global()
            .statuses()
            .into_iter()
            .filter(|s| s.state == "ready" && !is_java_manifest_root(&s.root))
            .map(|s| s.root),
    );
    roots.sort();
    roots.dedup();
    Ok(roots)
}

/// Whether `root` carries a Java build manifest — the cheap check `bennu_loaded_projects` needs to
/// tell "judged by its index" from "judged by its server", without parsing the project.
fn is_java_manifest_root(root: &str) -> bool {
    ["pom.xml", "build.gradle", "build.gradle.kts"]
        .iter()
        .any(|m| Path::new(root).join(m).is_file())
}

/// Open `root` and start everything that opening it starts: the language-server warm-up,
/// the framework-extension registration, and the symbol-index build.
///
/// Shared because there is now more than one door into a project — the editor's
/// `bennu_open_project` and the agent surface's `bennu_project_summary` — and a second
/// door that starts only *some* of the engines is a project that behaves differently
/// depending on who opened it. Idempotent: re-opening re-reads the manifest and leaves
/// a running index alone.
///
/// `origin` is the one thing the two doors do NOT share, and it is about the language server
/// rather than the project: a window has somebody looking at it, so its server runs in full and is
/// never reclaimed; a request from an AI client has nothing on screen between one call and the
/// next, so its server runs lean and is stopped once it goes quiet. Both doors otherwise start
/// exactly the same engines, which is what this function is for.
pub(crate) fn open_and_start(
    ctx: &BennuState,
    root: &str,
    origin: SessionOrigin,
    warm: bool,
) -> Result<ProjectInfo, String> {
    let args = OpenProjectArgs { root: root.to_string(), active: Some(warm) };
    let cfg = bennu_core::config::load();
    let jdk_override = cfg.jdk_overrides.get(&args.root).map(|s| s.as_str());
    let opts = OpenOptions { default_encoding: &cfg.default_encoding, jdk_override };
    let info = open_project(Path::new(&args.root), &opts).map_err(String::from)?;
    // Every engine below keys this project by `args.root`, while the window will later name it by
    // `info.root` — and the two are not always the same string. Recorded under both, so closing it
    // releases what was actually opened. See `project_close`.
    let first_open = crate::project_close::opened(&args.root, &info.root);

    // The registry needs the sink before it can report its own progress, and `warm_start`
    // itself only claims slots and spawns threads — the handshake happens on those, so this
    // never blocks the open.
    crate::lsp_registry::LspRegistry::global().set_sink(ctx.event_sink());
    // Not for a project being loaded as an inactive workspace member: see `OpenProjectArgs::active`.
    // Nothing is lost by waiting — the first request against one of its files starts the server on
    // its own, and switching to it says so through `bennu_activate_project`.
    if warm {
        crate::lsp_registry::LspRegistry::global().warm_start(&args.root, origin);
    }

    // Every project kind, and BEFORE the early return below: the framework-extension host resolves a
    // file's project through this, and a Cargo root that never registered made every caret-based
    // framework query on it answer "no project owns this file" — see `frameworks::register_root`.
    crate::frameworks::register_root(&args.root);
    // The Spring extension needs classpath type names to complete a class written as a string
    // (`@ConditionalOnClass(name = "…")`), and it cannot have them — a class name is a fact about
    // the classpath, not about Spring. Installed here, once, as a live lookup rather than a
    // snapshot: the index rebuilds and the answer has to rebuild with it.
    crate::frameworks::set_spring_class_names(
        &args.root,
        std::sync::Arc::new(ProjectClassNames { root: args.root.replace('\\', "/") }),
    );
    // The extension models are built by the first question, which used to be the first file validated. Built
    // now instead, off-thread, once per open and only for the project on screen.
    if warm && first_open {
        crate::frameworks::warm_in_background(&args.root);
    }

    // Retention, off-thread. Opening a project is the one moment that is already slow for
    // other reasons and happens once per session — which is exactly what a policy that
    // deletes things should be attached to, rather than to a timer nobody can predict.
    // Once per open, not once per activation: switching to a project re-enters this function.
    if first_open {
        crate::history::purge_in_background(&args.root);
    }

    // The symbol index only for a Java project somebody is looking at. A workspace restore opens
    // every member to read its manifest, and building an index for each — a walk, a parse and the
    // classpath of every project in the workspace — is how opening one Java project came to index
    // all of them. A member's index starts when it is activated, like its language server.
    if !info.kind.is_java() || !warm {
        return Ok(info);
    }

    // Kick off the symbol-index build off the IPC thread (async, non-blocking). The
    // completion provider goes live when it finishes; until then `bennu_completion`
    // serves the empty list. Resolve the JDK level from the project (else the target
    // stack's JDK 8). The build emits `arbor://bennu/index-progress` events on the event
    // sink so the FE can show a live "Indexing…" status.
    let jdk_version = index_jdk_of(info.jdk.as_ref());
    // Index sources in the project's declared encoding (per-project override → pom
    // `sourceEncoding` → config default) so a legacy Cp1252 tree is indexed in its real
    // encoding; a mislabelled file is recovered + reported, not dropped.
    let encoding_label = crate::index_service::resolve_index_encoding(&args.root);
    // Wire the reverse channel so the background analysis warm-up can register a tracked job.
    IndexService::global().set_host(ctx.host_caller());
    IndexService::global().open(&args.root, &jdk_version, &encoding_label, ctx.event_sink());

    Ok(info)
}

/// The JDK level an index is built at, from what the manifest declared — the target stack's default
/// when it declares nothing.
fn index_jdk_of(jdk: Option<&bennu_proto::prelude::JdkInfo>) -> String {
    jdk.map(|j| j.version.clone()).unwrap_or_else(|| DEFAULT_JDK.to_string())
}

/// Detect `root`'s JDK level again from its poms, the per-project override winning — the same answer
/// an open gives, for a rebuild that must not reuse the level the project was opened at.
pub(crate) fn detect_index_jdk(root: &str) -> String {
    let cfg = bennu_core::config::load();
    let override_version = cfg.jdk_overrides.get(root).map(|s| s.as_str());
    if crate::build::is_gradle_root(Path::new(root)) {
        let jdk = match override_version.filter(|v| !v.is_empty()) {
            Some(v) => Some(bennu_proto::prelude::JdkInfo { version: v.to_string(), source: "override".to_string() }),
            None => bennu_gradle::prelude::read(Path::new(root)).java_level().map(|level| bennu_proto::prelude::JdkInfo {
                version: level.version,
                source: format!("gradle {}", level.source),
            }),
        };
        return index_jdk_of(jdk.as_ref());
    }
    let pom = std::fs::read_to_string(Path::new(root).join("pom.xml"))
        .map(|xml| bennu_project::prelude::parse_pom(&xml))
        .unwrap_or_default();
    index_jdk_of(bennu_project::prelude::detect_jdk(Path::new(root), &pom, override_version).as_ref())
}

/// Args for [`bennu_project_info`].
#[derive(Deserialize)]
pub struct ProjectInfoArgs {
    /// Absolute path to an already-open project root.
    pub root: String,
}

/// Re-read a project's model — name, modules, JDK, capabilities, declared encoding — and
/// nothing else.
///
/// The manifest is not frozen at open: an `<artifactId>` gets renamed, a module is added, the
/// compiler level moves. [`bennu_open_project`] is not the way to notice, because it also
/// warm-starts a language server, registers the root and kicks off an index build — everything
/// it does beyond parsing is exactly what must NOT happen every time somebody saves a `pom.xml`.
///
/// So the parse stands alone here, and the model on screen can follow the file that defines it.
#[arbor_rpc::handler]
fn bennu_project_info(_ctx: &BennuState, args: ProjectInfoArgs) -> Result<ProjectInfo, String> {
    let cfg = bennu_core::config::load();
    let jdk_override = cfg.jdk_overrides.get(&args.root).map(|s| s.as_str());
    let opts = OpenOptions { default_encoding: &cfg.default_encoding, jdk_override };
    open_project(Path::new(&args.root), &opts).map_err(String::from)
}

/// Args for [`bennu_project_tree`].
#[derive(Deserialize, schemars::JsonSchema)]
pub struct ProjectTreeArgs {
    /// Absolute path to the directory to build the tree from (the project root, or a
    /// sub-directory the FE is lazily expanding).
    pub root: String,
    /// Optional depth override; defaults to [`TREE_DEPTH`].
    pub depth: Option<usize>,
}

/// The deepest an explicitly requested `depth` goes. Omitting `depth` materialises the whole
/// source tree for the editor; a caller that names one is asking for a bounded look.
const MAX_REQUESTED_DEPTH: usize = 12;

/// List the files and directories under a project path, directories first, with the usual
/// noise left out.
///
/// Use it to find your way around a project you have not read yet. `depth` bounds how
/// far it descends (at most 12) — keep it small on a large tree and call again on the
/// sub-directory you care about, rather than pulling the whole thing into context at once.
///
/// Never walked: `target`, `.git`, `node_modules`, `.idea`, `.gradle`, `.venv`, `__pycache__`, and
/// `build` / `dist` / `out` beside a build manifest. Symbolic links are listed but not followed.
/// The tree holds at most 20,000 entries; past that the root's last child is a marker node saying
/// the listing was cut, and the way to see the rest is to list a sub-directory.
#[arbor_rpc::handler(mcp(
    title = "List a project's files",
    safety = read,
))]
fn bennu_project_tree(_ctx: &BennuState, args: ProjectTreeArgs) -> Result<TreeNode, String> {
    let depth = args.depth.map_or(TREE_DEPTH, |d| d.min(MAX_REQUESTED_DEPTH));
    build_tree(Path::new(&args.root), depth).map_err(Into::into)
}

/// Args for [`bennu_read_file`].
#[derive(Deserialize, schemars::JsonSchema)]
pub struct ReadFileArgs {
    /// Absolute path to the project root (used to resolve the pom-declared encoding).
    pub root: String,
    /// Absolute path to the file to read.
    pub file: String,
    /// First line to return, 1-based. Omit for the start of the file.
    #[serde(default)]
    pub from_line: Option<u32>,
    /// Last line to return, 1-based and inclusive. Omit for the end of the file.
    ///
    /// A range is worth reaching for far more often than it is: a two-thousand-line file read in
    /// full to look at one function is that whole file spent to learn twenty lines of it, and the
    /// reply tells you how many lines there are so a second call can widen if the first was short.
    #[serde(default)]
    pub to_line: Option<u32>,
    /// Read exactly one **declaration** instead: `SavedWorld.extra_moles`, or a bare type name.
    ///
    /// The precise version of a range, and it needs no line numbers — which is the point, because
    /// finding the line numbers is what a caller would otherwise read the file to do. The span
    /// comes from the file's own symbol tree, so it is the whole declaration including its body
    /// and the doc comment above it. Overrides `from_line` / `to_line`.
    #[serde(default)]
    pub symbol: Option<String>,
}

/// Read a project file as text, decoded with the encoding that file is actually in.
///
/// Prefer this over a plain filesystem read for anything inside a Java project: legacy
/// sources are frequently Cp1252 or Latin-1 rather than UTF-8, and the encoding is
/// resolved from the build manifest and per-file overrides. Reading those bytes as UTF-8
/// silently mangles every accented character. The reply names the encoding that applied.
///
/// **Ask for less than the whole file when you can.** `symbol` returns one declaration and
/// nothing else; `from_line` / `to_line` return a range. `total_lines` always says how big the
/// file is, so a short answer is never mistaken for a complete one.
#[arbor_rpc::handler(mcp(
    title = "Read a project file",
    safety = read,
))]
fn bennu_read_file(_ctx: &BennuState, args: ReadFileArgs) -> Result<FileContents, String> {
    let file = crate::project_paths::in_root(&args.root, &args.file)?;
    let cfg = bennu_core::config::load();
    let override_label = encoding_override_for(&cfg, &args.root, &file);
    let mut contents =
        read_file(Path::new(&args.root), Path::new(&file), &cfg.default_encoding, override_label)?;
    refuse_binary(&file, &contents.text)?;

    let total = contents.text.lines().count() as u32;
    contents.total_lines = total;

    // A named declaration first: it is the precise request, and it decides the range.
    let (from, to) = match args.symbol.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(name) => match crate::agent::declaration_lines(&file, &contents.text, name) {
            Some(range) => range,
            None => {
                return Err(format!(
                    "`{name}` is not declared in this file — or its symbol tree is not available \
                     yet, which is what a language server that has not loaded the project looks \
                     like. bennu_find_symbol says which."
                ));
            }
        },
        None => requested_range(args.from_line, args.to_line, total)?,
    };

    if from > 1 || to < total {
        contents.text = contents
            .text
            .lines()
            .skip(from.saturating_sub(1) as usize)
            .take(to.saturating_sub(from).saturating_add(1) as usize)
            .collect::<Vec<_>>()
            .join("\n");
        contents.from_line = from;
    }
    if contents.text.len() > MAX_READ_BYTES {
        return Err(format!(
            "{} is {} KB of text; at most {} KB are returned per read. Ask for a slice with \
             `from_line` / `to_line` (the file has {total} lines) or a `symbol`.",
            args.file,
            contents.text.len() / 1024,
            MAX_READ_BYTES / 1024
        ));
    }
    Ok(contents)
}

/// The most text one read returns. Generous enough that the editor opening a large generated source
/// still works, small enough that a model is never handed a whole log file by accident.
const MAX_READ_BYTES: usize = 4 * 1024 * 1024;

/// Args for [`bennu_read_file_for_view`].
#[derive(Deserialize)]
pub struct ViewerReadArgs {
    /// Absolute path to the project root (used to resolve the pom-declared encoding).
    pub root: String,
    /// Absolute path to the file to read.
    pub file: String,
}

/// The most a **viewer** reads: a dictionary or a table export can be tens of megabytes, which is
/// past what the editor opens ([`MAX_READ_BYTES`]) but perfectly fine to browse. Still bounded,
/// so a stray multi-gigabyte log opened by mistake cannot take the process down with it.
const MAX_VIEWER_BYTES: usize = 256 * 1024 * 1024;

/// Args for [`bennu_splice_file_lines`].
#[derive(Deserialize)]
pub struct SpliceLinesArgs {
    pub root: String,
    pub file: String,
    /// First line replaced, 1-based. `lines + 1` appends.
    pub from_line: u32,
    /// Last line replaced, inclusive; `from_line - 1` inserts before `from_line`.
    pub to_line: u32,
    /// What goes there (`\n` inside it is written as the file's own line ending). Absent deletes the range.
    #[serde(default)]
    pub text: Option<String>,
    /// The stamp the viewer's text was read at; the edit is refused when the file changed since.
    #[serde(default)]
    pub expect_stamp: Option<String>,
}

/// Replace, insert or delete whole lines of a file on disk — what a viewer's inline edit (a table
/// row, a dictionary entry) writes, without the viewer ever holding the file as an editable buffer.
///
/// Read, spliced and written in the file's own encoding and line endings; everything outside the
/// range is byte-for-byte what it was. Deliberately **not** pushed to the index, the language
/// servers or the framework model: a file that needs a viewer instead of the editor is data, and
/// handing a 30 MB dictionary to the indexer on every cell edit is the cost this handler exists to
/// avoid. Local history still records the previous version (it applies its own size ceiling).
#[arbor_rpc::handler]
fn bennu_splice_file_lines(_ctx: &BennuState, args: SpliceLinesArgs) -> Result<WriteResult, String> {
    let file = crate::project_paths::in_root(&args.root, &args.file)?;
    let cfg = bennu_core::config::load();
    let override_label = encoding_override_for(&cfg, &args.root, &file);
    let contents =
        read_file(Path::new(&args.root), Path::new(&file), &cfg.default_encoding, override_label)?;
    refuse_binary(&file, &contents.text)?;
    let spliced = crate::line_splice::splice_lines(
        &contents.text,
        args.from_line,
        args.to_line,
        args.text.as_deref(),
    )?;

    let disk_before = std::fs::read(&file).ok();
    let result: WriteResult = write_file(
        Path::new(&args.root),
        Path::new(&file),
        &spliced,
        &cfg.default_encoding,
        override_label,
        args.expect_stamp.as_deref().filter(|s| !s.is_empty()),
    )
    .map_err(|e| -> String { e.into() })?;
    crate::history::on_write(&args.root, &file, disk_before, &Default::default());
    Ok(result)
}

/// Read a whole file as text for a read-only viewer — same decoding as [`bennu_read_file`], no
/// 4 MB ceiling.
///
/// Not an MCP tool and not for the editor: nothing that comes back from here ever becomes a
/// buffer, which is what makes lifting the ceiling safe. The editor's refusal exists because an
/// editable 30 MB buffer is a different proposition from a 30 MB list you can search.
#[arbor_rpc::handler]
fn bennu_read_file_for_view(_ctx: &BennuState, args: ViewerReadArgs) -> Result<FileContents, String> {
    let file = crate::project_paths::in_root(&args.root, &args.file)?;
    let cfg = bennu_core::config::load();
    let override_label = encoding_override_for(&cfg, &args.root, &file);
    let mut contents =
        read_file(Path::new(&args.root), Path::new(&file), &cfg.default_encoding, override_label)?;
    refuse_binary(&file, &contents.text)?;
    if contents.text.len() > MAX_VIEWER_BYTES {
        return Err(format!(
            "{} is {} MB of text; a viewer reads at most {} MB.",
            args.file,
            contents.text.len() / (1024 * 1024),
            MAX_VIEWER_BYTES / (1024 * 1024)
        ));
    }
    contents.total_lines = contents.text.lines().count() as u32;
    Ok(contents)
}

/// The 1-based inclusive line range a caller asked for, validated against the file's `total` lines.
///
/// Errors rather than clamping: `from_line > to_line` used to come back as a single line, and a
/// `from_line` past the end as empty text — both read as "that part of the file is empty".
fn requested_range(from: Option<u32>, to: Option<u32>, total: u32) -> Result<(u32, u32), String> {
    let from = from.unwrap_or(1).max(1);
    let to = to.unwrap_or(total).max(1);
    if from > to {
        return Err(format!("from_line ({from}) is after to_line ({to})"));
    }
    if from > total.max(1) {
        return Err(format!("from_line ({from}) is past the end of the file, which has {total} lines"));
    }
    Ok((from, to))
}

/// Extensions that are never text. Checked next to the NUL sniff because a short binary can be NUL-free.
const BINARY_EXTS: [&str; 18] = [
    "class", "jar", "war", "ear", "zip", "gz", "png", "jpg", "jpeg", "gif", "ico", "pdf", "exe", "dll",
    "so", "bin", "o", "wasm",
];

/// Refuse to return a binary file as lossy text: the reply would be mojibake the caller cannot tell
/// from a real file, at the cost of its whole context.
fn refuse_binary(file: &str, text: &str) -> Result<(), String> {
    let by_ext = Path::new(file)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| BINARY_EXTS.iter().any(|b| b.eq_ignore_ascii_case(e)));
    // Sniffed on the decoded text: a UTF-16 file is full of NULs on disk but has none once decoded.
    let sniff_end = text.char_indices().nth(8192).map_or(text.len(), |(i, _)| i);
    if by_ext || text[..sniff_end].contains('\0') {
        return Err(format!("{file} is a binary file; it cannot be read as text"));
    }
    Ok(())
}

/// The encoding override for `file`, falling back to the project's.
///
/// A per-file override wins over a per-project one. The config is keyed by whatever spelling the
/// editor stored, so keys are compared normalised (`\` vs `/`, drive-letter case on Windows) — the
/// read and the write must agree, or a save re-encodes a file the read decoded differently.
fn encoding_override_for<'a>(
    cfg: &'a bennu_core::config::BennuConfig,
    root: &str,
    file: &str,
) -> Option<&'a str> {
    let want = normalise_key(file);
    cfg.encoding_overrides
        .iter()
        .find(|(k, _)| normalise_key(k) == want)
        .map(|(_, v)| v.as_str())
        .or_else(|| cfg.encoding_overrides.get(root).map(|s| s.as_str()))
}

pub(crate) fn normalise_key(path: &str) -> String {
    let slashed = path.replace('\\', "/");
    if cfg!(windows) { slashed.to_lowercase() } else { slashed }
}

/// Args for [`bennu_file_stamps`].
#[derive(Deserialize)]
pub struct FileStampsArgs {
    /// Absolute paths to stat. Typically the editor's open tabs — a handful, not a tree.
    pub files: Vec<String>,
}

/// Stat `files` and return each one's current on-disk [`FileStamp`].
///
/// The external-change poll: the FE holds the stamp each open buffer was read from and
/// compares. A stat per open tab is cheap enough to run whenever the window regains focus
/// (and on a slow tick while it has focus), which is what makes "somebody else changed this
/// file" a thing Bennu notices rather than something it discovers by overwriting it.
///
/// Never fails: an unreadable path comes back with an empty stamp and `exists: false`, and
/// the caller decides what that means (see `bennu_write_file`'s guard — a vanished file
/// must not block the save that recreates it).
#[arbor_rpc::handler]
fn bennu_file_stamps(_ctx: &BennuState, args: FileStampsArgs) -> Result<Vec<FileStamp>, String> {
    Ok(args
        .files
        .into_iter()
        .map(|file| {
            let stamp = file_stamp(Path::new(&file));
            FileStamp { exists: !stamp.is_empty(), file, stamp }
        })
        .collect())
}

/// Args for [`bennu_write_file`].
#[derive(Deserialize, schemars::JsonSchema)]
pub struct WriteFileArgs {
    /// Absolute path to the project root (used to resolve the pom-declared encoding).
    pub root: String,
    /// Absolute path to the file to write.
    pub file: String,
    /// The buffer text to save (always valid UTF-8 on the wire).
    pub text: String,
    /// The on-disk stamp the caller's buffer was read from. When present and still
    /// matching, the save proceeds; when the file has changed underneath, the save is
    /// **refused** (see [`bennu_project::prelude::write_file`]). Omitted / empty disables
    /// the check — `#[serde(default)]`, so a caller that never read the file still saves.
    ///
    /// `stamp` is accepted as an alias: the tool text used to say "pass the `stamp`", and serde
    /// silently dropped it — which switched the guard off for exactly the caller that asked for it.
    #[serde(default, alias = "stamp")]
    pub expect_stamp: Option<String>,
}

/// Write a file encoded in the project's resolved encoding — the round-trip inverse of
/// [`bennu_read_file`] (per-file/per-project override → pom-declared → config default). A
/// char the declared encoding can't represent falls back to UTF-8 and still succeeds.
/// Returns the encoding that actually applied + the new on-disk stamp.
///
/// Refuses with an [`ERR_EXTERNALLY_MODIFIED`](bennu_proto::prelude::ERR_EXTERNALLY_MODIFIED)-
/// prefixed error when `expect_stamp` says the file changed since it was read — the guard
/// that keeps autosave from throwing away an edit made outside Bennu.
#[arbor_rpc::handler(mcp(
    title = "Write a project file in its own encoding",
    safety = write,
    description = "Save text to a project file, encoded the way that file actually is. \
Use this instead of an ordinary file write for anything inside a Java project: legacy \
sources are frequently Cp1252 or Latin-1, and writing UTF-8 bytes over them silently \
mangles every accented character — a corruption that reads back fine to you, because you \
read through bennu_read_file, and is wrong for everyone else. Pass the `stamp` \
bennu_read_file gave you as `expect_stamp` and the save is refused if the file changed underneath instead \
of overwriting someone's work.",
))]
fn bennu_write_file(_ctx: &BennuState, args: WriteFileArgs) -> Result<WriteResult, String> {
    let file = crate::project_paths::in_root(&args.root, &args.file)?;
    let args = WriteFileArgs { file, ..args };
    let cfg = bennu_core::config::load();
    // The same resolution `bennu_read_file` uses, so a read and its save agree on encoding.
    let override_label = encoding_override_for(&cfg, &args.root, &args.file);
    // Read BEFORE the write: once it has happened, what the file used to be exists
    // nowhere else. Only needed for a file history has never heard of — after the first
    // revision, the previous save is the "before" — and `on_write` is what decides that,
    // so this is a read of a file that is about to be written anyway.
    let disk_before = std::fs::read(&args.file).ok();

    let result: WriteResult = write_file(
        Path::new(&args.root),
        Path::new(&args.file),
        &args.text,
        &cfg.default_encoding,
        override_label,
        args.expect_stamp.as_deref(),
    )
    .map_err(|e| -> String { e.into() })?;

    // After the write and after the guard: a refused save must not leave a revision
    // claiming something happened.
    crate::history::on_write(&args.root, &args.file, disk_before, &Default::default());

    // Tell a language server the file was saved. This is where the real diagnostics come from:
    // rust-analyzer runs `cargo check` on save, so a type or borrow error only exists after
    // this. Done here rather than in the frontend so autosave counts too — a user who never
    // presses Ctrl+S would otherwise only ever see parse errors.
    crate::lsp_route::did_save(&args.file, &args.text);

    // And tell the index and the framework model the file changed (`patch_files` does both). The
    // editor also sends its buffer for a save it makes, but a write from anywhere else — Imber's
    // edits, a tool — has no buffer behind it, and its class stayed unknown to completion, imports
    // and usages until the file watcher caught up (or never, with it off). Coalesced where it costs:
    // a rename touching four hundred files rebuilds the framework model once.
    crate::index_service::IndexService::global().patch_files(&[(args.file.clone(), Some(args.text.clone()))]);

    Ok(result)
}

/// Args for [`bennu_rename_path`].
#[derive(Deserialize)]
pub struct RenamePathArgs {
    /// Absolute path to the project root — the history is keyed by it.
    pub root: String,
    /// Absolute path of the file to rename.
    pub file: String,
    /// Its absolute path afterwards. The caller builds it, so this is also how a file is *moved*.
    pub new_path: String,
}

/// A rename, and what it means for the code that referred to the file.
#[derive(Serialize)]
pub struct RenamePathResult {
    /// Where the file now is.
    pub new_path: String,
    /// The edits the rename implies — a Rust `mod` declaration that names the file and every `use`
    /// path through the module it declares. Empty when the language does not care (or no server
    /// does): a `.txt` rename implies nothing.
    ///
    /// Returned rather than applied: Bennu applies edits through the editor so they land in the undo
    /// history, and a backend that wrote them behind the frontend's back would leave open buffers
    /// disagreeing with their files.
    pub edits: Vec<SourceEdit>,
}

/// Rename a file, and answer with the code edits the rename implies.
///
/// The order is the whole subtlety, and it is dictated by the protocol: the server is asked
/// **before** the file moves (`workspace/willRenameFiles` — it answers about the tree as it stands,
/// and after the move the old path names nothing). Then the file moves. If the move fails, the edits
/// are dropped on the floor, which is the correct outcome — they described a rename that did not
/// happen.
///
/// Refuses rather than overwriting; see [`bennu_project::prelude::rename_path`] for which cases and
/// why.
#[arbor_rpc::handler]
fn bennu_rename_path(_ctx: &BennuState, args: RenamePathArgs) -> Result<RenamePathResult, String> {
    // Asked first: after `rename` the old path is gone, and a server asked about a file that no
    // longer exists has nothing to say.
    let edits = crate::lsp_route::will_rename(&args.file, &args.new_path);
    rename_path(Path::new(&args.file), Path::new(&args.new_path))
        .map_err(|e| -> String { e.into() })?;
    crate::history::on_rename(&args.root, &args.file, &args.new_path);
    // The index follows the file whoever moved it — the editor also says so, Imber and other callers
    // do not: the old path is gone, the new one holds what the old one did.
    // Lossy: `None` would tell the index the file is gone, and a Cp1252 source is not valid UTF-8.
    let moved_text = std::fs::read(&args.new_path).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
    crate::index_service::IndexService::global().patch_files(&[(args.file.clone(), None), (args.new_path.clone(), moved_text)]);
    Ok(RenamePathResult { new_path: args.new_path, edits })
}

/// Args for [`bennu_move_to_package`].
#[derive(Deserialize)]
pub struct MoveToPackageArgs {
    /// Absolute path of the `.java` file to move.
    pub file: String,
    /// The buffer text — its declared `package` determines the destination folder.
    pub source: String,
}

/// Where the file ended up after moving it to match its declared package.
#[derive(Serialize)]
pub struct MoveResult {
    /// The new absolute path.
    pub new_path: String,
}

/// Move a `.java` file into the folder that matches the `package` it declares — the filesystem
/// counterpart of the `change-package` quick-fix (which instead rewrites the declaration). The
/// destination is the file's source root (`src/main/java` …) joined with the declared package path.
///
/// The caller must save the buffer first: this renames the on-disk file as-is. Errors (never panics)
/// when the source root can't be determined, the file is already in place, or a file already exists
/// at the destination.
#[arbor_rpc::handler]
fn bennu_move_to_package(_ctx: &BennuState, args: MoveToPackageArgs) -> Result<MoveResult, String> {
    let src_path = Path::new(&args.file);
    let parent = src_path.parent().ok_or("file has no parent directory")?;
    let package = bennu_java::prelude::extract_symbols(&args.source).package.unwrap_or_default();
    let target_dir = bennu_java::prelude::package_dir(parent, &package)
        .ok_or("cannot determine the project source root for this file")?;
    let file_name = src_path.file_name().ok_or("file has no name")?;
    let target = target_dir.join(file_name);

    if target == src_path {
        return Err("The file is already in the folder matching its package".to_string());
    }
    if target.exists() {
        return Err(format!("A file already exists at {}", target.display()));
    }
    std::fs::create_dir_all(&target_dir).map_err(|e| format!("create target dir: {e}"))?;
    std::fs::rename(src_path, &target).map_err(|e| format!("move file: {e}"))?;
    let new_path = target.to_string_lossy().replace('\\', "/");
    let old_path = args.file.replace('\\', "/");
    let index = crate::index_service::IndexService::global();
    // Local History follows it like any rename: without it the file's revisions stayed behind at a
    // path that no longer exists, and the move itself was nowhere.
    if let Some(root) = index.root_for_file(&old_path) {
        crate::history::on_rename(&root, &old_path, &new_path);
    }
    // The index follows the move (the old path is gone, the new one holds `source`) — see `bennu_rename_path`.
    index.patch_files(&[(old_path, None), (new_path.clone(), Some(args.source.clone()))]);

    Ok(MoveResult { new_path })
}

/// The project's classpath type names, as the Spring extension's [`ClassNameSource`].
///
/// Holds the ROOT and not the provider: a provider is replaced every time the index rebuilds, and
/// a source pinned to one would go on completing from the classpath the project had when it was
/// opened.
///
/// [`ClassNameSource`]: bennu_spring::prelude::ClassNameSource
struct ProjectClassNames {
    root: String,
}

impl bennu_spring::prelude::ClassNameSource for ProjectClassNames {
    fn matching(&self, typed: &str, limit: usize) -> Vec<String> {
        IndexService::global().type_name_matches(&self.root, typed, limit)
    }
}

/// Args for [`bennu_project_modules`].
#[derive(Deserialize)]
pub struct ModulesArgs {
    pub root: String,
}

/// Every build manifest of the project at `root` — Maven, Gradle, Cargo, Node — each with its folder.
///
/// A project is often more than one thing (a Tauri app is a Node project with a Cargo project in
/// `src-tauri`), so the activity bar, the tool windows and the assistant ask this rather than guess a
/// single kind from the root. Cheap: a few directory listings, three levels deep at most.
#[arbor_rpc::handler]
fn bennu_project_modules(_ctx: &BennuState, args: ModulesArgs) -> Result<Vec<bennu_project::prelude::Module>, String> {
    Ok(bennu_project::prelude::modules_of(Path::new(&args.root)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reversed_or_out_of_range_line_range_is_an_error() {
        assert_eq!(requested_range(None, None, 10), Ok((1, 10)));
        assert_eq!(requested_range(Some(3), Some(5), 10), Ok((3, 5)));
        assert!(requested_range(Some(5), Some(3), 10).is_err());
        assert!(requested_range(Some(11), None, 10).is_err());
        // An empty file still has a line 1 to ask for.
        assert_eq!(requested_range(None, None, 0), Ok((1, 1)));
    }

    #[test]
    fn binary_files_are_refused() {
        assert!(refuse_binary("a/Foo.class", "x").is_err());
        assert!(refuse_binary("a/Foo.java", "ab\0cd").is_err());
        assert!(refuse_binary("a/Foo.java", "class Foo {}").is_ok());
    }

    #[test]
    fn encoding_keys_compare_across_slash_styles() {
        assert_eq!(normalise_key("C:\\p\\A.java"), normalise_key("C:/p/A.java"));
    }

    #[test]
    fn the_stamp_alias_arms_the_overwrite_guard() {
        let args: WriteFileArgs =
            serde_json::from_str(r#"{"root":"/p","file":"A","text":"t","stamp":"1:2"}"#).unwrap();
        assert_eq!(args.expect_stamp.as_deref(), Some("1:2"));
    }
}
