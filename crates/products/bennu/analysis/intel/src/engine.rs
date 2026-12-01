//! The project's **semantic engine** — everything the editor asks about Java that needs the whole
//! project rather than the file in front of you.
//!
//! It was called `RenameEngine` and lived in `rename.rs`, which was true when rename was the only
//! thing that needed a whole-project reference index. Find-usages needed the same index, then
//! go-to, hover, inherited members and the hierarchies; each was added where the index already was,
//! and the name went on describing one of its seven answers. A name that has to be explained is a
//! name that will mislead someone, and there is nothing here a rename owns.
//!
//! What it holds is the answer to "what does this project mean": the reference index, the sources
//! those offsets refer to, the simple→binary type map and the subtype map — all four behind one
//! lock, because an edit invalidates them together (see [`Live`]) — plus the resolvers and the
//! language level.
//!
//! Everything on it is a **query**. The work of answering lives in the modules that own each
//! question (`rename`, `refs`, `hierarchy`, `bennu-query`); this type is where they all get the
//! same consistent view of the project to answer from, from one read of the lock.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, RwLock};

use bennu_java::prelude::TypeResolver;
use bennu_query::prelude::{
    inherited_members, IndexResolver, InheritedMember, JdkMemberIndex, PlanFile,
};

use crate::java_index::parallel_map;
use crate::hierarchy::{HierarchyCtx, HierarchyDirection, HierarchyHandle, HierarchyItem};
use crate::safe_delete::SafeDelete;
use crate::refs::{
    build_reference_index_incremental, build_reference_index_with_progress, classify_caret,
    classify_target, references, AliasUsages, DeclKey, LangLevel, ReferenceIndex, ReferencesResult,
    walk_file, FileContribution, RenameTarget, SourceFile, UsageLocation,
};
use crate::rename::{
    decl_site_for_key, generated_aliases, hover_for_call, plan_types,
    project_source, rename_plan, resolve_declaration, DeclarationLocation, Edit, HoverInfo,
    RenamePlan, SubtypeMap, TypeRename,
};

/// A ready-to-query semantic model of one project, built once (on the index background thread,
/// alongside the completion provider) and cached behind an `Arc` in the be layer.
///
/// `Send + Sync` so it lives in the shared project slot across the dispatcher. The resolver is
/// type-erased behind an `Arc` because in production it is the **provider's own** fully-resolving
/// one, shared rather than duplicated (see [`for_project`](Self::for_project)).
pub struct SemanticEngine {
    /// What an edit changes — see [`Live`].
    live: RwLock<Live>,
    resolver: Arc<dyn TypeResolver + Send + Sync>,
    /// The resolver POLICY questions are asked of — see [`SemanticEngine::with_policy_resolver`].
    /// Defaults to `resolver`, so an engine built without one behaves exactly as before.
    ///
    /// Behind a lock because it can arrive **after** the engine does. The reference walk needs only
    /// the cheap JDK view, so the engine is built as soon as the walk lands; the full classpath is
    /// still resolving on another thread and is lent in when it gets here
    /// ([`upgrade_policy`](Self::upgrade_policy)).
    policy: RwLock<Policy>,
    xml_files: Vec<PlanFile>,
    /// The project's Java language level — gates recognition of version-specific binding forms
    /// (records, pattern variables, lambda inferred params) during caret classification.
    lang_level: LangLevel,
}

impl SemanticEngine {
    /// What the semantic engine is holding, for a backend's `__memory` answer.
    ///
    /// Taken under the live read lock, which every query also takes — so it is asked for on demand,
    /// when somebody opens the breakdown, and never on a timer.
    pub fn memory_estimate(&self) -> Vec<crate::memory::MemoryEstimate> {
        use crate::memory::{string_map, MemoryEstimate};
        fn plan_files(files: &[PlanFile]) -> usize {
            files.iter().map(|f| f.path.capacity() + f.source.capacity()).sum()
        }
        let live = self.live();
        let refs = live.index.memory_estimate();
        vec![
            MemoryEstimate::text(
                "Sources held as text",
                live.java_files.len() + self.xml_files.len(),
                plan_files(&live.java_files) + plan_files(&self.xml_files),
            ),
            MemoryEstimate::sized("Reference index (use sites)", refs.usages, refs.bytes),
            MemoryEstimate::counted("Parsed symbols per file", refs.files),
            MemoryEstimate::sized(
                "Type hierarchy and type names",
                live.project_types.len(),
                string_map(&live.project_types) + live.subtypes.heap_estimate(),
            ),
        ]
    }
}

/// The policy resolver, and whether it is the full classpath yet.
///
/// The flag is not a detail: an incomplete policy answers "does this override something in a jar?"
/// with a confident no, which is precisely the answer that makes a rename or a delete go ahead
/// when it must not. So the two operations that ask refuse while it is provisional, rather than
/// being told a cheaper truth.
struct Policy {
    resolver: Arc<dyn TypeResolver + Send + Sync>,
    complete: bool,
}

impl Policy {
    fn complete(resolver: Arc<dyn TypeResolver + Send + Sync>) -> Self {
        Self { resolver, complete: true }
    }
    fn provisional(resolver: Arc<dyn TypeResolver + Send + Sync>) -> Self {
        Self { resolver, complete: false }
    }
}

/// The two halves of the engine an edit invalidates, behind **one** lock.
///
/// They have to move together. A rename plan is built by looking a use site up in the index and
/// then rewriting the identifier at that offset in the file's text — so an index that has caught up
/// with an edit, paired with source text that hasn't, produces edits aimed at offsets that no
/// longer mean anything. One lock makes "the index and the sources agree" an invariant of the type
/// rather than a rule someone has to remember.
///
/// Everything else in the engine is genuinely build-time: the resolver has its own live overlay,
/// and `lang_level` changes only when the project's shape does.
struct Live {
    index: ReferenceIndex,
    java_files: Vec<PlanFile>,
    /// `java_files`' path → position, so finding a file's text is a probe and not a scan of the
    /// project. Kept in step by [`Live::set_source`], the only place the list changes shape.
    slots: HashMap<String, usize>,
    /// The project's simple→binary type map, which the walk resolves bare type names through. In
    /// here because a file that declares a *new* type has to make it resolvable to every other
    /// file's walk, and the map is how they find it.
    ///
    /// Behind an `Arc` so a dependents sweep can walk against a snapshot of it without holding the
    /// lock: the snapshot is a pointer copy, and an edit that adds a type pays the map clone only
    /// when a sweep is actually holding the old one (`Arc::make_mut`).
    project_types: Arc<HashMap<String, String>>,
    /// Who extends/implements whom, so an override family descends instead of scanning the project
    /// once per rename. In here because an `extends` clause is something an edit changes, and a
    /// stale answer here is not a missing feature but a **wrong rename**: a method's override family
    /// is what carries the rename to its implementations, so a subtype the map has not heard of
    /// keeps the old name and stops overriding what it declares.
    subtypes: SubtypeMap,
    /// Bumped whenever an edit changes what OTHER files resolve against (a declaration fingerprint
    /// moved). A dependents sweep walks outside the lock against a snapshot; if this has moved by
    /// the time it comes back to swap its results in, the snapshot was taken against a different
    /// project shape and the sweep is redone rather than applied.
    shape_generation: u64,
}

impl Live {
    fn new(
        index: ReferenceIndex,
        java_files: Vec<PlanFile>,
        project_types: HashMap<String, String>,
        subtypes: SubtypeMap,
    ) -> Self {
        let slots = slot_map(&java_files);
        Self {
            index,
            java_files,
            slots,
            project_types: Arc::new(project_types),
            subtypes,
            shape_generation: 0,
        }
    }

    /// Keep the plan sources in step with the index — see [`Live`]. `None` removes the file.
    fn set_source(&mut self, file: &str, source: Option<&str>) {
        match source {
            Some(text) => match self.slots.get(file) {
                Some(&slot) => self.java_files[slot].source = text.to_string(),
                None => {
                    self.slots.insert(file.to_string(), self.java_files.len());
                    self.java_files.push(PlanFile { path: file.to_string(), source: text.to_string() });
                }
            },
            None => {
                if self.slots.contains_key(file) {
                    // `retain` keeps the order the planners see; a delete is rare enough to pay
                    // for rebuilding the positions after it.
                    self.java_files.retain(|f| f.path != file);
                    self.slots = slot_map(&self.java_files);
                }
            }
        }
    }
}

/// `files`' path → position.
fn slot_map(files: &[PlanFile]) -> HashMap<String, usize> {
    files.iter().enumerate().map(|(i, f)| (f.path.clone(), i)).collect()
}

/// The `(path, text)` pairs as the reference walk's input — moved, not cloned: a project's whole
/// source text is held twice for the length of the walk otherwise.
fn into_source_files(sources: Vec<(String, String)>) -> Vec<SourceFile> {
    sources.into_iter().map(|(path, source)| SourceFile { path, source }).collect()
}

/// The walk input back into the plan sources the engine keeps — the other half of
/// [`into_source_files`], so the text changes hands twice and is copied never.
fn into_plan_files(files: Vec<SourceFile>) -> Vec<PlanFile> {
    files.into_iter().map(|f| PlanFile { path: f.path, source: f.source }).collect()
}

/// What a dependents sweep takes out of the lock to work on without it: the files to re-walk (their
/// text as it was), the type map as it was, and the shape generation both were read at.
struct SweepJob {
    files: Vec<PlanFile>,
    project_types: Arc<HashMap<String, String>>,
    generation: u64,
}

impl SweepJob {
    /// Read the files to re-walk off the live state: the dependents of `touched` (other than
    /// `edited`), and the files whose text names one of `appeared` — see [`files_naming`]. Cost: the
    /// index lookup, a text scan when a type appeared, and one copy of each file's text — no parsing.
    fn capture(live: &Live, touched: &HashSet<String>, appeared: &[String], edited: &str) -> Self {
        let files = sweep_paths(live, touched, appeared, edited)
            .into_iter()
            .filter_map(|dep| live.slots.get(&dep).map(|&slot| live.java_files[slot].clone()))
            .collect();
        Self { files, project_types: Arc::clone(&live.project_types), generation: live.shape_generation }
    }

    /// Re-walk every captured file in parallel. Touches no lock: a walk needs only the resolver and
    /// the type map it was captured with.
    fn walk(&self, resolver: &(dyn TypeResolver + Send + Sync)) -> Vec<FileContribution> {
        parallel_map(&self.files, |f| walk_file(&f.path, &f.source, resolver, &self.project_types))
    }
}

/// The files a declaration change has to re-walk: those holding an edge to one of `touched`, and —
/// when a type **appeared** (added, or renamed into being) — those whose text names it.
///
/// The second set is the one the index cannot find by itself. A file walked while the type did not
/// exist yet resolved its uses to nothing, so it holds no edge to the type and is nobody's dependent;
/// and in a rename, the files that use the class are typically re-walked *before* the class's own file
/// (their text changed too, and the order is the editor's). Without this they keep their unresolved
/// uses until a full rebuild — every member of the renamed class reads as unused. A word scan of the
/// project's text is the price, paid only when a type name appears, never on a body edit.
fn sweep_paths(live: &Live, touched: &HashSet<String>, appeared: &[String], edited: &str) -> Vec<String> {
    let mut paths = live.index.dependents_of(touched, edited);
    if !appeared.is_empty() {
        let mut seen: HashSet<String> = paths.iter().cloned().collect();
        for f in live.java_files.iter() {
            if f.path != edited && !seen.contains(&f.path) && appeared.iter().any(|name| contains_word(&f.source, name)) {
                seen.insert(f.path.clone());
                paths.push(f.path.clone());
            }
        }
        paths.sort_unstable();
    }
    paths
}

/// The simple names of the types in `after` that are not in `before` — types that came into being.
fn appeared_types(before: &[String], after: &[String]) -> Vec<String> {
    after
        .iter()
        .filter(|b| !before.contains(b))
        .filter_map(|b| b.rsplit(['/', '$']).next().map(str::to_string))
        .collect()
}

/// A resolver over the persisted project index ALONE — no JDK, no dependencies. The fallback for
/// [`SemanticEngine::for_project`] when the caller has no shared resolver to lend it (the provider
/// failed to build, or no JDK is installed): rename over project symbols keeps working, it just
/// cannot follow a library generic back to a project type. An empty member source stands in for
/// the unused classpath slot.
fn project_only_resolver(
    index_dir: &Path,
    project_simple_names: &[(String, String)],
) -> Result<IndexResolver<JdkMemberIndex>, String> {
    use bennu_classpath::prelude::MultiSource;
    use bennu_index::prelude::PersistedIndex;

    let blob = index_dir.join("symbols.blob");
    let fst = index_dir.join("names.fst");
    let project = PersistedIndex::open(&blob, &fst).map_err(|e| e.to_string())?;
    let jdk = JdkMemberIndex::new(Box::new(MultiSource::new(Vec::new())));
    let mut resolver = IndexResolver::new(project, jdk).project_only();
    for (simple, binary) in project_simple_names {
        resolver.add_simple_hint(simple, binary);
    }
    Ok(resolver)
}

impl SemanticEngine {
    /// Build the engine from the project's `.java` sources (path, text) + `.xml` config
    /// fragments (path, text), a type resolver, and the project-wide simple→binary type map.
    /// The reference index is walked here (the O(N) step) so `plan` is cheap.
    pub fn new(
        java_sources: Vec<(String, String)>,
        xml_sources: Vec<(String, String)>,
        resolver: Arc<dyn TypeResolver + Send + Sync>,
        project_types: HashMap<String, String>,
        on_progress: &(dyn Fn(usize, usize) + Sync),
    ) -> Self {
        let ref_input = into_source_files(java_sources);
        let index = build_reference_index_with_progress(
            &ref_input,
            &*resolver,
            &project_types,
            on_progress,
        );
        let java_files = into_plan_files(ref_input);
        let xml_files = xml_sources
            .into_iter()
            .map(|(path, source)| PlanFile { path, source })
            .collect();
        // No project version here (the test/plain constructor) → unknown level enables all
        // binding forms.
        let policy = RwLock::new(Policy::complete(Arc::clone(&resolver)));
        let subtypes = SubtypeMap::build(&index, &*resolver);
        Self {
            live: RwLock::new(Live::new(index, java_files, project_types, subtypes)),
            resolver,
            policy,
            xml_files,
            lang_level: LangLevel(0),
        }
    }

    /// Lend the engine a SECOND resolver, used only to answer policy questions — today, "does this
    /// method override something declared in a dependency jar?".
    ///
    /// The two differ in cost, not in kind. The walk resolver is deliberately cheap (JDK-only by
    /// default, see [`SemanticEngine::for_project`]) because it is consulted once per reference in
    /// every file; a policy question is asked **once per rename**, so it can afford the full
    /// classpath — and it has to, because the interface whose contract a rename would break lives
    /// exactly in the tier the cheap resolver drops. Without this, a method implementing
    /// `jakarta.validation.ConstraintValidator` renamed clean and stopped compiling: the ancestor
    /// was named in the project's own record, but nothing could read its members to see the
    /// method declared there.
    pub fn with_policy_resolver(self, policy: Arc<dyn TypeResolver + Send + Sync>) -> Self {
        *self.policy.write().unwrap_or_else(|p| p.into_inner()) = Policy::complete(policy);
        self
    }

    /// Lend a policy resolver that is **not the full classpath yet** — the dependency tier is still
    /// being resolved on another thread.
    ///
    /// Everything the engine does apart from rename and safe-delete is answered by the walk
    /// resolver and is correct without this, which is the point: go-to-declaration, hover and
    /// find-usages come up as soon as the walk lands instead of queueing behind a Maven run that
    /// they never needed. The two that DO need it refuse until [`upgrade_policy`](Self::upgrade_policy)
    /// arrives, because a rename planned against a partial classpath is the trap that plans clean
    /// and stops compiling — measured at 20 broken builds out of 134.
    pub fn with_provisional_policy(self, policy: Arc<dyn TypeResolver + Send + Sync>) -> Self {
        *self.policy.write().unwrap_or_else(|p| p.into_inner()) = Policy::provisional(policy);
        self
    }

    /// Install the full-classpath policy resolver on a live engine. Monotonic by construction: this
    /// is the only way a policy becomes complete, and nothing ever takes it back.
    pub fn upgrade_policy(&self, policy: Arc<dyn TypeResolver + Send + Sync>) {
        *self.policy.write().unwrap_or_else(|p| p.into_inner()) = Policy::complete(policy);
    }

    /// Mark the engine's OWN resolver as the policy, complete.
    ///
    /// For the case where there is no fuller view to lend — the provider build failed outright — and
    /// the choice is between the engine's own view and refusing rename for the rest of the session.
    /// The first is what the engine did before a policy resolver existed at all.
    pub fn upgrade_policy_to_own(&self) {
        let own = Arc::clone(&self.resolver);
        *self.policy.write().unwrap_or_else(|p| p.into_inner()) = Policy::complete(own);
    }

    /// Whether the policy resolver is the full classpath — i.e. whether rename and safe delete can
    /// answer at all. `false` only in the window between the reference walk landing and the
    /// dependency tier arriving.
    pub fn policy_ready(&self) -> bool {
        self.policy.read().unwrap_or_else(|p| p.into_inner()).complete
    }

    /// The policy resolver, or `None` while it is still provisional.
    fn full_policy(&self) -> Option<Arc<dyn TypeResolver + Send + Sync>> {
        let g = self.policy.read().unwrap_or_else(|p| p.into_inner());
        g.complete.then(|| Arc::clone(&g.resolver))
    }

    /// Build the engine over the given source sets, resolving types with `shared_resolver` when
    /// the caller has one. `Err` only when no resolver is supplied AND the index can't be opened.
    ///
    /// ## Why the resolver is shared, not built here
    /// This engine used to build its own **project-only** resolver: find-usages / rename target
    /// project symbols, so resolving JDK types looked like pure waste — and back when every
    /// `members_of` re-parsed the bytecode, it really did make the walk crawl for minutes.
    ///
    /// That reasoning has one hole. A library type is not only a destination, it is a **conduit**:
    /// in `failures.stream().map(f -> f.getPath())` the lambda parameter `f` is typed by
    /// substituting the project type through `List` → `Stream` → `Function`. With no JDK the
    /// substitution dead-ends, the walk records no edge for `f.getPath()`, and a rename of that
    /// member silently misses every such call — the symptom being an edit list that covers the
    /// declaration and the plain call sites but skips the ones inside stream/optional chains.
    ///
    /// ## Why it is still project-only by DEFAULT
    ///
    /// Lending the engine the provider's full resolver fixes that, and costs too much to be the
    /// default. The walk is parallel, and every JDK / dependency lookup funnels through
    /// `JdkMemberIndex`'s single mutex — the JDK-8 `JarSource` is `!Sync`, so serializing is not
    /// an implementation detail to tune away. Turning it on made a 700-file project's index take
    /// far longer with every core busy, and until that walk finishes there is no engine at
    /// all: every name comes back "cannot be renamed".
    ///
    /// So the trade is explicit. Off: indexing is fast, and a rename misses call sites whose
    /// receiver is typed only through a library generic. On (`BENNU_RENAME_FULL_RESOLVER=1`): those
    /// call sites are found, and the first walk pays for decoding the classpath.
    ///
    /// `jdk_version` is read as the project's Java **language level**, to gate version-specific
    /// binding forms (records, pattern variables, lambda inferred params) during classification.
    pub fn for_project(
        index_dir: &Path,
        jdk_version: &str,
        project_simple_names: &[(String, String)],
        java_sources: Vec<(String, String)>,
        xml_sources: Vec<(String, String)>,
        shared_resolver: Option<Arc<dyn TypeResolver + Send + Sync>>,
        on_progress: &(dyn Fn(usize, usize) + Sync),
    ) -> Result<Self, String> {
        let mut project_types = HashMap::new();
        for (simple, binary) in project_simple_names {
            project_types.insert(simple.clone(), binary.clone());
        }
        // Whether to accept the loan is the CALLER's decision — it knows what the walk will cost on
        // this machine and this project. Here we only honour it.
        let resolver: Arc<dyn TypeResolver + Send + Sync> = match shared_resolver {
            Some(shared) => shared,
            None => Arc::new(project_only_resolver(index_dir, project_simple_names)?),
        };

        // Incremental, persisted reference walk: reuse the on-disk cache (keyed by per-file
        // content hash) where valid, re-walking only changed files + their dependents. The
        // cache lives at a STABLE path under the index base (the parent of the per-build gen
        // dir), so it survives across opens — a full walk only happens on the first open or a
        // structural type change.
        let cache_path = index_dir.parent().map(crate::refcache::cache_path);
        let prior = cache_path.as_deref().and_then(crate::refcache::load);

        let ref_input = into_source_files(java_sources);
        let built = build_reference_index_incremental(
            &ref_input,
            &*resolver,
            &project_types,
            prior,
            on_progress,
        );
        let index = built.index;
        if let (Some(path), Some(cache)) = (&cache_path, &built.cache_to_save) {
            // Off the critical path: the engine goes live now, the cache reaches the disk behind it.
            crate::refcache::save_in_background(path.clone(), cache.clone());
        }

        // The sources move back out of the walk input instead of being cloned into it.
        let java_files = into_plan_files(ref_input);
        let xml_files = xml_sources
            .into_iter()
            .map(|(path, source)| PlanFile { path, source })
            .collect();
        // Same view for both until the caller lends a fuller one (`with_policy_resolver`).
        let policy = RwLock::new(Policy::complete(Arc::clone(&resolver)));
        let subtypes = SubtypeMap::build(&index, &*resolver);
        Ok(Self {
            live: RwLock::new(Live::new(index, java_files, project_types, subtypes)),
            resolver,
            policy,
            xml_files,
            lang_level: LangLevel::from_version(jdk_version),
        })
    }

    /// Read the live half of the engine, recovering from a panicked writer rather than propagating
    /// it: a poisoned lock here would take find-usages, go-to and hover down for the rest of the
    /// session over one bad file.
    fn live(&self) -> std::sync::RwLockReadGuard<'_, Live> {
        self.live.read().unwrap_or_else(|p| p.into_inner())
    }

    /// Bring the reference index up to date with an edit to `file`, and with the edits it implies
    /// elsewhere. `source == None` is a delete.
    ///
    /// A file's edges depend on the *types other files declare*, so re-walking only the edited file
    /// is right exactly when the edit didn't change what that file declares. When it did — a method
    /// added, renamed or removed — every file resolving against those types is holding edges that
    /// were computed against the old shape, and they are re-walked too. That set comes from the
    /// index's own record of which buckets each file is in, so finding it costs no parsing.
    ///
    /// Returns how many files were re-walked (the edited one included), for logging.
    ///
    /// The edited file is refreshed under the write lock, briefly. The dependents are NOT: they are
    /// re-walked in parallel against a snapshot with no lock held, so go-to, hover and find-usages keep
    /// answering while a declaration change fans out, and only the swap-in takes the lock again.
    pub fn refresh_file(&self, file: &str, source: Option<&str>) -> usize {
        let (touched, appeared) = {
            let mut guard = self.live.write().unwrap_or_else(|p| p.into_inner());
            // Reborrow as a plain `&mut Live` so the fields below can be borrowed apart — the index
            // mutably while the type map is read. Through the guard's `DerefMut` they cannot be.
            let live = &mut *guard;

            // Done FIRST because the sweep reads `java_files` for the dependents, and one of them
            // could be this file.
            live.set_source(file, source);

            let before_types: Vec<String> = live.index.types_declared_in(file);
            let before_print = live.index.declaration_fingerprint(file);
            live.index.refresh_file(file, source, &*self.resolver, &live.project_types);
            let after_print = live.index.declaration_fingerprint(file);

            // A body-only edit — which is nearly every edit — changes nothing another file resolves
            // against, so it costs exactly one walk. Only a moved fingerprint earns the sweep.
            if before_print == after_print {
                return 1;
            }
            live.shape_generation += 1;

            // A type this file declares may be new, and until the map knows it every other file's walk
            // resolves the bare name to nothing. Additive on purpose: a type that went away leaves its
            // entry behind until the next full build, which resolves a name to a type that no longer
            // exists — strictly better than the alternative, where removing one class from a file
            // silently unresolves the ones still in it.
            let after_types = live.index.types_declared_in(file);
            if !after_types.is_empty() {
                let types = Arc::make_mut(&mut live.project_types);
                for binary in &after_types {
                    if let Some(simple) = binary.rsplit(['/', '$']).next() {
                        types.insert(simple.to_string(), binary.clone());
                    }
                }
            }

            // Re-file this file's types in the subtype map, so an `extends` or `implements` that just
            // changed is reflected in the override families a rename descends. Driven by the INDEX's
            // view of which types the file declares rather than by the resolver's: the resolver keeps
            // serving a deleted type out of the persisted index until a full rebuild, and a subtype the
            // map still believes in would have a rename plan edits into a class that is not there.
            for binary in &before_types {
                if !after_types.iter().any(|b| b == binary) {
                    live.subtypes.withdraw_type(binary);
                }
            }
            for binary in &after_types {
                live.subtypes.refresh_type(binary, &*self.resolver);
            }

            // Whatever this file declared before or declares now: a type that disappeared invalidates
            // its referrers exactly as much as one that appeared. A type that appeared also has
            // referrers the index does not know of yet — see `sweep_paths`.
            let appeared = appeared_types(&before_types, &after_types);
            let mut touched: HashSet<String> = before_types.into_iter().collect();
            touched.extend(after_types);
            (touched, appeared)
        };
        if touched.is_empty() {
            return 1;
        }
        1 + self.rewalk_dependents(&touched, &appeared, file)
    }

    /// Re-walk every file that resolves against one of `touched` (other than `edited`) and swap the
    /// results in. Returns how many files were swapped.
    ///
    /// Optimistic: capture under the read lock, walk with none, then take the write lock and apply
    /// only if the project's declaration shape is what the capture saw. If another declaration edit
    /// landed in between, the snapshot may have resolved names against a stale type map, so it is
    /// redone from the new state; after a few lost races it is done serially under the write lock —
    /// the old behaviour — so the result is always correct, merely not always concurrent.
    fn rewalk_dependents(&self, touched: &HashSet<String>, appeared: &[String], edited: &str) -> usize {
        const OPTIMISTIC_ATTEMPTS: usize = 3;
        for _ in 0..OPTIMISTIC_ATTEMPTS {
            let job = SweepJob::capture(&self.live(), touched, appeared, edited);
            if job.files.is_empty() {
                return 0;
            }
            let walked = job.walk(&*self.resolver);

            let mut guard = self.live.write().unwrap_or_else(|p| p.into_inner());
            let live = &mut *guard;
            if live.shape_generation != job.generation {
                continue;
            }
            let mut swapped = 0;
            for (planned, contribution) in job.files.iter().zip(walked) {
                // A dependent that was itself edited while the sweep ran has already been walked
                // against its newer text by that edit's own refresh; writing the older walk over it
                // would put the stale edges back.
                let current = live.slots.get(&planned.path).map(|&slot| &live.java_files[slot]);
                if current.is_some_and(|f| f.source == planned.source) {
                    live.index.replace_file(&planned.path, contribution);
                    swapped += 1;
                }
            }
            return swapped;
        }

        let mut guard = self.live.write().unwrap_or_else(|p| p.into_inner());
        let live = &mut *guard;
        let mut swapped = 0;
        for dep in sweep_paths(live, touched, appeared, edited) {
            let Some(&slot) = live.slots.get(&dep) else {
                continue; // not a project source we hold — nothing to re-walk it from
            };
            let text = live.java_files[slot].source.clone();
            live.index.refresh_file(&dep, Some(&text), &*self.resolver, &live.project_types);
            swapped += 1;
        }
        swapped
    }

    /// Visit every project Java source — `(path, text)` — as the index last saw it, without copying
    /// any. For a pass over the whole project that something other than the Java reference index has
    /// to make (queries that name a renamed field).
    pub fn for_each_java_source(&self, mut visit: impl FnMut(&str, &str)) {
        let live = self.live();
        for f in live.java_files.iter() {
            visit(&f.path, &f.source);
        }
    }

    /// Plan a rename at `file`:`offset` → the new name. `None` when the caret isn't on a
    /// renameable identifier. `source` is the (possibly-unsaved) current buffer text.
    pub fn plan(
        &self,
        file: &str,
        source: &str,
        offset: usize,
        new_name: &str,
    ) -> Option<RenamePlan> {
        // No full classpath yet → no verdict. See `with_provisional_policy`.
        let policy = self.full_policy()?;
        let live = self.live();
        rename_plan(
            &live.index,
            file,
            source,
            offset,
            new_name,
            &*self.resolver,
            &*policy,
            &live.project_types,
            &live.subtypes,
            &live.java_files,
            &self.xml_files,
            self.lang_level,
        )
    }

    /// Plan adding `param` to the method at `file`:`offset`.
    ///
    /// Wired like [`Self::plan`] — both resolvers, in both roles — because it asks the same two
    /// questions: who calls this (the index) and whether a library type binds it (the policy).
    pub fn add_parameter(
        &self,
        file: &str,
        source: &str,
        offset: usize,
        param: &crate::add_parameter::NewParameter,
        anchor: crate::add_parameter::Anchor,
    ) -> Option<crate::add_parameter::AddParameterPlan> {
        let policy = self.full_policy()?;
        let live = self.live();
        crate::add_parameter::add_parameter_plan(
            &live.index,
            file,
            source,
            offset,
            param,
            anchor,
            &*self.resolver,
            &*policy,
            &live.project_types,
            &live.subtypes,
            &live.java_files,
            self.lang_level,
        )
    }

    /// What a **safe delete** at `file`:`offset` would do, or why it will not.
    ///
    /// The same wiring as [`Self::plan`], and deliberately so: both resolvers, in both roles. The
    /// `policy` one carries the full classpath and answers the question that makes a delete refuse
    /// — "does this override something in a jar" — so passing the project-only resolver here would
    /// report every override of a JDK method as safely deletable. It is the same trap rename
    /// documents, and it has the same shape.
    pub fn safe_delete(&self, file: &str, source: &str, offset: usize) -> Option<SafeDelete> {
        let policy = self.full_policy()?;
        let live = self.live();
        crate::safe_delete::safe_delete_plan(
            &live.index,
            file,
            source,
            offset,
            &*self.resolver,
            &*policy,
            &live.project_types,
            &live.subtypes,
            &live.java_files,
            self.lang_level,
        )
    }

    /// How many places use **every declaration** in one buffer — the counts drawn above a file's
    /// members, and the greying-out of the ones nothing reaches.
    ///
    /// One parse and a lookup per declaration, rather than [`Self::find_usages`] thirty times: that
    /// one classifies a caret through the resolver, which is the right price for a keystroke and
    /// the wrong one for a whole file.
    ///
    /// Same wiring as [`Self::safe_delete`], and for the same reason — the `policy` resolver is
    /// what knows an override of a library method is reached from outside the project. With the
    /// walk resolver here, a file would come back with every `toString` greyed out.
    pub fn usage_marks(&self, source: &str) -> Vec<crate::usage_marks::UsageMark> {
        let Some(policy) = self.full_policy() else { return Vec::new() };
        let live = self.live();
        crate::usage_marks::usage_marks(&live.index, source, &*policy, &live.subtypes)
    }

    /// The binary name of the **type** declared at `file`:`offset`, if the caret is on one.
    ///
    /// The classification half of a rename, on its own. It costs an index + resolver lookup and
    /// touches no project sources, which is what lets a batch caller resolve a hundred carets and
    /// then plan them all in one pass — see [`plan_types`].
    pub fn classify_type(&self, file: &str, source: &str, offset: usize) -> Option<String> {
        let live = self.live();
        let target = classify_target(
            &live.index,
            file,
            source,
            offset,
            &*self.resolver,
            &live.project_types,
            self.lang_level,
        )?;
        match target {
            RenameTarget::Type { binary, .. } => Some(binary),
            _ => None,
        }
    }

    /// Plan several **type** renames in one pass over the project's sources — see [`plan_types`].
    ///
    /// The batch entry point exists because the per-type cost is a pass over every project file,
    /// so a bulk fix that calls [`plan`](Self::plan) once per type pays that pass once per type.
    /// Returns one bucket of edits per input rename, in order, plus whether the pass **completed**
    /// — see [`plan_types`], whose `on_file` this forwards.
    pub fn plan_types(
        &self,
        renames: &[TypeRename],
        on_file: &dyn Fn(usize, usize) -> bool,
    ) -> (Vec<Vec<Edit>>, bool) {
        let live = self.live();
        plan_types(
            &live.index,
            renames,
            &live.java_files,
            &self.xml_files,
            on_file,
        )
    }

    /// The project file declaring the type `binary`, if any — the index's answer, without lending
    /// the index itself out (it lives behind a lock now, so a borrow of it can't outlive the guard).
    pub fn file_declaring(&self, binary: &str) -> Option<String> {
        self.live().index.file_declaring(binary).map(str::to_string)
    }

    /// The sources a ghost accessor for `site`'s interface is derived from: the classes that
    /// implement it (read off the subtype map, from the live sources), or — when none does — the
    /// project files that mention every property the interface's accessors name.
    ///
    /// The second set is only worth reading when it is small; a name as common as `id` would
    /// otherwise parse half the project on a keystroke, for an answer that could not be certain.
    pub fn interface_getter_candidates(
        &self,
        site: &crate::interface_getters::InterfaceSite,
    ) -> crate::interface_getters::Candidates {
        /// More survivors than this and the evidence is too common to point at one class.
        const MAX_SCANNED: usize = 40;
        use crate::interface_getters::Candidates;
        let live = self.live();
        let source_of = |file: &str| live.slots.get(file).map(|&i| live.java_files[i].source.clone());
        let implementors: Vec<String> = live
            .subtypes
            .children(&site.binary_name())
            .iter()
            .filter_map(|binary| live.index.file_declaring(binary))
            .filter_map(source_of)
            .collect();
        if !implementors.is_empty() {
            return Candidates::Implementors(implementors);
        }
        let needles = site.needles();
        let scanned: Vec<String> = live
            .java_files
            .iter()
            .filter(|f| needles.iter().all(|(lower, upper)| f.source.contains(lower.as_str()) || f.source.contains(upper.as_str())))
            .take(MAX_SCANNED + 1)
            .map(|f| f.source.clone())
            .collect();
        Candidates::Scanned(if scanned.len() > MAX_SCANNED { Vec::new() } else { scanned })
    }

    /// Resolve the symbol at `file`:`offset` to its DECLARATION site (go-to-declaration).
    /// Runs the same caret classification find-usages / rename share, then returns the
    /// declaration NAME span + the owning **project** file (with 1-based line/col computed
    /// from the declaring file's source). `source` is the current (possibly-unsaved) buffer.
    ///
    /// `None` (never an error) when the caret isn't on a resolvable symbol, or when the
    /// declaration lives in a JDK / dep-jar (no project source declares it → nothing to
    /// open). A **local variable / parameter** resolves to its declarator in the CURRENT
    /// file (scope-exact); a **method / field** to its name token on the owner type's
    /// declaration; a **class / interface / enum** to its type-declaration name token.
    pub fn declaration(
        &self,
        file: &str,
        source: &str,
        offset: usize,
    ) -> Option<DeclarationLocation> {
        let live = self.live();
        resolve_declaration(
            &live.index,
            file,
            source,
            offset,
            &*self.resolver,
            &live.project_types,
            &live.java_files,
            self.lang_level,
        )
    }

    /// Find all usages of the symbol at `file`:`offset` (byte offset), for find-usages.
    /// Shares the engine's reference index + resolver with rename (same off-thread build).
    /// `source` is the current (possibly-unsaved) buffer. `None` when the caret isn't on a
    /// referenceable symbol (a local/param is scope-exact and not bucketed here).
    pub fn find_usages(&self, file: &str, source: &str, offset: usize) -> Option<ReferencesResult> {
        let live = self.live();
        let mut result = references(
            &live.index,
            file,
            source,
            offset,
            &*self.resolver,
            &live.project_types,
        )?;

        // A call is filed under the type it was WRITTEN against: `service.run()` on an interface-typed
        // receiver is a use of the interface's method, and nothing under the implementation's. Find
        // usages from the implementing method then reported a method nobody calls. The override
        // family is the same set a rename carries, so the two never disagree about what is "this
        // method".
        if let DeclKey::Method { owner, name } = result.target.clone() {
            let family = crate::rename::override_family(&*self.resolver, &live.subtypes, &owner, &name);
            let mut seen: HashSet<(String, usize)> =
                result.usages.iter().map(|u| (u.file.clone(), u.start)).collect();
            for member in family.iter().filter(|m| **m != owner) {
                let key = DeclKey::Method { owner: member.clone(), name: name.clone() };
                for usage in live.index.usages_of(&key) {
                    if seen.insert((usage.file.clone(), usage.start)) {
                        result.usages.push(usage.clone());
                    }
                }
            }
            result
                .usages
                .sort_by(|a, b| a.file.cmp(&b.file).then(a.start.cmp(&b.start)));
        }

        // A field's generated accessors are the field under another name, and on a class whose
        // accessors Lombok writes they are the ONLY way the field is used from outside — so without
        // this, find-usages on such a field reports a field nobody touches. The getter cannot be
        // asked about directly either: it has no declaration anywhere to put a caret on.
        //
        // Done here rather than in `references` because finding them needs the TEXT of the file
        // that declares the owner, which the index does not hold and the engine does.
        if let DeclKey::Field { owner, name } = result.target.clone() {
            // The text that declares the owner: the project's own file for a project type, and — for a
            // field in a LIBRARY source view, whose type no project file declares — the buffer the
            // caret is in. A `@Data` class from a dependency's `-sources.jar` is used through
            // `getX()` / `setX()` exactly like a project one; without this the search from its field
            // found a field nobody touches. `generated_aliases` reads nothing when the text does not
            // declare `owner`, so a caret in some other file costs a parse and answers nothing.
            let declaring = live
                .index
                .file_declaring(&owner)
                .and_then(|f| project_source(&live.java_files, f));
            if let Some(decl) = declaring.or_else(|| {
                live.index.file_declaring(&owner).is_none().then_some(source)
            }) {
                for alias in generated_aliases(decl, &owner, &name) {
                    let usages = live.index.usages_of(&alias.key).to_vec();
                    if !usages.is_empty() {
                        result.aliases.push(AliasUsages { label: alias.label, usages });
                    }
                }
            }
        }

        // A LIBRARY member — the caret is in a dependency's source view. The index holds no edge
        // into it (the walk records only project-owned members, see `refs`), so its uses are found
        // now, by walking the few project files that mention the name.
        let foreign = self.foreign_keys(&live, &result.target);
        if !foreign.is_empty() {
            let name = member_name(&result.target).unwrap_or_default().to_string();
            let candidates: Vec<(String, String)> = live
                .java_files
                .iter()
                .filter(|f| contains_word(&f.source, &name))
                .map(|f| (f.path.clone(), f.source.clone()))
                .collect();
            let project_types = Arc::clone(&live.project_types);
            // The walk below reads no live state: release it so an edit landing meanwhile waits on
            // nothing longer than the snapshot above.
            drop(live);
            let mut seen: HashSet<(String, usize)> =
                result.usages.iter().map(|u| (u.file.clone(), u.start)).collect();
            for usage in self.foreign_usages(&candidates, &project_types, &foreign) {
                if seen.insert((usage.file.clone(), usage.start)) {
                    result.usages.push(usage);
                }
            }
            result.usages.sort_by(|a, b| a.file.cmp(&b.file).then(a.start.cmp(&b.start)));
        }
        Some(result)
    }

    /// The keys whose uses the index does NOT hold for `target`: `target` itself when its owner is a
    /// library type, plus — for a method — every library type in its override family (a call is
    /// filed under the type it was written against, so `filter.accept(x)` on a library sub-interface
    /// is a use of the method asked about). Empty for a project member, and for a type: type
    /// references are recorded whoever declares them.
    fn foreign_keys(&self, live: &Live, target: &DeclKey) -> HashSet<DeclKey> {
        let (owner, name, method) = match target {
            DeclKey::Method { owner, name } => (owner, name, true),
            DeclKey::Field { owner, name } => (owner, name, false),
            DeclKey::Type { .. } => return HashSet::new(),
        };
        if self.resolver.is_project_type(owner) || live.index.file_declaring(owner).is_some() {
            return HashSet::new();
        }
        let mut keys = HashSet::from([target.clone()]);
        if method {
            let family = crate::rename::override_family(&*self.resolver, &live.subtypes, owner, name);
            for member in family {
                if !self.resolver.is_project_type(&member) {
                    keys.insert(DeclKey::Method { owner: member, name: name.clone() });
                }
            }
        }
        keys
    }

    /// The uses of `wanted` (library-owned keys) in `files`, walked in parallel with the fullest
    /// resolver there is: the policy one, when the classpath has landed, sees the dependency types
    /// the walk's own JDK-only view cannot — so a call reached through an inherited library member
    /// is filed under the type that declares it, which is the one the caret classified to.
    fn foreign_usages(
        &self,
        files: &[(String, String)],
        project_types: &HashMap<String, String>,
        wanted: &HashSet<DeclKey>,
    ) -> Vec<UsageLocation> {
        let policy = self.full_policy();
        let resolver: &(dyn TypeResolver + Send + Sync) = match policy.as_deref() {
            Some(full) => full,
            None => &*self.resolver,
        };
        parallel_map(files, |(path, source)| {
            crate::refs::foreign_usages_in(path, source, resolver, project_types, wanted)
        })
        .into_iter()
        .flatten()
        .collect()
    }

    /// The root of a call (`calls`) or type hierarchy for the symbol at `file`:`offset`, or `[]`
    /// when the caret is not on one that can be built from. `source` is the current buffer.
    ///
    /// Shares the caret classifier with find-usages and rename, so the three agree about what the
    /// caret is on before they ever differ about what to do with it.
    pub fn prepare_hierarchy(
        &self,
        file: &str,
        source: &str,
        offset: usize,
        calls: bool,
    ) -> Vec<HierarchyItem> {
        let live = self.live();
        let Some(key) = classify_caret(
            &live.index,
            file,
            source,
            offset,
            &*self.resolver,
            &live.project_types,
        ) else {
            return Vec::new();
        };
        crate::hierarchy::prepare(&self.hierarchy_ctx(&live), &key, calls)
    }

    /// What the caret is on or uses, as the declaration key find-usages and rename share. The
    /// classification half of [`implementations`](Self::implementations), for a caller that needs
    /// only the name (a framework resolver keyed by owner + method).
    pub fn key_at(&self, file: &str, source: &str, offset: usize) -> Option<DeclKey> {
        let live = self.live();
        self.classify_wide(&live, file, source, offset)
    }

    /// [`classify_caret`] with the FULL resolver when there is one — the choice `hover` makes, for
    /// the same reason. The walk resolver is project-only and cannot name a library type, so a caret
    /// on `OncePerRequestFilter` classified to nothing and "go to implementation" had no key to ask
    /// about. Find-usages must keep the walk's own keys; a question about what a name *means* can
    /// afford the wider view.
    fn classify_wide(&self, live: &Live, file: &str, source: &str, offset: usize) -> Option<DeclKey> {
        let policy = self.full_policy();
        let resolver: &dyn TypeResolver = match policy.as_deref() {
            Some(full) => full,
            None => &*self.resolver,
        };
        classify_caret(&live.index, file, source, offset, resolver, &live.project_types)
    }

    /// The declaration the caret is on (or uses), with what implements / overrides it — "go to
    /// implementation". `None` when the caret classifies to nothing; an empty list when the
    /// declaration is real but nothing builds on it. Same classifier as find-usages and hierarchy.
    pub fn implementations(
        &self,
        file: &str,
        source: &str,
        offset: usize,
    ) -> Option<(DeclKey, Vec<HierarchyItem>)> {
        let live = self.live();
        let key = self.classify_wide(&live, file, source, offset)?;
        let items = crate::hierarchy::implementations(&self.hierarchy_ctx(&live), &key);
        Some((key, items))
    }

    /// One level of a hierarchy, expanded from a node's own handle.
    pub fn hierarchy_step(
        &self,
        handle: &HierarchyHandle,
        direction: HierarchyDirection,
    ) -> Vec<HierarchyItem> {
        let live = self.live();
        crate::hierarchy::step(&self.hierarchy_ctx(&live), handle, direction)
    }

    /// The four things a hierarchy question is answered from, from ONE read of the live state —
    /// see [`HierarchyCtx`] for why they cannot be gathered separately.
    fn hierarchy_ctx<'a>(&'a self, live: &'a Live) -> HierarchyCtx<'a> {
        HierarchyCtx {
            index: &live.index,
            files: &live.java_files,
            resolver: &*self.resolver,
            subtypes: &live.subtypes,
            slots: &live.slots,
        }
    }

    /// The inherited ("super") members of the type declared at `file`:(`type_name`,`line`) —
    /// the Structure panel's lazy "Inherited" bucket. Resolves the type's binary name off its
    /// declaring source, then collects the members of its SUPERCLASS + INTERFACES recursively
    /// (NOT the type's own members), deduping overrides, tagging each with its declaring FQCN
    /// + visibility + (for a project supertype) a source file+line. `[]` when the type can't
    /// be resolved in `file`. Shares the engine's resolver + java sources (same off-thread
    /// build) with completion / rename.
    pub fn inherited_members(
        &self,
        file: &str,
        type_name: &str,
        line: i64,
    ) -> Vec<InheritedMember> {
        inherited_members(&*self.resolver, &self.live().java_files, file, type_name, line)
    }

    /// Resolve the symbol at `file`:`offset` to a hover card (signature + kind + owner).
    /// Shares the engine's classifier + resolver with rename/find-usages (same off-thread
    /// build). `source` is the current (possibly-unsaved) buffer. `None` when the caret
    /// isn't on a symbol we can classify (a local variable / parameter isn't keyed here).
    pub fn hover(&self, file: &str, source: &str, offset: usize) -> Option<HoverInfo> {
        // Classified with the FULL resolver when there is one — the same choice `card_for_key`
        // makes below, for the same reason, one step earlier.
        //
        // The walk resolver is project-only, and project-only `resolve_simple_name` stops before
        // the one probe that reads an import-on-demand of a LIBRARY package: a bare name bound by
        // `import org.springframework.stereotype.*;` came back as nothing, so `@Service` under a
        // star import had no key and no card, while the same annotation under
        // `import org.springframework.stereotype.Service;` hovered fine — a single-type import binds
        // before any probe. Not an annotation problem at all; every star-imported library type did it.
        //
        // Hover can afford the difference where find-usages cannot. Find-usages has to produce the
        // key the walk filed its edges under, and the walk runs project-only; a hover only has to
        // name what is under the caret. A PROJECT type still keys identically either way, because
        // `project_types` answers before any resolver is asked.
        let policy = self.full_policy();
        let resolver: &dyn TypeResolver = match policy.as_deref() {
            Some(full) => full,
            None => &*self.resolver,
        };
        let key = {
            let live = self.live();
            classify_caret(&live.index, file, source, offset, resolver, &live.project_types)?
        };
        // How many arguments the call under the caret passes, and — when the applicability rules can
        // tell — which overload it binds to: `uri(b -> …)` and `uri(someUri)` pass one argument each
        // and are different methods. Only a method has overloads worth the extra parse.
        let argc = bennu_java::prelude::call_arity_at(source, offset);
        let overload = matches!(key, DeclKey::Method { .. })
            .then(|| bennu_java::prelude::call_overload_at(source, offset, resolver))
            .flatten();
        Some(self.card_for_key(&key, argc, overload.as_ref().map(|m| m.params.as_slice())))
    }

    /// The hover card for a symbol named **directly**, rather than found under a caret.
    ///
    /// What the completion popup's documentation panel asks (`bennu_completion_doc`). The
    /// candidate list already resolved which type declares each item, so there is no caret left
    /// to classify — only the key, which the item carries as its `owner`.
    ///
    /// `member` is the field or method name, or `None` for the type itself. `is_field` tells the
    /// two apart, because Java lets one name be both — and the caller knows: the completion item
    /// whose documentation this is came out of the same member walk that decided its kind.
    pub fn member_card(
        &self,
        owner: &str,
        member: Option<&str>,
        is_field: bool,
    ) -> Option<HoverInfo> {
        let key = match member {
            None => DeclKey::Type { binary: owner.to_string() },
            Some(name) if is_field => {
                DeclKey::Field { owner: owner.to_string(), name: name.to_string() }
            }
            Some(name) => DeclKey::Method { owner: owner.to_string(), name: name.to_string() },
        };
        Some(self.card_for_key(&key, None, None))
    }

    /// The card for a resolved [`DeclKey`] — the half of [`Self::hover`] after the caret has been
    /// classified, shared so a card asked for by name says exactly what a card asked for by
    /// position says.
    fn card_for_key(
        &self,
        key: &DeclKey,
        argc: Option<usize>,
        overload: Option<&[bennu_java::prelude::TypeRef]>,
    ) -> HoverInfo {
        // The FULL resolver when there is one, and not the walk's.
        //
        // The walk resolver is project-only by design (see `for_project`), so `members_of` on
        // anything from a jar answers `None` — and every question the card asks it then falls back:
        // `@Bean` was reported as a **class** because "is it an annotation" is read off the class
        // flags, and a library member's signature was the synthesized `name(…)` for the same
        // reason. It is the same trap rename and safe delete document, arriving here as a card
        // that calls every library type a class.
        //
        // Cost is one memoized `members_of` on a card that already reads an archive off disk to
        // find the library's Javadoc.
        let policy = self.full_policy();
        let resolver: &dyn TypeResolver = match policy.as_deref() {
            Some(full) => full,
            None => &*self.resolver,
        };
        let mut info = hover_for_call(key, resolver, argc, overload);
        // Best-effort: attach the leading Javadoc of the PROJECT declaration this key
        // resolves to (None for a classpath-only / JDK symbol we can't read the source of) — the
        // declaration of the overload the call binds to, the same one go-to opens.
        info.doc = self.project_doc_for_key(key, overload);
        // A constant's value beside its type — `int MAX = 42`. What a reader hovers a constant to
        // find out, and the one thing its name and type do not say.
        if let Some(value) = self.constant_value_for(key, info.owner.as_deref(), resolver) {
            info.signature = format!("{} = {value}", info.signature);
        }
        info
    }

    /// The value of the constant field `key` names, as source text: a project field's initializer
    /// (read from the file declaring it), else a library field's `ConstantValue`. `None` for anything
    /// that is not a field, or not a constant.
    ///
    /// Asked of the type that **declares** the field (`declaring`, from the card), not the one it was
    /// reached through: `Sub.MAX` is written in `Base`, and so is its value.
    fn constant_value_for(
        &self,
        key: &DeclKey,
        declaring: Option<&str>,
        resolver: &dyn TypeResolver,
    ) -> Option<String> {
        let DeclKey::Field { owner, name } = key else { return None };
        let owner = declaring.unwrap_or(owner);
        let declared = DeclKey::Field { owner: owner.to_string(), name: name.clone() };
        let live = self.live();
        if let Some(file) = live.index.file_declaring(owner) {
            let source = project_source(&live.java_files, file)?;
            return crate::constant_value::project_constant(source, &declared);
        }
        drop(live);
        resolver.constant_value(owner, name)
    }

    /// Extract the leading Javadoc (`/** … */`) of the project declaration `key` names. `None` when
    /// the declaration isn't in a project source (a JDK / dep-jar symbol) or carries no Javadoc.
    /// Best-effort — a parse/lookup miss just yields `None`.
    ///
    /// It asks the reference index which file declares the owning type and parses **that one**.
    /// The previous version walked every `.java` in the project, running a full tree-sitter parse
    /// per file — and, when the declaration it found carried no Javadoc (the common case in a
    /// legacy codebase), kept going through the rest anyway. On a 1300-file project that is 1300
    /// parses for one tooltip, which is why hovering a method took an age while hovering a local
    /// variable (one parse, on the fallback path) was instant.
    ///
    /// `overload` is the parameter list of the overload a call binds to, when known: each overload
    /// carries its own block, and the doc must be the one above the declaration go-to would open.
    fn project_doc_for_key(
        &self,
        key: &DeclKey,
        overload: Option<&[bennu_java::prelude::TypeRef]>,
    ) -> Option<String> {
        let live = self.live();
        let file = live.index.file_declaring(key.owner_binary())?;
        let source = project_source(&live.java_files, file)?;
        let decl_start = decl_site_for_key(source, key, overload)?;
        bennu_java::prelude::leading_javadoc(source, decl_start)
    }
}

/// The simple name of a member key; `None` for a type.
fn member_name(key: &DeclKey) -> Option<&str> {
    match key {
        DeclKey::Method { name, .. } | DeclKey::Field { name, .. } => Some(name),
        DeclKey::Type { .. } => None,
    }
}

/// Whether `text` contains `word` as a whole Java identifier — the cheap filter that decides which
/// files an on-demand walk reads. A false positive costs one walk; a false negative would lose a use,
/// so it errs wide: a comment or string mentioning the name passes too.
fn contains_word(text: &str, word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    let is_ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i].chars().next_back().map_or(true, |c| !is_ident(c));
        let after = text[i + word.len()..].chars().next().map_or(true, |c| !is_ident(c));
        before && after
    })
}

#[cfg(test)]
mod tests {
    use super::{appeared_types, contains_word};

    #[test]
    fn a_renamed_or_added_type_appears_and_a_kept_one_does_not() {
        let before = vec!["p/Foo".to_string(), "p/Keep".to_string()];
        let after = vec!["p/Bar".to_string(), "p/Keep".to_string(), "p/Bar$Inner".to_string()];
        assert_eq!(appeared_types(&before, &after), vec!["Bar".to_string(), "Inner".to_string()]);
        assert!(appeared_types(&after, &after).is_empty(), "a body edit makes nothing appear");
        assert!(appeared_types(&before, &[]).is_empty(), "a delete makes nothing appear");
    }

    #[test]
    fn a_word_match_is_bounded_by_identifier_characters() {
        assert!(contains_word("return PredicateFilters.exactValue(name);", "exactValue"));
        assert!(contains_word("exactValue", "exactValue"));
        assert!(!contains_word("exactValues(x)", "exactValue"), "a longer name is another name");
        assert!(!contains_word("my_exactValue()", "exactValue"));
        assert!(!contains_word("$exactValue", "exactValue"), "`$` is part of a Java identifier");
        assert!(contains_word("a.èx; x.accept()", "accept"), "non-ASCII text before the hit is fine");
        assert!(!contains_word("anything", ""));
    }
}
