//! Swapping recompiled classes into the program being debugged.
//!
//! ## What "different" means
//!
//! The VM has the classes it loaded when the program started (or when the debugger attached). The
//! project's compiled output is what a build wrote since. A class is *changed* when its file's bytes are
//! not the ones remembered for it — a baseline taken when the session began and moved forward by every
//! swap that succeeded. Comparing bytes, not times, is what stops a rebuild that rewrote every file
//! with identical content from lighting up the whole project.
//!
//! ## What can be swapped
//!
//! Decided before the VM is asked ([`bennu_jdwp::redefine`]): a stock HotSpot takes a changed method body
//! and nothing else. A class that changed more is reported with the reason, so the answer to "why did
//! it not swap" is on the panel before the button is pressed, not in a refusal after.
//!
//! ## Who owns the reload
//!
//! A Tomcat that Bennu started knows whether it was started `reloadable`, and then it reloads the
//! context itself — a swap on top would race that and lose the application's state twice. So the
//! session is told ([`set_tomcat_reload`]) and the panel only reports. Every other session — a jar
//! Bennu started, a JVM attached to — is a plain JDWP target: that is the default, and it is the
//! case where Bennu can do something.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use bennu_jdwp::prelude::{
    blockers, capabilities, classes_by_signature, parse_shape, redefine_class, Capabilities, Client, ClassShape,
};
use bennu_proto::prelude::{HotswapChange, HotswapFailure, HotswapResult, HotswapStatus};

/// How deep under the project root output folders are looked for. A multi-module build keeps them one
/// or two levels down; a deeper search walks `node_modules`-sized trees for nothing.
const SEARCH_DEPTH: usize = 5;

/// Folders that never hold a module's compiled output.
const SKIPPED: &[&str] = &[".git", "node_modules", ".arbor", ".idea", "src"];

/// What was last seen of one class file.
struct Known {
    len: u64,
    modified: Option<SystemTime>,
    hash: u64,
    shape: ClassShape,
}

/// One session's memory of the program it is attached to.
struct Swap {
    root: PathBuf,
    known: HashMap<PathBuf, Known>,
    caps: Option<Capabilities>,
    /// Tomcat started from Bennu with `reloadable`: it reloads by itself.
    tomcat_reload: bool,
}

fn sessions() -> &'static Mutex<HashMap<String, Arc<Mutex<Swap>>>> {
    static SESSIONS: OnceLock<Mutex<HashMap<String, Arc<Mutex<Swap>>>>> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn reloading() -> &'static Mutex<std::collections::HashSet<String>> {
    static RELOADING: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    RELOADING.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

/// Say that the run with this id is a Tomcat that reloads the context on its own. Called at launch,
/// before the debug session exists, which is why it is its own set and not a field of the session.
pub(crate) fn set_tomcat_reload(run_id: &str) {
    reloading().lock().unwrap_or_else(|p| p.into_inner()).insert(run_id.to_string());
}

/// Start remembering a session's program: the baseline is what is on disk now. Runs on the session's
/// own thread, which is not a runtime worker, so the walk may take as long as it takes.
pub(crate) fn begin(session_id: &str, root: &str) {
    let tomcat_reload = reloading().lock().unwrap_or_else(|p| p.into_inner()).remove(session_id);
    let root = PathBuf::from(root);
    let known = scan(&root)
        .into_iter()
        .filter_map(|(path, stamp)| {
            let bytes = std::fs::read(&path).ok()?;
            let shape = parse_shape(&bytes)?;
            Some((path, Known { len: stamp.len, modified: stamp.modified, hash: hash_of(&bytes), shape }))
        })
        .collect();
    let swap = Swap { root, known, caps: None, tomcat_reload };
    sessions().lock().unwrap_or_else(|p| p.into_inner()).insert(session_id.to_string(), Arc::new(Mutex::new(swap)));
}

/// Forget a session whose program ended.
pub(crate) fn end(session_id: &str) {
    sessions().lock().unwrap_or_else(|p| p.into_inner()).remove(session_id);
    reloading().lock().unwrap_or_else(|p| p.into_inner()).remove(session_id);
}

fn swap_of(session_id: &str) -> Result<Arc<Mutex<Swap>>, String> {
    sessions()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(session_id)
        .cloned()
        .ok_or_else(|| "this session has nothing to swap".to_string())
}

/// What swapping the recompiled classes would do right now, for the debug console.
#[arbor_rpc::handler]
fn bennu_hotswap_status(_ctx: &bennu_core::prelude::BennuState, args: crate::debug::SessionArgs) -> Result<HotswapStatus, String> {
    let backend = crate::debug_backend::get(&args.session_id)?;
    match backend.jvm_client() {
        Some(client) => status(&args.session_id, client),
        None => Ok(unavailable("This debugger runs a native program: there is nothing to swap.")),
    }
}

/// Swap the recompiled classes the VM will take into the running program.
#[arbor_rpc::handler]
fn bennu_hotswap_apply(_ctx: &bennu_core::prelude::BennuState, args: crate::debug::SessionArgs) -> Result<HotswapResult, String> {
    let backend = crate::debug_backend::get(&args.session_id)?;
    let client = backend.jvm_client().ok_or_else(|| "this debugger cannot swap code".to_string())?;
    apply(&args.session_id, client)
}

fn unavailable(note: &str) -> HotswapStatus {
    HotswapStatus { mode: "unavailable".into(), note: note.into(), can_add_method: false, changes: Vec::new() }
}

/// What a swap would do now.
pub(crate) fn status(session_id: &str, client: &Client) -> Result<HotswapStatus, String> {
    let swap = swap_of(session_id)?;
    let mut swap = swap.lock().unwrap_or_else(|p| p.into_inner());
    Ok(status_of(&mut swap, client).0)
}

/// Swap every class that can be, one at a time so one refusal does not sink the others.
pub(crate) fn apply(session_id: &str, client: &Client) -> Result<HotswapResult, String> {
    let swap = swap_of(session_id)?;
    let mut swap = swap.lock().unwrap_or_else(|p| p.into_inner());
    if swap.tomcat_reload {
        return Err("Tomcat reloads the application by itself — there is nothing to swap".to_string());
    }
    let (before, pending) = status_of(&mut swap, client);
    if before.mode != "jdwp" {
        return Err(before.note);
    }
    let (mut swapped, mut failed) = (Vec::new(), Vec::new());
    for mut p in pending {
        match std::mem::replace(&mut p.verdict, Verdict::OnLoad) {
            Verdict::Ready(ids) => match redefine_all(client, &p, &ids) {
                Ok(()) => {
                    swapped.push(p.shape.dotted());
                    adopt(&mut swap, p);
                }
                Err(reason) => failed.push(HotswapFailure { class: p.shape.dotted(), reason }),
            },
            // The VM has nothing of it loaded: it will read the new file, so the new file is the baseline.
            Verdict::OnLoad => adopt(&mut swap, p),
            Verdict::Blocked(_) => {}
        }
    }
    let status = status_of(&mut swap, client).0;
    Ok(HotswapResult { swapped, failed, status })
}

fn redefine_all(client: &Client, p: &Pending, ids: &[u64]) -> Result<(), String> {
    let bytes = std::fs::read(&p.path).map_err(|e| format!("reading the class file: {e}"))?;
    ids.iter().try_for_each(|id| redefine_class(client, *id, &bytes).map_err(|e| e.to_string()))
}

fn adopt(swap: &mut Swap, p: Pending) {
    swap.known.insert(p.path, Known { len: p.len, modified: p.modified, hash: p.hash, shape: p.shape });
}

enum Verdict {
    /// The VM's ids for the loaded class (one per class loader that has it).
    Ready(Vec<u64>),
    Blocked(Vec<String>),
    OnLoad,
}

struct Pending {
    path: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
    hash: u64,
    shape: ClassShape,
    verdict: Verdict,
}

fn status_of(swap: &mut Swap, client: &Client) -> (HotswapStatus, Vec<Pending>) {
    if swap.tomcat_reload {
        let changes = changed(swap).iter().map(|c| change_row(c, "on-load", Vec::new())).collect();
        let note = "Tomcat was started with reloading on: it reloads the application when a class changes.".to_string();
        return (HotswapStatus { mode: "tomcat-reload".into(), note, can_add_method: false, changes }, Vec::new());
    }
    let caps = *swap.caps.get_or_insert_with(|| capabilities(client).unwrap_or_default());
    if !caps.can_redefine_classes {
        let note = "This VM cannot redefine classes while it runs.".to_string();
        return (HotswapStatus { mode: "unavailable".into(), note, can_add_method: false, changes: Vec::new() }, Vec::new());
    }
    let mut pending = changed(swap);
    for p in &mut pending {
        let verdict = judge(swap.known.get(&p.path).map(|k| &k.shape), p, &caps, client);
        p.verdict = verdict;
    }
    let changes = pending
        .iter()
        .map(|p| match &p.verdict {
            Verdict::Ready(_) => change_row(p, "ready", Vec::new()),
            Verdict::Blocked(reasons) => change_row(p, "blocked", reasons.clone()),
            Verdict::OnLoad => change_row(p, "on-load", Vec::new()),
        })
        .collect();
    let status = HotswapStatus { mode: "jdwp".into(), note: String::new(), can_add_method: caps.can_add_method, changes };
    (status, pending)
}

fn change_row(p: &Pending, state: &str, reasons: Vec<String>) -> HotswapChange {
    HotswapChange { class: p.shape.dotted(), file: p.path.display().to_string(), state: state.into(), reasons }
}

fn judge(old: Option<&ClassShape>, p: &Pending, caps: &Capabilities, client: &Client) -> Verdict {
    let Some(old) = old else { return Verdict::OnLoad };
    let loaded = classes_by_signature(client, &p.shape.signature()).unwrap_or_default();
    if loaded.is_empty() {
        return Verdict::OnLoad;
    }
    let reasons: Vec<String> = blockers(old, &p.shape, caps).iter().map(|b| b.to_string()).collect();
    if reasons.is_empty() {
        Verdict::Ready(loaded.iter().map(|c| c.id).collect())
    } else {
        Verdict::Blocked(reasons)
    }
}

/// The files whose bytes are not the remembered ones. Refreshes the remembered time of a file that was
/// rewritten with the same bytes, so it is not read again next time.
fn changed(swap: &mut Swap) -> Vec<Pending> {
    let mut out = Vec::new();
    for (path, stamp) in scan(&swap.root) {
        if let Some(k) = swap.known.get(&path) {
            if k.len == stamp.len && k.modified == stamp.modified {
                continue;
            }
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let hash = hash_of(&bytes);
        if let Some(k) = swap.known.get_mut(&path) {
            if k.hash == hash {
                (k.len, k.modified) = (stamp.len, stamp.modified);
                continue;
            }
        }
        let Some(shape) = parse_shape(&bytes) else { continue };
        out.push(Pending { path, len: stamp.len, modified: stamp.modified, hash, shape, verdict: Verdict::OnLoad });
    }
    out.sort_by(|a, b| a.shape.name.cmp(&b.shape.name));
    out
}

struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

/// Every `.class` file under the project's output folders.
fn scan(root: &Path) -> Vec<(PathBuf, Stamp)> {
    let mut out = Vec::new();
    for dir in output_dirs(root) {
        collect_classes(&dir, &mut out);
    }
    out
}

fn collect_classes(dir: &Path, out: &mut Vec<(PathBuf, Stamp)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            collect_classes(&path, out);
        } else if is_swappable_file(&path) {
            out.push((path, Stamp { len: meta.len(), modified: meta.modified().ok() }));
        }
    }
}

/// `module-info` and `package-info` are not classes a program runs.
fn is_swappable_file(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.ends_with(".class") && name != "module-info.class" && name != "package-info.class"
}

/// The folders a build writes classes into: Maven's `target/classes`, Gradle's `build/classes/{java,kotlin}/main`.
fn output_dirs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    find_outputs(root, 0, &mut out);
    out
}

fn find_outputs(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > SEARCH_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        match name.as_str() {
            "target" => out.extend(Some(path.join("classes")).filter(|p| p.is_dir())),
            "build" => out.extend(
                ["classes/java/main", "classes/kotlin/main"].iter().map(|rel| path.join(rel)).filter(|p| p.is_dir()),
            ),
            n if SKIPPED.contains(&n) => {}
            _ => find_outputs(&path, depth + 1, out),
        }
    }
}

fn hash_of(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bennu-hotswap-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn output_folders_are_found_at_any_module_depth_and_nowhere_else() {
        let root = temp("outputs");
        for rel in ["target/classes", "svc/core/target/classes", "app/build/classes/java/main", "src/target/classes"] {
            std::fs::create_dir_all(root.join(rel)).unwrap();
        }
        let found: Vec<String> = output_dirs(&root)
            .iter()
            .map(|p| p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/"))
            .collect();
        assert!(found.contains(&"target/classes".to_string()), "{found:?}");
        assert!(found.contains(&"svc/core/target/classes".to_string()), "{found:?}");
        assert!(found.contains(&"app/build/classes/java/main".to_string()), "{found:?}");
        // `src` never holds a module's output.
        assert_eq!(found.len(), 3, "{found:?}");
    }

    #[test]
    fn only_runnable_classes_are_swappable_files() {
        assert!(is_swappable_file(Path::new("a/Order.class")));
        assert!(is_swappable_file(Path::new("a/Order$1.class")));
        assert!(!is_swappable_file(Path::new("a/module-info.class")));
        assert!(!is_swappable_file(Path::new("a/package-info.class")));
        assert!(!is_swappable_file(Path::new("a/Order.java")));
    }

    #[test]
    fn identical_bytes_hash_alike_and_different_bytes_do_not() {
        assert_eq!(hash_of(b"abc"), hash_of(b"abc"));
        assert_ne!(hash_of(b"abc"), hash_of(b"abd"));
    }
}
