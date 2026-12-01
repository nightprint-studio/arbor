//! [`JarBlocks`] — the dependency tier as **one block per jar**, kept on disk and shared by every project.
//!
//! A dependency jar decodes to the same members whichever project asks, so what one project has decoded of `commons-lang3-3.14.0.jar`
//! is written to a file of its own, named after the jar's place in the Maven repository
//! (`<group path>/<artifact>/<version>/<jar>-<size>.members.json`), and a second project that depends on the same jar reads it
//! back as it is. There is no merged index and no stack of tiers: a lookup finds the jar that holds the class (a hash probe against
//! the central directory already in memory), and that jar's block answers.
//!
//! A block grows lazily, as classes of the jar are asked for, and is written at the same checkpoints as the JDK memo. Only resolved
//! classes reach disk. The jar's size is part of the file name, so a rebuilt `SNAPSHOT` starts a new block instead of serving the old
//! decode; blocks are kept under a schema directory, to be bumped when the decoder changes what it produces.
//!
//! ## Shared in memory too, and seen per module
//!
//! An opened jar is also shared **in memory**: every project open at once, and every provider one project builds, that names the
//! same jar holds the same decoded block ([`open_shared`]). A reactor is therefore one set of jars, however many modules it has —
//! and which of them a lookup may answer from is decided per module, by a mask over that one set
//! ([`JarBlocks::open_scoped`]). The module is the one being resolved in (`module_scope`): a library only `web` declares does not
//! resolve, complete or import from a file of `core`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use bennu_classpath::prelude::{ClassAnnotations, ClassMembers, ClassSource, JarSource, MemberIndex};

use crate::jdk::JdkMemberIndex;
use crate::module_scope;

/// Bumped whenever the decoded form of a class changes, so a block written by an older decoder is never read.
pub const BLOCK_SCHEMA: u32 = 1;

/// One opened jar: its decoded block and the classes it holds.
struct OpenJar {
    index: JdkMemberIndex,
    names: Vec<String>,
}

/// The dependency jars of one project, each with its shared on-disk block.
pub struct JarBlocks {
    /// In classpath order: the first jar that holds a class answers for it.
    jars: Vec<Arc<OpenJar>>,
    /// Module id → which of [`Self::jars`] its files see. Empty when the classpath does not say, and a module it does not
    /// list (a file in no reactor module) sees every jar.
    scopes: HashMap<String, Arc<[bool]>>,
}

impl JarBlocks {
    /// Opens every jar that can be opened, each with the block `dir` keeps for it. A jar that cannot be opened is left out, as
    /// the combined source it replaces left it out. Every module sees every jar.
    pub fn open(jars: &[PathBuf], dir: &Path) -> Self {
        Self::open_scoped(jars, dir, &[])
    }

    /// [`open`](Self::open), with which jars each module sees: `(module id, indices into jars)`. A jar no module lists is seen
    /// by all of them — it is one the per-module resolve did not find (Maven added it), and hiding it would turn a classpath
    /// the resolve was unsure of into errors.
    pub fn open_scoped(jars: &[PathBuf], dir: &Path, modules: &[(String, Vec<usize>)]) -> Self {
        let dir = dir.join(format!("v{BLOCK_SCHEMA}"));
        let mut kept = Vec::with_capacity(jars.len());
        let mut opened = Vec::with_capacity(jars.len());
        for (i, jar) in jars.iter().enumerate() {
            if let Some(open) = open_shared(jar, &block_path(&dir, jar)) {
                kept.push(i);
                opened.push(open);
            }
        }
        forget_closed();
        Self { jars: opened, scopes: scope_masks(&kept, jars.len(), modules) }
    }

    /// One block per `(path of its file, source of its classes)`. Not shared — for tests and callers with a source of their own.
    pub fn from_sources(sources: Vec<(PathBuf, Box<dyn ClassSource>)>) -> Self {
        let jars = sources
            .into_iter()
            .map(|(block, source)| {
                let names = source.class_names();
                Arc::new(OpenJar { index: JdkMemberIndex::persistent(source, block), names })
            })
            .collect();
        Self { jars, scopes: HashMap::new() }
    }

    /// Every class name the jars hold, for the "Import class" list. All of them, whatever the module: the list is built once
    /// per project, and what a module may not see is filtered where a name is offered ([`Self::hidden`]).
    pub fn class_names(&self) -> Vec<String> {
        self.jars.iter().flat_map(|j| j.names.iter().cloned()).collect()
    }

    /// The mask of the module being resolved in, when the classpath has one for it.
    fn mask(&self) -> Option<Arc<[bool]>> {
        if self.scopes.is_empty() {
            return None;
        }
        module_scope::with_current(|module| module.and_then(|m| self.scopes.get(m).cloned()))
    }

    /// Whether lookups right now are narrowed to a module's jars — `false` outside a module, or when the classpath does not
    /// say which jars it sees. The cheap test before asking [`Self::hidden`] of many names.
    pub fn scoped(&self) -> bool {
        self.mask().is_some()
    }

    /// The jars the module being resolved in sees, in classpath order.
    fn visible(&self) -> impl Iterator<Item = &JdkMemberIndex> {
        let mask = self.mask();
        self.jars
            .iter()
            .enumerate()
            .filter(move |(i, _)| mask.as_ref().map_or(true, |m| m[*i]))
            .map(|(_, j)| &j.index)
    }

    /// The position of the first jar holding `binary_name`, whatever the module — `None` when the classpath does not scope
    /// by module (nothing to gate) or no jar holds it.
    pub fn first_holder(&self, binary_name: &str) -> Option<usize> {
        if self.scopes.is_empty() {
            return None;
        }
        self.jars.iter().position(|j| j.index.origin(binary_name).is_some())
    }

    /// Whether the module being resolved in sees jar `jar`. Every jar, outside a module.
    pub fn sees(&self, jar: usize) -> bool {
        self.mask().map_or(true, |m| m.get(jar).copied().unwrap_or(true))
    }

    /// The jar that holds `binary_name`, among those the module sees.
    fn holder(&self, binary_name: &str) -> Option<&JdkMemberIndex> {
        self.visible().find(|j| j.origin(binary_name).is_some())
    }

    /// The archive `binary_name` came out of, among the jars the module sees.
    pub fn origin(&self, binary_name: &str) -> Option<PathBuf> {
        self.visible().find_map(|j| j.origin(binary_name))
    }

    /// Whether `binary_name` is a dependency class the module being resolved in may not see: some jar holds it, and none of
    /// the module's does. `false` outside a module, and for a class no jar holds (the project's, the JDK's).
    pub fn hidden(&self, binary_name: &str) -> bool {
        let Some(mask) = self.mask() else { return false };
        let held = |seen: bool| {
            self.jars.iter().enumerate().any(|(i, jar)| mask[i] == seen && jar.index.origin(binary_name).is_some())
        };
        // The jars the module does not see first: usually the fewer, and for almost every name the answer is already no.
        held(false) && !held(true)
    }

    /// [`JdkMemberIndex::members_unmemoized`], routed to the jar that holds the class.
    pub fn members_unmemoized(&self, binary_name: &str) -> Option<ClassMembers> {
        self.holder(binary_name)?.members_unmemoized(binary_name)
    }

    /// Writes every block that has learned something since it was read.
    pub fn flush(&self) {
        self.jars.iter().for_each(|j| j.index.flush());
    }

    /// `(classes decoded, estimated bytes)` over all blocks. A jar another open project shares is counted by both.
    pub fn memory_estimate(&self) -> (usize, usize) {
        self.jars.iter().map(|j| j.index.memory_estimate()).fold((0, 0), |(n, b), (cn, cb)| (n + cn, b + cb))
    }
}

impl MemberIndex for JarBlocks {
    fn members_of(&self, binary_name: &str) -> Option<ClassMembers> {
        self.holder(binary_name)?.members_of(binary_name)
    }

    fn class_annotations(&self, binary_name: &str) -> Option<ClassAnnotations> {
        self.holder(binary_name)?.class_annotations(binary_name)
    }

    fn constant_value(&self, binary_name: &str, field: &str) -> Option<String> {
        self.holder(binary_name)?.constant_value(binary_name, field)
    }

    fn enum_values(&self, binary_name: &str) -> Vec<(String, Vec<String>)> {
        self.holder(binary_name).map(|h| h.enum_values(binary_name)).unwrap_or_default()
    }

    /// Present in any jar the module sees is present; absent needs every one of them to have said so, and one that cannot list
    /// its classes leaves it open.
    fn package_exists(&self, package: &str) -> Option<bool> {
        let mut all_no = true;
        for jar in self.visible() {
            match jar.package_exists(package) {
                Some(true) => return Some(true),
                Some(false) => {}
                None => all_no = false,
            }
        }
        all_no.then_some(false)
    }
}

/// The jars open in this process, by block path (which carries the jar's place and size, so a rebuilt `SNAPSHOT` is another
/// entry). Weak: a jar no project holds any more is closed, and its entry is pruned by [`forget_closed`].
fn open_jars() -> &'static Mutex<HashMap<PathBuf, Weak<OpenJar>>> {
    static OPEN: OnceLock<Mutex<HashMap<PathBuf, Weak<OpenJar>>>> = OnceLock::new();
    OPEN.get_or_init(Mutex::default)
}

/// The open jar for `block`, opening `jar` when nobody has it open yet.
///
/// The open itself happens outside the lock — reading a central directory is I/O, and a second project opening its own jars
/// must not wait behind it. Two that race for the same jar keep whichever got there first.
fn open_shared(jar: &Path, block: &Path) -> Option<Arc<OpenJar>> {
    let live = |map: &HashMap<PathBuf, Weak<OpenJar>>| map.get(block).and_then(Weak::upgrade);
    if let Some(open) = live(&open_jars().lock().unwrap_or_else(|p| p.into_inner())) {
        return Some(open);
    }
    let source = JarSource::open(jar).ok()?;
    let names = source.class_names();
    let fresh = Arc::new(OpenJar { index: JdkMemberIndex::persistent(Box::new(source), block.to_path_buf()), names });
    let mut map = open_jars().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(open) = live(&map) {
        return Some(open);
    }
    map.insert(block.to_path_buf(), Arc::downgrade(&fresh));
    Some(fresh)
}

/// Drop the entries of jars nobody holds any more.
fn forget_closed() {
    open_jars().lock().unwrap_or_else(|p| p.into_inner()).retain(|_, open| open.strong_count() > 0);
}

/// Per module, a mask over the jars that were opened (`kept` maps each to its index in the original list of `total`).
fn scope_masks(kept: &[usize], total: usize, modules: &[(String, Vec<usize>)]) -> HashMap<String, Arc<[bool]>> {
    let mut claimed = vec![false; total];
    for (_, jars) in modules {
        for &j in jars {
            if let Some(c) = claimed.get_mut(j) {
                *c = true;
            }
        }
    }
    modules
        .iter()
        .map(|(module, jars)| {
            let mut sees = vec![false; total];
            for &j in jars {
                if let Some(s) = sees.get_mut(j) {
                    *s = true;
                }
            }
            let mask: Arc<[bool]> = kept.iter().map(|&j| sees[j] || !claimed[j]).collect();
            (module.clone(), mask)
        })
        .collect()
}

/// Where the block of `jar` lives under `dir`: its place in a Maven repository when it has one, `_other` when it does not.
pub fn block_path(dir: &Path, jar: &Path) -> PathBuf {
    let size = std::fs::metadata(jar).map(|m| m.len()).unwrap_or(0);
    let stem = jar.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "jar".into());
    let parts: Vec<String> = jar.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    let folder = parts
        .iter()
        .rposition(|p| p == "repository")
        .filter(|i| i + 1 < parts.len().saturating_sub(1))
        .map(|i| parts[i + 1..parts.len() - 1].join("/"))
        .unwrap_or_else(|| "_other".into());
    dir.join(folder).join(format!("{stem}-{size}.members.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// A source that holds `class` and counts how often its bytes are read.
    struct Jar {
        class: &'static str,
        reads: Arc<AtomicUsize>,
    }

    impl ClassSource for Jar {
        fn class_bytes(&self, binary_name: &str) -> Result<Option<Vec<u8>>, String> {
            if binary_name == self.class {
                self.reads.fetch_add(1, Ordering::SeqCst);
            }
            Ok(None)
        }
        fn class_names(&self) -> Vec<String> {
            vec![self.class.to_string()]
        }
        fn origin(&self, binary_name: &str) -> Option<PathBuf> {
            (binary_name == self.class).then(|| PathBuf::from(format!("/m2/{}.jar", self.class.replace('/', "_"))))
        }
    }

    fn blocks(reads: &Arc<AtomicUsize>) -> JarBlocks {
        let dir = std::env::temp_dir().join("bennu-shared-jars-test-unused");
        JarBlocks::from_sources(vec![
            (dir.join("a.json"), Box::new(Jar { class: "a/A", reads: Arc::clone(reads) })),
            (dir.join("b.json"), Box::new(Jar { class: "b/B", reads: Arc::clone(reads) })),
        ])
    }

    #[test]
    fn the_jar_that_holds_a_class_is_the_one_asked_and_the_others_are_not_touched() {
        let reads = Arc::new(AtomicUsize::new(0));
        let b = blocks(&reads);
        assert!(b.members_of("b/B").is_none(), "the fake serves no decodable bytes");
        assert_eq!(reads.load(Ordering::SeqCst), 1);
        assert!(b.members_of("z/Z").is_none());
        assert_eq!(reads.load(Ordering::SeqCst), 1, "a class no jar holds reads nothing");
        assert_eq!(b.class_names(), vec!["a/A".to_string(), "b/B".to_string()]);
        assert_eq!(b.origin("a/A"), Some(PathBuf::from("/m2/a_A.jar")));
    }

    #[test]
    fn a_module_sees_only_its_own_jars_and_the_unclaimed_ones() {
        let reads = Arc::new(AtomicUsize::new(0));
        let mut b = blocks(&reads);
        // `core` lists jar 0; jar 1 is `web`'s.
        b.scopes = scope_masks(&[0, 1], 2, &[("core".into(), vec![0]), ("web".into(), vec![0, 1])]);
        {
            let _core = module_scope::enter(Some("core".into()));
            assert!(b.origin("b/B").is_none(), "web's library is not core's");
            assert!(b.hidden("b/B"));
            assert!(!b.hidden("a/A"));
            assert!(!b.hidden("z/Z"), "a class no jar holds is not a hidden one");
            assert_eq!(b.package_exists("b"), Some(false));
        }
        {
            let _web = module_scope::enter(Some("web".into()));
            assert!(b.origin("b/B").is_some());
            assert!(!b.hidden("b/B"));
        }
        // Outside any module — or in one the classpath does not know — everything is seen.
        assert!(b.origin("b/B").is_some());
        let _other = module_scope::enter(Some("tools".into()));
        assert!(!b.hidden("b/B"));
    }

    #[test]
    fn a_jar_no_module_claims_is_seen_by_every_module() {
        let masks = scope_masks(&[0, 1, 2], 3, &[("core".into(), vec![0])]);
        // Jar 0 is core's own; 1 and 2 nobody claims.
        assert_eq!(&*masks["core"], &[true, true, true]);
    }

    #[test]
    fn a_jar_that_failed_to_open_shifts_nothing() {
        // jar 1 could not be opened: the mask covers jars 0 and 2, by their original indices.
        let masks = scope_masks(&[0, 2], 3, &[("core".into(), vec![2]), ("web".into(), vec![0])]);
        assert_eq!(&*masks["core"], &[false, true]);
        assert_eq!(&*masks["web"], &[true, false]);
    }

    #[test]
    fn a_block_written_by_one_project_is_read_by_the_next_without_touching_the_jar() {
        let dir = std::env::temp_dir().join(format!("bennu-shared-jars-{}", std::process::id()));
        let path = dir.join("lib-1.json");
        // what a first project left behind: one decoded class
        let mut memo: std::collections::HashMap<String, Option<ClassMembers>> = std::collections::HashMap::new();
        memo.insert("a/A".to_string(), None);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, serde_json::to_vec(&memo).unwrap()).unwrap();

        let reads = Arc::new(AtomicUsize::new(0));
        let second = JarBlocks::from_sources(vec![(path, Box::new(Jar { class: "a/A", reads: Arc::clone(&reads) }))]);
        assert!(second.members_of("a/A").is_none(), "a block that holds a miss still answers");
        assert_eq!(reads.load(Ordering::SeqCst), 0, "the jar's bytes were never read");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_blocks_place_follows_the_jars_place_in_the_repository() {
        let dir = Path::new("/cache");
        let jar = Path::new("/home/u/.m2/repository/org/apache/commons/commons-lang3/3.14.0/commons-lang3-3.14.0.jar");
        assert_eq!(
            block_path(dir, jar),
            Path::new("/cache/org/apache/commons/commons-lang3/3.14.0/commons-lang3-3.14.0-0.members.json")
        );
        let loose = block_path(dir, Path::new("/work/libs/own.jar"));
        assert_eq!(loose, Path::new("/cache/_other/own-0.members.json"));
    }

    #[test]
    fn a_package_is_missing_only_when_every_jar_says_so() {
        let reads = Arc::new(AtomicUsize::new(0));
        let b = blocks(&reads);
        assert_eq!(b.package_exists("b"), Some(true), "one jar has it");
        assert_eq!(b.package_exists("q"), Some(false), "no jar has it");
    }
}
