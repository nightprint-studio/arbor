//! [`JdkMemberIndex`] — a `Send + Sync`, **persistent, lazy** member index over a JDK classpath
//! source.
//!
//! The JDK bytecode is immutable, and the same JDK is shared by every project and every session —
//! so parsing a class's members should happen **at most once, ever**, not on every `members_of`
//! call. This index memoizes each lookup (hits *and* definitive misses) and, when given a path,
//! persists that memo to a single JSON file keyed by the JDK identity. On the next session the memo
//! is loaded back, so a warm JDK index resolves without touching the jar/jimage at all — the
//! IntelliJ "shared JDK index" model, scoped to what's actually been queried.
//!
//! ### Why the wrapper (and the one narrowly-scoped `unsafe`)
//! `resolve_jdk_classpath` returns a `Box<dyn ClassSource>`. On **JDK 8** the concrete source is a
//! `JarSource` holding a `RefCell<ZipArchive<File>>` — `Send` but **`!Sync`**. We restore `Sync`
//! the standard way: **serialize every access through a `Mutex`**. The compiler can't see through
//! the boxed `dyn ClassSource` that the concrete is `Send`, so we assert it with a documented
//! `unsafe impl`; every concrete source `resolve_jdk_classpath` yields is `Send`, and all access
//! goes through the `Mutex`.
//!
//! ### Persistence
//! `persistent(source, path)` loads the memo from `path` (JSON `binary_name -> ClassMembers`) and,
//! once `FLUSH_EVERY` fresh **resolved** classes accumulate, writes it back atomically (temp +
//! rename) — the write is done **outside** the lock (on a cloned snapshot) so a flush never stalls a
//! concurrent `members_of`. `new(source)` is the in-memory-only variant (no path, no flush) used by
//! the empty / `project_only` resolvers. The path is chosen by the caller (the be layer) and keyed
//! by the resolved JDK — two JDKs never share a memo.
//!
//! **Only resolved JDK classes are persisted, never misses.** A miss is memoized in-memory (so the
//! source is never re-touched within a session), but it's almost always a project DEPENDENCY type
//! that isn't on the unindexed classpath — not a JDK class. Persisting misses bloated the shared,
//! cross-session JDK file without bound and made every flush re-serialize a growing map: O(K²) disk
//! churn in the number of distinct types K seen, which is why per-file validation slowed down over a
//! large legacy project. Filtering the snapshot to resolved classes keeps the file bounded to the
//! (finite) JDK surface a project touches, so flushes stop once the JDK is warm.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

use bennu_classpath::prelude::ClassSource;
use bennu_classpath::prelude::{ClassMembers, MemberIndex, SourceMemberIndex};

/// Flush the memo to disk once this many fresh entries have accumulated since the last write. A
/// coarse threshold: the flush clones + serializes the whole memo, so we amortise it over many
/// lookups rather than writing on every miss. Small enough that a modest project still persists its
/// warmed JDK classes (an explicit [`JdkMemberIndex::flush`] at a checkpoint catches the tail).
const FLUSH_EVERY: usize = 128;

/// The mutable interior, guarded by the index's `Mutex`.
struct Inner {
    /// The parse-on-miss source (re-reads bytecode only for entries not yet memoized).
    source: SourceMemberIndex<Box<dyn ClassSource>>,
    /// Fresh entries added since the last flush (drives the coarse write threshold).
    unsaved: usize,
}

/// A mutex-serialized, `Send + Sync`, persistent lazy JDK member index over a boxed classpath source.
pub struct JdkMemberIndex {
    inner: Mutex<Inner>,
    /// Memoized lookups: `Some(members)` for a resolved class, `None` for a definitive miss (the
    /// class is absent from this JDK). Both are authoritative — a `None` is a real "not here".
    ///
    /// Behind its own `RwLock`, apart from the source's `Mutex`: a lookup that the memo answers (almost all
    /// of them once the JDK is warm) takes only a read lock, so threads sweeping a project in parallel
    /// no longer queue on one lock to clone a table. The write lock is taken only under `inner`, and
    /// `inner` is always taken before the memo — one order everywhere, so no cycle.
    memo: RwLock<HashMap<String, Option<ClassMembers>>>,
    /// Does this package exist in the JDK — remembered for the session (the JDK is immutable). Asked for every class a project
    /// names, and before it took the source's lock each time; a class in a package that is not there is a miss without a lookup.
    packages: RwLock<HashMap<String, Option<bool>>>,
    /// Where the memo is persisted, or `None` for an in-memory-only index (empty / test resolvers).
    path: Option<PathBuf>,
}

// SAFETY: the concrete boxed source is always `Send`; the `Mutex` serializes every access, so the
// `!Sync` `RefCell` inside a JDK-8 `JarSource` is never borrowed concurrently. No `&`-shared
// interior mutation escapes the lock.
unsafe impl Sync for JdkMemberIndex {}
unsafe impl Send for JdkMemberIndex {}

impl JdkMemberIndex {
    /// How many classes the memo holds, and an estimate of the heap it owns — for the process
    /// monitor.
    ///
    /// Misses count as entries too: a `None` is a real answer ("not in this JDK") and it is kept as
    /// firmly as a hit, so a project that asked about many absent names holds them all. Estimated
    /// rather than measured — see `ClassMembers::heap_estimate` — and behind the same lock every
    /// lookup takes, so it is asked for on demand and never on a timer.
    pub fn memory_estimate(&self) -> (usize, usize) {
        let Ok(memo) = self.memo.read() else { return (0, 0) };
        let slot = std::mem::size_of::<String>() + std::mem::size_of::<Option<ClassMembers>>() + 1;
        let bytes = memo.capacity() * slot
            + memo
                .iter()
                .map(|(key, members)| key.capacity() + members.as_ref().map_or(0, ClassMembers::heap_estimate))
                .sum::<usize>();
        (memo.len(), bytes)
    }

    /// The archive `binary_name` came out of — see `ClassSource::origin`.
    ///
    /// Behind the same lock every other access takes, and it does no decoding: a hash probe per
    /// jar against central directories already in memory. The memo is not consulted, because the
    /// memo remembers *members* and this question is about *provenance*.
    pub fn origin(&self, binary_name: &str) -> Option<std::path::PathBuf> {
        let guard = self.inner.lock().ok()?;
        guard.source.origin(binary_name)
    }

    /// Decode `binary_name` and **hand it back without remembering it** — a read-through for a
    /// sweep over many classes, which must not grow the memo or drive its persistence.
    ///
    /// [`members_of`](MemberIndex::members_of) memoizes every class it decodes and flushes the whole
    /// memo to disk every [`FLUSH_EVERY`] fresh ones, which is right for the classes a user touches
    /// and ruinous for a walk over every class on the classpath: thousands of flushes of a growing
    /// file, and all of it held in memory afterwards. A class already memoized is still served from
    /// the memo. The lock is taken per class, so a lookup from the editor waits for one decode and
    /// not for the sweep.
    pub fn members_unmemoized(&self, binary_name: &str) -> Option<ClassMembers> {
        if let Some(hit) = self.memo.read().unwrap_or_else(|p| p.into_inner()).get(binary_name) {
            return hit.clone();
        }
        let guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        guard.source.members_of(binary_name)
    }

    /// An **in-memory-only** index over a boxed classpath source (no persistence). Used by the
    /// empty and `project_only` resolvers, which never resolve the JDK.
    pub fn new(source: Box<dyn ClassSource>) -> Self {
        Self {
            inner: Mutex::new(Inner {
                source: SourceMemberIndex::new(source),
                unsaved: 0,
            }),
            memo: RwLock::new(HashMap::new()),
            packages: RwLock::new(HashMap::new()),
            path: None,
        }
    }

    /// A **persistent** index: load the memo from `path` (if it exists) and write it back as fresh
    /// entries accumulate. `path` must be keyed by the resolved JDK identity so a cached miss is
    /// only ever consulted for the JDK that produced it.
    pub fn persistent(source: Box<dyn ClassSource>, path: PathBuf) -> Self {
        let memo = load_memo(&path);
        Self {
            inner: Mutex::new(Inner {
                source: SourceMemberIndex::new(source),
                unsaved: 0,
            }),
            memo: RwLock::new(memo),
            packages: RwLock::new(HashMap::new()),
            path: Some(path),
        }
    }

    /// Persist the memo now (best-effort, no-op when in-memory or nothing changed). Called at safe
    /// checkpoints (e.g. project close) in addition to the automatic threshold flush.
    pub fn flush(&self) {
        let Some(path) = &self.path else { return };
        let snapshot = {
            let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            if g.unsaved == 0 {
                return;
            }
            g.unsaved = 0;
            positive_snapshot(&self.memo.read().unwrap_or_else(|p| p.into_inner()))
        };
        write_memo(path, &snapshot);
    }
}

impl MemberIndex for JdkMemberIndex {
    // ⚠️ Every defaulted method of `MemberIndex` has to be forwarded here: a missing one compiles,
    // and the wrapped source is then never asked — `class_annotations` was answering `None` for the
    // whole JDK, so no check could read a `@Target` or a `@Repeatable`.
    fn class_annotations(
        &self,
        binary_name: &str,
    ) -> Option<bennu_classpath::prelude::ClassAnnotations> {
        let guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        guard.source.class_annotations(binary_name)
    }

    fn constant_value(&self, binary_name: &str, field: &str) -> Option<String> {
        let guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        guard.source.constant_value(binary_name, field)
    }

    fn enum_values(&self, binary_name: &str) -> Vec<(String, Vec<String>)> {
        let guard = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        guard.source.enum_values(binary_name)
    }

    fn package_exists(&self, package: &str) -> Option<bool> {
        if let Some(hit) = self.packages.read().unwrap_or_else(|p| p.into_inner()).get(package) {
            return *hit;
        }
        let found = self.inner.lock().unwrap_or_else(|p| p.into_inner()).source.package_exists(package);
        self.packages.write().unwrap_or_else(|p| p.into_inner()).insert(package.to_string(), found);
        found
    }

    fn members_of(&self, binary_name: &str) -> Option<ClassMembers> {
        // The common case first, on a read lock only: memoized (resolved OR definitive miss) — no source touch, and
        // concurrent lookups do not wait for each other.
        if let Some(hit) = self.memo.read().unwrap_or_else(|p| p.into_inner()).get(binary_name) {
            return hit.clone();
        }
        // A class in a package the JDK does not have cannot be in it: answered from the (remembered) package question, without
        // a lookup in the image under the source's lock. Most definitive misses of a project that depends on libraries are these.
        if let Some((package, _)) = binary_name.rsplit_once('/') {
            if self.package_exists(package) == Some(false) {
                self.memo.write().unwrap_or_else(|p| p.into_inner()).insert(binary_name.to_string(), None);
                return None;
            }
        }
        // A flush snapshot is taken under the lock but written after releasing it, so the disk I/O
        // never blocks a concurrent lookup.
        let (result, flush_snapshot) = {
            // Poisoned lock (a prior panic in a member decode) is recoverable — the source is
            // immutable, so we take the inner guard and keep serving.
            let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());

            // another thread may have decoded it while this one waited for the source
            if let Some(hit) = self.memo.read().unwrap_or_else(|p| p.into_inner()).get(binary_name) {
                return hit.clone();
            }

            let parsed = g.source.members_of(binary_name);
            let resolved = parsed.is_some();
            self.memo.write().unwrap_or_else(|p| p.into_inner()).insert(binary_name.to_string(), parsed.clone());

            // Only a RESOLVED JDK class drives persistence. A miss is memoized in-memory but is
            // (overwhelmingly) a dependency type, not JDK — persisting misses grew the shared file
            // without bound and made each flush re-serialize a growing map (O(K²) disk churn, the
            // per-file slowdown). So misses never count toward the flush threshold nor reach disk.
            let snap = if resolved {
                g.unsaved += 1;
                if self.path.is_some() && g.unsaved >= FLUSH_EVERY {
                    g.unsaved = 0;
                    Some(positive_snapshot(&self.memo.read().unwrap_or_else(|p| p.into_inner())))
                } else {
                    None
                }
            } else {
                None
            };
            (parsed, snap)
        };

        if let (Some(path), Some(snapshot)) = (&self.path, flush_snapshot) {
            write_memo(path, &snapshot);
        }
        result
    }
}

/// Load a persisted memo, or an empty map on any error (a missing / corrupt cache just re-warms
/// lazily — never fatal).
fn load_memo(path: &Path) -> HashMap<String, Option<ClassMembers>> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => HashMap::new(),
    }
}

/// The persistable subset of the memo: only resolved JDK classes. Definitive misses are kept
/// in-memory (so the source is never re-touched within a session) but never written — they're
/// overwhelmingly dependency types that don't belong in the shared JDK cache and would grow it
/// without bound, making every flush O(memo). Filtering here bounds the file to the JDK surface.
fn positive_snapshot(
    memo: &HashMap<String, Option<ClassMembers>>,
) -> HashMap<String, Option<ClassMembers>> {
    memo.iter()
        .filter(|(_, v)| v.is_some())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// Write the memo atomically (temp file + rename), best-effort: a failed write just means the next
/// session re-warms from bytecode. Creates the parent dir if needed.
fn write_memo(path: &Path, memo: &HashMap<String, Option<ClassMembers>>) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let Ok(bytes) = serde_json::to_vec(memo) else {
        return;
    };
    // unique per write: a dependency jar's block is shared, so two projects (or two processes) can be writing the same file at once
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.{}.{n}.tmp", std::process::id()));
    if std::fs::write(&tmp, &bytes).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bennu_classpath::prelude::{Member, MemberKind, TypeRef, Visibility};
    use std::sync::{Arc, Mutex as StdMutex};

    /// A fake `ClassSource` that COUNTS how many times each class's bytes were requested — so a
    /// test can assert the memo avoids re-touching the source. Returns `Ok(None)` (a definitive
    /// miss), which still exercises the cache-a-miss path.
    struct CountingSource {
        hits: Arc<StdMutex<HashMap<String, usize>>>,
    }

    impl ClassSource for CountingSource {
        fn class_bytes(&self, binary_name: &str) -> Result<Option<Vec<u8>>, String> {
            *self
                .hits
                .lock()
                .unwrap()
                .entry(binary_name.to_string())
                .or_insert(0) += 1;
            Ok(None)
        }
    }

    /// Lists one JDK class, so the index knows which packages exist; counts the bytes it is asked for.
    struct ListedSource {
        asked: Arc<StdMutex<Vec<String>>>,
    }

    impl ClassSource for ListedSource {
        fn class_bytes(&self, binary_name: &str) -> Result<Option<Vec<u8>>, String> {
            self.asked.lock().unwrap().push(binary_name.to_string());
            Ok(None)
        }

        fn class_names(&self) -> Vec<String> {
            vec!["java/util/List".to_string()]
        }
    }

    #[test]
    fn a_class_in_a_package_the_jdk_lacks_is_a_miss_without_a_lookup() {
        let asked = Arc::new(StdMutex::new(Vec::new()));
        let idx = JdkMemberIndex::new(Box::new(ListedSource { asked: asked.clone() }));
        // no such package: answered from the package question, the image is not asked about the class
        assert!(idx.members_of("org/springframework/web/Thing").is_none());
        assert!(idx.members_of("org/springframework/web/Thing").is_none());
        assert!(asked.lock().unwrap().is_empty());
        // a package it has: the class is looked up (once, then remembered)
        assert!(idx.members_of("java/util/Nope").is_none());
        assert!(idx.members_of("java/util/Nope").is_none());
        assert_eq!(*asked.lock().unwrap(), vec!["java/util/Nope".to_string()]);
        // a class in the default package has no package to ask about: it is looked up
        assert!(idx.members_of("Plain").is_none());
        assert_eq!(asked.lock().unwrap().len(), 2);
    }

    #[test]
    fn miss_is_memoized_not_reparsed() {
        let hits = Arc::new(StdMutex::new(HashMap::new()));
        let idx = JdkMemberIndex::new(Box::new(CountingSource { hits: hits.clone() }));

        assert!(idx.members_of("java/util/Nope").is_none());
        assert!(idx.members_of("java/util/Nope").is_none());
        assert!(idx.members_of("java/util/Nope").is_none());
        // The source was touched exactly once despite three lookups — the memo served the rest.
        assert_eq!(*hits.lock().unwrap().get("java/util/Nope").unwrap_or(&0), 1);
    }

    #[test]
    fn persistent_roundtrip_reloads_memo() {
        let dir = std::env::temp_dir().join(format!("bennu-jdk-index-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("jdk-memo.json");
        let _ = std::fs::remove_file(&path);

        // Hand-build a memo and persist it via the same writer the index uses.
        let mut memo: HashMap<String, Option<ClassMembers>> = HashMap::new();
        memo.insert(
            "com/acme/Foo".to_string(),
            Some(ClassMembers {
                type_params: Vec::new(),
                superclass: Some(TypeRef::plain("java/lang/Object")),
                interfaces: vec![],
                methods: vec![Member {
                    name: "bar".to_string(),
                    kind: MemberKind::Method,
                    return_type: TypeRef::plain("int"),
                    params: vec![],
                    is_static: false,
                    is_abstract: false,
                    is_default: false,
                    is_final: false,
                    visibility: Visibility::Public,
                    raw_signature: "int bar()".to_string(),
                    throws: Vec::new(),
                }],
                fields: vec![],
                flags: Default::default(),
            }),
        );
        memo.insert("com/acme/Absent".to_string(), None);
        write_memo(&path, &memo);

        // Load it back — a persistent index reads this at construction.
        let loaded = load_memo(&path);
        assert_eq!(loaded.len(), 2);
        assert!(loaded.get("com/acme/Absent").unwrap().is_none());
        let foo = loaded
            .get("com/acme/Foo")
            .unwrap()
            .as_ref()
            .expect("Foo present");
        assert_eq!(foo.methods[0].name, "bar");
        assert_eq!(
            foo.superclass.as_ref().map(|c| c.binary_name.as_str()),
            Some("java/lang/Object")
        );

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn missing_cache_file_loads_empty() {
        let path = std::env::temp_dir().join("bennu-jdk-index-does-not-exist-xyz.json");
        let _ = std::fs::remove_file(&path);
        assert!(load_memo(&path).is_empty());
    }
}
