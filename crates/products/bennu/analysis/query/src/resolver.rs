//! [`IndexResolver`] — the [`bennu_java`] [`TypeResolver`] backed by the persisted
//! project index (source types) + a JDK member index (bytecode types).
//!
//! This is the boundary the design flagged: `bennu-classpath` produces its OWN
//! `ClassMembers`/`Member`/`TypeRef` (the bytecode-decoded seam), and `bennu-java`
//! consumes ITS OWN `ClassMembers` (the resolver seam) — same *shape*, distinct
//! *types*. The resolver converts one into the other in [`convert_members`].
//!
//! Resolution order for `members_of(binary)`:
//!   1. the project index (a `.java`-declared type, `members_json` off the record) —
//!      mutable, patched per file;
//!   2. the JDK member index (rt.jar / jimage) — immutable, resolved live.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::dep_record;
use crate::module_graph::ModuleGraph;
use crate::module_scope;
use crate::rank::ProjectUsage;
use bennu_classpath::prelude::MemberIndex as CpMemberIndex;
use bennu_index::prelude::{PersistedIndex, Symbol, SymbolKind};
use bennu_java::prelude::{
    Annotation as JAnnotation, ClassFlags as JClassFlags, ClassMembers as JClassMembers, Import,
    Member as JMember, MemberKind as JMemberKind, TypeRef as JTypeRef, TypeResolver,
    Visibility as JVisibility,
};

/// A [`TypeResolver`] composing the persisted project index and a JDK `MemberIndex`,
/// with an **in-memory overlay** for files edited since the last full build. The overlay
/// is consulted before the persisted mmap so a keystroke's fresh members are visible to
/// completion without re-persisting the (memory-mapped) index files.
pub struct IndexResolver<M: CpMemberIndex> {
    project: PersistedIndex,
    jdk: M,
    /// Simple-name → binary-name hints (the project's own types + the `java.lang` names in
    /// [`COMMON_SIMPLE`]), so `resolve_simple_name` works even without an explicit import.
    ///
    /// A name in here can never be reported as unresolved, so nothing that genuinely needs an
    /// import belongs in it — see [`COMMON_SIMPLE`].
    simple_hints: HashMap<String, String>,
    /// The in-memory patch overlay for files edited since the last full build
    /// (interior-mutable so a patch mutates the live, `Arc`-shared provider in place).
    overlay: RwLock<Overlay>,
    /// Memoized `members_of` results (incl. negative — `None` — hits). The reference-index
    /// walk resolves the same types (`String`, `List`, project base classes, …) tens of
    /// thousands of times; without this each call re-parses the members JSON or re-reads the
    /// class bytecode, which made the walk take many minutes on a large project. Cleared when
    /// the overlay changes ([`apply_file_patch`](Self::apply_file_patch)), since an edit can
    /// change a type's members.
    members_cache: RwLock<HashMap<String, Option<Arc<JClassMembers>>>>,
    /// For a classpath that scopes its dependencies by module: binary name → the dependency jar the
    /// memoized (module-free) answer came from, `None` for one every module sees. The memo above is
    /// shared by every module, so a module that does not see that jar must not be handed its answer
    /// — see [`Self::gate`]. Never cleared: the jars of a resolver do not change.
    dep_jars: RwLock<HashMap<String, Option<usize>>>,
    /// Which modules of the build a module's sources may use the types of — see [`ModuleGraph`].
    /// `None` (no build graph) leaves every project type visible from everywhere.
    modules: RwLock<Option<Arc<ModuleGraph>>>,
    /// Project binary name → the module that declares it, as [`module_scope`] names modules.
    /// Dropped for the types a patch touches.
    type_modules: RwLock<HashMap<String, Option<Arc<str>>>>,
    /// Directory → module, for [`Self::type_modules`].
    module_dirs: bennu_index::prelude::ModuleCache,
    /// When set, `members_of` resolves ONLY project types — it never decodes JDK / library
    /// bytecode. Used by the reference / semantic engine: a use site on a JDK member is never
    /// queried by find-usages / rename (you can't rename it), so decoding the JDK for it is
    /// pure waste that made the whole reference walk crawl. The provider (completion) keeps
    /// full JDK resolution (a separate resolver instance).
    project_only: bool,
    /// Whether the project declares any type in more than one module, so that some records are
    /// filed under per-module alias keys. Read once at construction: when it is `false` (nearly
    /// always) [`scoped_key`](Self::scoped_key) is a branch and nothing more.
    module_aliases: bool,
    /// What the project does with its members, counted while the index was built — completion's
    /// ranking asks it. Interior-mutable because the resolver is shared behind an `Arc` the moment
    /// it is built, while the census falls out of the index build a step later.
    usage: RwLock<Option<Arc<dyn ProjectUsage>>>,
}

impl<M: CpMemberIndex> IndexResolver<M> {
    /// Install the project's usage census — see [`ProjectUsage`]. Replaces any previous one.
    pub fn set_project_usage(&self, usage: Arc<dyn ProjectUsage>) {
        match self.usage.write() {
            Ok(mut slot) => *slot = Some(usage),
            Err(poisoned) => *poisoned.into_inner() = Some(usage),
        }
    }

    /// Builder-style [`set_project_usage`](Self::set_project_usage), for a resolver not yet shared.
    pub fn with_project_usage(self, usage: Arc<dyn ProjectUsage>) -> Self {
        self.set_project_usage(usage);
        self
    }

    /// The project's usage census, when one was installed. `None` ranks exactly as the signal being
    /// switched off does.
    pub fn project_usage(&self) -> Option<Arc<dyn ProjectUsage>> {
        match self.usage.read() {
            Ok(slot) => slot.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// The key `binary`'s project record is filed under **for the module being resolved in** — its
    /// own copy's alias when two modules both declare `binary` and a module is in scope
    /// ([`module_scope`]), else `binary` itself.
    ///
    /// Only the project's own record lookups go through this. The simple-name map, the JDK and the
    /// overlay keep their plain keys: a simple name resolves to the same binary in either module,
    /// and it is the *members* behind that binary that differ.
    fn scoped_key<'a>(&self, binary: &'a str) -> Cow<'a, str> {
        if !self.module_aliases {
            return Cow::Borrowed(binary);
        }
        module_scope::with_current(|module| match module {
            Some(module) => {
                let alias = bennu_index::prelude::module_alias_key(module, binary);
                if self.project.contains(&alias) { Cow::Owned(alias) } else { Cow::Borrowed(binary) }
            }
            None => Cow::Borrowed(binary),
        })
    }

    /// How many types the `members_of` memo holds, for the process monitor.
    ///
    /// **Counted, not sized.** The entries are the Java model's `ClassMembers`, a nested structure
    /// of its own, and sizing it would mean walking every member of every type each time somebody
    /// opens the breakdown. The count is what moves when this cache is the problem.
    pub fn cached_members(&self) -> usize {
        self.members_cache.read().map_or(0, |cache| cache.len())
    }
}

/// The edited-file overlay: a binary→members-JSON lookup for the resolver, plus a
/// simple→binary hint map, plus a per-file record of what each file contributed (so a
/// re-patch of the same file drops that file's stale entries — rename/remove correctness).
#[derive(Default, Clone)]
struct Overlay {
    /// binary-name → resolved members JSON. `Some` overrides the persisted record; an
    /// absent key falls through to the mmap.
    members: HashMap<String, String>,
    /// simple-name → binary-name for edited-file types (a renamed/added type).
    simple: HashMap<String, String>,
    /// file key → the (binary, simple) names that file currently contributes, so the next
    /// patch of the same file drops exactly its prior overlay entries.
    by_file: HashMap<String, Vec<(String, String)>>,
    /// Project types that no longer exist — deleted, or renamed / moved away — although the
    /// persisted index (memory-mapped until the next full build) still has their records. Checked
    /// before every fall-back to it, so a deleted `Foo` stops resolving, completing and counting as
    /// a project type the moment it goes, rather than at the next rebuild. A type written again (an
    /// undo, a restore) leaves this set when its file is patched.
    removed: std::collections::HashSet<String>,
}

impl<M: CpMemberIndex> IndexResolver<M> {
    /// Build the resolver over a persisted project index + a JDK member index.
    pub fn new(project: PersistedIndex, jdk: M) -> Self {
        let mut simple_hints = HashMap::new();
        for (s, b) in COMMON_SIMPLE {
            simple_hints.insert((*s).to_string(), (*b).to_string());
        }
        let module_aliases = project.has_module_aliases();
        Self {
            project,
            jdk,
            simple_hints,
            overlay: RwLock::new(Overlay::default()),
            members_cache: RwLock::new(HashMap::new()),
            dep_jars: RwLock::new(HashMap::new()),
            modules: RwLock::new(None),
            type_modules: RwLock::new(HashMap::new()),
            module_dirs: bennu_index::prelude::ModuleCache::default(),
            project_only: false,
            module_aliases,
            usage: RwLock::new(None),
        }
    }

    /// Restrict this resolver to PROJECT types only — `members_of` returns `None` for a JDK /
    /// library type instead of decoding its bytecode. For the reference / semantic engine, where
    /// resolving JDK receivers is wasted work (their edges are never queried). The provider
    /// (completion) does NOT call this, so it keeps full JDK resolution.
    pub fn project_only(mut self) -> Self {
        self.project_only = true;
        self
    }

    /// Seed a simple→binary hint (e.g. the project's own declared types).
    pub fn add_simple_hint(&mut self, simple: &str, binary: &str) {
        self.simple_hints
            .insert(simple.to_string(), binary.to_string());
    }

    /// The persisted project index (for the completion query's prefix search).
    pub fn project(&self) -> &PersistedIndex {
        &self.project
    }

    /// The JDK member index (e.g. to flush its persistent memo at a checkpoint).
    pub fn jdk_index(&self) -> &M {
        &self.jdk
    }

    /// Every project member (`Method` / `Field`) symbol in the persisted index, deduped
    /// by symbol id (a member is reachable under one fst key, but this stays robust to a
    /// future alias). For the index inspector's members list — a read-only enumeration of
    /// the already-built index, no source re-parse. The overlay (unsaved edits) is NOT
    /// consulted: the inspector reflects the last full build, like the symbol counts.
    pub fn member_symbols(&self) -> Vec<Symbol> {
        let mut seen = std::collections::HashSet::new();
        self.project
            .prefix("")
            .into_iter()
            .filter(|s| matches!(s.kind, SymbolKind::Method | SymbolKind::Field))
            .filter(|s| seen.insert(s.id))
            .collect()
    }

    /// The project-only resolved members-JSON for `binary` (an edited-file overlay override wins,
    /// else the persisted project record). `None` when `binary` isn't a PROJECT type — the JDK /
    /// library bytecode is **never** consulted here. This is the mutable surface the diagnostic
    /// cache fingerprints: two validations of a file agree iff this string is unchanged for every
    /// project type the file read.
    fn project_members_json(&self, binary: &str) -> Option<String> {
        if self.hides_project_type(binary) {
            return None;
        }
        {
            let ov = self.overlay.read().unwrap_or_else(|p| p.into_inner());
            if let Some(json) = ov.members.get(binary) {
                return Some(json.clone());
            }
            if ov.removed.contains(binary) {
                return None;
            }
        }
        let sym = self.project.get(&self.scoped_key(binary))?;
        (!sym.members_json.is_empty()).then_some(sym.members_json)
    }

    /// A stable hash of `binary`'s project members-JSON, or `None` when it isn't a project type —
    /// the per-dependency fingerprint the diagnostic cache stores and re-checks. Mirrors exactly
    /// the project branch of [`members_of`](TypeResolver::members_of) (overlay → persisted, no
    /// JDK), so a recorded dependency and its freshness check read the same source of truth.
    pub fn dep_signature(&self, binary: &str) -> Option<u64> {
        self.project_members_json(binary)
            .map(|j| dep_record::fnv1a(j.as_bytes()))
    }

    /// The project binary a bare `simple` name resolves to (an overlay-added type wins, else a
    /// persisted project type of that simple name). `None` when no PROJECT type has that simple
    /// name. Mirrors the project branch of
    /// [`resolve_simple_name`](TypeResolver::resolve_simple_name) (minus imports / JDK), so a
    /// recorded "simple hit" and its freshness check agree by construction.
    pub fn project_simple(&self, simple: &str) -> Option<String> {
        let edited = self.overlay.read().unwrap_or_else(|p| p.into_inner()).simple.get(simple).cloned();
        if let Some(binary) = edited {
            return (!self.hides_project_type(&binary)).then_some(binary);
        }
        let sym = self.project.get(simple)?;
        // Types only — see `is_type_symbol`. And not one that has since gone, nor one of a module
        // the asking module does not depend on.
        (is_type_symbol(&sym) && !sym.fqn.is_empty() && !self.is_retired(&sym.fqn) && !self.hides_project_type(&sym.fqn))
            .then_some(sym.fqn)
    }

    /// Install the build's module graph — see [`ModuleGraph`]. `None` makes every project type
    /// visible from every module again.
    pub fn set_module_graph(&self, graph: Option<Arc<ModuleGraph>>) {
        *self.modules.write().unwrap_or_else(|p| p.into_inner()) = graph.filter(|g| !g.is_empty());
        self.members_cache.write().unwrap_or_else(|p| p.into_inner()).clear();
    }

    /// Whether `binary` is a project type declared in a module the module being resolved in does
    /// not depend on — a class of `web`, asked from `core`. `false` without a module graph, outside
    /// a module, and for anything that is not a project type.
    pub fn hides_project_type(&self, binary: &str) -> bool {
        let Some(graph) = self.modules.read().unwrap_or_else(|p| p.into_inner()).clone() else { return false };
        module_scope::with_current(|here| {
            let Some(here) = here else { return false };
            match self.declaring_module(binary) {
                Some(there) => !graph.allows(here, &there),
                None => false,
            }
        })
    }

    /// The module that declares project type `binary`: the module of the file it is in.
    fn declaring_module(&self, binary: &str) -> Option<Arc<str>> {
        if let Some(known) = self.type_modules.read().unwrap_or_else(|p| p.into_inner()).get(binary) {
            return known.clone();
        }
        let edited = {
            let ov = self.overlay.read().unwrap_or_else(|p| p.into_inner());
            ov.by_file.iter().find(|(_, types)| types.iter().any(|(b, _)| b == binary)).map(|(file, _)| file.clone())
        };
        let file = edited.or_else(|| self.project.get(binary).map(|s| s.loc_file).filter(|f| !f.is_empty()));
        let module: Option<Arc<str>> =
            file.and_then(|f| self.module_dirs.module_of(std::path::Path::new(&f))).map(Arc::from);
        self.type_modules.write().unwrap_or_else(|p| p.into_inner()).insert(binary.to_string(), module.clone());
        module
    }

    /// `binary` as declared by a module the asking module may use, when one of them has its own copy
    /// (two modules declaring the same type) — the answer [`Self::hides_project_type`] took away.
    fn visible_copy(&self, binary: &str) -> Option<Arc<JClassMembers>> {
        if !self.module_aliases {
            return None;
        }
        let graph = self.modules.read().unwrap_or_else(|p| p.into_inner()).clone()?;
        let here = module_scope::with_current(|m| m.map(str::to_string))?;
        let module = graph
            .visible_from(&here)
            .into_iter()
            .find(|m| self.project.contains(&bennu_index::prelude::module_alias_key(m, binary)))?
            .to_string();
        let _there = module_scope::enter(Some(module));
        self.compute_members(binary).map(|m| self.with_delegates(binary, m)).map(Arc::new)
    }

    /// Whether `key` names a PROJECT type — as a binary name OR a simple name. The diagnostic
    /// cache's negative-dependency check: a recorded miss on `key` stays valid only while this is
    /// `false` (a project type appearing under that name invalidates the cached file).
    ///
    /// **Both spellings of a nested type are accepted.** The index stores what the source says —
    /// `p/Outer/Inner` — while the JVM writes `p/Outer$Inner`, and a binary that came back from
    /// bytecode carries the `$`. Once a project has been compiled, its own classes are on its own
    /// classpath, so a nested type of the project resolves under the JVM spelling; answering
    /// "not mine" there is how go-to came to open a decompiled stub of the user's own record.
    ///
    /// The exact spelling is tried first, so a top-level class genuinely named `A$B` still wins
    /// over a nested reading of it, and the `$` retry only ever turns a miss into a hit.
    pub fn project_contains(&self, key: &str) -> bool {
        if self.dep_signature(key).is_some() || self.project_simple(key).is_some() {
            return true;
        }
        // An ANONYMOUS class is a project type exactly when the type it is written inside is. Its
        // own key carries no signature of its own — it is filed under an ordinal javac assigns
        // (`p/Outer/1`), which nothing looks up — so asking for it directly always answered "not a
        // project type", and every reference the walk attributed to an anonymous body was dropped.
        // A Java identifier is never all digits, so the last segment settles it with no ambiguity.
        if let Some((outer, last)) = key.rsplit_once('/') {
            if !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit()) {
                return self.project_contains(outer);
            }
        }
        if !key.contains('$') {
            return false;
        }
        let nested = key.replace('$', "/");
        self.dep_signature(&nested).is_some() || self.project_simple(&nested).is_some()
    }

    /// Apply one edited `file`'s freshly-extracted [`Symbol`] records to the in-memory
    /// overlay — **no disk write**. The overlay shadows the persisted mmap so completion
    /// on the edited file reflects the edit immediately, while the (memory-mapped)
    /// `symbols.blob` / `names.fst` are left untouched until the next full build (which
    /// swaps in a brand-new provider and clears the overlay).
    ///
    /// The file's PRIOR overlay entries (tracked internally, keyed by `file`) are dropped
    /// first, so a renamed/removed type doesn't leave a stale entry. An empty `records`
    /// (a deleted / cleared file) just drops the file's prior overlay.
    pub fn apply_file_patch(&self, file: &str, records: &[Symbol]) {
        // The set of binary names whose members this edit can change — the file's PREVIOUS types
        // (renamed / removed / body-changed) plus its NEW types. Editing THIS file can't change any
        // OTHER type's members (`members_of` returns a type's OWN declared members + its superclass
        // NAME, never another type's contents), so ONLY these entries are stale.
        let mut touched: Vec<String> = Vec::new();
        {
            let mut ov = self.overlay.write().unwrap_or_else(|p| p.into_inner());
            // Drop this file's previous contributions (rename/remove correctness).
            if let Some(prev) = ov.by_file.remove(file) {
                for (binary, simple) in prev {
                    touched.push(binary.clone());
                    ov.members.remove(&binary);
                    // Only clear the simple hint if it still points at this file's type.
                    if ov.simple.get(&simple).map(String::as_str) == Some(binary.as_str()) {
                        ov.simple.remove(&simple);
                    }
                }
            }
            // Add the fresh type records (only Class symbols carry members_json).
            let mut contributed = Vec::new();
            for sym in records {
                if sym.members_json.is_empty() {
                    continue;
                }
                touched.push(sym.fqn.clone());
                ov.removed.remove(&sym.fqn);
                ov.members.insert(sym.fqn.clone(), sym.members_json.clone());
                if !sym.simple_name.is_empty() {
                    ov.simple.insert(sym.simple_name.clone(), sym.fqn.clone());
                }
                contributed.push((sym.fqn.clone(), sym.simple_name.clone()));
            }
            if !contributed.is_empty() {
                ov.by_file.insert(file.to_string(), contributed);
            }
        } // release the overlay lock before touching the memo (never hold both at once)
          // SCOPED memo invalidation: drop only the edited file's own types (positive AND negative
          // entries), keeping every JDK, dependency and other-project-file resolution warm. This is
          // what stops a Ctrl+click / completion right after a keystroke from re-decoding the world —
          // the previous behaviour cleared the ENTIRE memo on every debounced patch.
        if !touched.is_empty() {
            {
                let mut modules = self.type_modules.write().unwrap_or_else(|p| p.into_inner());
                for binary in &touched {
                    modules.remove(binary);
                }
            }
            let mut cache = self
                .members_cache
                .write()
                .unwrap_or_else(|p| p.into_inner());
            for binary in &touched {
                cache.remove(binary);
            }
            // An edit's overlay entry is filed under the plain binary and wins over every module's
            // copy, so each module's memoized answer for a touched type is stale too.
            if self.module_aliases {
                cache.retain(|key, _| {
                    !touched.iter().any(|binary| {
                        key.starts_with(bennu_index::prelude::ALIAS_MARK) && key.ends_with(binary.as_str())
                    })
                });
            }
            // A type whose members are folded in from another (Lombok's `@Delegate`) is stale when
            // that other one changes, and nothing records which it reads: such entries are few, so
            // they go whenever anything is patched. Recognised by the annotation, not by
            // `has_hidden_members` — a complete expansion clears that flag on what it caches.
            cache.retain(|_, entry| {
                !entry.as_ref().is_some_and(|cm| {
                    cm.fields.iter().chain(cm.methods.iter()).any(|m| m.annotations.iter().any(|a| a.name == "Delegate"))
                })
            });
        }
    }

    /// Whether `binary` is a project type that has gone since the persisted index was written.
    fn is_retired(&self, binary: &str) -> bool {
        let ov = self.overlay.read().unwrap_or_else(|p| p.into_inner());
        !ov.removed.is_empty() && ov.removed.contains(binary)
    }

    /// Mark project types as gone — a class deleted, or renamed / moved to another name — so the
    /// persisted index (which still holds them until the next full build) stops answering for them:
    /// no members, no simple-name hit, not a project type. Binary names (`p/Foo`). A type that comes
    /// back is un-retired by the patch that brings it.
    pub fn retire_types(&self, binaries: &[String]) {
        if binaries.is_empty() {
            return;
        }
        {
            let mut ov = self.overlay.write().unwrap_or_else(|p| p.into_inner());
            for binary in binaries {
                // Still declared by an edited file (a type moved between two files of one batch):
                // not gone.
                if ov.members.contains_key(binary) {
                    continue;
                }
                ov.removed.insert(binary.clone());
                ov.simple.retain(|_, b| b != binary);
            }
        }
        let mut cache = self.members_cache.write().unwrap_or_else(|p| p.into_inner());
        for binary in binaries {
            cache.remove(binary);
        }
    }

    /// Take over `other`'s edits — its overlay of patched files and retired types — for a resolver
    /// built to REPLACE it (the dependency tier landing): built from the persisted index, a new
    /// resolver knows the project as it was at the last full build, and everything typed meanwhile
    /// would silently revert until each file was edited again.
    pub fn adopt_overlay_from<N: CpMemberIndex>(&self, other: &IndexResolver<N>) {
        let theirs = other.overlay.read().unwrap_or_else(|p| p.into_inner()).clone();
        *self.overlay.write().unwrap_or_else(|p| p.into_inner()) = theirs;
        self.members_cache.write().unwrap_or_else(|p| p.into_inner()).clear();
    }
}

impl<M: CpMemberIndex> IndexResolver<M> {
    /// Resolve a type's members from the overlay → persisted project index → JDK bytecode,
    /// WITHOUT the memo cache. The uncached core [`members_of`](TypeResolver::members_of)
    /// wraps for hot re-resolution of the same types.
    fn compute_members(&self, binary_name: &str) -> Option<JClassMembers> {
        // 0) in-memory overlay for a file edited since the last full build — wins over
        //    the persisted mmap so a keystroke's fresh members are visible without a
        //    re-persist of the memory-mapped index files.
        {
            let ov = self.overlay.read().unwrap_or_else(|p| p.into_inner());
            if let Some(json) = ov.members.get(binary_name) {
                if let Ok(cm) = serde_json::from_str::<JClassMembers>(json) {
                    return Some(cm);
                }
            }
        }
        // 1) project source type — its resolved members are baked into the record.
        //
        // Not under a bare capital letter (`A`, `D`): the project table also answers a SIMPLE name, so
        // a type variable written like that was handed the members of whichever nested `A` some file
        // declares — and a call on it judged against that class. Silence beats a wrong class.
        let type_variable_shaped = binary_name.len() == 1 && binary_name.bytes().all(|b| b.is_ascii_uppercase());
        let retired = self.is_retired(binary_name);
        if let Some(sym) = self.project.get(&self.scoped_key(binary_name)).filter(|_| !type_variable_shaped && !retired) {
            if !sym.members_json.is_empty() {
                if let Ok(mut cm) = serde_json::from_str::<JClassMembers>(&sym.members_json) {
                    // Every reference type ultimately extends `java.lang.Object`. A project class
                    // written WITHOUT an explicit `extends` has no recorded superclass, so the member
                    // walk would miss Object's base methods (`getClass`/`equals`/`hashCode`/`toString`/
                    // `wait`/`notify`/…) — flagging `x.getClass()` as unresolved — and cast/assignability
                    // checks would judge the type "unrelated" to Object. Synthesize the implicit
                    // superclass the source omitted (interfaces have none; an enum/record carries its
                    // own root). Only when unset, and never for Object itself.
                    // Only for the full resolver (validation/completion): the project-only reference/
                    // semantic engine never resolves JDK types, so a synthesized Object ancestor would
                    // just be an unresolvable link on every walk — leave its hierarchy as declared.
                    if !self.project_only
                        && cm.superclass.is_none()
                        && binary_name != "java/lang/Object"
                    {
                        // Mirror the bytecode convention: in a `.class` the `super_class` of a plain
                        // class, an interface, AND an annotation is `java/lang/Object`; an enum's is
                        // `java/lang/Enum`, a record's is `java/lang/Record`. (An interface reference
                        // can legally call Object's public methods — JLS §9.2.)
                        cm.superclass = Some(JTypeRef::simple(if cm.flags.is_enum {
                            "java/lang/Enum"
                        } else if cm.flags.is_record {
                            "java/lang/Record"
                        } else {
                            "java/lang/Object"
                        }));
                    }
                    return Some(cm);
                }
            }
        }
        // 2) JDK bytecode type (converted from the classpath seam) — skipped entirely for a
        //    project-only resolver (the reference/semantic engine), which never needs it.
        if self.project_only {
            return None;
        }
        // Read as no module would: this answer is memoized for all of them, and what one module may
        // not see is taken out on the way back (`gate`).
        let _anywhere = module_scope::enter(None);
        self.classpath_members(binary_name)
    }

    /// A JDK or dependency type's members, as the module scope currently in effect sees them.
    fn classpath_members(&self, binary_name: &str) -> Option<JClassMembers> {
        if let Some(cp) = self.jdk.members_of(binary_name) {
            return Some(convert_members(&cp));
        }
        // A nested type is stored `$`-joined in bytecode (`pkg/Outer$Inner`), but the project-side
        // name resolvers join every segment with `/` (`pkg/Outer/Inner`) — so a project class that
        // `extends`/`implements` a JDK/dependency NESTED type resolves its supertype to a `/`-form
        // that misses here, `members_of` returns None, and that single miss poisons `complete` for
        // the whole hierarchy walk (→ `unknown method`/arity checks silently give up on every class
        // on that base). Retry the bytecode `$`-form so the nested supertype resolves.
        if let Some(alt) = nested_bytecode_name(binary_name) {
            if let Some(cp) = self.jdk.members_of(&alt) {
                return Some(convert_members(&cp));
            }
        }
        None
    }
}

/// The bytecode nesting form of a `/`-joined binary: keep the lowercase package prefix `/`-joined
/// and `$`-join the type segments (the first Uppercase segment onward, Java naming convention).
/// `pkg/Outer/Inner` → `Some("pkg/Outer$Inner")`. `None` when there's no nesting to fix (fewer than
/// two type segments) — the caller then keeps the original miss. Only consulted on a miss, so a
/// wrong guess (e.g. an Uppercase package segment) just yields another miss, never a bad resolve.
fn nested_bytecode_name(binary: &str) -> Option<String> {
    let segs: Vec<&str> = binary.split('/').collect();
    let first_type = segs
        .iter()
        .position(|s| s.chars().next().is_some_and(|c| c.is_uppercase()))?;
    if segs.len() - first_type < 2 {
        return None; // at most one type segment → nothing nested to re-join
    }
    let types = segs[first_type..].join("$");
    if first_type == 0 {
        Some(types)
    } else {
        Some(format!("{}/{}", segs[..first_type].join("/"), types))
    }
}

thread_local! {
    /// The types whose `@Delegate`s are being expanded on this thread, so a class that delegates to
    /// itself (or two that delegate to each other) ends instead of asking for each other forever.
    static EXPANDING: std::cell::RefCell<std::collections::HashSet<String>> = Default::default();
}

impl<M: CpMemberIndex> IndexResolver<M> {
    /// `members` with the methods its Lombok `@Delegate`s forward added — see
    /// [`bennu_java::prelude::expand_delegates`]. Done here, once per type per memo, because it asks
    /// the resolver about OTHER types, which cannot be answered while the index is being built.
    fn with_delegates(&self, binary_name: &str, members: JClassMembers) -> JClassMembers {
        if !members.flags.has_hidden_members {
            return members;
        }
        let entered = EXPANDING.with(|s| s.borrow_mut().insert(binary_name.to_string()));
        if !entered {
            return members;
        }
        let expanded = bennu_java::prelude::expand_delegates(self, &members);
        EXPANDING.with(|s| s.borrow_mut().remove(binary_name));
        expanded.unwrap_or(members)
    }

    /// The name the **bytecode** holds for a type the name resolvers spelled with slashes.
    ///
    /// The two halves of the product spell a nested type differently, and both are right where they
    /// live: the project index files `pkg/Outer/Inner` (it is a path into a source tree), a class
    /// file is `pkg/Outer$Inner` (JVMS §4.2.1). [`members_of`] papers over the difference by
    /// retrying the `$` form on a miss, which is enough for *reading members* and not enough for
    /// anything that hands the name onward — a jar's central directory, a `package` line written
    /// into a decompiled view, a Maven lookup. Those get a name nothing has, and say so.
    ///
    /// So the same rule is available as an answer rather than only as a retry. It only ever renames
    /// a type the classpath **confirms** under the `$` form: an unrecognised name comes back exactly
    /// as it went in, and a project type is never touched, because `pkg/Outer/Inner` is the spelling
    /// the project index itself uses.
    ///
    /// [`members_of`]: TypeResolver::members_of
    pub fn bytecode_name(&self, binary_name: &str) -> String {
        if self.project_contains(binary_name) || self.project_only {
            return binary_name.to_string();
        }
        if self.jdk.members_of(binary_name).is_some() {
            return binary_name.to_string();
        }
        match nested_bytecode_name(binary_name) {
            Some(alt) if self.jdk.members_of(&alt).is_some() => alt,
            _ => binary_name.to_string(),
        }
    }

    /// The memoized answer for `binary_name`, as the module being resolved in may see it.
    ///
    /// The memo holds what the whole classpath says, shared by every module. When that answer came
    /// out of a dependency jar this module does not depend on, the module is asked again on its own
    /// terms — which finds its own version of the library when it has one, and nothing when it has
    /// none. Rare, so not memoized; the jar's own block remembers the decode either way.
    fn gate(&self, binary_name: &str, found: Option<Arc<JClassMembers>>) -> Option<Arc<JClassMembers>> {
        if found.is_none() || self.project_only {
            return found;
        }
        // A project type of a module this one does not depend on — unless a module it does depend on
        // declares its own copy.
        if self.hides_project_type(binary_name) {
            return self.visible_copy(binary_name);
        }
        if !self.jdk.module_scoped() {
            return found;
        }
        let jar = self.dep_jar(binary_name);
        match jar {
            Some(jar) if !self.jdk.sees_jar(jar) => self
                .classpath_members(binary_name)
                .map(|m| self.with_delegates(binary_name, m))
                .map(Arc::new),
            _ => found,
        }
    }

    /// The dependency jar the module-free answer for `binary_name` comes from — see `dep_jars`.
    fn dep_jar(&self, binary_name: &str) -> Option<usize> {
        if let Some(known) = self.dep_jars.read().unwrap_or_else(|p| p.into_inner()).get(binary_name) {
            return *known;
        }
        let jar = if self.project_contains(binary_name) {
            None
        } else {
            let _anywhere = module_scope::enter(None);
            self.jdk
                .gating_jar(binary_name)
                .or_else(|| nested_bytecode_name(binary_name).and_then(|alt| self.jdk.gating_jar(&alt)))
        };
        self.dep_jars.write().unwrap_or_else(|p| p.into_inner()).insert(binary_name.to_string(), jar);
        jar
    }
}

impl<M: CpMemberIndex> TypeResolver for IndexResolver<M> {
    fn members_of(&self, binary_name: &str) -> Option<Arc<JClassMembers>> {
        // Record this file's dependency on the project type `binary_name` when a validation
        // recording scope is active — present → its members hash, absent → a negative dep. Done
        // here (not in `compute_members`) so a memo hit still records the dependency, and gated by
        // the cheap `recording()` flag so it's a no-op on the (hot) reference-walk path.
        if dep_record::recording() {
            dep_record::note_type(binary_name, self.dep_signature(binary_name));
        }
        // Memo hit (incl. a cached negative) — skips the JSON parse / bytecode read AND the
        // deep clone: on a hit we hand back a clone of the shared `Arc` (a refcount bump),
        // not a copy of every method/field. This is what makes the reference walk tractable.
        // Memoized under the SCOPED key: the same binary read from two modules is two different
        // answers, and one memo slot would hand the first module's members to the second.
        let key = self.scoped_key(binary_name);
        let hit = self.members_cache.read().unwrap_or_else(|p| p.into_inner()).get(&*key).cloned();
        let found = match hit {
            Some(hit) => hit,
            None => {
                // Miss — resolve once, then memoize (the walk re-asks for the same types constantly).
                let computed =
                    self.compute_members(binary_name).map(|m| self.with_delegates(binary_name, m)).map(Arc::new);
                self.members_cache
                    .write()
                    .unwrap_or_else(|p| p.into_inner())
                    .insert(key.into_owned(), computed.clone());
                computed
            }
        };
        self.gate(binary_name, found)
    }

    fn is_project_type(&self, binary_name: &str) -> bool {
        // The project source index knows its own declared types; anything else is JDK/dependency
        // bytecode, whose visibility we deliberately don't police (see the trait doc).
        self.project_contains(binary_name)
    }

    fn class_annotations(&self, binary_name: &str) -> Vec<JAnnotation> {
        // A PROJECT annotation type carries its own annotations beside its members, under their own
        // key (the index writer's `type_annotations`). Any other project type has none recorded,
        // which reads as "not known" — the same as a type that does not resolve.
        let project = self
            .project_members_json(binary_name)
            .or_else(|| binary_name.contains('$').then(|| self.project_members_json(&binary_name.replace('$', "/"))).flatten());
        if let Some(json) = project {
            return serde_json::from_str::<serde_json::Value>(&json)
                .ok()
                .and_then(|mut v| v.get_mut("type_annotations").map(serde_json::Value::take))
                .and_then(|a| serde_json::from_value::<Vec<JAnnotation>>(a).ok())
                .unwrap_or_default();
        }
        let Some(found) = self.jdk.class_annotations(binary_name) else { return Vec::new() };
        found.class.iter().map(convert_annotation).collect()
    }

    fn constant_value(&self, owner: &str, field: &str) -> Option<String> {
        // A project type's constant is its initializer, read from the source by the caller; and a
        // project-only resolver has no class files to read at all.
        if self.project_only || self.project_contains(owner) {
            return None;
        }
        self.jdk.constant_value(owner, field).or_else(|| {
            nested_bytecode_name(owner).and_then(|alt| self.jdk.constant_value(&alt, field))
        })
    }

    fn enum_values(&self, owner: &str) -> Vec<(String, Vec<String>)> {
        // a project enum's values are its source's, read by the caller
        if self.project_only || self.project_contains(owner) {
            return Vec::new();
        }
        let found = self.jdk.enum_values(owner);
        if !found.is_empty() {
            return found;
        }
        nested_bytecode_name(owner).map(|alt| self.jdk.enum_values(&alt)).unwrap_or_default()
    }

    fn nested_types(&self, binary_name: &str) -> Vec<String> {
        // The index files every declared type under its BINARY name, so a nested type of `p/Outer`
        // is literally the key `p/Outer/Inner` — a prefix scan on the fst, which costs the matches
        // and nothing else. Only the PROJECT tier answers: the bytecode reader does not decode the
        // `InnerClasses` attribute, so a library type reports none, which the seam's contract reads
        // as "not read" rather than "has none".
        let prefix = format!("{binary_name}/");
        let mut out: Vec<String> = self
            .project
            .prefix(&prefix)
            .into_iter()
            .filter(is_type_symbol)
            .map(|s| s.fqn)
            .filter(|fqn| {
                // DIRECTLY inside: one more segment, not a whole subtree. And never an anonymous
                // class, whose name is the ordinal javac assigns it — offering `1` in a completion
                // popup is offering something nobody can type.
                let Some(tail) = fqn.strip_prefix(&prefix) else { return false };
                !tail.is_empty()
                    && !tail.contains('/')
                    && !tail.bytes().all(|b| b.is_ascii_digit())
            })
            .collect();
        out.sort();
        out.dedup();
        out
    }

    fn package_exists(&self, package: &str) -> Option<bool> {
        let package = package.trim_matches('/');
        if package.is_empty() {
            return None;
        }
        let prefix = format!("{package}/");
        // Only the types the asking module may use count: a package that lives in a module it does
        // not depend on is, for it, a package that does not exist.
        let edited: Vec<String> = {
            let ov = self.overlay.read().unwrap_or_else(|p| p.into_inner());
            ov.members.keys().filter(|binary| binary.starts_with(&prefix)).cloned().collect()
        };
        if edited.iter().any(|binary| !self.hides_project_type(binary)) {
            return Some(true);
        }
        if self
            .project
            .prefix(&prefix)
            .iter()
            .any(|s| is_type_symbol(s) && !self.is_retired(&s.fqn) && !self.hides_project_type(&s.fqn))
        {
            return Some(true);
        }
        // The project index is not the classpath: a project-only resolver never sees the JDK, so
        // it cannot say that anything is missing.
        if self.project_only {
            return None;
        }
        self.jdk.package_exists(package)
    }

    fn resolve_simple_name(&self, name: &str, imports: &[Import]) -> Option<String> {
        use bennu_java::prelude::ScopeKind;
        // Every way the FILE can bring `name` into scope, in Java's precedence — the workspace's
        // one statement of that rule (`bennu_java::prelude::scope_candidates`), where this used to
        // walk the import list three times in three slightly different ways. Minus the file's own
        // package: this seam is not told it, so that tier belongs to the caller (`FileScope`,
        // `bind_simple_name`), and the project-wide map below stands in for it when nobody asked.
        let candidates: Vec<_> = bennu_java::prelude::scope_candidates(name, None, imports)
            .into_iter()
            .filter(|c| c.kind != ScopeKind::OwnPackage)
            .collect();
        // Imports win (a `java.util.List` import binds `List`) — but only the ones that bind a
        // TYPE. A static import binds a **member**: `import static java.lang.String.format;` makes
        // `format` a method, and reading its last segment as a type name answered
        // `java/lang/String/format` — a binary that is not a class and never was. So only a
        // `SingleImport` binds unconfirmed; the static form has to prove itself further down.
        if let Some(c) = candidates.iter().find(|c| c.kind == ScopeKind::SingleImport) {
            return Some(c.binary.clone());
        }
        // An import-on-demand that the JDK / classpath proves holds `name` binds it — BEFORE the
        // project-wide simple-name map below. That map is keyed by simple name alone and knows
        // nothing of packages, so a project type called `Point` in some unrelated package (a record
        // in another module, say) beat `import java.awt.*;` and `point.x` was then judged against the
        // record's private fields: "`x` has private access in `Point`", on a public `java.awt.Point`.
        // The file's own package and its single-type imports have already been tried by now (by the
        // caller and above), and a project package it star-imports is probed further down, so what
        // is left for this tier to shadow is exactly a type from a package the file never mentions.
        // Classpath-only knowledge: nothing project-side is read, so nothing is recorded.
        if !self.project_only {
            let exists = |binary: &str| self.jdk.members_of(binary).is_some();
            if let Some(c) = candidates
                .iter()
                .find(|c| {
                    // `java.lang` is an import on demand too (JLS §7.5.5), and it outranks a type of a
                    // package the file never mentions for the same reason: that type is not in scope.
                    // `Error` or `Character` declared by some unrelated project package beat
                    // `java.lang.Error` through the map below, and `e.getMessage()` was then "not found
                    // in `Error`".
                    matches!(c.kind, ScopeKind::OnDemand | ScopeKind::JavaLang)
                        && self.project.get(&c.binary).is_none()
                        && c.confirmed_by(&exists)
                })
            {
                return Some(c.binary.clone());
            }
        }
        // From here on we probe the PROJECT for `name`: record the outcome (hit / miss) for the
        // diagnostic cache when recording. An import-bound name (above) is project-independent, so
        // it was deliberately not recorded. A miss recorded here means "a project type appearing
        // under this name must invalidate the file" (the negative dependency).
        let recording = dep_record::recording();
        let type_variable_shaped = name.len() == 1 && name.bytes().all(|b| b.is_ascii_uppercase());
        // An edited file's own (possibly renamed/added) type overrides the stale mmap.
        {
            let ov = self.overlay.read().unwrap_or_else(|p| p.into_inner());
            if let Some(binary) = ov.simple.get(name).filter(|_| !type_variable_shaped) {
                if recording {
                    dep_record::note_simple_hit(name, binary);
                }
                return Some(binary.clone());
            }
        }
        // A non-static star import (`import com.x.*;`) of a PROJECT package disambiguates a simple name
        // that COLLIDES across packages — rife in generated JAXB `*Type` classes, where several
        // packages each declare a `ComunicazioneType`. The `self.project.get(name)` fallback just below
        // is keyed by SIMPLE name and keeps only ONE binary per name, so on a collision it binds the
        // WRONG package's type — and every member access on the receiver then reads as "does not exist"
        // even though it resolves fine at the source. `self.project` also indexes each type under its
        // BINARY name (a non-lossy key), so probe `<star-pkg>/<name>` there and prefer a real hit: it
        // pins the exact package the star import brought in. (Single-type imports and same-package types
        // were already tried above / by the caller, so they still take precedence.)
        for c in candidates.iter().filter(|c| c.kind == ScopeKind::OnDemand) {
            if self.project.get(&c.binary).is_some() {
                if recording {
                    dep_record::note_simple_hit(name, &c.binary);
                }
                return Some(c.binary.clone());
            }
        }
        // Then a project TYPE of that simple name (a member of that name is not one — see
        // `is_type_symbol`), then the common-JDK table.
        //
        // Not a name shaped like a type variable (`A`, `D`): this map is keyed by simple name alone, so
        // it answers with whichever NESTED `A` some other file declares, for a `D d;` field that is
        // only the class's variable — a method call on it was then "unknown in `D`".
        if let Some(sym) = self.project.get(name).filter(|_| !type_variable_shaped) {
            if is_type_symbol(&sym) && !sym.fqn.is_empty() {
                if recording {
                    dep_record::note_simple_hit(name, &sym.fqn);
                }
                return Some(sym.fqn.clone());
            }
        }
        // The project has no type named `name` → a negative dependency (a future project type of
        // this name would resolve here first, shadowing the JDK fall-through below).
        // Not for a name shaped like a type variable: the project was never asked about it (see the
        // guard above), so no project type appearing under it could change the answer — and recording
        // it made every cached file that wrote `B b` stale the moment a class `B` was in the project.
        if recording && !type_variable_shaped {
            dep_record::note_simple_miss(name);
        }
        // The same guard as the project map above: a name shaped like a type variable is the class's own.
        if let Some(hint) = self.simple_hints.get(name).filter(|_| !type_variable_shaped) {
            return Some(hint.clone());
        }
        // Fall through to the JDK / library bytecode, for the remaining tiers in Java's order: a
        // static import of a nested type, the imports-on-demand, `java.lang`. Each has to PROVE
        // itself against the member index — fast now (the resolver's per-name memo + the persistent
        // JDK memo) — which is what tells `import static a.b.Outer.Inner;` apart from the
        // `String.format` shape above. A hit means the type genuinely EXISTS, so `None` here is a
        // real "cannot resolve" — the definitive answer the validator's unresolved-type check needs.
        // Skipped in `project_only` mode (the reference / semantic engine never resolves JDK
        // receivers, so decoding bytecode for them is waste).
        if self.project_only {
            return None;
        }
        let exists = |binary: &str| self.jdk.members_of(binary).is_some();
        candidates
            .iter()
            .find(|c| c.kind != ScopeKind::SingleImport && c.confirmed_by(&exists))
            .map(|c| c.binary.clone())
    }
}

/// The read-only view of the mutable project surface the diagnostic cache checks a file's
/// recorded dependencies against. Implemented by [`IndexResolver`]; mockable in tests so the
/// cache's freshness logic is unit-testable without a live index. Every method is project-only
/// (never the JDK / library bytecode — those are guarded by the cache's classpath epoch).
pub trait ProjectView {
    /// A stable hash of `binary`'s project members-JSON, or `None` when it isn't a project type.
    fn dep_signature(&self, binary: &str) -> Option<u64>;
    /// The project binary a bare `simple` name resolves to, or `None` when no project type has it.
    fn project_simple(&self, simple: &str) -> Option<String>;
    /// Whether `key` names a project type as a binary OR a simple name.
    fn project_contains(&self, key: &str) -> bool;
}

impl<M: CpMemberIndex> ProjectView for IndexResolver<M> {
    fn dep_signature(&self, binary: &str) -> Option<u64> {
        IndexResolver::dep_signature(self, binary)
    }
    fn project_simple(&self, simple: &str) -> Option<String> {
        IndexResolver::project_simple(self, simple)
    }
    fn project_contains(&self, key: &str) -> bool {
        IndexResolver::project_contains(self, key)
    }
}

/// Convert a [`bennu_classpath`] `ClassMembers` into a [`bennu_java`] seam
/// `ClassMembers`. Field-by-field over identical shapes across the crate boundary.
pub fn convert_members(cp: &bennu_classpath::prelude::ClassMembers) -> JClassMembers {
    JClassMembers {
        superclass: cp.superclass.as_ref().map(convert_typeref),
        interfaces: cp.interfaces.iter().map(convert_typeref).collect(),
        methods: cp.methods.iter().map(convert_member).collect(),
        fields: cp.fields.iter().map(convert_member).collect(),
        flags: convert_flags(&cp.flags),
        type_params: cp.type_params.clone(),
    }
}

fn convert_flags(f: &bennu_classpath::prelude::ClassFlags) -> JClassFlags {
    JClassFlags {
        is_interface: f.is_interface,
        is_abstract: f.is_abstract,
        is_final: f.is_final,
        is_enum: f.is_enum,
        is_annotation: f.is_annotation,
        is_record: f.is_record,
        is_sealed: f.is_sealed,
        is_package_private: f.is_package_private,
        has_hidden_members: f.has_hidden_members,
    }
}

fn convert_member(m: &bennu_classpath::prelude::Member) -> JMember {
    JMember {
        name: m.name.clone(),
        kind: match m.kind {
            bennu_classpath::prelude::MemberKind::Method => JMemberKind::Method,
            bennu_classpath::prelude::MemberKind::Field => JMemberKind::Field,
        },
        return_type: convert_typeref(&m.return_type),
        params: m.params.iter().map(convert_typeref).collect(),
        is_static: m.is_static,
        is_abstract: m.is_abstract,
        is_default: m.is_default,
        is_final: m.is_final,
        visibility: match m.visibility {
            bennu_classpath::prelude::Visibility::Public => JVisibility::Public,
            bennu_classpath::prelude::Visibility::Protected => JVisibility::Protected,
            bennu_classpath::prelude::Visibility::Private => JVisibility::Private,
            bennu_classpath::prelude::Visibility::Package => JVisibility::Package,
        },
        raw_signature: m.raw_signature.clone(),
        throws: m.throws.clone(),
        // A member decoded from BYTECODE. A `.class` does carry runtime-visible annotations, but
        // this decoder does not read them yet — so empty here means "not read", not "none".
        annotations: Vec::new(),
    }
}

/// A bytecode annotation in the shape the checks read.
///
/// The class file stores the type as a descriptor and the decoder has already turned it into a
/// dotted FQN, so `qualified` is exact and `name` is its last segment — which is what a check
/// matching `@Repeatable` compares, because source may write either.
///
/// Spans are zero: there is no source to point at. A caller that needs a span must be looking at a
/// declaration it parsed itself, never at one recovered from a jar.
fn convert_annotation(a: &bennu_classpath::prelude::Annotation) -> JAnnotation {
    let qualified = a.type_name.clone();
    let name = qualified.rsplit('.').next().unwrap_or(&qualified).to_string();
    JAnnotation {
        name,
        qualified,
        start: 0,
        end: 0,
        strings: Vec::new(),
        args: a
            .elements
            .iter()
            .map(|(k, v)| (k.clone(), format!("{v:?}")))
            .collect(),
        positional: Vec::new(),
    }
}

fn convert_typeref(t: &bennu_classpath::prelude::TypeRef) -> JTypeRef {
    JTypeRef {
        binary_name: t.binary_name.clone(),
        type_args: t.type_args.iter().map(convert_typeref).collect(),
        // The bridge between the two type models: the depth has to cross it, or a `String[]` read
        // out of bytecode arrives on the other side as a `String` — and so does the capture bit, or
        // a `Class<?>` arrives as a perfectly ordinary `Class<Object>` that nothing will decline to
        // write into a declaration.
        dims: t.dims,
        wildcard: t.wildcard,
        super_bound: t.super_bound,
    }
}

/// A small simple→binary table for the names an unqualified program may use with **no import at
/// all** — a fast path that answers before the bytecode probe, and the only thing that answers in
/// `project_only` mode.
///
/// **`java.lang` only, and that is the whole rule.** `java.lang.*` is the one package the language
/// imports for you (JLS §7.3); every other package needs an import, and a name bound here is a name
/// no check can ever report as missing. The table used to carry `List`, `ArrayList`, `Map`,
/// `HashMap`, `Set`, `Collection`, `Iterator` and `Optional` on the grounds that the target stack is
/// full of them — which it is, and which is exactly why it mattered: a file using `Set<String>` in a
/// method signature with no `import java.util.Set;` resolved here and compiled clean in Bennu while
/// javac refused it. The other `java.util` names had no entry and were reported correctly, so the
/// check looked like it worked.
///
/// Nothing is lost by their absence: an imported name is bound by the import loop long before this,
/// and `import java.util.*;` is bound by the star-import probe below.
const COMMON_SIMPLE: &[(&str, &str)] = &[
    ("String", "java/lang/String"),
    ("Object", "java/lang/Object"),
    ("Integer", "java/lang/Integer"),
    ("Long", "java/lang/Long"),
    ("Boolean", "java/lang/Boolean"),
    ("CharSequence", "java/lang/CharSequence"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use bennu_classpath::prelude::ClassMembers as CpClassMembers;
    use bennu_index::prelude::{IndexBuilder, IndexRecord, Source, SymbolKind};
    use std::path::PathBuf;

    #[test]
    fn nested_bytecode_name_rejoins_type_segments() {
        assert_eq!(
            nested_bytecode_name("pkg/Outer/Inner").as_deref(),
            Some("pkg/Outer$Inner")
        );
        assert_eq!(
            nested_bytecode_name("java/util/Map/Entry").as_deref(),
            Some("java/util/Map$Entry")
        );
        assert_eq!(
            nested_bytecode_name("a/b/Outer/Inner/Deep").as_deref(),
            Some("a/b/Outer$Inner$Deep")
        );
        // No package prefix.
        assert_eq!(
            nested_bytecode_name("Outer/Inner").as_deref(),
            Some("Outer$Inner")
        );
        // Nothing nested (single or zero type segment) → None, keep the original miss.
        assert!(nested_bytecode_name("java/util/List").is_none());
        assert!(nested_bytecode_name("pkg/sub").is_none());
    }

    /// A JDK stub that resolves nothing — the overlay/persisted-index precedence under
    /// test never needs the JDK fall-through, so this keeps the test free of a live JDK.
    struct NoJdk;
    impl CpMemberIndex for NoJdk {
        fn members_of(&self, _binary_name: &str) -> Option<CpClassMembers> {
            None
        }
    }

    /// A JDK stub that resolves a couple of well-known bytecode types (NOT in `COMMON_SIMPLE`), so
    /// the `resolve_simple_name` bytecode fall-through (java.lang + star imports) can be tested.
    struct FakeJdk;
    impl CpMemberIndex for FakeJdk {
        fn members_of(&self, binary_name: &str) -> Option<CpClassMembers> {
            matches!(
                binary_name,
                "java/lang/Runnable" | "java/util/LinkedHashMap" | "java/util/Set"
            )
            .then(|| CpClassMembers {
                type_params: Vec::new(),
                superclass: None,
                interfaces: Vec::new(),
                methods: Vec::new(),
                fields: Vec::new(),
                flags: Default::default(),
            })
        }
    }

    /// A resolver with an EMPTY project index over a given JDK stub — for the simple-name
    /// resolution fall-through tests (no project types, so the JDK probe is what answers).
    fn empty_resolver_with_jdk<M: CpMemberIndex>(jdk: M) -> IndexResolver<M> {
        let dir = std::env::temp_dir().join(format!(
            "bennu-jdkprobe-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let b = IndexBuilder::new(&dir);
        b.persist().unwrap(); // empty index → project.get always misses
        let project = PersistedIndex::open(b.blob_path(), b.fst_path()).unwrap();
        IndexResolver::new(project, jdk)
    }

    #[test]
    fn resolves_java_lang_type_via_bytecode_probe() {
        let r = empty_resolver_with_jdk(FakeJdk);
        // `Runnable` isn't in COMMON_SIMPLE → only the java.lang bytecode probe resolves it.
        assert_eq!(
            r.resolve_simple_name("Runnable", &[]).as_deref(),
            Some("java/lang/Runnable")
        );
        // A genuinely unknown name → None. This is the DEFINITIVE answer the validator relies on.
        assert!(r.resolve_simple_name("Nope", &[]).is_none());
    }

    #[test]
    fn resolves_type_via_non_static_star_import() {
        let r = empty_resolver_with_jdk(FakeJdk);
        let imports = vec![Import {
            span: None,
            path: "java.util".into(),
            star: true,
            static_: false,
        }];
        assert_eq!(
            r.resolve_simple_name("LinkedHashMap", &imports).as_deref(),
            Some("java/util/LinkedHashMap"),
        );
        // Without the star import, java.util.LinkedHashMap isn't implicitly available → None.
        assert!(r.resolve_simple_name("LinkedHashMap", &[]).is_none());
        // A STATIC star import doesn't bind a type name → still None.
        let static_star = vec![Import {
            span: None,
            path: "java.util".into(),
            star: true,
            static_: true,
        }];
        assert!(r
            .resolve_simple_name("LinkedHashMap", &static_star)
            .is_none());
    }

    #[test]
    fn a_java_util_type_is_unresolved_until_something_imports_it() {
        let r = empty_resolver_with_jdk(FakeJdk);
        // The regression this pins. `Set` sat in `COMMON_SIMPLE`, so a file that never imported it
        // resolved anyway — the unresolved-type check had nothing to report and javac did. Only
        // `java.lang` is implicitly imported; `java.util` is not, however common it is.
        assert!(r.resolve_simple_name("Set", &[]).is_none());
        let single = vec![Import {
            span: None,
            path: "java.util.Set".into(),
            star: false,
            static_: false,
        }];
        assert_eq!(
            r.resolve_simple_name("Set", &single).as_deref(),
            Some("java/util/Set")
        );
        let star = vec![Import {
            span: None,
            path: "java.util".into(),
            star: true,
            static_: false,
        }];
        assert_eq!(
            r.resolve_simple_name("Set", &star).as_deref(),
            Some("java/util/Set")
        );
    }

    #[test]
    fn project_only_skips_the_jdk_probe() {
        let r = empty_resolver_with_jdk(FakeJdk).project_only();
        // The reference/semantic engine never resolves JDK receivers — even a real java.lang type
        // must not resolve here (it's wasted bytecode decoding for a use-site we can't rename).
        assert!(r.resolve_simple_name("Runnable", &[]).is_none());
    }

    /// A class `Symbol` carrying a members-JSON, reachable under its binary name.
    fn class_symbol(simple: &str, binary: &str, members_json: &str) -> Symbol {
        Symbol {
            id: 0,
            kind: SymbolKind::Class,
            simple_name: simple.to_string(),
            fqn: binary.to_string(),
            owner_id: u32::MAX,
            source: Source::ProjectSource,
            signature: format!("class {simple}"),
            modifiers: String::new(),
            loc_file: format!("{simple}.java"),
            loc_start: 0,
            loc_end: 0,
            loc_container: String::new(),
            loc_class: String::new(),
            members_json: members_json.to_string(),
        }
    }

    /// A members-JSON blob with a single field of the given name, so `members_of` returns
    /// a distinguishable `ClassMembers`.
    fn members_json_with_field(field: &str) -> String {
        serde_json::to_string(&JClassMembers {
            type_params: Vec::new(),
            superclass: None,
            interfaces: Vec::new(),
            methods: Vec::new(),
            fields: vec![JMember {
                name: field.to_string(),
                kind: JMemberKind::Field,
                return_type: JTypeRef {
                    binary_name: "int".into(),
                    type_args: Vec::new(),
                    dims: 0,
                    wildcard: false, super_bound: false,
                },
                params: Vec::new(),
                is_static: false,
                is_abstract: false,
                is_default: false,
                is_final: false,
                visibility: JVisibility::Public,
                raw_signature: format!("int {field}"),
                throws: Vec::new(),
                annotations: Vec::new(),
            }],
            flags: Default::default(),
        })
        .unwrap()
    }

    /// Build a persisted index with one class type, then a resolver over it + `NoJdk`.
    /// A class of `web` does not exist for `core`, which does not depend on it; it does for `web`,
    /// and outside any module.
    #[test]
    fn a_type_of_a_module_not_depended_on_does_not_resolve() {
        let root = std::env::temp_dir().join(format!("bennu-module-graph-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for module in ["core", "web"] {
            std::fs::create_dir_all(root.join(module)).unwrap();
            std::fs::write(root.join(module).join("pom.xml"), "<project/>").unwrap();
        }
        let r = resolver_with("p/Other", "Other", &members_json_with_field("x"));
        let page = root.join("web").join("Page.java");
        r.apply_file_patch(&page.to_string_lossy(), &[class_symbol("Page", "w/Page", &members_json_with_field("y"))]);
        let core = bennu_index::prelude::module_id(&root.join("core"));
        let web = bennu_index::prelude::module_id(&root.join("web"));
        r.set_module_graph(Some(Arc::new(ModuleGraph::new([(core.clone(), vec![]), (web.clone(), vec![core.clone()])]))));
        {
            let _core = module_scope::enter(Some(core));
            assert!(r.members_of("w/Page").is_none());
            assert!(r.project_simple("Page").is_none());
            assert!(!r.project_contains("w/Page"));
            assert_ne!(r.package_exists("w"), Some(true), "web's package is not core's");
        }
        {
            let _web = module_scope::enter(Some(web.clone()));
            assert!(r.members_of("w/Page").is_some());
            assert_eq!(r.package_exists("w"), Some(true));
        }
        assert!(r.members_of("w/Page").is_some(), "outside a module everything is seen");
        let _ = std::fs::remove_dir_all(&root);
    }

    fn resolver_with(binary: &str, simple: &str, members_json: &str) -> IndexResolver<NoJdk> {
        let dir = std::env::temp_dir().join(format!(
            "bennu-overlay-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut b = IndexBuilder::new(&dir);
        b.set_file(
            PathBuf::from("Order.java"),
            vec![IndexRecord::new(
                class_symbol(simple, binary, members_json),
                simple.to_string(),
            )
            .with_key(binary.to_string())],
        );
        b.persist().unwrap();
        let project = PersistedIndex::open(b.blob_path(), b.fst_path()).unwrap();
        IndexResolver::new(project, NoJdk)
    }

    #[test]
    fn overlay_shadows_persisted_members() {
        // Persisted index says `com/acme/Order` has field `oldField`.
        let r = resolver_with(
            "com/acme/Order",
            "Order",
            &members_json_with_field("oldField"),
        );
        let before = r.members_of("com/acme/Order").expect("persisted members");
        assert_eq!(before.fields[0].name, "oldField");

        // A keystroke adds `newField` to Order (a new members-JSON) via the overlay.
        let patched = class_symbol(
            "Order",
            "com/acme/Order",
            &members_json_with_field("newField"),
        );
        r.apply_file_patch("src/Order.java", &[patched]);
        let after = r.members_of("com/acme/Order").expect("overlay members");
        assert_eq!(
            after.fields[0].name, "newField",
            "overlay wins over the mmap"
        );
    }

    #[test]
    fn overlay_rename_drops_stale_entry() {
        let r = resolver_with("com/acme/Order", "Order", &members_json_with_field("f"));
        // First patch registers Order under the file.
        r.apply_file_patch(
            "src/Order.java",
            &[class_symbol(
                "Order",
                "com/acme/Order",
                &members_json_with_field("f"),
            )],
        );
        assert!(r.members_of("com/acme/Order").is_some());
        // Second patch of the SAME file renames the type to Invoice → Order's overlay
        // entry must be dropped (it now falls back to the persisted record, still present),
        // and the new binary resolves from the overlay.
        r.apply_file_patch(
            "src/Order.java",
            &[class_symbol(
                "Invoice",
                "com/acme/Invoice",
                &members_json_with_field("g"),
            )],
        );
        // Invoice resolves via overlay simple-name hint.
        assert_eq!(
            r.resolve_simple_name("Invoice", &[]).as_deref(),
            Some("com/acme/Invoice")
        );
        let inv = r
            .members_of("com/acme/Invoice")
            .expect("renamed type in overlay");
        assert_eq!(inv.fields[0].name, "g");
    }

    /// A member `Symbol` (method or field) keyed by its simple name, mirroring what the
    /// java-index build emits for the search-everywhere axis.
    fn member_symbol(
        id: u32,
        kind: SymbolKind,
        name: &str,
        owner_binary: &str,
        sig: &str,
    ) -> Symbol {
        Symbol {
            id,
            kind,
            simple_name: name.to_string(),
            fqn: owner_binary.to_string(),
            owner_id: 0,
            source: Source::ProjectSource,
            signature: sig.to_string(),
            modifiers: String::new(),
            loc_file: "Order.java".to_string(),
            loc_start: 0,
            loc_end: 0,
            loc_container: String::new(),
            loc_class: String::new(),
            members_json: String::new(),
        }
    }

    /// `member_symbols()` enumerates only Method/Field records (not the Class type record),
    /// deduped by id — the members-list source for the index inspector.
    #[test]
    fn member_symbols_lists_methods_and_fields_only() {
        let dir = std::env::temp_dir().join(format!(
            "bennu-members-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut b = IndexBuilder::new(&dir);
        b.set_file(
            PathBuf::from("Order.java"),
            vec![
                // The type record (Class) — must NOT appear in member_symbols().
                IndexRecord::new(
                    class_symbol("Order", "com/acme/Order", "{}"),
                    "Order".to_string(),
                )
                .with_key("com/acme/Order".to_string()),
                // A method + a field record.
                IndexRecord::new(
                    member_symbol(
                        1,
                        SymbolKind::Method,
                        "getId",
                        "com/acme/Order",
                        "long getId()",
                    ),
                    "getId".to_string(),
                ),
                IndexRecord::new(
                    member_symbol(2, SymbolKind::Field, "id", "com/acme/Order", "long id"),
                    "id".to_string(),
                ),
            ],
        );
        b.persist().unwrap();
        let project = PersistedIndex::open(b.blob_path(), b.fst_path()).unwrap();
        let r = IndexResolver::new(project, NoJdk);

        let mut members = r.member_symbols();
        members.sort_by(|a, b| a.simple_name.cmp(&b.simple_name));
        assert_eq!(
            members.len(),
            2,
            "only the method + field, not the Class type"
        );
        assert_eq!(members[0].simple_name, "getId");
        assert!(matches!(members[0].kind, SymbolKind::Method));
        assert_eq!(members[0].fqn, "com/acme/Order");
        assert_eq!(members[0].signature, "long getId()");
        assert_eq!(members[1].simple_name, "id");
        assert!(matches!(members[1].kind, SymbolKind::Field));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn overlay_delete_clears_file_entries() {
        let r = resolver_with("com/acme/Order", "Order", &members_json_with_field("f"));
        r.apply_file_patch(
            "src/Order.java",
            &[class_symbol(
                "Order2",
                "com/acme/Order2",
                &members_json_with_field("h"),
            )],
        );
        assert!(r.members_of("com/acme/Order2").is_some());
        // Delete (empty records) drops the file's overlay contributions.
        r.apply_file_patch("src/Order.java", &[]);
        assert!(
            r.members_of("com/acme/Order2").is_none(),
            "deleted file's overlay cleared"
        );
    }

    // ── project-view queries (the diagnostic cache's freshness source of truth) ──────────────

    #[test]
    fn project_queries_distinguish_project_types_from_absent() {
        let r = resolver_with("com/acme/Order", "Order", &members_json_with_field("f"));
        // A project type: dep_signature is Some, project_simple maps the bare name, contains true.
        assert!(r.dep_signature("com/acme/Order").is_some());
        assert_eq!(r.project_simple("Order").as_deref(), Some("com/acme/Order"));
        assert!(r.project_contains("com/acme/Order"));
        assert!(r.project_contains("Order"));
        // An absent type: all None / false.
        assert!(r.dep_signature("com/acme/Ghost").is_none());
        assert!(r.project_simple("Ghost").is_none());
        assert!(!r.project_contains("Ghost"));
    }

    #[test]
    fn dep_signature_tracks_member_changes_and_is_stable() {
        let r = resolver_with("com/acme/Order", "Order", &members_json_with_field("f"));
        let sig1 = r.dep_signature("com/acme/Order").expect("project type");
        // Same content → same signature (stable).
        assert_eq!(r.dep_signature("com/acme/Order"), Some(sig1));
        // An overlay edit that changes the members → the signature changes (the cache would then
        // re-validate any file depending on Order).
        r.apply_file_patch(
            "src/Order.java",
            &[class_symbol(
                "Order",
                "com/acme/Order",
                &members_json_with_field("g"),
            )],
        );
        let sig2 = r
            .dep_signature("com/acme/Order")
            .expect("still a project type");
        assert_ne!(sig1, sig2, "changed members ⇒ changed dependency signature");
    }

    #[test]
    fn recording_captures_members_hit_and_miss() {
        let r = resolver_with("com/acme/Order", "Order", &members_json_with_field("f"));
        let (_out, deps) = crate::dep_record::record(|| {
            // A hit on a project type, and a miss on an absent one.
            let _ = r.members_of("com/acme/Order");
            let _ = r.members_of("com/acme/Ghost");
        });
        assert_eq!(
            deps.members.get("com/acme/Order").copied(),
            r.dep_signature("com/acme/Order"),
            "recorded members hash matches the live dep_signature",
        );
        assert!(
            deps.misses.contains("com/acme/Ghost"),
            "absent type recorded as a negative dep"
        );
    }

    #[test]
    fn recording_captures_simple_hits_and_negative_deps() {
        let r = resolver_with("com/acme/Order", "Order", &members_json_with_field("f"));
        let (_out, deps) = crate::dep_record::record(|| {
            // Resolves to a project type → simple hit.
            assert_eq!(
                r.resolve_simple_name("Order", &[]).as_deref(),
                Some("com/acme/Order")
            );
            // No project type named `Widget` → a negative dep (adding one later must invalidate).
            assert!(r.resolve_simple_name("Widget", &[]).is_none());
        });
        assert_eq!(
            deps.simple_hits.get("Order").map(String::as_str),
            Some("com/acme/Order")
        );
        assert!(deps.misses.contains("Widget"));
        // An import-bound name is project-independent → NOT recorded (neither hit nor miss).
        let (_o2, deps2) = crate::dep_record::record(|| {
            let imports = vec![Import {
                span: None,
                path: "com.other.Order".into(),
                star: false,
                static_: false,
            }];
            let _ = r.resolve_simple_name("Order", &imports);
        });
        assert!(
            deps2.simple_hits.is_empty(),
            "import-bound name not recorded as a project hit"
        );
        assert!(
            deps2.misses.is_empty(),
            "import-bound name not recorded as a miss"
        );
    }
}

/// Whether a [`Symbol`] is a TYPE, as opposed to one of its members.
///
/// The index registers a type under its simple name **and** every member under its own name, and a
/// member symbol carries its OWNER's binary in `fqn` — so "the symbol called `x`" answers a field
/// name with a perfectly well-formed class name. Reading that as a type turned
/// `gare_genere_repository.get_genere(…)` — a call into a dependency — into a use of the enclosing
/// class's own `get_genere`, and a rename then rewrote it to a name the jar does not declare. In
/// one case the answer was not even the enclosing class, but whichever class happened to declare a
/// field of that name.
fn is_type_symbol(sym: &Symbol) -> bool {
    matches!(
        sym.kind,
        SymbolKind::Class | SymbolKind::Interface | SymbolKind::Enum | SymbolKind::Record
    )
}
