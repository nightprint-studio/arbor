//! Cross-file references / find-usages + the caret classifier both find-usages and
//! rename key off (docs §5 #7, #10-12).
//!
//! The inverse of the Phase-1 receiver inference: Phase-1 resolves a `receiver.member`
//! use site to its declaring type; here we run that resolution over EVERY use site in the
//! project and bucket the results by the declaration they resolve to, building the reverse
//! map
//!
//! ```text
//!   Declaration (a type FQN, or a method/field on a type)  →  Vec<UsageLocation>
//! ```
//!
//! A `references(file, offset)` query picks the declaration under the caret and returns
//! its usage bucket. Unresolved sites are skipped, never fatal — a receiver we can't type
//! (missing dep, flow-typed, static-on-name) simply contributes no edge.
//!
//! The classifier is shared with rename: [`classify_caret`] yields the [`DeclKey`] a
//! reference query keys off; [`classify_target`] is its rename superset that also
//! recognises a **local variable / parameter** (which find-usages doesn't bucket).

use std::collections::{HashMap, HashSet};

use bennu_java::prelude::{
    extract_symbols_from_root, infer_receiver_type_at, infer_receiver_type_cached, parent_of, FileSymbols,
    InferCache, ParentTable,
    TypeRef as JTypeRef,
    TypeResolver,
};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tree_sitter::Node;

/// The project's Java language level — gates recognition of version-specific binding forms
/// (a Java-8 project has no records or pattern variables). Level `0` means "unknown" (the
/// project JDK wasn't detected) and ENABLES every construct, so go-to never silently breaks
/// on valid source just because the level couldn't be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LangLevel(pub u32);

impl LangLevel {
    /// Parse a Maven/JDK version (`"1.8"`, `"8"`, `"11"`, `"17.0.2"`, `"21-ea"`) to its Java
    /// feature number (8, 11, 17, 21). Unparseable / empty → `0` ("unknown", all enabled).
    pub fn from_version(v: &str) -> Self {
        let major = v
            .trim()
            .trim_start_matches("1.") // "1.8" → "8"; "17" is untouched
            .split(['.', '-', '_'])
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        LangLevel(major)
    }

    /// Whether the level is at least `min` (an unknown level `0` counts as "yes" — never gate
    /// OUT a construct when the level wasn't detected).
    fn at_least(self, min: u32) -> bool {
        self.0 == 0 || self.0 >= min
    }

    /// Lambda inferred parameters `(x, y) -> …` — Java 8.
    fn lambda_inferred(self) -> bool {
        self.at_least(8)
    }

    // No `records()` gate any more. It existed to decide whether a record component counted as a
    // *local* binding, and a component is never a local at any language level — it is a member.
    // Renaming one has to reach its accessor, which a local rename cannot do.

    /// `instanceof` / `switch` pattern variables (`o instanceof String s`) — Java 16.
    fn patterns(self) -> bool {
        self.at_least(16)
    }
}

/// What a declaration *is*: a type, or a member (method/field) owned by a type. The key
/// the reverse map buckets usages under.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeclKey {
    /// A type declaration, identified by its JVM binary name (`com/acme/Order`).
    Type { binary: String },
    /// A method on a type: owner binary name + method simple name. (Overloads collapse to
    /// one key — see the honest-limits note; Phase-3 does not resolve by arity.)
    Method { owner: String, name: String },
    /// A field on a type: owner binary name + field simple name.
    Field { owner: String, name: String },
}

impl DeclKey {
    /// A short human label for a preview / results header.
    pub fn label(&self) -> String {
        match self {
            DeclKey::Type { binary } => format!("type {}", binary.replace('/', ".")),
            DeclKey::Method { owner, name } => {
                format!("method {}.{}()", owner.replace('/', "."), name)
            }
            DeclKey::Field { owner, name } => format!("field {}.{}", owner.replace('/', "."), name),
        }
    }

    /// The binary name of the TYPE this key references — the type itself, or the owner of a
    /// member. The incremental cache keys reverse-dependencies off this: a file "depends on"
    /// every type binary its edges resolve to, so when that type's file changes the referring
    /// file is re-walked.
    pub fn owner_binary(&self) -> &str {
        match self {
            DeclKey::Type { binary } => binary,
            DeclKey::Method { owner, .. } => owner,
            DeclKey::Field { owner, .. } => owner,
        }
    }
}

/// One resolved use site of a declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageLocation {
    /// Absolute path to the file the use is in.
    pub file: String,
    /// Start byte offset of the referencing identifier.
    pub start: usize,
    /// End byte offset (exclusive).
    pub end: usize,
    /// 1-based line of the reference (computed from `start`).
    pub line: usize,
    /// 1-based column of the reference.
    pub col: usize,
    /// The source line text (trimmed), for a preview in the results list.
    pub preview: String,
}

/// The built reverse index: `declaration → its use sites`, across the whole project.
pub struct ReferenceIndex {
    by_decl: HashMap<DeclKey, Vec<UsageLocation>>,
    /// Per-file parsed symbols, kept so a `references(file, offset)` can classify the
    /// caret against the declaration it sits on.
    file_symbols: HashMap<String, FileSymbols>,
    /// Use sites attempted / resolved (the resolve rate, for logging).
    pub attempted: usize,
    pub resolved: usize,
    /// Every qualified member access the walk could not type, grouped by the MEMBER NAME written
    /// at the site. Keyed by name because that is the question a rename asks: "is there anywhere
    /// spelling this name that I cannot see?" — see [`ReferenceIndex::unresolved_named`].
    unresolved_by_name: HashMap<String, Vec<UsageLocation>>,
    /// Which buckets each file put something in — see [`FileFootprint`].
    footprints: HashMap<String, FileFootprint>,
    /// Reverse lookups over the two per-file tables above — see [`FileLookups`].
    lookups: FileLookups,
}

impl DeclKey {
    /// Heap the key's names own.
    fn heap_estimate(&self) -> usize {
        match self {
            DeclKey::Type { binary } => binary.capacity(),
            DeclKey::Method { owner, name } | DeclKey::Field { owner, name } => owner.capacity() + name.capacity(),
        }
    }
}

/// What the reference index holds, for the memory breakdown.
pub struct ReferenceMemory {
    /// Use sites kept, resolved and unresolved.
    pub usages: usize,
    /// An estimate of the heap those use sites and their keys own.
    pub bytes: usize,
    /// Files whose parsed symbols are kept — counted, not sized: see `crate::memory`.
    pub files: usize,
}

impl ReferenceIndex {
    /// What this index holds. The use sites are the part that grows with the size of a project:
    /// each carries its file's path and a preview of its line, both as owned strings, so a symbol
    /// used ten thousand times owns ten thousand copies of both.
    pub fn memory_estimate(&self) -> ReferenceMemory {
        fn sites(list: &Vec<UsageLocation>) -> usize {
            list.capacity() * std::mem::size_of::<UsageLocation>()
                + list.iter().map(|u| u.file.capacity() + u.preview.capacity()).sum::<usize>()
        }
        let decl_slot = std::mem::size_of::<DeclKey>() + std::mem::size_of::<Vec<UsageLocation>>() + 1;
        let name_slot = std::mem::size_of::<String>() + std::mem::size_of::<Vec<UsageLocation>>() + 1;
        let bytes = self.by_decl.capacity() * decl_slot
            + self.by_decl.iter().map(|(k, v)| k.heap_estimate() + sites(v)).sum::<usize>()
            + self.unresolved_by_name.capacity() * name_slot
            + self.unresolved_by_name.iter().map(|(k, v)| k.capacity() + sites(v)).sum::<usize>();
        let usages = self.by_decl.values().map(Vec::len).sum::<usize>()
            + self.unresolved_by_name.values().map(Vec::len).sum::<usize>();
        ReferenceMemory { usages, bytes, files: self.file_symbols.len() }
    }
}

/// Where one file's contribution landed, so it can be taken back out again.
///
/// The index is a merge: every file's edges are poured into shared buckets keyed by declaration,
/// and once poured there is nothing in a bucket that says which file an entry came from except the
/// entry's own path. Withdrawing a file without this means visiting every bucket in the project to
/// ask — which is the whole index, on every keystroke. The footprint turns that into a visit to the
/// handful of buckets the file actually touched.
///
/// It also carries the file's share of the resolve counters, which are sums: subtracting on
/// withdrawal is what keeps them a count of what is currently in the index rather than of
/// everything ever walked into it.
#[derive(Default, Clone)]
struct FileFootprint {
    /// The declaration buckets this file has entries in (deduplicated).
    keys: Vec<DeclKey>,
    /// The unresolved-name buckets this file has entries in (deduplicated).
    names: Vec<String>,
    attempted: usize,
    resolved: usize,
}

/// Two reverse lookups over the per-file tables, so the questions "which file declares this type" and
/// "which files resolve against these types" are a hash probe instead of a scan of every file.
///
/// Both used to walk the whole project per call — `file_declaring` once per classified caret and per
/// hover, `dependents_of` on every edit that moves a declaration fingerprint. Maintained by the same
/// two places that maintain `file_symbols` / `footprints` (absorb and withdraw), so they cannot drift.
#[derive(Default)]
struct FileLookups {
    /// Dotted FQN → the files declaring it (normally one; a vec because a duplicate class across two
    /// source roots must not make withdrawing one of them forget the other).
    declarers: HashMap<String, Vec<Arc<str>>>,
    /// Owner binary → the files with at least one edge resolving to it.
    owner_files: HashMap<String, HashSet<Arc<str>>>,
}

impl FileLookups {
    fn add_declarations(&mut self, path: &Arc<str>, symbols: &FileSymbols) {
        for t in &symbols.types {
            self.declarers.entry(t.fqn.clone()).or_default().push(Arc::clone(path));
        }
    }

    fn remove_declarations(&mut self, path: &str, symbols: &FileSymbols) {
        for t in &symbols.types {
            if let Some(files) = self.declarers.get_mut(t.fqn.as_str()) {
                files.retain(|f| &**f != path);
                if files.is_empty() {
                    self.declarers.remove(t.fqn.as_str());
                }
            }
        }
    }

    fn add_dependencies(&mut self, path: &Arc<str>, keys: &[DeclKey]) {
        for key in keys {
            let owner = key.owner_binary();
            match self.owner_files.get_mut(owner) {
                Some(files) => {
                    files.insert(Arc::clone(path));
                }
                None => {
                    self.owner_files
                        .insert(owner.to_string(), HashSet::from([Arc::clone(path)]));
                }
            }
        }
    }

    fn remove_dependencies(&mut self, path: &str, keys: &[DeclKey]) {
        for key in keys {
            let owner = key.owner_binary();
            if let Some(files) = self.owner_files.get_mut(owner) {
                files.remove(path);
                if files.is_empty() {
                    self.owner_files.remove(owner);
                }
            }
        }
    }
}

/// Pour one file's `(bucket key, use site)` pairs into the shared buckets and record each distinct
/// key once in `touched`.
///
/// A hash set decides "seen already": the `Vec::contains` this replaced was O(edges × distinct keys)
/// per file, and it runs on every edit through [`ReferenceIndex::refresh_file`]. Each distinct key is
/// cloned exactly once (into the set); `touched` ends up holding the same keys, in arbitrary order —
/// nothing reads the order, only membership.
fn pour_edges<K: Eq + std::hash::Hash + Clone>(
    buckets: &mut HashMap<K, Vec<UsageLocation>>,
    touched: &mut Vec<K>,
    edges: Vec<(K, UsageLocation)>,
) {
    let mut seen: HashSet<K> = HashSet::new();
    for (key, usage) in edges {
        if !seen.contains(&key) {
            seen.insert(key.clone());
        }
        buckets.entry(key).or_default().push(usage);
    }
    touched.extend(seen);
}

impl ReferenceIndex {
    /// Every usage of a declaration key (empty when none / unknown key).
    pub fn usages_of(&self, key: &DeclKey) -> &[UsageLocation] {
        self.by_decl.get(key).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// Re-walk one file and swap its contribution into the index, in place.
    ///
    /// The index is otherwise a build artefact: it is walked once when the project opens and stays
    /// as it was until something rebuilds it. That is why a method you had just written had no
    /// usages and the one you had just stopped calling still had its old one — find-usages was
    /// answering from the project as it looked when you opened it, while go-to (which classifies
    /// against the live buffer through the resolver) answered from the project as it is.
    ///
    /// Cost is one file's parse and walk, and the withdrawal visits only the buckets that file is
    /// actually in (see [`FileFootprint`]) — so this is proportional to the file, not the project,
    /// and can run on every debounced edit.
    ///
    /// `source == None` removes the file (a delete).
    pub fn refresh_file(
        &mut self,
        path: &str,
        source: Option<&str>,
        resolver: &dyn TypeResolver,
        project_types: &HashMap<String, String>,
    ) {
        self.withdraw_file(path);
        let Some(src) = source else { return };
        self.absorb(path, walk_file(path, src, resolver, project_types));
    }

    /// [`refresh_file`](Self::refresh_file) for a file that was already walked elsewhere (see
    /// [`walk_file`]): withdraw the old contribution and pour the new one in. Splitting the walk (pure,
    /// expensive, needs no index) from the swap (cheap, needs `&mut self`) is what lets a caller run
    /// many walks in parallel and hold the index's write lock only for the swaps.
    pub(crate) fn replace_file(&mut self, path: &str, walked: FileContribution) {
        self.withdraw_file(path);
        self.absorb(path, walked);
    }

    /// Take a file's entries back out of every bucket it is in, and un-count its stats.
    fn withdraw_file(&mut self, path: &str) {
        if let Some(old) = self.file_symbols.remove(path) {
            self.lookups.remove_declarations(path, &old);
        }
        let Some(fp) = self.footprints.remove(path) else { return };
        self.lookups.remove_dependencies(path, &fp.keys);
        self.attempted = self.attempted.saturating_sub(fp.attempted);
        self.resolved = self.resolved.saturating_sub(fp.resolved);
        for key in &fp.keys {
            if let Some(bucket) = self.by_decl.get_mut(key) {
                bucket.retain(|u| u.file != path);
                if bucket.is_empty() {
                    self.by_decl.remove(key);
                }
            }
        }
        for name in &fp.names {
            if let Some(bucket) = self.unresolved_by_name.get_mut(name) {
                bucket.retain(|u| u.file != path);
                if bucket.is_empty() {
                    self.unresolved_by_name.remove(name);
                }
            }
        }
    }

    /// Pour a freshly-walked file's contribution in, recording where it landed.
    fn absorb(&mut self, path: &str, c: FileContribution) {
        self.attempted += c.attempted;
        self.resolved += c.resolved;
        let mut fp =
            FileFootprint { attempted: c.attempted, resolved: c.resolved, ..FileFootprint::default() };
        pour_edges(&mut self.by_decl, &mut fp.keys, c.edges);
        pour_edges(&mut self.unresolved_by_name, &mut fp.names, c.unresolved);
        let shared_path: Arc<str> = Arc::from(path);
        self.lookups.add_declarations(&shared_path, &c.symbols);
        self.lookups.add_dependencies(&shared_path, &fp.keys);
        self.file_symbols.insert(path.to_string(), c.symbols);
        self.footprints.insert(path.to_string(), fp);
    }

    /// The binary names of the types `path` declares, as the index currently understands it.
    ///
    /// Read *before* a refresh and compared with the same read *after*, this is how a change to a
    /// file's declaration surface is noticed: what other files resolve against is the set of types
    /// a file declares, so a change to it is exactly the change their edges depend on.
    pub fn types_declared_in(&self, path: &str) -> Vec<String> {
        self.file_symbols
            .get(path)
            .map(|s| s.types.iter().map(|t| t.fqn.replace('.', "/")).collect())
            .unwrap_or_default()
    }

    /// A fingerprint of everything about `path` that another file could resolve against: the types
    /// it declares, their supertypes, and the names and shapes of their members.
    ///
    /// It exists to answer one question cheaply — *did this edit change anything outside this
    /// file?* Typing inside a method body doesn't, and that is the overwhelming majority of edits;
    /// only when the fingerprint moves is it worth re-walking the files that resolve against these
    /// types. Deliberately blind to bodies, spans and modifiers-that-aren't-visibility: those change
    /// on every keystroke and change nothing anybody else resolves.
    pub fn declaration_fingerprint(&self, path: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let Some(syms) = self.file_symbols.get(path) else { return 0 };
        syms.package.hash(&mut h);
        for t in &syms.types {
            t.fqn.hash(&mut h);
            t.kind.hash(&mut h);
            t.type_params.hash(&mut h);
            t.extends.hash(&mut h);
            t.implements.hash(&mut h);
            for m in &t.methods {
                m.name.hash(&mut h);
                m.return_type_text.hash(&mut h);
                m.is_static.hash(&mut h);
                m.visibility.hash(&mut h);
                m.params.len().hash(&mut h);
                for p in &m.params {
                    p.type_text.hash(&mut h);
                }
            }
            for f in &t.fields {
                f.name.hash(&mut h);
                f.type_text.hash(&mut h);
                f.is_static.hash(&mut h);
                f.visibility.hash(&mut h);
            }
        }
        h.finish()
    }

    /// Every file with an edge resolving to one of `owners` — the files whose view of those types
    /// is now out of date, and so the files that have to be re-walked after they change.
    ///
    /// `exclude` is the file that changed: it has already been refreshed and re-walking it a second
    /// time would be pure cost.
    pub fn dependents_of(&self, owners: &HashSet<String>, exclude: &str) -> Vec<String> {
        let mut found: HashSet<&str> = HashSet::new();
        for owner in owners {
            if let Some(files) = self.lookups.owner_files.get(owner.as_str()) {
                found.extend(files.iter().map(|f| &**f));
            }
        }
        found.remove(exclude);
        // Sorted so the re-walk order (and any log of it) is the same run to run.
        let mut out: Vec<String> = found.into_iter().map(str::to_string).collect();
        out.sort_unstable();
        out
    }

    /// Every place this project writes `.<name>` on a receiver the walk could not type.
    ///
    /// These are the sites a rename of `name` cannot account for. The code is almost certainly
    /// correct — it is the walk that fell short — which is exactly why they matter: an edit plan
    /// built without them looks complete and is not.
    pub fn unresolved_named(&self, name: &str) -> &[UsageLocation] {
        self.unresolved_by_name
            .get(name)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// Every type this project declares, as a binary name — nested and ANONYMOUS ones included.
    ///
    /// The project's simple→binary map cannot answer this: it keeps one binary per simple name, so
    /// a project with thirty classes called `Builder` offers exactly one of them. Anything that
    /// searches the project's types (an override family, say) and reads that map is searching a
    /// list with twenty-nine types missing, and the ones it misses are precisely the ones whose
    /// name repeats — which is what a nested helper class IS.
    pub fn project_type_binaries(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .file_symbols
            .values()
            .flat_map(|fs| fs.types.iter().map(|t| t.fqn.replace('.', "/")))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The number of distinct declarations that have at least one recorded usage.
    pub fn declared_with_usages(&self) -> usize {
        self.by_decl.len()
    }

    /// The parsed symbols of a file (for the caret classifier). `None` if not indexed.
    /// Every indexed project file with its extracted symbols — for a question the per-name tables
    /// cannot answer, such as which types *write* a given supertype in their `extends` clause.
    pub fn all_symbols(&self) -> impl Iterator<Item = (&String, &FileSymbols)> {
        self.file_symbols.iter()
    }

    pub fn symbols(&self, file: &str) -> Option<&FileSymbols> {
        self.file_symbols.get(file)
    }

    /// The project file that DECLARES the type with JVM binary name `type_binary`
    /// (`it/acme/Foo`, or `it/acme/Outer.Inner` for a nested type). `None` when no indexed
    /// project source declares it. Go-to keys the member/type declaration lookup off this so a
    /// same-named member in a *different* class can't hijack the jump.
    /// The project file declaring `type_binary`, if a project source declares it.
    ///
    /// Accepts **both spellings of a nested type**. The project model names one from source —
    /// `p.Outer.Inner`, all dots — while the JVM names it `p/Outer$Inner`, and a binary that came
    /// back from bytecode (a generic signature, a classpath member lookup) carries the `$` form.
    /// Comparing only the dotted form meant a nested type of the project's own, once compiled into
    /// `target/classes`, was not recognised as a project type at all: go-to opened a decompiled
    /// stub of the user's own record, and a rename could find no source to edit.
    ///
    /// The exact spelling is tried first, so a top-level class genuinely named `A$B` still wins
    /// over a nested reading of it.
    pub fn file_declaring(&self, type_binary: &str) -> Option<&str> {
        let dotted = type_binary.replace('/', ".");
        if let Some(hit) = self.declaring_fqn(&dotted) {
            return Some(hit);
        }
        if !dotted.contains('$') {
            return None;
        }
        self.declaring_fqn(&dotted.replace('$', "."))
    }

    fn declaring_fqn(&self, fqn: &str) -> Option<&str> {
        self.lookups.declarers.get(fqn).and_then(|files| files.first()).map(|f| &**f)
    }

    /// Iterate every `(declaration, usages)` bucket (for ranking / reporting).
    pub fn iter(&self) -> impl Iterator<Item = (&DeclKey, &Vec<UsageLocation>)> {
        self.by_decl.iter()
    }
}

/// A `.java` file to index: its absolute path + its source text.
pub struct SourceFile {
    pub path: String,
    pub source: String,
}

/// Build the whole-project reference index. `resolver` resolves receiver types to their
/// declaring types, `project_types` is the project-wide simple→binary type map so a bare
/// `Foo` type reference resolves. Progress-free — see [`build_reference_index_with_progress`].
pub fn build_reference_index(
    files: &[SourceFile],
    resolver: &(dyn TypeResolver + Sync),
    project_types: &HashMap<String, String>,
) -> ReferenceIndex {
    build_reference_index_with_progress(files, resolver, project_types, &|_, _| {})
}

/// [`build_reference_index`] that reports `on_progress(files_done, total)` as it walks — so
/// the be layer can surface the walk (the O(N) phase that dominates a large-project index) as
/// live progress in the "Indexing" operation card. A full walk is just
/// [`build_reference_index_incremental`] with no prior cache.
pub fn build_reference_index_with_progress(
    files: &[SourceFile],
    resolver: &(dyn TypeResolver + Sync),
    project_types: &HashMap<String, String>,
    on_progress: &(dyn Fn(usize, usize) + Sync),
) -> ReferenceIndex {
    build_reference_index_incremental(files, resolver, project_types, None, on_progress).index
}

/// The outcome of an incremental build: the queryable index, plus the cache to persist — or
/// `None` when nothing was re-walked (the on-disk cache is already current, so the caller
/// skips a pointless multi-MB rewrite).
pub struct IncrementalBuild {
    pub index: ReferenceIndex,
    pub cache_to_save: Option<crate::refcache::RefCache>,
}

/// One file's contribution to the reference index: its resolved edges + parsed symbols + the
/// resolve stats. The unit the incremental cache stores and reuses.
pub(crate) struct FileContribution {
    symbols: FileSymbols,
    edges: Vec<(DeclKey, UsageLocation)>,
    attempted: usize,
    resolved: usize,
    /// Qualified member accesses whose OWNER could not be typed — `(member name, where)`.
    ///
    /// Not a diagnostic: the code is almost certainly fine and it is the walk that fell short. It
    /// is recorded because a rename has to know about it. `x.foo()` on a receiver we could not type
    /// might be a use of the very `foo` being renamed, and the plan cannot see it — so renaming
    /// would rewrite the declaration and leave that call spelling a name nothing declares. With
    /// this, the engine refuses and says where, which is the one outcome a refactor must never
    /// trade for silence.
    unresolved: Vec<(String, UsageLocation)>,
}

/// Parse + walk ONE file (parse once, reuse the tree for both the symbol map and the walk —
/// see [`FileWalker::walk`]).
pub(crate) fn walk_file(
    path: &str,
    source: &str,
    resolver: &dyn TypeResolver,
    project_types: &HashMap<String, String>,
) -> FileContribution {
    let mut walker = FileWalker::new(path, source, resolver, project_types);
    // The workspace's one parse — thread-local parser, shared cache, and the recovery of the one
    // construct the grammar cannot handle. Keeping a private parser here made this walk blind to
    // every file containing it, which is how the index and the rest of the product came to
    // disagree about what a file declares.
    let symbols = match bennu_java::prelude::parse_java(source) {
        Some(tree) => {
            let root = tree.root_node();
            // Every ancestor climb below answers from this table instead of re-descending from the
            // root. Declared after the tree so it drops first.
            let _parents = ParentTable::arm(root);
            let symbols = extract_symbols_from_root(&root, source);
            walker.walk(&root, &symbols);
            symbols
        }
        None => FileSymbols::default(),
    };
    FileContribution {
        symbols,
        edges: walker.edges,
        attempted: walker.attempted,
        resolved: walker.resolved,
        unresolved: walker.unresolved,
    }
}

/// The use sites in ONE file of any of `wanted` — keys whose owner is a **library** type, which the
/// project-wide walk deliberately does not record (see [`FileWalker::records_owner`]).
///
/// The on-demand half of "find usages from a library class": the index cannot answer it, so the
/// files that could contain such a use are walked again, one at a time, with library edges kept.
/// The caller narrows the files first (a word match on the member's name); this only walks.
pub(crate) fn foreign_usages_in(
    path: &str,
    source: &str,
    resolver: &dyn TypeResolver,
    project_types: &HashMap<String, String>,
    wanted: &HashSet<DeclKey>,
) -> Vec<UsageLocation> {
    let Some(tree) = bennu_java::prelude::parse_java(source) else {
        return Vec::new();
    };
    let root = tree.root_node();
    let _parents = ParentTable::arm(root);
    let symbols = extract_symbols_from_root(&root, source);
    let mut walker = FileWalker::new(path, source, resolver, project_types);
    walker.record_foreign = true;
    walker.walk(&root, &symbols);
    walker
        .edges
        .into_iter()
        .filter(|(key, _)| wanted.contains(key))
        .map(|(_, usage)| usage)
        .collect()
}

/// Fold the per-file cache map into the queryable [`ReferenceIndex`].
///
/// With `keep_cache` the map is also handed back as the [`RefCache`](crate::refcache::RefCache) to
/// persist, which means the index is built from CLONES (the two owners stay independent: the index is
/// queried live, the cache is written to disk). Without it nothing will be saved, so the entries are
/// MOVED into the index instead — no second copy of every file's edges and symbols is ever made.
fn assemble(
    files_map: HashMap<String, crate::refcache::CachedFile>,
    tm_hash: u64,
    keep_cache: bool,
) -> (ReferenceIndex, Option<crate::refcache::RefCache>) {
    fn contribution(cf: crate::refcache::CachedFile) -> FileContribution {
        FileContribution {
            symbols: cf.symbols,
            edges: cf.edges,
            attempted: cf.attempted,
            resolved: cf.resolved,
            unresolved: cf.unresolved,
        }
    }
    let mut index = ReferenceIndex {
        by_decl: HashMap::new(),
        file_symbols: HashMap::with_capacity(files_map.len()),
        attempted: 0,
        resolved: 0,
        unresolved_by_name: HashMap::new(),
        footprints: HashMap::with_capacity(files_map.len()),
        lookups: FileLookups::default(),
    };
    if keep_cache {
        for (path, cf) in &files_map {
            index.absorb(path, contribution(cf.clone()));
        }
        let cache = crate::refcache::RefCache {
            version: crate::refcache::CACHE_VERSION,
            type_map_hash: tm_hash,
            files: files_map,
        };
        (index, Some(cache))
    } else {
        for (path, cf) in files_map {
            index.absorb(&path, contribution(cf));
        }
        (index, None)
    }
}

/// Build the reference index, REUSING a prior on-disk cache where valid: walk only the files
/// whose source changed, plus (dependency-aware) any file that references a type declared by a
/// changed file. Returns the index + the refreshed cache to persist. `prior = None` (or a
/// cache whose version / project type-set no longer matches) → a full walk. See
/// [`crate::refcache`] for the invalidation model.
pub fn build_reference_index_incremental(
    files: &[SourceFile],
    resolver: &(dyn TypeResolver + Sync),
    project_types: &HashMap<String, String>,
    prior: Option<crate::refcache::RefCache>,
    on_progress: &(dyn Fn(usize, usize) + Sync),
) -> IncrementalBuild {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let tm_hash = crate::refcache::type_map_hash(project_types);
    // Global type-set guard: any type added / removed / renamed / moved shifts resolution
    // project-wide → drop the whole cache and walk fully.
    let prior =
        prior.filter(|c| c.version == crate::refcache::CACHE_VERSION && c.type_map_hash == tm_hash);
    let prior_valid = prior.is_some();

    // A pure per-file map over the whole project's text — parallel, like the walk it feeds.
    let hashes: Vec<u64> =
        crate::java_index::parallel_map(files, |f| crate::refcache::content_hash(&f.source));
    let cur_paths: HashSet<&str> = files.iter().map(|f| f.path.as_str()).collect();

    // Which files must be (re)walked?
    let walk_indices: Vec<usize> = match &prior {
        None => (0..files.len()).collect(),
        Some(prior) => {
            // Changed: a new file, or one whose content hash no longer matches the cache.
            let mut changed: Vec<usize> = Vec::new();
            for (i, f) in files.iter().enumerate() {
                match prior.files.get(&f.path) {
                    Some(cf) if cf.hash == hashes[i] => {}
                    _ => changed.push(i),
                }
            }
            // The types declared by the changed files (their names are unchanged — the type-set
            // guard passed — so read them off the cached symbols). Anything referencing one of
            // these must re-resolve against the (possibly new) signatures.
            let mut changed_types: HashSet<String> = HashSet::new();
            for &i in &changed {
                if let Some(cf) = prior.files.get(&files[i].path) {
                    changed_types.extend(crate::refcache::defined_types(&cf.symbols));
                }
            }
            // Dependents: unchanged files whose recorded deps name a changed type.
            let changed_set: HashSet<usize> = changed.iter().copied().collect();
            let mut walk = changed;
            if !changed_types.is_empty() {
                for (i, f) in files.iter().enumerate() {
                    if changed_set.contains(&i) {
                        continue;
                    }
                    if let Some(cf) = prior.files.get(&f.path) {
                        let deps = crate::refcache::deps_of(&cf.edges, &cf.symbols);
                        if deps.iter().any(|b| changed_types.contains(b)) {
                            walk.push(i);
                        }
                    }
                }
            }
            walk
        }
    };

    let total = walk_indices.len();
    let reused = files.len().saturating_sub(total);
    eprintln!(
        "bennu-be: reference walk starting — {total} to walk, {reused} reused (of {} files)",
        files.len()
    );
    let walk_start = std::time::Instant::now();
    on_progress(0, total);

    // Walk the selected files in parallel; a shared counter drives throttled progress.
    let walk_items: Vec<(usize, &SourceFile)> =
        walk_indices.iter().map(|&i| (i, &files[i])).collect();
    let done = AtomicUsize::new(0);
    let walked: Vec<(String, u64, FileContribution)> =
        crate::java_index::parallel_map(&walk_items, |(i, f)| {
            let contrib = walk_file(&f.path, &f.source, resolver, project_types);
            let n = done.fetch_add(1, Ordering::Relaxed) + 1;
            if n % 100 == 0 || n == total {
                on_progress(n, total);
            }
            (f.path.clone(), hashes[*i], contrib)
        });

    // New per-file map: reuse prior entries for files we didn't walk (still present), then
    // insert the freshly-walked ones.
    let mut files_map: HashMap<String, crate::refcache::CachedFile> = HashMap::new();
    if let Some(prior) = prior {
        for (path, cf) in prior.files {
            if cur_paths.contains(path.as_str()) {
                files_map.insert(path, cf);
            }
        }
    }
    for (path, hash, contrib) in walked {
        files_map.insert(
            path,
            crate::refcache::CachedFile {
                hash,
                edges: contrib.edges,
                symbols: contrib.symbols,
                attempted: contrib.attempted,
                resolved: contrib.resolved,
                unresolved: contrib.unresolved,
            },
        );
    }

    // Nothing re-walked and the prior cache was valid → the on-disk copy is already current;
    // don't rewrite it (it can be tens of MB), and don't keep a second copy to avoid doing so.
    let (index, cache_to_save) = assemble(files_map, tm_hash, !(prior_valid && total == 0));
    eprintln!(
        "bennu-be: reference walk done in {:?} — {} decls, {} attempted, {} resolved ({total} walked, {reused} reused)",
        walk_start.elapsed(),
        index.by_decl.len(),
        index.attempted,
        index.resolved
    );
    IncrementalBuild {
        index,
        cache_to_save,
    }
}

/// The outcome of a references query.
#[derive(Debug, Clone)]
pub struct ReferencesResult {
    /// The declaration the caret resolved to (for the header / debug).
    pub target: DeclKey,
    /// Its use sites across the project.
    pub usages: Vec<UsageLocation>,
    /// Uses reached through a member the declaration is **also known by** — a generated accessor.
    ///
    /// Separate from `usages` because they are not spelled like the target: `order.getName()` is a
    /// use of the field `name`, and a results list that showed it without saying so would look
    /// wrong. Each group carries the name it was found under.
    ///
    /// Empty for everything that has no such members, which is nearly everything.
    pub aliases: Vec<AliasUsages>,
}

/// One generated member's use sites, and what it is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AliasUsages {
    /// How the member is written at the call sites — `getName()`, `withName()`.
    pub label: String,
    pub usages: Vec<UsageLocation>,
}

/// Resolve the declaration at `offset` in `file` and return its usages. `None` when the
/// caret isn't on an identifier we can turn into a declaration key.
pub fn references(
    index: &ReferenceIndex,
    file: &str,
    source: &str,
    offset: usize,
    resolver: &dyn TypeResolver,
    project_types: &HashMap<String, String>,
) -> Option<ReferencesResult> {
    // A local variable / parameter is scope-exact and not reference-bucketed: `classify_caret`
    // now returns `None` for a local (so a local shadowing a field never reports the field's
    // uses), so no separate guard is needed here.
    let key = classify_caret(index, file, source, offset, resolver, project_types)?;
    let usages = index.usages_of(&key).to_vec();
    Some(ReferencesResult {
        target: key,
        usages,
        // Filled in by the caller that can: finding a field's generated accessors needs the text of
        // the file that declares it, which this index does not hold. See
        // `SemanticEngine::find_usages`.
        aliases: Vec::new(),
    })
}

// ── the per-file reference walk ────────────────────────────────────────────────────

/// Walks one file's CST, emitting `(DeclKey, UsageLocation)` edges for each resolvable use
/// site (method invocation, field access, type reference).
struct FileWalker<'a> {
    path: &'a str,
    source: &'a str,
    bytes: &'a [u8],
    resolver: &'a dyn TypeResolver,
    project_types: &'a HashMap<String, String>,
    line_starts: Vec<usize>,
    edges: Vec<(DeclKey, UsageLocation)>,
    /// Memo for [`records_owner`](FileWalker::records_owner). A file names only a handful of
    /// distinct owners but calls into them thousands of times, and the project-membership probe
    /// goes to the persisted index — unmemoized it doubled the walk on a call-heavy file.
    owner_is_project: HashMap<String, bool>,
    attempted: usize,
    resolved: usize,
    /// Qualified member accesses this file makes on a receiver the walk could not type — see
    /// [`FileContribution::unresolved`].
    unresolved: Vec<(String, UsageLocation)>,
    /// The types THIS FILE declares, simple name → binary. Authoritative for a bare name written in
    /// it, and set before the walk starts.
    file_types: HashMap<String, String>,
    /// The file's `package`, for the same-package rule.
    package: Option<String>,
    /// The file's `import`s, set by [`walk`](Self::walk) before it starts. A dependency type
    /// is reachable by its simple name **only** through these — see `resolve_type_simple`.
    imports: Vec<bennu_java::prelude::Import>,
    /// Every name bound by a local, parameter, catch, resource or pattern **anywhere in this
    /// file**, set by [`walk`](Self::walk). The cheap half of the shadowing test in
    /// [`on_bare_identifier`](Self::on_bare_identifier): a name nothing in the file binds cannot
    /// be shadowed, so the precise scope walk never runs for it.
    local_names: std::collections::HashSet<String>,
    /// Per enclosing type, `field name → the type that declares it`. See
    /// [`field_owners`](Self::field_owners).
    field_owners: HashMap<String, HashMap<String, String>>,
    /// The fields each type in THIS file declares, by simple type name — what the buffer says,
    /// independently of what the built index knows. The fallback half of
    /// [`field_owner`](Self::field_owner).
    file_fields: HashMap<String, std::collections::HashSet<String>>,
    /// Receiver-type inference memo for THIS file. Every `obj.member` site asks the same scope and
    /// hierarchy questions (which locals are in scope, which methods a type reaches), and a fresh
    /// cache per site re-answered them each time: the reference walk went quadratic per file. One
    /// walker is one file on one thread, and the cache is keyed by position over the file's fixed
    /// tree, so sharing it changes no answer — it only stops recomputing them.
    infer_cache: InferCache,
    /// What each body scope of this file binds — see [`ScopeBindings`].
    scope_bindings: ScopeBindings,
    /// [`enclosing_type_binary`] answers, by the type scope they were asked from — see
    /// [`FileWalker::enclosing_type_binary`].
    type_binaries: std::cell::RefCell<HashMap<usize, Option<String>>>,
    /// Whether the file has any `import static` — set by [`walk`](Self::walk).
    has_static_imports: bool,
    /// Record edges into LIBRARY members too. Off for the project-wide walk (see
    /// [`records_owner`](Self::records_owner)); on only for [`foreign_usages_in`], which walks a
    /// handful of files on demand to answer a question about one library member.
    record_foreign: bool,
}

impl<'a> FileWalker<'a> {
    fn new(
        path: &'a str,
        source: &'a str,
        resolver: &'a dyn TypeResolver,
        project_types: &'a HashMap<String, String>,
    ) -> Self {
        let mut line_starts = vec![0usize];
        for (i, b) in source.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        Self {
            path,
            source,
            bytes: source.as_bytes(),
            resolver,
            project_types,
            line_starts,
            edges: Vec::new(),
            owner_is_project: HashMap::new(),
            attempted: 0,
            resolved: 0,
            unresolved: Vec::new(),
            file_types: HashMap::new(),
            package: None,
            imports: Vec::new(),
            local_names: std::collections::HashSet::new(),
            field_owners: HashMap::new(),
            file_fields: HashMap::new(),
            infer_cache: InferCache::new(),
            scope_bindings: ScopeBindings::new(LangLevel(0)),
            type_binaries: Default::default(),
            has_static_imports: false,
            record_foreign: false,
        }
    }

    /// Whether a member edge whose owner is `binary` is worth recording — i.e. the project
    /// declares that type.
    ///
    /// The walk *resolves* library types, because a library type is a **conduit**: in
    /// `list.stream().map(x -> x.foo())` the project type only reaches `x` by being substituted
    /// through `List` → `Stream` → `Function`, and without resolving those the `x.foo()` edge is
    /// never found at all. But an edge INTO a library member is never queried — find-usages and
    /// rename only ever target project symbols — so recording one would grow the in-memory index
    /// and the on-disk reference cache by every `list.add(…)` in the project, for nothing.
    ///
    /// Resolve widely, record narrowly.
    fn records_owner(&mut self, binary: &str) -> bool {
        if self.record_foreign {
            return true;
        }
        if let Some(known) = self.owner_is_project.get(binary) {
            return *known;
        }
        let is_project = self.resolver.is_project_type(binary);
        self.owner_is_project.insert(binary.to_string(), is_project);
        is_project
    }

    /// Walk the file's CST emitting reference edges. `root`/`symbols` are the ALREADY-parsed
    /// tree + extracted symbols for this file — the caller parses once and shares both here
    /// and for the file-symbols map, so a file is never re-parsed per concern. Every
    /// receiver-type inference below reuses `root` + `symbols` (via `infer_receiver_type_at`)
    /// instead of re-parsing the whole file per call site — linear, not quadratic.
    fn walk(&mut self, root: &Node, symbols: &FileSymbols) {
        // The file's imports, for the whole walk: they are what turns a bare `SharedService`
        // into `com/acme/SharedService` when the class lives in a dependency.
        self.imports = symbols.imports.clone();
        self.has_static_imports = self.imports.iter().any(|i| i.static_);
        self.file_types = file_type_map(symbols);
        self.package = symbols.package.clone();
        self.local_names = collect_bound_names(root, self.bytes);
        // What the BUFFER declares, which is not the same question as what the index holds.
        self.file_fields = symbols
            .types
            .iter()
            .map(|t| {
                (
                    t.name.clone(),
                    t.fields.iter().map(|f| f.name.clone()).collect(),
                )
            })
            .collect();
        self.walk_static_imports(symbols);
        let mut stack = vec![*root];
        while let Some(n) = stack.pop() {
            let mut cur = n.walk();
            for c in n.named_children(&mut cur) {
                stack.push(c);
            }
            match n.kind() {
                "method_invocation" => self.on_method_invocation(&n, root, symbols),
                "method_reference" => self.on_method_reference(&n, root, symbols),
                "element_value_pair" => self.on_annotation_element(&n),
                // `@Ann` is a use of the TYPE `Ann`. Its name is the `name` field of an
                // `annotation` / `marker_annotation`, never a `type_identifier`, so the arm below
                // never saw one: every annotation use in the project was missing from the index.
                // A rename of the annotation then moved its declaration and its imports — both
                // found by a source walk — and left every `@Ann` spelling the old name.
                "annotation" | "marker_annotation" => self.on_annotation_name(&n),
                "field_access" => self.on_field_access(&n, root, symbols),
                // `Foo.class`: the grammar types the name as a `type_identifier` (so the arm below
                // sees it); this arm is for the day it is a plain `identifier`.
                "class_literal" => self.on_class_literal(&n),
                // `{@link Foo}`, `@see Foo`, `@throws Foo`: a name in a comment is a use of the type
                // all the same, and a rename that leaves it behind leaves a dangling link.
                "block_comment" => self.on_javadoc(&n),
                "identifier" => self.on_bare_identifier(&n),
                "type_identifier" => self.on_type_identifier(&n),
                _ => {}
            }
        }
    }

    /// `Type::method` / `expr::method` — a method reference names a method as surely as a call
    /// does, and a rename that moves the calls but not these leaves the reference pointing at a
    /// name that no longer exists.
    ///
    /// The qualifier resolves exactly like a call's receiver: a type for `Failure::source_path` or
    /// `Reports::helper`, an expression for `obj::run`. `Foo::new` is skipped — a constructor
    /// reference names no method of its own, and the type it names is already recorded as a type
    /// use by the walk.
    fn on_method_reference(&mut self, node: &Node, root: &Node, symbols: &FileSymbols) {
        // The qualifier of `Foo::bar` and `Foo::new` is a use of the type `Foo` — and the grammar
        // reads it as a plain `identifier` (an expression that could equally be a variable), so the
        // `type_identifier` arm never sees it. This must come first: `Foo::new` has no method name
        // and returns below, which is exactly the spelling that went uncounted.
        let first = {
            let mut cur = node.walk();
            let first = node.named_children(&mut cur).next();
            first
        };
        if let Some(qualifier) = first {
            self.note_type_qualifier(&qualifier);
        }
        let Some((qualifier, name_node)) = method_reference_parts(node) else {
            return;
        };
        let Some(name) = self.node_text(&name_node) else {
            return;
        };
        self.attempted += 1;
        let Some(owner) = self.resolve_receiver_owner(
            &qualifier,
            name_node.start_byte(),
            &name,
            MemberSort::Method,
            root,
            symbols,
        ) else {
            self.note_unresolved(&name, &name_node);
            return;
        };
        self.resolved += 1;
        if self.records_owner(&owner) {
            let usage = self.usage_at(&name_node);
            self.edges.push((DeclKey::Method { owner, name }, usage));
        }
    }

    /// `Foo.class` whose `Foo` came out as an `identifier` rather than a `type_identifier`.
    fn on_class_literal(&mut self, node: &Node) {
        let Some(first) = node.named_child(0) else {
            return;
        };
        if first.kind() != "identifier" {
            return;
        }
        let Some(text) = self.node_text(&first) else {
            return;
        };
        self.attempted += 1;
        let Some(binary) = self.resolve_type_simple(&text) else {
            return;
        };
        self.resolved += 1;
        if self.records_owner(&binary) {
            let usage = self.usage_at(&first);
            self.edges.push((DeclKey::Type { binary }, usage));
        }
    }

    /// The types a Javadoc comment names — see [`javadoc_type_refs`].
    fn on_javadoc(&mut self, node: &Node) {
        let Some(text) = self.node_text(node) else {
            return;
        };
        if !text.starts_with("/**") {
            return;
        }
        let base = node.start_byte();
        for (path, start, end) in javadoc_type_refs(&text) {
            self.attempted += 1;
            let Some(binary) = self.resolve_type_simple(&path) else {
                continue;
            };
            self.resolved += 1;
            if self.records_owner(&binary) {
                let usage = self.usage_span(base + start, base + end);
                self.edges.push((DeclKey::Type { binary }, usage));
            }
        }
    }

    /// `@Ann` / `@a.b.Ann(…)` — the annotation's own NAME, recorded as a use of its type.
    ///
    /// The name is a `scoped_identifier` when written qualified, and only its last segment is the
    /// type; the rest is the package, which a rename of the type must not touch.
    fn on_annotation_name(&mut self, node: &Node) {
        let Some(name_node) = node.child_by_field_name("name") else {
            return;
        };
        let Some(text) = self.node_text(&name_node) else {
            return;
        };
        let simple = text.rsplit('.').next().unwrap_or(&text).to_string();
        self.attempted += 1;
        let Some(binary) = self.resolve_type_simple(&text) else {
            return;
        };
        self.resolved += 1;
        // Anchor on the SIMPLE name only — the trailing segment of the written name.
        let start = name_node.end_byte() - simple.len();
        let usage = self.usage_span(start, name_node.end_byte());
        if self.records_owner(&binary) {
            self.edges.push((DeclKey::Type { binary }, usage));
        }
    }

    /// `@Customizer(with_check_utenza = true)` — the KEY names an element of the annotation type,
    /// and an annotation element is a method (JLS §9.6.1: `@interface` members compile to public
    /// abstract no-arg methods, which is exactly how `bennu-java` indexes them).
    ///
    /// It is recorded because of what happens otherwise. `is_bound_name` correctly refuses to treat
    /// the key as a use of a *field* — it isn't one — but nothing else claimed it either, so the
    /// element had uses that the index could not see. Every rename of an `@interface` member was
    /// then refused for having no declaration to edit, which on a real project was 239 of 629
    /// refusals, the single largest reason. Recording the use and finding the declaration have to
    /// land together: either alone renames one half of a pair and stops the code compiling.
    fn on_annotation_element(&mut self, node: &Node) {
        let Some(key) = node.child_by_field_name("key") else {
            return;
        };
        let Some(name) = self.node_text(&key) else {
            return;
        };
        let Some(owner) = self.enclosing_annotation_binary(node) else {
            return;
        };
        self.attempted += 1;
        self.resolved += 1;
        let usage = self.usage_at(&key);
        if self.records_owner(&owner) {
            self.edges.push((DeclKey::Method { owner, name }, usage));
        }
    }

    /// The binary name of the annotation type whose argument list `node` sits in.
    fn enclosing_annotation_binary(&self, node: &Node) -> Option<String> {
        let mut cur = parent_of(node);
        while let Some(n) = cur {
            if n.kind() == "annotation" {
                let name = n.child_by_field_name("name")?;
                let text = self.node_text(&name)?;
                // `@a.b.Ann(…)` is written as a scoped identifier: the last segment is the type.
                let simple = text.rsplit('.').next().unwrap_or(&text).to_string();
                return self.resolve_type_simple(&simple);
            }
            cur = parent_of(n);
        }
        None
    }

    fn on_method_invocation(&mut self, node: &Node, root: &Node, symbols: &FileSymbols) {
        let Some(name_node) = node.child_by_field_name("name") else {
            return;
        };
        let Some(name) = self.node_text(&name_node) else {
            return;
        };

        let owner = match node.child_by_field_name("object") {
            Some(obj) => {
                self.note_type_qualifier(&obj);
                self.attempted += 1;
                let dot_off = name_node.start_byte();
                match self.resolve_receiver_owner(
                    &obj,
                    dot_off,
                    &name,
                    MemberSort::Method,
                    root,
                    symbols,
                ) {
                    Some(o) => {
                        self.resolved += 1;
                        o
                    }
                    None => {
                        self.note_unresolved(&name, &name_node);
                        return;
                    }
                }
            }
            None => {
                self.attempted += 1;
                match self.enclosing_owner(node, &name, MemberSort::Method) {
                    Some(o) => {
                        self.resolved += 1;
                        o
                    }
                    None => return,
                }
            }
        };
        if self.records_owner(&owner) {
            let usage = self.usage_at(&name_node);
            self.edges.push((DeclKey::Method { owner, name }, usage));
        }
    }

    /// Remember a qualified member access whose owner we could not type — see
    /// [`FileContribution::unresolved`].
    fn note_unresolved(&mut self, name: &str, name_node: &Node) {
        let usage = self.usage_at(name_node);
        self.unresolved.push((name.to_string(), usage));
    }

    fn on_field_access(&mut self, node: &Node, root: &Node, symbols: &FileSymbols) {
        let Some(field_node) = node.child_by_field_name("field") else {
            return;
        };
        let Some(name) = self.node_text(&field_node) else {
            return;
        };
        let Some(obj) = node.child_by_field_name("object") else {
            return;
        };
        // Before the member is resolved, not after: whether we can say what `VALUE` is has no
        // bearing on `Holder` being a use of the type `Holder`, and tying the two together lost
        // every qualifier whose member the walk happened not to type.
        self.note_type_qualifier(&obj);
        self.attempted += 1;
        let dot_off = field_node.start_byte();
        let Some(owner) =
            self.resolve_receiver_owner(&obj, dot_off, &name, MemberSort::Field, root, symbols)
        else {
            self.note_unresolved(&name, &field_node);
            return;
        };
        self.resolved += 1;
        if self.records_owner(&owner) {
            let usage = self.usage_at(&field_node);
            self.edges.push((DeclKey::Field { owner, name }, usage));
        }
    }

    /// A TYPE named as the qualifier of a static access — the `Holder` of `Holder.VALUE` or
    /// `Holder.make()`.
    ///
    /// It is a use of that type, and it was invisible to this walk. The walk records type uses by
    /// node KIND, and tree-sitter reads a static qualifier as a plain `identifier` inside the
    /// access — a `type_identifier` is what a declaration, a cast or a `new` produces, not this. So
    /// renaming the type moved its declaration and its file and left every static access in the
    /// project spelling the old name: on Guava, `Murmur3_32HashFunction.MURMUR3_32`.
    ///
    /// A variable can perfectly well be named like a type, so a name bound as a LOCAL is left
    /// alone: it is a value here, whatever it is called.
    fn note_type_qualifier(&mut self, obj: &Node) {
        if obj.kind() != "identifier" {
            return;
        }
        let Some(text) = self.node_text(obj) else {
            return;
        };
        // Cheapest question first: this runs on every qualified access in the project, and the
        // overwhelming majority of qualifiers are variables. A hashed miss on the local names, then
        // a name lookup, and only for a name that really is a type do we pay for the scope walk.
        if self.local_names.contains(&text) && self.is_local(obj, &text) {
            return;
        }
        let Some(binary) = self.resolve_type_simple(&text) else {
            return;
        };
        // A FIELD of the enclosing type shadows a same-named type for a value read, and this
        // position is a value read whenever such a field exists.
        if let Some(enclosing) = self.enclosing_type_binary(obj) {
            if self.field_owner(&enclosing, &text, obj).is_some() {
                return;
            }
        }
        if self.records_owner(&binary) {
            let usage = self.usage_at(obj);
            self.edges.push((DeclKey::Type { binary }, usage));
        }
    }

    /// A bare `identifier` standing for `this.<field>` — `count` where the source could equally
    /// have written `this.count`.
    ///
    /// Without this arm a field was indexed **only** at the sites that spell a receiver
    /// (`this.count`, `other.count`, `Config.MAX`). In ordinary Java that is the minority of
    /// them, and for a `private static final` constant it is usually none at all: find-usages
    /// answered "no usages" while the declaring class read it five lines down, and rename
    /// quietly left every one of those behind.
    ///
    /// Mirrors [`classify_caret_at`]'s bare-identifier arm — the index and the query must
    /// produce the same [`DeclKey`] or the lookup finds an empty bucket. The order of the tests
    /// is about cost rather than correctness: the field lookup is one hashed probe and rejects
    /// nearly every identifier in a method body (they are locals), so the scope walk that
    /// decides shadowing only runs for the few names that really are fields.
    fn on_bare_identifier(&mut self, node: &Node) {
        if is_member_selector_node(node) || is_bound_name(node) {
            return;
        }
        let Some(name) = self.node_text(node) else {
            return;
        };
        let Some(enclosing) = self.enclosing_type_binary(node) else {
            return;
        };
        let Some(owner) = self.field_owner(&enclosing, &name, node) else {
            return;
        };
        self.attempted += 1;
        // A local or parameter of the same name shadows the field. `classify_caret` refuses to
        // classify those at all, so indexing them here would file a local's reads under a field
        // nobody touched.
        if self.local_names.contains(&name) && self.is_local(node, &name) {
            return;
        }
        self.resolved += 1;
        if self.records_owner(&owner) {
            let usage = self.usage_at(node);
            self.edges.push((DeclKey::Field { owner, name }, usage));
        }
    }

    /// The type that declares field `name`, for a bare read sitting inside `binary`.
    ///
    /// Two sources, and the second is the one that makes this work on a real project:
    ///
    /// 1. the **resolver**, walked up the supertypes — the only thing that can find an inherited
    ///    field, and the answer the query side computes for the same caret;
    /// 2. failing that, the **file's own parsed declarations**. The resolver answers from the
    ///    built index, which is a different thing from the buffer: a class the index has not
    ///    reached yet, one whose members did not survive a partial build, a nested type it holds
    ///    under another name — in every one of those `members_of` says nothing, and the field
    ///    three lines below the method reading it does not exist as far as this walk is
    ///    concerned. The query side never noticed because its own lookup is *lenient*: when
    ///    nothing declares the name it hands back the enclosing type anyway, so the caret builds
    ///    a key for a bucket the index never filled. That gap is the whole bug — a field with no
    ///    usages that <kbd>Ctrl</kbd>+click navigates from correctly — and the fallback closes it
    ///    on the one thing always available here, the file being walked.
    ///
    /// Still **strict overall**: a name neither the resolver nor the file knows as a field
    /// produces nothing, so an unresolvable identifier is not filed under whichever class it
    /// happened to sit in. Both branches name the same owner the query side would, which is the
    /// invariant that matters — a different answer is a key that matches nothing.
    ///
    /// Memoized per type: this is asked once per identifier in the project.
    fn field_owner(&mut self, binary: &str, name: &str, node: &Node) -> Option<String> {
        if !self.field_owners.contains_key(binary) {
            let table = self.build_field_owners(binary);
            self.field_owners.insert(binary.to_string(), table);
        }
        if let Some(owner) = self.field_owners.get(binary).and_then(|t| t.get(name)) {
            return Some(owner.clone());
        }
        let declared = enclosing_type_simple_str(node, self.bytes)
            .and_then(|simple| self.file_fields.get(simple))
            .is_some_and(|fields| fields.contains(name));
        if declared {
            return Some(binary.to_string());
        }
        // A bare name can also be bound by an `import static`, which is how a shared test fixture's
        // constants are read: `import static p.Fixture.*;` then `db_dettaglio` on its own. The
        // METHOD path already asked this question (see `enclosing_owner`); the field path did not,
        // so those uses were filed under nobody and a rename of the field left every one of them
        // behind — in test sources, where one fixture is star-imported by half a dozen classes.
        // Asked of every identifier that is not a field — nearly all of them — and a file with no
        // `import static` can only answer no, so skip building the target list to find that out.
        if !self.has_static_imports {
            return None;
        }
        static_import_owner(self.resolver, &self.imports, name, MemberSort::Field, None)
    }

    /// `field name → declaring type` for every scope a bare field read inside `start` can bind to:
    /// `start` and its supertypes, then each lexically enclosing type and its supertypes.
    fn build_field_owners(&self, start: &str) -> HashMap<String, String> {
        let mut out: HashMap<String, String> = HashMap::new();
        // The type's OWN hierarchy first: a field it inherits is in a nearer scope than one an
        // enclosing class declares, so it must win the name.
        self.collect_field_owners(start, &mut out);
        // Then every class this one is written INSIDE, each with its own hierarchy. A nested class
        // reads the outer class's fields unqualified (JLS §8.1.3) — `z_offset` inside
        // `Mapper.Deserializer` is `Mapper.z_offset` — and without this those reads were filed
        // under the inner class, a key no rename looks up. The stop condition is the same as
        // everywhere else in this walk: climb while the trimmed prefix is still a project TYPE,
        // because what is above the outermost one is the package.
        let mut scope = start;
        while let Some(i) = scope.rfind('/') {
            let outer = &scope[..i];
            if !self.resolver.is_project_type(outer) {
                break;
            }
            self.collect_field_owners(outer, &mut out);
            scope = outer;
        }
        out
    }

    /// Fold `start` and its supertypes' fields into `out`, keeping the first declaration of a name.
    ///
    /// Walks in the same order [`declaring_owner`](Self::declaring_owner) does, so the owner this
    /// names is byte-identical to the one the query side computes for the same caret. A different
    /// answer would be a key that matches nothing, which is the failure mode this whole arm exists
    /// to fix.
    fn collect_field_owners(&self, start: &str, out: &mut HashMap<String, String>) {
        bennu_java::prelude::walk_up::<()>(self.resolver, &JTypeRef::simple(start), |a| {
            for f in &a.members.fields {
                out.entry(f.name.clone()).or_insert_with(|| a.ty.binary_name.clone());
            }
            None
        });
    }

    fn on_type_identifier(&mut self, node: &Node) {
        let Some(simple) = self.node_text(node) else {
            return;
        };
        if self.is_declaration_name(node) {
            return;
        }
        self.attempted += 1;
        let Some(binary) = self.resolve_type_simple(&simple) else {
            return;
        };
        self.resolved += 1;
        let usage = self.usage_at(node);
        self.edges.push((DeclKey::Type { binary }, usage));
    }

    fn resolve_receiver_owner(
        &self,
        obj: &Node,
        dot_off: usize,
        member: &str,
        sort: MemberSort,
        root: &Node,
        symbols: &FileSymbols,
    ) -> Option<String> {
        // Reuse the file's already-parsed tree + symbols — NOT a per-call-site re-parse.
        if let Some(recv) = infer_receiver_type_cached(
            root,
            self.source,
            symbols,
            dot_off,
            self.resolver,
            &self.infer_cache,
        ) {
            if let Some(owner) = self.declaring_owner(&recv.binary_name, member, sort) {
                return Some(owner);
            }
        }
        // Static access via a TYPE name (`Util.create()`, `Config.CONST`): the receiver is a
        // type, not a value, so `infer` can't type it. Resolve the object text as a type and
        // look the member up there — otherwise static call/field USE SITES are never indexed and
        // find-usages / rename on a static member silently report nothing. The interactive query
        // path (`receiver_owner`) already has this fallback, so the two MUST agree.
        //
        // Only for a receiver that could BE a type name. A type name is spelled as an identifier or
        // a dotted chain of them, never as a call or an index — and the fallback below happily
        // slashes whatever text it is given, so `m.thing()` became the "type" `m/thing()` and the
        // member was filed under it. That is not a resolution, it is a name nothing will ever look
        // up: the use was lost, and — worse — the walk counted it as resolved, so the semantic engine
        // had no way to know it was blind there.
        if !matches!(
            obj.kind(),
            "identifier"
                | "scoped_identifier"
                | "field_access"
                | "type_identifier"
                | "scoped_type_identifier"
        ) {
            return None;
        }
        let obj_text = self.node_text(obj)?;
        let binary = self.resolve_type_simple(&obj_text)?;
        self.declaring_owner(&binary, member, sort)
    }

    /// Record the member each `import static a.b.C.member;` names, at the span of the member
    /// segment itself.
    ///
    /// The import is a use site like any other, and the only one a rename cannot afford to miss:
    /// leaving `import static p.Util.join_all;` behind after renaming `join_all` is not a cosmetic
    /// miss, it is a file that no longer compiles. Wildcard imports name no member and so have
    /// nothing to rewrite.
    ///
    /// Whether the name is a method or a field is not in the import — `import static p.Util.FOO;`
    /// reads the same either way — so the owner is asked, and a name that is both (legal in Java)
    /// is recorded under both keys. Only one of them is ever the target of a given rename.
    fn walk_static_imports(&mut self, symbols: &FileSymbols) {
        for target in bennu_java::prelude::static_import_targets(&symbols.imports) {
            let Some(member) = target.member.clone() else {
                continue;
            };
            if !self.records_owner(&target.owner_binary) {
                continue;
            }
            let Some(cm) = self.resolver.members_of(&target.owner_binary) else {
                continue;
            };
            let is_method = cm.methods.iter().any(|m| m.name == member);
            let is_field = cm.fields.iter().any(|f| f.name == member);
            if !is_method && !is_field {
                continue;
            }
            let Some(span) =
                self.static_import_member_span(&symbols.imports, &target.owner_binary, &member)
            else {
                continue;
            };
            let usage = self.usage_span(span.0, span.1);
            if is_method {
                self.edges.push((
                    DeclKey::Method {
                        owner: target.owner_binary.clone(),
                        name: member.clone(),
                    },
                    usage.clone(),
                ));
            }
            if is_field {
                self.edges.push((
                    DeclKey::Field {
                        owner: target.owner_binary.clone(),
                        name: member.clone(),
                    },
                    usage,
                ));
            }
        }
    }

    /// The byte span of `member` inside the `import static …` declaration that names it — the one
    /// belonging to `owner_binary`.
    ///
    /// Matching the trailing NAME alone is not enough, and the difference is a broken build: a file
    /// may statically import the same member name from two owners, and Guava's `AbstractTable` does
    /// exactly that (`Collections2.safeRemove` and `Maps.safeRemove`). Renaming either then rewrote
    /// whichever import came first — so one import named a method its owner no longer declares and
    /// the other still named the old spelling.
    ///
    /// The name-only match survives as a fallback for the single unambiguous import, where the
    /// owner we resolved and the path as written can legitimately be spelled differently.
    fn static_import_member_span(
        &self,
        imports: &[bennu_java::prelude::Import],
        owner_binary: &str,
        member: &str,
    ) -> Option<(usize, usize)> {
        let wanted = format!("{owner_binary}/{member}");
        let candidates = || imports.iter().filter(|i| i.static_ && !i.star);
        let exact = candidates().find(|i| i.path.replace('.', "/") == wanted);
        let named: Vec<_> = candidates().filter(|i| i.path.ends_with(member)).collect();
        let imp = match exact {
            Some(i) => i,
            // Ambiguous by name and unmatched by owner: saying nothing costs one import edit;
            // guessing costs the wrong file.
            None if named.len() == 1 => named[0],
            None => return None,
        };
        let span = imp.span.as_ref()?;
        let text = self.source.get(span.start..span.end)?;
        let at = text.rfind(member)?;
        Some((span.start + at, span.start + at + member.len()))
    }

    fn enclosing_owner(&self, node: &Node, member: &str, sort: MemberSort) -> Option<String> {
        let fqn = self.enclosing_type_binary(node)?;
        let arity = (node.kind() == "method_invocation").then(|| call_arity(node)).flatten();
        Some(bare_member_owner(self.resolver, &self.imports, &fqn, member, sort, arity))
    }

    fn declaring_owner(
        &self,
        start_binary: &str,
        member: &str,
        sort: MemberSort,
    ) -> Option<String> {
        self.declaring_owner_strict(start_binary, member, sort)
            .or_else(|| Some(start_binary.to_string()))
    }

    /// The type in `start_binary`'s hierarchy that declares `member`, or `None` when none does.
    ///
    /// Separate from [`declaring_owner`], which falls back to the starting type: that fallback is
    /// right for a member whose supertypes we simply cannot resolve, and wrong for a name that is
    /// not a member of this hierarchy at all — a statically-imported one, say, which belongs to
    /// somebody else entirely. Telling the two apart is what lets the caller look elsewhere.
    fn declaring_owner_strict(
        &self,
        start_binary: &str,
        member: &str,
        sort: MemberSort,
    ) -> Option<String> {
        bennu_java::prelude::declaring(self.resolver, &JTypeRef::simple(start_binary), |m| {
            match sort {
                MemberSort::Method => m.methods.iter().any(|x| x.name == member),
                MemberSort::Field => m.fields.iter().any(|x| x.name == member),
            }
        })
        .map(|t| t.binary_name)
    }

    /// The binary name of the type `node` sits in.
    ///
    /// Delegates to the FREE function of the same name — the one the caret classifier uses — and
    /// that is the whole point. This used to have its own copy that asked the resolver to turn
    /// the simple name into a binary one, where the query's falls back to the buffer's `package`
    /// line. For a type the project map holds they agree; for one it does not — a **nested**
    /// class, a file the index has not reached — the copy gave up and the query did not, so a
    /// member's own-class uses were filed under a key nothing ever looked up. Two spellings of
    /// one question is how an index and the query that reads it drift apart silently.
    ///
    /// Memoized by the nearest type scope above `node`. The answer is a function of that scope alone —
    /// the climb from `node` up to it neither pushes onto the chain nor returns — and the walk asks it
    /// for every identifier in the file, each time re-climbing the tree, re-reading the package line
    /// and rebuilding the same strings.
    fn enclosing_type_binary(&self, node: &Node) -> Option<String> {
        let scope = type_scope_of(node)?;
        if let Some(known) = self.type_binaries.borrow().get(&scope.id()) {
            return known.clone();
        }
        let binary = enclosing_type_binary(&scope, self.bytes, self.project_types);
        self.type_binaries.borrow_mut().insert(scope.id(), binary.clone());
        binary
    }

    /// The binary name a type EXPRESSION denotes — see [`bennu_java::prelude::resolve_written_type`],
    /// the one reading of a written type name this workspace has.
    fn resolve_type_simple(&self, text: &str) -> Option<String> {
        self.names().binary_of(text)
    }

    /// This file's name scope — the one [`type_key`] also reads, see [`WalkNames`].
    fn names(&self) -> WalkNames<'_> {
        WalkNames {
            file_types: &self.file_types,
            package: self.package.as_deref(),
            imports: &self.imports,
            project_types: self.project_types,
            resolver: self.resolver,
        }
    }

    fn is_declaration_name(&self, node: &Node) -> bool {
        let Some(parent) = parent_of(node) else {
            return false;
        };
        // Must list EVERY kind that declares a type. A kind missing here is indexed as a *use* of
        // itself, and the rename planner adds the declaration edit separately — so the same byte
        // range would be rewritten twice, once from the index and once from the walk.
        if !matches!(
            parent.kind(),
            "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration"
                | "annotation_type_declaration"
        ) {
            return false;
        }
        parent
            .child_by_field_name("name")
            .map(|nm| nm.id() == node.id())
            .unwrap_or(false)
    }

    fn usage_at(&self, node: &Node) -> UsageLocation {
        self.usage_span(node.start_byte(), node.end_byte())
    }

    /// A use site given as a raw byte range — for the places a use is NOT a node of its own, such
    /// as the member segment inside an `import static` declaration.
    fn usage_span(&self, start: usize, end: usize) -> UsageLocation {
        let (line, col) = self.line_col(start);
        UsageLocation {
            file: self.path.to_string(),
            start,
            end,
            line,
            col,
            preview: self.line_text(line),
        }
    }

    fn line_col(&self, off: usize) -> (usize, usize) {
        let idx = match self.line_starts.binary_search(&off) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let line_start = self.line_starts[idx];
        (idx + 1, off - line_start + 1)
    }

    fn line_text(&self, line: usize) -> String {
        let start = self.line_starts.get(line - 1).copied().unwrap_or(0);
        let end = self
            .line_starts
            .get(line)
            .copied()
            .unwrap_or(self.source.len());
        self.source[start..end].trim().to_string()
    }

    /// Whether `name`, written at `at`, is bound by a local, parameter or pattern in scope there.
    fn is_local(&self, at: &Node, name: &str) -> bool {
        find_local_binding_with(at, self.bytes, name, LangLevel(0), &|scope| {
            self.scope_bindings.find(scope, self.bytes, name)
        })
        .is_some()
    }

    fn node_text(&self, node: &Node) -> Option<String> {
        node.utf8_text(self.bytes).ok().map(|s| s.to_string())
    }
}

#[derive(Debug, Clone, Copy)]
enum MemberSort {
    Method,
    Field,
}

// ── caret classification (shared by references + rename) ───────────────────────────

/// Turn a caret into the [`DeclKey`] it references (declaration site or use site).
pub fn classify_caret(
    index: &ReferenceIndex,
    file: &str,
    source: &str,
    offset: usize,
    resolver: &dyn TypeResolver,
    project_types: &HashMap<String, String>,
) -> Option<DeclKey> {
    let tree = bennu_java::prelude::parse_java(source)?;
    classify_caret_at(
        index,
        file,
        source,
        &tree.root_node(),
        offset,
        resolver,
        project_types,
    )
}

/// Whether `inner` lies within `outer`'s byte range — the cheap "is this the same subtree" test,
/// for a name node that may itself be a `scoped_identifier` holding the clicked segment.
fn contains_node(outer: &Node, inner: &Node) -> bool {
    outer.start_byte() <= inner.start_byte() && inner.end_byte() <= outer.end_byte()
}

/// The core of [`classify_caret`] over an ALREADY-PARSED `root`, so a caller that has already
/// parsed `source` (rename's [`classify_target`]) doesn't re-parse it, and the receiver-type
/// inference reuses the same tree + a single symbol extraction (via [`infer_receiver_type_at`])
/// instead of re-parsing AND re-extracting the whole file per query. This is the interactive
/// go-to / find-usages / hover HOT PATH: the old per-query re-parse of a large legacy file cost
/// hundreds of ms and read to the user as a UI freeze.
#[allow(clippy::too_many_arguments)]
fn classify_caret_at(
    index: &ReferenceIndex,
    file: &str,
    source: &str,
    root: &Node,
    offset: usize,
    resolver: &dyn TypeResolver,
    project_types: &HashMap<String, String>,
) -> Option<DeclKey> {
    let bytes = source.as_bytes();

    let ident = smallest_named_at(root, offset)?;
    let ident_text = ident.utf8_text(bytes).ok()?.to_string();

    // A local variable / parameter is scope-exact and NOT a bucketed `DeclKey` — never classify
    // it to a same-named field (the bare-identifier fallback below would otherwise resolve a
    // local that shadows a field to that field). Callers that navigate locals use
    // `classify_target` (which has a `Local` variant); every `classify_caret` consumer
    // (find-usages, hover) wants nothing for a local. Reuses the already-parsed node.
    if ident.kind() == "identifier"
        && !is_member_selector_node(&ident)
        && find_local_binding(&ident, bytes, &ident_text, LangLevel(0)).is_some()
    {
        return None;
    }

    if let Some(key) = decl_name_key(&ident, bytes, file, index, project_types) {
        return Some(key);
    }

    let parent = parent_of(ident)?;
    match parent.kind() {
        "method_invocation" => {
            let name_node = parent.child_by_field_name("name")?;
            if name_node.id() != ident.id() {
                let symbols = extract_symbols_from_root(root, source);
                return receiver_side_key(
                    &ident,
                    &ident_text,
                    source,
                    resolver,
                    project_types,
                    &symbols,
                );
            }
            let owner = match parent.child_by_field_name("object") {
                Some(obj) => {
                    // Extract symbols from the SHARED tree once (only when a receiver is present)
                    // — no re-parse, no re-extract per query.
                    let symbols = extract_symbols_from_root(root, source);
                    receiver_owner(
                        &obj,
                        name_node.start_byte(),
                        &ident_text,
                        true,
                        source,
                        bytes,
                        root,
                        &symbols,
                        resolver,
                        project_types,
                    )?
                }
                None => {
                    // The same scope the walk used to file this call — see `bare_member_owner`.
                    // Two different answers here is not a wrong jump, it is no jump at all.
                    let symbols = extract_symbols_from_root(root, source);
                    let fqn = enclosing_type_binary(&parent, bytes, project_types)?;
                    bare_member_owner(
                        resolver,
                        &symbols.imports,
                        &fqn,
                        &ident_text,
                        MemberSort::Method,
                        call_arity(&parent),
                    )
                }
            };
            Some(DeclKey::Method {
                owner,
                name: ident_text,
            })
        }
        "field_access" => {
            let field_node = parent.child_by_field_name("field")?;
            if field_node.id() != ident.id() {
                let symbols = extract_symbols_from_root(root, source);
                return receiver_side_key(
                    &ident,
                    &ident_text,
                    source,
                    resolver,
                    project_types,
                    &symbols,
                );
            }
            let obj = parent.child_by_field_name("object")?;
            let symbols = extract_symbols_from_root(root, source);
            let owner = receiver_owner(
                &obj,
                field_node.start_byte(),
                &ident_text,
                false,
                source,
                bytes,
                root,
                &symbols,
                resolver,
                project_types,
            )?;
            Some(DeclKey::Field {
                owner,
                name: ident_text,
            })
        }
        // `Reports::helper`, `this::run`, `service::fetch` — a method reference names a method as
        // surely as `recv.name(…)` does, and the reference walk records it as one
        // (`on_method_reference`). This classifier had no arm for it: the name after `::` fell to
        // the bare-identifier fallback below, which rightly refuses a member selector, so go-to,
        // find-usages and hover all answered nothing on a use the index had counted.
        //
        // The qualifier is the receiver, and `receiver_owner` already answers both of its shapes:
        // a value (`find_receiver` climbs from the name to the qualifier) and a type (its static
        // fallback).
        "method_reference" => {
            if let Some((qualifier, name_node)) = method_reference_parts(&parent) {
                if name_node.id() == ident.id() {
                    let symbols = extract_symbols_from_root(root, source);
                    let owner = receiver_owner(
                        &qualifier,
                        name_node.start_byte(),
                        &ident_text,
                        true,
                        source,
                        bytes,
                        root,
                        &symbols,
                        resolver,
                        project_types,
                    )?;
                    return Some(DeclKey::Method {
                        owner,
                        name: ident_text,
                    });
                }
            }
            // The caret is on the QUALIFIER — `Reports` in `Reports::helper`, or in `Reports::new`,
            // which names no method at all. It is the same question as the receiver of a call.
            if !matches!(ident.kind(), "identifier" | "type_identifier") {
                return None;
            }
            let symbols = extract_symbols_from_root(root, source);
            receiver_side_key(
                &ident,
                &ident_text,
                source,
                resolver,
                project_types,
                &symbols,
            )
        }
        // An annotation's NAME is a type reference, and the grammar does not say so: a
        // `marker_annotation`'s name field is a plain `identifier` (or a `scoped_identifier` for
        // `@org.junit.Test`), never a `type_identifier`. Without this arm it fell through to the
        // bare-identifier fallback at the bottom and was resolved as a **field of the enclosing
        // class** — so hovering `@DynamicPropertySource` said `FIELD DynamicPropertySource` of the
        // test class it was written in, and go-to and find-usages agreed with it, because all
        // three ask this one function.
        "marker_annotation" | "annotation" => {
            let name = parent.child_by_field_name("name")?;
            // Only the name itself. A caret inside `@Column(name = "x")`'s arguments is on
            // something else entirely, and claiming it is the annotation type would make go-to
            // jump away from what was clicked.
            if name.id() != ident.id() && !contains_node(&name, &ident) {
                return None;
            }
            let text = name.utf8_text(bytes).map(str::to_string).unwrap_or(ident_text);
            let symbols = extract_symbols_from_root(root, source);
            type_key(&text, &symbols, project_types, resolver)
        }
        "type_identifier" | "scoped_type_identifier" | "generic_type" => {
            // Use the FULL type expression (the parent), not just the clicked segment, so a
            // fully-qualified `alpha.Widget` resolves by its package (never the ambiguous bare
            // `Widget` shared with another package). `type_key` strips generics.
            let text = parent
                .utf8_text(bytes)
                .map(str::to_string)
                .unwrap_or_else(|_| ident_text.clone());
            let symbols = extract_symbols_from_root(root, source);
            type_key(&text, &symbols, project_types, resolver)
        }
        _ => {
            if ident.kind() == "type_identifier" {
                let symbols = extract_symbols_from_root(root, source);
                return type_key(&ident_text, &symbols, project_types, resolver);
            }
            // `@org.junit.jupiter.api.Test` — the clicked segment sits inside a
            // `scoped_identifier` whose parent is the annotation. The whole dotted name is what
            // resolves, exactly as it is for a qualified type expression above.
            if parent.kind() == "scoped_identifier" {
                if let Some(gp) = parent_of(parent) {
                    if matches!(gp.kind(), "marker_annotation" | "annotation") {
                        let text = parent.utf8_text(bytes).unwrap_or(&ident_text).to_string();
                        let symbols = extract_symbols_from_root(root, source);
                        return type_key(&text, &symbols, project_types, resolver);
                    }
                }
            }
            // A bare `identifier` that isn't a declaration name, a member selector
            // (`x.foo` / `foo.bar()` — handled above), or a local/param (filtered before
            // this in `classify_target`): resolve it as a FIELD of the enclosing type and
            // its supertypes — a `this`-less field reference like `foo` standing for
            // `this.foo`. Without this a bare field usage classified to nothing, so go-to
            // silently did nothing (and the FE mis-fell-back to a same-named class).
            if ident.kind() == "identifier" && !is_member_selector_node(&ident) {
                let symbols = extract_symbols_from_root(root, source);
                let fqn = enclosing_type_binary(&ident, bytes, project_types)?;
                // A bare constant is statically imported as often as a bare call is — `MAX_VALUE`,
                // `EMPTY_LIST` — and it reaches the same dead end without this.
                let owner = bare_member_owner(
                    resolver,
                    &symbols.imports,
                    &fqn,
                    &ident_text,
                    MemberSort::Field,
                    None,
                );
                return Some(DeclKey::Field {
                    owner,
                    name: ident_text,
                });
            }
            None
        }
    }
}

/// If `node` is the NAME of a declaration, return the corresponding [`DeclKey`].
fn decl_name_key(
    node: &Node,
    bytes: &[u8],
    file: &str,
    index: &ReferenceIndex,
    project_types: &HashMap<String, String>,
) -> Option<DeclKey> {
    let parent = parent_of(node)?;
    let name = node.utf8_text(bytes).ok()?.to_string();
    match parent.kind() {
        "class_declaration"
        | "interface_declaration"
        | "enum_declaration"
        | "record_declaration"
        | "annotation_type_declaration" => {
            if parent.child_by_field_name("name")?.id() != node.id() {
                return None;
            }
            let binary = index
                .symbols(file)
                .and_then(|fs| fs.types.iter().find(|t| t.name == name))
                .map(|t| t.fqn.replace('.', "/"))
                .or_else(|| project_types.get(&name).cloned())
                // Neither indexed nor a project type: a library source view, where the caret
                // is on the dependency class's own declaration. Its own `package` line names
                // it, and asking the file is the only thing that can work — there is no index
                // entry for a file that is under no project.
                .or_else(|| {
                    buffer_package(bytes).map(|pkg| format!("{}/{name}", pkg.replace('.', "/")))
                })?;
            Some(DeclKey::Type { binary })
        }
        "method_declaration" => {
            if parent.child_by_field_name("name")?.id() != node.id() {
                return None;
            }
            let owner = enclosing_type_binary(&parent, bytes, project_types)?;
            Some(DeclKey::Method { owner, name })
        }
        // An `@interface` element is a METHOD — `bennu-java` indexes it as one (a public abstract
        // no-arg method, which is what it compiles to), and the walk records its use sites under a
        // method key. Without this arm the caret fell through to the bare-identifier path and came
        // back as a FIELD of the annotation type: a key with no declaration to edit and no use
        // sites recorded against it, so both find-usages and rename answered empty.
        "annotation_type_element_declaration" => {
            if parent.child_by_field_name("name")?.id() != node.id() {
                return None;
            }
            let owner = enclosing_type_binary(&parent, bytes, project_types)?;
            Some(DeclKey::Method { owner, name })
        }
        "variable_declarator" => {
            let gp = parent_of(parent)?;
            if gp.kind() != "field_declaration" {
                return None;
            }
            if parent.child_by_field_name("name")?.id() != node.id() {
                return None;
            }
            let owner = enclosing_type_binary(&gp, bytes, project_types)?;
            Some(DeclKey::Field { owner, name })
        }
        // An enum constant declaration — `VALUE` in `enum E { VALUE, OTHER; }` — is a static final
        // field of the enum, keyed like any other field declaration.
        "enum_constant" => {
            if parent.child_by_field_name("name")?.id() != node.id() {
                return None;
            }
            let owner = enclosing_type_binary(&parent, bytes, project_types)?;
            Some(DeclKey::Field { owner, name })
        }
        _ => None,
    }
}

fn receiver_side_key(
    ident: &Node,
    ident_text: &str,
    source: &str,
    resolver: &dyn TypeResolver,
    project_types: &HashMap<String, String>,
    symbols: &FileSymbols,
) -> Option<DeclKey> {
    // The receiver of a member access (`obj` in `obj.foo()` / `obj.field`, the qualifier of
    // `obj::foo`) is usually a VARIABLE, not a type. A field the enclosing type really declares
    // comes first — a `this`-less `stepper` for `this.stepper`, and Java's own rule besides: a
    // variable obscures a type of the same name (JLS §6.5.2). Locals are resolved by
    // `classify_target` before this. Then a TYPE name — the static receiver in `Util.helper()`.
    //
    // "Really declares" is the point. This used to ask `declaring_owner`, which answers with the
    // type it started from when nothing declares the name, so every receiver came back a field and
    // the type arm was unreachable: `Util` in `Util.helper()` hovered as a field of the class it
    // was written in, go-to had no declaration to open, and find usages found none.
    //
    // The lenient answer stays as the LAST resort, where it is right: a field inherited from a
    // supertype the index cannot see — a library base class's `logger` — is declared nowhere this
    // can look, and is still a field.
    let bytes = source.as_bytes();
    let enclosing = enclosing_type_binary(ident, bytes, project_types);
    let field = |owner: String| DeclKey::Field {
        owner,
        name: ident_text.to_string(),
    };
    let declared = enclosing
        .as_deref()
        .and_then(|fqn| declared_owner(resolver, fqn, ident_text, false));
    if let Some(owner) = declared {
        return Some(field(owner));
    }
    type_key(ident_text, symbols, project_types, resolver).or_else(|| enclosing.map(field))
}

/// The owner type of `member` accessed on `obj` in `obj.member` (`obj.foo()` / `obj.field`).
/// First infers `obj`'s VALUE type and finds the member there (walking supertypes); if that
/// fails, treats `obj` as a TYPE name — a STATIC access `Type.member` (`Util.helper()`,
/// `Config.CONST`, `Registry.size`) whose receiver is a type, not a value. `None` otherwise.
#[allow(clippy::too_many_arguments)]
fn receiver_owner(
    obj: &Node,
    dot_off: usize,
    member: &str,
    is_method: bool,
    source: &str,
    bytes: &[u8],
    root: &Node,
    symbols: &FileSymbols,
    resolver: &dyn TypeResolver,
    project_types: &HashMap<String, String>,
) -> Option<String> {
    // Reuse the caret's already-parsed tree + once-extracted symbols (NOT a per-call re-parse).
    if let Some(recv) = infer_receiver_type_at(root, source, symbols, dot_off, resolver) {
        if let Some(owner) = declaring_owner(resolver, &recv.binary_name, member, is_method) {
            return Some(owner);
        }
    }
    let obj_text = obj.utf8_text(bytes).ok()?;
    if let Some(DeclKey::Type { binary }) =
        type_key(obj_text, symbols, project_types, resolver)
    {
        return declaring_owner(resolver, &binary, member, is_method);
    }
    None
}

/// The [`DeclKey`] of the type a written name under the caret denotes.
///
/// It has to be byte-identical to the key the walk filed that type's uses under, so it is read
/// through the walk's own scope ([`WalkNames`]) rather than a lookup of its own — that is what
/// `Outer.Inner` versus `a.b.C`, the file's own types, inherited member types and every import form
/// all come out of, identically on both sides.
fn type_key(
    text: &str,
    symbols: &FileSymbols,
    project_types: &HashMap<String, String>,
    resolver: &dyn TypeResolver,
) -> Option<DeclKey> {
    let file_types = file_type_map(symbols);
    WalkNames {
        file_types: &file_types,
        package: symbols.package.as_deref(),
        imports: &symbols.imports,
        project_types,
        resolver,
    }
    .binary_of(text)
    .map(|binary| DeclKey::Type { binary })
}

fn declaring_owner(
    resolver: &dyn TypeResolver,
    start: &str,
    member: &str,
    is_method: bool,
) -> Option<String> {
    declared_owner(resolver, start, member, is_method).or_else(|| Some(start.to_string()))
}

/// The type in `start`'s hierarchy that really declares `member`, or `None` when none does.
///
/// [`declaring_owner`] answers `start` itself in that case, so a member of a supertype the index
/// cannot see still gets a key. That is right for a member NAME and wrong for a question of the
/// form "is this identifier a field at all?", which it answers yes to every time.
fn declared_owner(
    resolver: &dyn TypeResolver,
    start: &str,
    member: &str,
    is_method: bool,
) -> Option<String> {
    bennu_java::prelude::declaring(resolver, &JTypeRef::simple(start), |cm| {
        if is_method {
            cm.methods.iter().any(|m| m.name == member)
        } else {
            cm.fields.iter().any(|f| f.name == member)
        }
    })
    .map(|t| t.binary_name)
}

/// The number of arguments a `method_invocation` passes, for telling apart two statically
/// imported methods of the same name — which is how Java itself tells them apart.
fn call_arity(node: &Node) -> Option<usize> {
    let args = node.child_by_field_name("arguments")?;
    let mut c = args.walk();
    Some(args.named_children(&mut c).count())
}

/// Who owns a bare `member` — one written with no receiver — inside the type `fqn`.
///
/// **The one definition of Java's scope for an unqualified name**, and it has to stay that way: the
/// walk files a use site under the key this returns and the caret classifier looks one up, so the
/// two answering differently is not a wrong answer, it is *no* answer — go-to does nothing,
/// find-usages is empty, and nothing reports an error anywhere. That is exactly what happened to a
/// statically imported call: the walk consulted the imports, the classifier did not, and
/// `my_static_method()` resolved to nothing while `Helper.my_static_method()` resolved fine.
///
/// In order:
///
/// 1. `fqn` itself or anything it inherits;
/// 2. each **lexically enclosing** type and its supertypes — a nested class sees the members of
///    every class it is written inside (JLS §8.1.3) and writes them unqualified. The climb is over
///    the binary name rather than the AST because nesting *is* the binary name here
///    (`pkg/Outer/Inner`, `pkg/Outer/1` for an anonymous body), and it stops the moment the trimmed
///    prefix is no longer a project type: above the outermost type is the package, whose types are
///    not in scope unqualified;
/// 3. an `import static`, which is how a statically imported helper is called;
/// 4. failing all three, `fqn` — right for a member of a supertype the index cannot see.
fn bare_member_owner(
    resolver: &dyn TypeResolver,
    imports: &[bennu_java::prelude::Import],
    fqn: &str,
    member: &str,
    sort: MemberSort,
    arity: Option<usize>,
) -> String {
    let is_method = matches!(sort, MemberSort::Method);
    if let Some(found) = declared_owner(resolver, fqn, member, is_method) {
        return found;
    }
    let mut scope = fqn;
    while let Some(i) = scope.rfind('/') {
        let outer = &scope[..i];
        if !resolver.is_project_type(outer) {
            break;
        }
        if let Some(found) = declared_owner(resolver, outer, member, is_method) {
            return found;
        }
        scope = outer;
    }
    static_import_owner(resolver, imports, member, sort, arity)
        .unwrap_or_else(|| fqn.to_string())
}

/// The static-import owner that binds a bare `member` into a file with these `imports`, if one does.
fn static_import_owner(
    resolver: &dyn TypeResolver,
    imports: &[bennu_java::prelude::Import],
    member: &str,
    sort: MemberSort,
    arity: Option<usize>,
) -> Option<String> {
    // Two static imports can name the same member from different owners; Java picks between them by
    // the call's shape, and arity is the part of that we can see. Without it the first import won
    // every call, and the calls to the OTHER method were filed under a method that does not have
    // them.
    if let Some(n) = arity {
        let mut matching = bennu_java::prelude::static_import_targets(imports)
            .into_iter()
            .filter(|t| t.member.as_deref() == Some(member))
            .filter(|t| {
                resolver.members_of(&t.owner_binary).is_some_and(|cm| {
                    cm.methods.iter().any(|m| m.name == member && m.params.len() == n)
                })
            });
        if let (Some(only), None) = (matching.next(), matching.next()) {
            return Some(only.owner_binary);
        }
    }
    for target in bennu_java::prelude::static_import_targets(imports) {
        match &target.member {
            // `import static a.b.C.member;` — named outright.
            Some(named) if named == member => return Some(target.owner_binary),
            Some(_) => continue,
            // `import static a.b.C.*;` — binds it only if the owner declares it.
            None => {
                let Some(cm) = resolver.members_of(&target.owner_binary) else {
                    continue;
                };
                let declares = match sort {
                    MemberSort::Method => cm.methods.iter().any(|m| m.name == member),
                    MemberSort::Field => cm.fields.iter().any(|f| f.name == member),
                };
                if declares {
                    return Some(target.owner_binary);
                }
            }
        }
    }
    None
}

/// Whether `kind` declares a type. One list for [`enclosing_type_binary`] and [`type_scope_of`], so
/// the climb that finds the scope and the climb that names it stop at the same nodes.
fn declares_type(kind: &str) -> bool {
    matches!(
        kind,
        "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            // A record and an `@interface` declare types like any other. Missing them here sent
            // every member declared in one to the type ABOVE it — or to nothing at all for a
            // top-level record.
            | "record_declaration"
            | "annotation_type_declaration"
    )
}

/// The nearest node at or above `node` that [`enclosing_type_binary`] stops at: an anonymous class
/// body or a type declaration. Everything below it is irrelevant to the answer.
fn type_scope_of<'t>(node: &Node<'t>) -> Option<Node<'t>> {
    let mut cur = Some(*node);
    while let Some(n) = cur {
        if bennu_java::prelude::is_anonymous_body(&n) || declares_type(n.kind()) {
            return Some(n);
        }
        cur = parent_of(n);
    }
    None
}

fn enclosing_type_binary(
    node: &Node,
    bytes: &[u8],
    project_types: &HashMap<String, String>,
) -> Option<String> {
    // The whole chain of enclosing type declarations, innermost first — not just the nearest one.
    //
    // `project_types` is keyed by SIMPLE name, which is unique for top-level types and emphatically
    // not for nested ones: eleven test classes in one real project each declared a nested
    // `JakartaValidationTest`, so every caret in any of them resolved to whichever binary happened
    // to win the map. The key named a type in another file, so nothing was declared there and
    // nothing used it — 237 refusals reading "nothing here can be renamed". The file is the
    // authority on what it declares, so when it says which package it is in, the binary is built
    // from the chain and the map is only a fallback.
    let mut chain: Vec<String> = Vec::new();
    let mut cur = Some(*node);
    while let Some(n) = cur {
        // An anonymous class body is a type too, and the FIRST one going up: everything written
        // inside `new Runnable() { … }` belongs to it, not to the class the `new` appears in.
        // Climbing past it filed an anonymous `run()` under the enclosing class — so find-usages on
        // that class's own `run()` reported a method nobody had called.
        if bennu_java::prelude::is_anonymous_body(&n) {
            if let Some(name) = bennu_java::prelude::anonymous_type_name(&n, bytes) {
                let outer = parent_of(n)
                    .and_then(|p| enclosing_type_binary(&p, bytes, project_types));
                if let Some(outer) = outer {
                    return Some(join_binary(&outer, &name, &chain));
                }
            }
        }
        if declares_type(n.kind()) {
            let name = n
                .child_by_field_name("name")?
                .utf8_text(bytes)
                .ok()?
                .to_string();
            chain.push(name);
        }
        cur = parent_of(n);
    }
    let innermost = chain.first()?.clone();
    // The buffer's own package + the chain it declares. Also the only thing that can work inside a
    // LIBRARY source view, which is under no project and so in no map at all.
    if let Some(pkg) = buffer_package(bytes) {
        let outermost = chain.last().cloned().unwrap_or_else(|| innermost.clone());
        let rest = &chain[..chain.len().saturating_sub(1)];
        return Some(join_binary(
            &format!("{}/{outermost}", pkg.replace('.', "/")),
            "",
            rest,
        ));
    }
    if let Some(b) = project_types.get(&innermost) {
        return Some(b.clone());
    }
    Some(innermost)
}

/// `outer` + an optional next segment + the remaining chain (which is stored innermost-first, so it
/// is appended in reverse). The index spells a nested type `p/Outer/Inner`, so the separator is `/`.
fn join_binary(outer: &str, next: &str, rest_innermost_first: &[String]) -> String {
    let mut out = outer.to_string();
    if !next.is_empty() {
        out.push('/');
        out.push_str(next);
    }
    for seg in rest_innermost_first.iter().rev() {
        out.push('/');
        out.push_str(seg);
    }
    out
}

/// The `package` a buffer declares, read off its own text.
///
/// The file is the authority on what it declares — more so than an index, which may not hold
/// it at all (a library source view is under no project). Scans only the head: a package
/// declaration precedes every type, so anything after the first `{` is past the point.
fn buffer_package(bytes: &[u8]) -> Option<String> {
    let head_len = bytes
        .iter()
        .position(|b| *b == b'{')
        .unwrap_or(bytes.len())
        .min(4096);
    let head = std::str::from_utf8(&bytes[..head_len]).ok()?;
    for line in head.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("package ") else {
            continue;
        };
        // Cut at the `;`, not at the end of the line: the declaration ends at the semicolon, and
        // `package p; class C {}` on one line is legal Java (and is how fixtures are written).
        // Trimming only a trailing `;` swallowed the rest of the line into the package name.
        let pkg = rest.split(';').next().unwrap_or("").trim();
        if !pkg.is_empty() {
            return Some(pkg.to_string());
        }
    }
    None
}

// ── rename classification (superset: also local var / param) ───────────────────────

/// What the caret sits on, for a RENAME (a superset of the references [`DeclKey`]: it also
/// recognises a **local variable / parameter**, which find-usages doesn't bucket).
#[derive(Debug, Clone)]
pub enum RenameTarget {
    /// A local variable or parameter: single-file, scope-exact. `def_start`/`def_end` is
    /// its declarator name span (the anchor the scope walk keys off).
    Local {
        name: String,
        def_start: usize,
        def_end: usize,
    },
    /// A method or field — the reference index buckets its cross-file uses.
    Member { key: DeclKey },
    /// A type — refs + imports + Spring bean XML.
    Type { key: DeclKey, binary: String },
}

/// Classify the caret at `offset` for a rename. Tries **local variable / parameter**
/// first (a bare `identifier` bound in the enclosing method) — that path needs no index
/// and is scope-exact; otherwise falls back to the references classifier (member / type).
pub fn classify_target(
    index: &ReferenceIndex,
    file: &str,
    source: &str,
    offset: usize,
    resolver: &dyn TypeResolver,
    project_types: &HashMap<String, String>,
    level: LangLevel,
) -> Option<RenameTarget> {
    let tree = bennu_java::prelude::parse_java(source)?;
    let root = tree.root_node();
    let bytes = source.as_bytes();

    let ident = smallest_named_at(&root, offset)?;
    if ident.kind() == "identifier" && !is_member_selector_node(&ident) {
        let name = ident.utf8_text(bytes).ok()?.to_string();
        // A real local wins first: Java lets a local inside a record's method shadow a component,
        // and that one genuinely is scope-exact.
        if let Some((ds, de)) = find_local_binding(&ident, bytes, &name, level) {
            return Some(RenameTarget::Local {
                name,
                def_start: ds,
                def_end: de,
            });
        }
        // Then a record component — its declaration in the header, or a bare reference to it from
        // the record's body. Neither reaches the member classifier below on its own: that one
        // reads *uses on a receiver*, and both of these are unqualified.
        if let Some(owner) = record_component_owner(&ident, source, &name) {
            return Some(RenameTarget::Member {
                key: DeclKey::Field { owner, name },
            });
        }
    }

    // Reuse the tree this function already parsed — no second parse on the go-to hot path.
    let key = classify_caret_at(index, file, source, &root, offset, resolver, project_types)?;
    match &key {
        DeclKey::Type { binary } => Some(RenameTarget::Type {
            key: key.clone(),
            binary: binary.clone(),
        }),
        DeclKey::Method { .. } | DeclKey::Field { .. } => Some(RenameTarget::Member { key }),
    }
}

/// Whether an `identifier` is a name being **declared** (or a label, or an annotation element)
/// rather than a reference to something.
///
/// Java exposes every declared name as its parent's `name` field, so that one test covers a
/// field's own declarator, a parameter, a type, a method, an enum constant and an annotation's
/// own type in one line. The three exceptions below are the shapes where a bare identifier is
/// not an expression at all — and each of them is a place a legacy codebase reuses a field's
/// name freely.
///
/// The two member-selector shapes (`x.f`, `f()`) also carry a `name` field; they are filtered
/// ahead of this by [`is_member_selector_node`].
fn is_bound_name(node: &Node) -> bool {
    let Some(parent) = parent_of(node) else {
        return false;
    };
    match parent.kind() {
        // Labels are a namespace of their own: `outer:`, `break outer`, `continue outer`.
        "labeled_statement" | "break_statement" | "continue_statement" => true,
        // Package / import / qualified names: every segment is an `identifier`, and a field
        // called `com` would otherwise collect every import in the file.
        "scoped_identifier" | "package_declaration" | "import_declaration" => true,
        // `@Retention(value = RUNTIME)` — an annotation element is not a field of the enclosing
        // class, however identically the two are named.
        "element_value_pair" => parent
            .child_by_field_name("key")
            .map(|n| n.id() == node.id())
            .unwrap_or(false),
        _ => parent
            .child_by_field_name("name")
            .map(|n| n.id() == node.id())
            .unwrap_or(false),
    }
}

/// The SIMPLE name of the type declaration enclosing `node`.
///
/// The same walk `enclosing_type_binary` does and stopping at the same declaration kinds, so the
/// two always speak about one type — it is the binary form of exactly this name that a bare
/// field's key is built from.
fn enclosing_type_simple(node: &Node, bytes: &[u8]) -> Option<String> {
    enclosing_type_simple_str(node, bytes).map(str::to_string)
}

/// [`enclosing_type_simple`] borrowed from the source, for the callers that only compare or look up
/// by it and so have no need of an owned copy per identifier.
fn enclosing_type_simple_str<'b>(node: &Node, bytes: &'b [u8]) -> Option<&'b str> {
    let mut cur = Some(*node);
    while let Some(n) = cur {
        if matches!(
            n.kind(),
            "class_declaration" | "interface_declaration" | "enum_declaration"
        ) {
            return n.child_by_field_name("name")?.utf8_text(bytes).ok();
        }
        cur = parent_of(n);
    }
    None
}

/// Every name bound by a local, parameter, catch, resource, loop variable or pattern anywhere in
/// a file.
///
/// A coarse over-approximation on purpose — it ignores scope entirely, so a name bound in ONE
/// method counts as bound for the whole file. That is the right shape for what it is used for:
/// deciding whether the precise, per-scope [`find_local_binding`] walk is worth running at all.
/// A name in this set gets the exact answer; a name outside it cannot be shadowed anywhere, and
/// skipping the walk for it is what keeps indexing a field read 200 times in a 2000-line method
/// from re-scanning that method 200 times.
fn collect_bound_names(root: &Node, bytes: &[u8]) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    let mut stack = vec![*root];
    while let Some(n) = stack.pop() {
        let mut cur = n.walk();
        for c in n.named_children(&mut cur) {
            stack.push(c);
        }
        let bound = match n.kind() {
            // A declarator under a `field_declaration` is a field, not a local.
            "variable_declarator" => match parent_of(n).map(|p| p.kind()) {
                Some("field_declaration") => None,
                _ => n.child_by_field_name("name"),
            },
            // A varargs parameter keeps its name in a `variable_declarator`, not a `name` field —
            // see `parameter_name_node`.
            "formal_parameter" | "spread_parameter" | "catch_formal_parameter" => {
                bennu_java::prelude::parameter_name_node(&n)
            }
            "resource" | "enhanced_for_statement" | "instanceof_expression" => {
                n.child_by_field_name("name")
            }
            "type_pattern" | "record_pattern_component" => bennu_java::prelude::pattern_binding_name(&n),
            // `(x, y) -> …` and `x -> …`: inferred lambda parameters are bare identifiers with
            // no `name` field to ask for.
            "inferred_parameters" => {
                let mut cw = n.walk();
                for c in n.named_children(&mut cw) {
                    if let Ok(t) = c.utf8_text(bytes) {
                        out.insert(t.to_string());
                    }
                }
                None
            }
            "lambda_expression" => n
                .child_by_field_name("parameters")
                .filter(|p| p.kind() == "identifier"),
            _ => None,
        };
        if let Some(nm) = bound {
            if let Ok(t) = nm.utf8_text(bytes) {
                out.insert(t.to_string());
            }
        }
    }
    out
}

/// Whether an `identifier` is a member selector (`x.name`, `foo.bar()`) — a local rename
/// must not treat these as the variable.
pub(crate) fn is_member_selector_node(node: &Node) -> bool {
    let Some(parent) = parent_of(node) else {
        return false;
    };
    match parent.kind() {
        "field_access" => parent
            .child_by_field_name("field")
            .map(|f| f.id() == node.id())
            .unwrap_or(false),
        "method_invocation" => parent
            .child_by_field_name("name")
            .map(|n| n.id() == node.id())
            .unwrap_or(false),
        // `Failure::source_path` — the name after `::` selects a member of the qualifier, exactly
        // like the name after a `.`. The grammar gives it no field name, so it is the LAST named
        // child; the first is the qualifier. Without this it read as a bare identifier and was
        // filed as a field of whatever class the expression appeared in — a use of something
        // nobody wrote, and one a rename of that field would have rewritten.
        "method_reference" => {
            let mut cur = parent.walk();
            let children: Vec<Node> = parent.named_children(&mut cur).collect();
            children.len() >= 2
                && children
                    .last()
                    .map(|n| n.id() == node.id())
                    .unwrap_or(false)
                && children
                    .first()
                    .map(|n| n.id() != node.id())
                    .unwrap_or(false)
        }
        _ => false,
    }
}

/// The `(qualifier, member name)` of a method reference — `Failure::source_path`.
///
/// `None` for `Foo::new`: a constructor reference names no method, and `new` is not even a named
/// node, so the "last named child" would be the qualifier itself.
/// The type names a Javadoc comment links to — `{@link X}`, `{@linkplain X}`, `@see X`,
/// `@throws X`, `@exception X` — each as (the path as written, the byte span of its LAST segment
/// within `text`). A member after `#` is not part of the name, and a package in front of the type is
/// not the type: only the last segment is what a rename has to move.
pub(crate) fn javadoc_type_refs(text: &str) -> Vec<(String, usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(rel) = text[i..].find('@') {
        let at = i + rel;
        i = at + 1;
        let tag: String = text[i..].chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        if !matches!(tag.as_str(), "link" | "linkplain" | "see" | "throws" | "exception") {
            continue;
        }
        let mut j = i + tag.len();
        while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
            j += 1;
        }
        let start = j;
        while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b'_' | b'$' | b'.')) {
            j += 1;
        }
        let path = text[start..j].trim_end_matches('.');
        let Some(first) = path.chars().next() else { continue };
        if !(first.is_ascii_alphabetic() || first == '_' || first == '$') {
            continue;
        }
        let end = start + path.len();
        let last_start = path.rfind('.').map_or(start, |d| start + d + 1);
        if last_start < end {
            out.push((path.to_string(), last_start, end));
        }
    }
    out
}

pub(crate) fn method_reference_parts<'a>(node: &Node<'a>) -> Option<(Node<'a>, Node<'a>)> {
    let mut cur = node.walk();
    let children: Vec<Node<'a>> = node.named_children(&mut cur).collect();
    if children.len() < 2 {
        return None;
    }
    let name = *children.last()?;
    let qualifier = *children.first()?;
    if name.kind() != "identifier" || name.id() == qualifier.id() {
        return None;
    }
    Some((qualifier, name))
}

/// The binary name of the record `ident` is a **component** of, when it is one.
///
/// A component looks exactly like a method parameter to the grammar — `formal_parameter` under
/// `formal_parameters` — and only the grandparent tells them apart. `None` for anything else,
/// including a real parameter, so the caller falls through unchanged.
fn record_component_owner(ident: &Node, source: &str, name: &str) -> Option<String> {
    // Walk out to the nearest type. A `record` on the way means `ident` is either the component's
    // own declaration or an unqualified reference to it from the record's body — the two places a
    // component's name appears without a receiver.
    let mut cur = parent_of(ident);
    while let Some(n) = cur {
        if n.kind() == "record_declaration" {
            return has_component(&n, source.as_bytes(), name)
                .then(|| bennu_java::prelude::enclosing_type_binary(source, ident.start_byte()))
                .flatten();
        }
        // Any other type boundary: whatever this is, it is not a component of a record.
        if matches!(
            n.kind(),
            "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "annotation_type_declaration"
        ) {
            return None;
        }
        cur = parent_of(n);
    }
    None
}

/// Whether `record_declaration` declares a component called `name`.
fn has_component(record: &Node, bytes: &[u8], name: &str) -> bool {
    let Some(params) = record.child_by_field_name("parameters") else {
        return false;
    };
    let mut cursor = params.walk();
    // Bound rather than returned directly: the iterator borrows `cursor`, and as a tail expression
    // its temporary would outlive it.
    let found = params.named_children(&mut cursor).any(|p| {
        p.child_by_field_name("name")
            .and_then(|nm| nm.utf8_text(bytes).ok())
            == Some(name)
    });
    found
}

/// Find the declarator NAME span of the local variable / parameter `name` in scope at
/// `ident`. `None` when `name` is not a local/param binding (a field, or unresolved) — so
/// the caller falls back to member/type classification.
fn find_local_binding(
    ident: &Node,
    bytes: &[u8],
    name: &str,
    level: LangLevel,
) -> Option<(usize, usize)> {
    find_local_binding_with(ident, bytes, name, level, &|scope| find_local_decl(scope, bytes, name, level))
}

/// [`find_local_binding`] with the "does this body scope bind `name`" question answered by the
/// caller — so a walk that asks it thousands of times per file can answer from a table instead of
/// re-scanning the same block for every site (see [`ScopeBindings`]).
fn find_local_binding_with(
    ident: &Node,
    bytes: &[u8],
    name: &str,
    level: LangLevel,
    decl_in: &dyn Fn(&Node) -> Option<(usize, usize)>,
) -> Option<(usize, usize)> {
    let mut cur = parent_of(ident);
    while let Some(n) = cur {
        if matches!(
            n.kind(),
            "method_declaration"
                | "constructor_declaration"
                | "compact_constructor_declaration"
                | "lambda_expression"
        ) {
            if let Some(p) = find_param_decl(&n, bytes, name, level) {
                return Some(p);
            }
        }
        // Any body/statement scope that can bind a local. NB: a method body is a `block` but a
        // CONSTRUCTOR body is a `constructor_body`; `for`/enhanced-`for`/`catch`/try-with-
        // resources bind their own variables; static/instance initializers are `block`. Deeper
        // nested locals are reached because `find_local_decl` descends the scanned scope.
        if matches!(
            n.kind(),
            "block"
                | "constructor_body"
                | "for_statement"
                | "enhanced_for_statement"
                | "catch_clause"
                | "try_with_resources_statement"
        ) {
            if let Some(d) = decl_in(&n) {
                return Some(d);
            }
        }
        // A `record`'s components are NOT locals, however much the grammar makes them look like
        // parameters. Per JLS §8.10 each one declares a `private final` field *and* a public
        // accessor of the same name, and callers reach it through the accessor — `f.source_path()`.
        // Classified as a local, a rename walked only the record's own scope: the component was
        // renamed and every caller was left reading a method that no longer exists. So this is a
        // type boundary like any other, and the member classifier takes it from here.
        if n.kind() == "record_declaration" {
            break;
        }
        // Stop at the enclosing TYPE boundary — a field of the type is NOT a local.
        if matches!(
            n.kind(),
            "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "annotation_type_declaration"
        ) {
            break;
        }
        cur = parent_of(n);
    }
    None
}

fn find_param_decl(
    node: &Node,
    bytes: &[u8],
    name: &str,
    level: LangLevel,
) -> Option<(usize, usize)> {
    let params = node.child_by_field_name("parameters")?;
    // Lambda with INFERRED parameters — `(x, y) -> …` (`inferred_parameters` of bare
    // identifiers) or a single unparenthesized `x -> …` (the `parameters` field IS the
    // identifier). Java 8+ — gated. Typed lambda params `(int x) -> …` fall through to the
    // `formal_parameter` loop below.
    if node.kind() == "lambda_expression" && level.lambda_inferred() {
        if params.kind() == "identifier" {
            if params.utf8_text(bytes).ok() == Some(name) {
                return Some((params.start_byte(), params.end_byte()));
            }
        } else {
            let mut cw = params.walk();
            for c in params.named_children(&mut cw) {
                if c.kind() == "identifier" && c.utf8_text(bytes).ok() == Some(name) {
                    return Some((c.start_byte(), c.end_byte()));
                }
            }
        }
    }
    let mut cw = params.walk();
    for p in params.named_children(&mut cw) {
        if matches!(p.kind(), "formal_parameter" | "spread_parameter") {
            if let Some(nm) = bennu_java::prelude::parameter_name_node(&p) {
                if nm.utf8_text(bytes).ok() == Some(name) {
                    return Some((nm.start_byte(), nm.end_byte()));
                }
            }
        }
    }
    None
}

fn find_local_decl(
    node: &Node,
    bytes: &[u8],
    name: &str,
    level: LangLevel,
) -> Option<(usize, usize)> {
    let mut found = None;
    visit_local_decls(node, bytes, level, &mut |bound, span| {
        if bound == name {
            found = Some(span);
            return true;
        }
        false
    });
    found
}

/// Every name a body scope binds, in the order [`find_local_decl`] meets them, handed to `visit` with
/// its span; `visit` returns `true` to stop. The one traversal behind both the single-name search
/// and the per-scope table, so the two cannot disagree about what binds.
fn visit_local_decls(
    node: &Node,
    bytes: &[u8],
    level: LangLevel,
    visit: &mut dyn FnMut(&str, (usize, usize)) -> bool,
) {
    let mut stack: Vec<Node> = vec![*node];
    while let Some(n) = stack.pop() {
        let mut cw = n.walk();
        for c in n.named_children(&mut cw) {
            // Don't descend into a nested TYPE or CALLABLE: its bindings (a nested class's
            // field, a lambda's own parameter) belong to a different scope and must not match.
            if c.id() != node.id()
                && matches!(
                    c.kind(),
                    "class_declaration"
                        | "interface_declaration"
                        | "enum_declaration"
                        | "record_declaration"
                        | "annotation_type_declaration"
                        | "method_declaration"
                        | "constructor_declaration"
                        | "compact_constructor_declaration"
                        | "lambda_expression"
                )
            {
                continue;
            }
            stack.push(c);
        }
        // Every shape that BINDS a simple name in a body scope. A `variable_declarator` under a
        // `field_declaration` is a field (not a local); every other shape exposes its binding
        // through a `name` field: `for (X x : …)` (enhanced-for), `catch (E e)`, a
        // try-with-resources `resource`, a stray formal/spread parameter, and — Java 16+,
        // gated — an `instanceof` / `switch` pattern variable (`o instanceof String s`).
        let bound = match n.kind() {
            "variable_declarator" => {
                if parent_of(n).map(|p| p.kind()) == Some("field_declaration") {
                    None
                } else {
                    n.child_by_field_name("name")
                }
            }
            "enhanced_for_statement" | "resource" => n.child_by_field_name("name"),
            "catch_formal_parameter" | "formal_parameter" | "spread_parameter" => {
                bennu_java::prelude::parameter_name_node(&n)
            }
            // A pattern variable is a `type_pattern` in some grammar versions and a `name`
            // field on the `instanceof_expression` in others — accept both. (No `name` field
            // when there's no binding, e.g. a plain `o instanceof String`, so this is inert.)
            "instanceof_expression" if level.patterns() => n.child_by_field_name("name"),
            // Positional (`<type> <identifier>`), so the binding is not under a `name` field —
            // and a record deconstruction's components (`Num(double value)`) are all of this kind.
            "type_pattern" | "record_pattern_component" if level.patterns() => {
                bennu_java::prelude::pattern_binding_name(&n)
            }
            _ => None,
        };
        if let Some(nm) = bound {
            if let Ok(bound_name) = nm.utf8_text(bytes) {
                if visit(bound_name, (nm.start_byte(), nm.end_byte())) {
                    return;
                }
            }
        }
    }
}

/// Per-file table of what each body scope binds: `scope node → (name → first binding span)`.
///
/// [`find_local_binding`] answers "is this name a local here" by scanning the whole enclosing block
/// for a declaration of it. The reference walk asks that for every qualified access (`conn.close()`)
/// and every bare identifier that is also a field name, so a method with a few hundred of them
/// re-scanned the same block a few hundred times — most of the walk's time on a call-heavy project.
/// A scope is scanned once, here, and every later question is a hash probe.
///
/// The table keeps the FIRST binding of a name in [`visit_local_decls`] order, which is exactly what
/// [`find_local_decl`] returns, so the answers are the same ones. Keyed by node id, so it lives and
/// dies with the one parse tree it was filled from.
struct ScopeBindings {
    level: LangLevel,
    by_scope: std::cell::RefCell<HashMap<usize, HashMap<String, (usize, usize)>>>,
}

impl ScopeBindings {
    fn new(level: LangLevel) -> Self {
        Self { level, by_scope: Default::default() }
    }

    /// What [`find_local_decl`] would return for `name` in `scope`.
    fn find(&self, scope: &Node, bytes: &[u8], name: &str) -> Option<(usize, usize)> {
        let mut scopes = self.by_scope.borrow_mut();
        let table = scopes.entry(scope.id()).or_insert_with(|| {
            let mut table = HashMap::new();
            visit_local_decls(scope, bytes, self.level, &mut |bound, span| {
                table.entry(bound.to_string()).or_insert(span);
                false
            });
            table
        });
        table.get(name).copied()
    }
}

/// The smallest named node the caret at `offset` sits on — the identifier to classify.
///
/// A name spans `[start, end)`, so a caret at a name's START byte IS covered by it, but a
/// caret at its END byte is not — there we fall back to `offset - 1`. The identifier on
/// either adjacent byte wins over an enclosing expression, so a click anywhere on the token
/// resolves. (The old code biased to `offset - 1` UNCONDITIONALLY, so a click on the left
/// edge of a short name — a one/two-char local like `i`/`id` — landed on the previous token
/// and go-to silently missed ~half the time.) O(tree depth) via direct descent, not a full
/// scan.
fn smallest_named_at<'t>(root: &Node<'t>, offset: usize) -> Option<Node<'t>> {
    // Identifier directly under the caret (name start / mid-token).
    let on = root.named_descendant_for_byte_range(offset, offset);
    if let Some(n) = on {
        if is_ident_like(&n) {
            return Some(n);
        }
    }
    // Caret at a token's end byte (or between tokens) — the identifier is one byte left.
    if offset > 0 {
        if let Some(n) = root.named_descendant_for_byte_range(offset - 1, offset - 1) {
            if is_ident_like(&n) {
                return Some(n);
            }
        }
    }
    // Not on a name either side — hand back whatever covers the caret (the caret byte first,
    // then one left) so type/expression classification still has a node to work with.
    on.or_else(|| {
        offset
            .checked_sub(1)
            .and_then(|o| root.named_descendant_for_byte_range(o, o))
    })
}

/// A leaf the caret can "sit on" for go-to: a name token, `this`/`super`.
fn is_ident_like(n: &Node) -> bool {
    matches!(
        n.kind(),
        "identifier" | "type_identifier" | "this" | "super"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::java_index::project_type_map;
    use bennu_java::prelude::extract_symbols;

    // A tiny in-memory TypeResolver over project sources only (no JDK) — enough for the
    // pure-project reference/rename cases the unit tests cover.
    pub(super) struct SrcResolver {
        project: HashMap<String, bennu_java::prelude::ClassMembers>,
        simple: HashMap<String, String>,
    }

    impl SrcResolver {
        fn build(files: &[(&str, &str)]) -> (Self, HashMap<String, String>) {
            use bennu_java::prelude::{ClassMembers, Member, MemberKind, TypeRef, Visibility};
            let mut project_types: HashMap<String, String> = HashMap::new();
            for (_p, s) in files {
                for td in extract_symbols(s).types {
                    project_types.insert(td.name.clone(), td.fqn.replace('.', "/"));
                }
            }
            let mut project = HashMap::new();
            let mut simple = project_types.clone();
            for (_p, s) in files {
                let fs = extract_symbols(s);
                for td in &fs.types {
                    let binary = td.fqn.replace('.', "/");
                    let methods = td
                        .methods
                        .iter()
                        .map(|m| Member {
                            name: m.name.clone(),
                            kind: MemberKind::Method,
                            return_type: TypeRef {
                                binary_name: String::new(),
                                type_args: vec![],
                                dims: 0,
                                wildcard: false, super_bound: false,
                            },
                            params: vec![],
                            is_static: m.is_static,
                            is_abstract: false,
                            is_default: false,
                            is_final: m.is_final,
                            visibility: Visibility::Public,
                            raw_signature: String::new(),
                            throws: Vec::new(),
                            annotations: Vec::new(),
                        })
                        .collect();
                    let fields = td
                        .fields
                        .iter()
                        .map(|f| Member {
                            name: f.name.clone(),
                            kind: MemberKind::Field,
                            return_type: TypeRef {
                                binary_name: project_types
                                    .get(
                                        f.type_text
                                            .split('<')
                                            .next()
                                            .unwrap_or(&f.type_text)
                                            .trim(),
                                    )
                                    .cloned()
                                    .unwrap_or_else(|| f.type_text.replace('.', "/")),
                                type_args: vec![],
                                dims: 0,
                                wildcard: false, super_bound: false,
                            },
                            params: vec![],
                            is_static: f.is_static,
                            is_abstract: false,
                            is_default: false,
                            is_final: f.is_final,
                            visibility: Visibility::Public,
                            raw_signature: String::new(),
                            throws: Vec::new(),
                            annotations: Vec::new(),
                        })
                        .collect();
                    project.insert(
                        binary,
                        ClassMembers {
                            type_params: Vec::new(),
                            superclass: None,
                            interfaces: vec![],
                            methods,
                            fields,
                            flags: Default::default(),
                        },
                    );
                }
            }
            simple.insert("String".into(), "java/lang/String".into());
            (Self { project, simple }, project_types)
        }
    }

    impl TypeResolver for SrcResolver {
        fn members_of(
            &self,
            binary: &str,
        ) -> Option<std::sync::Arc<bennu_java::prelude::ClassMembers>> {
            self.project.get(binary).cloned().map(std::sync::Arc::new)
        }
        fn resolve_simple_name(
            &self,
            name: &str,
            imports: &[bennu_java::prelude::Import],
        ) -> Option<String> {
            for imp in imports {
                if imp.simple_name() == Some(name) {
                    return Some(imp.path.replace('.', "/"));
                }
            }
            self.simple.get(name).cloned()
        }
    }

    pub(super) fn index_of(files: &[(&str, &str)]) -> (ReferenceIndex, SrcResolver, HashMap<String, String>) {
        let (resolver, project_types) = SrcResolver::build(files);
        let src: Vec<SourceFile> = files
            .iter()
            .map(|(p, s)| SourceFile {
                path: p.to_string(),
                source: s.to_string(),
            })
            .collect();
        let index = build_reference_index(&src, &resolver, &project_types);
        (index, resolver, project_types)
    }

    // ── every way a type is written ──────────────────────────────────────────────────────────────

    /// The ways a project type `A` is spelled inside another class's body, one use each.
    const TYPE_SPELLINGS: &[(&str, &str)] = &[
        ("class literal", "Object x = A.class;"),
        ("array class literal", "Object x = A[].class;"),
        ("constructor reference", "Object x = A::new;"),
        ("method reference", "Object x = A::val;"),
        ("instanceof", "boolean x(Object o) { return o instanceof A; }"),
        ("cast", "Object x(Object o) { return (A) o; }"),
        ("generic argument", "java.util.List<A> x;"),
        ("annotation", "@A int x;"),
        ("static qualifier", "Object x = A.val();"),
        ("javadoc link", "/** See {@link A}. */ void x() {}"),
        ("javadoc link to a member", "/** See {@link A#val()}. */ void x() {}"),
        ("javadoc see", "/** @see A */ void x() {}"),
        ("javadoc throws", "/** @throws A if it fails */ void x() {}"),
    ];

    fn type_uses_in_b(snippet: &str, incremental: bool) -> usize {
        let b = format!("package p; public class B {{ {snippet} }}");
        let files = [("A.java", "package p; public class A { public static String val() { return \"\"; } }"), ("B.java", b.as_str())];
        let key = DeclKey::Type { binary: "p/A".into() };
        let (index, resolver, pt) = index_of(&files);
        if !incremental {
            return index.usages_of(&key).iter().filter(|u| u.file == "B.java").count();
        }
        let src: Vec<SourceFile> =
            files.iter().map(|(p, s)| SourceFile { path: p.to_string(), source: s.to_string() }).collect();
        let built = build_reference_index_incremental(&src, &resolver, &pt, None, &|_, _| {});
        built.index.usages_of(&key).iter().filter(|u| u.file == "B.java").count()
    }

    #[test]
    fn every_spelling_of_a_type_is_a_use_of_it() {
        for (what, snippet) in TYPE_SPELLINGS {
            assert_eq!(type_uses_in_b(snippet, false), 1, "{what}: {snippet}");
        }
    }

    #[test]
    fn the_incremental_index_sees_the_same_uses_as_the_full_scan() {
        for (what, snippet) in TYPE_SPELLINGS {
            assert_eq!(type_uses_in_b(snippet, true), type_uses_in_b(snippet, false), "{what}: {snippet}");
        }
    }

    /// A class that lives in another package and reaches the file only through its `import` — how a
    /// dependency's class is spelled — must be a use in every spelling, the class literal included.
    /// The generic argument is the control: if it counts and a class literal does not, the defect is in
    /// how that one spelling is walked, not in resolving the name.
    #[test]
    fn an_imported_class_is_a_use_in_every_spelling_including_the_class_literal() {
        let spellings = [
            ("generic argument (control)", "java.util.List<X> a;"),
            ("class literal", "Object a = X.class;"),
            ("array class literal", "Object a = X[].class;"),
            ("class literal then a call", "String a = X.class.getName();"),
            ("class literal as an argument", "Object a = java.util.Objects.requireNonNull(X.class);"),
        ];
        for (what, snippet) in spellings {
            let b = format!("package q; import lib.X; public class B {{ {snippet} }}");
            let files = [("X.java", "package lib; public class X { }"), ("B.java", b.as_str())];
            let (index, _r, _pt) = index_of(&files);
            let uses = index.usages_of(&DeclKey::Type { binary: "lib/X".into() });
            assert_eq!(uses.iter().filter(|u| u.file == "B.java").count(), 1, "{what}: {snippet}");
        }
    }

    #[test]
    fn a_qualified_this_names_the_class() {
        let a = "package p; public class A { class In { Object x = A.this; } }";
        let (index, _r, _pt) = index_of(&[("A.java", a)]);
        assert_eq!(index.usages_of(&DeclKey::Type { binary: "p/A".into() }).len(), 1);
    }

    #[test]
    fn a_variable_named_like_the_type_is_not_a_use_of_it() {
        // `a::val` — here `a` is a parameter.
        let b = "package p; public class B { Object x(A a) { return a::val; } }";
        let files = [("A.java", "package p; public class A { public String val() { return \"\"; } }"), ("B.java", b)];
        let (index, _r, _pt) = index_of(&files);
        let uses = index.usages_of(&DeclKey::Type { binary: "p/A".into() });
        assert_eq!(uses.len(), 1, "only the parameter's declared type: {uses:?}");
    }

    #[test]
    fn javadoc_names_are_read_by_their_last_segment() {
        let text = "/** See {@link p.q.Foo#bar()}, {@linkplain Baz label}, @see Qux and x@y.com\n * @throws java.io.IOException if it fails */";
        let got: Vec<(String, &str)> =
            javadoc_type_refs(text).into_iter().map(|(p, s, e)| (p, &text[s..e])).collect();
        assert_eq!(
            got,
            [
                ("p.q.Foo".to_string(), "Foo"),
                ("Baz".to_string(), "Baz"),
                ("Qux".to_string(), "Qux"),
                ("java.io.IOException".to_string(), "IOException"),
            ]
        );
    }

    #[test]
    fn method_usages_counted_across_files() {
        let files = [
            (
                "A.java",
                "package p; public class A { public int val() { return 1; } }",
            ),
            (
                "B.java",
                "package p; public class B { public int use(A a) { return a.val() + a.val(); } }",
            ),
        ];
        let (index, _r, _pt) = index_of(&files);
        let key = DeclKey::Method {
            owner: "p/A".into(),
            name: "val".into(),
        };
        assert_eq!(index.usages_of(&key).len(), 2);
    }

    #[test]
    fn type_usages_exclude_declaration_name() {
        let files = [
            ("A.java", "package p; public class A { }"),
            (
                "B.java",
                "package p; public class B { public int u(A a) { return 0; } }",
            ),
        ];
        let (index, _r, _pt) = index_of(&files);
        let usages = index.usages_of(&DeclKey::Type {
            binary: "p/A".into(),
        });
        assert_eq!(usages.len(), 1);
        assert_eq!(usages[0].file, "B.java");
    }

    #[test]
    fn classify_local_var_over_field() {
        let src = "package p; public class C { int x; int f() { int x = 1; return x; } }";
        let files = [("C.java", src)];
        let (index, resolver, pt) = index_of(&files);
        // caret on the local `x` in `int x = 1`
        let off = src.find("int x = 1").unwrap() + "int ".len() + 0;
        let t = classify_target(&index, "C.java", src, off, &resolver, &pt, LangLevel(0))
            .expect("classified");
        assert!(matches!(t, RenameTarget::Local { ref name, .. } if name == "x"));
    }

    #[test]
    fn goto_local_usage_at_name_start_byte() {
        // Caret at the START byte of a short local's USAGE — the case the old unconditional
        // `offset - 1` bias sent to the previous token, so go-to on a one/two-char local
        // silently missed. classify_target must resolve the local from its exact start.
        let src = "package p; public class C { int f() { int id = 1; return id; } }";
        let files = [("C.java", src)];
        let (index, resolver, pt) = index_of(&files);
        let usage = src.rfind("id").unwrap(); // the `id` in `return id`
        let t = classify_target(&index, "C.java", src, usage, &resolver, &pt, LangLevel(0))
            .expect("classified");
        assert!(matches!(t, RenameTarget::Local { ref name, .. } if name == "id"));
    }

    #[test]
    fn classify_bare_field_reference_resolves_to_field() {
        // A `this`-less field usage (`count` standing for `this.count`) must classify to the
        // FIELD, so go-to-declaration lands on the field decl instead of doing nothing / the
        // FE mis-jumping to a same-named class.
        let src = "package p; public class C { int count; int get() { return count; } }";
        let files = [("C.java", src)];
        let (index, resolver, pt) = index_of(&files);
        let off = src.find("return count").unwrap() + "return ".len();
        let key = classify_caret(&index, "C.java", src, off, &resolver, &pt).expect("classified");
        assert!(
            matches!(key, DeclKey::Field { ref owner, ref name } if owner == "p/C" && name == "count")
        );
    }

    #[test]
    fn goto_local_in_constructor_body_shadows_field() {
        // A CONSTRUCTOR body is a `constructor_body`, not a `block`. A local declared there
        // must resolve as a LOCAL (and shadow a same-named field) — the missing scope kind
        // made go-to fall through to the field for every constructor-local.
        let src = "package p; public class C { int ctx; C() { int ctx = 1; foo(ctx); } void foo(int x){} }";
        let files = [("C.java", src)];
        let (index, resolver, pt) = index_of(&files);
        let usage = src.rfind("ctx)").unwrap(); // the `ctx` in `foo(ctx)`
        let t = classify_target(&index, "C.java", src, usage, &resolver, &pt, LangLevel(0))
            .expect("classified");
        assert!(matches!(t, RenameTarget::Local { ref name, .. } if name == "ctx"));
    }

    #[test]
    fn goto_resolves_locals_in_all_body_scopes() {
        // enhanced-for, catch, and try-with-resources each bind a local through a `name` field
        // (NOT a `variable_declarator`) — all must still resolve as a local, like a plain block
        // local. (Also validates the tree-sitter node names for these shapes.)
        fn assert_local(src: &str, needle: &str, want: &str) {
            let files = [("C.java", src)];
            let (index, resolver, pt) = index_of(&files);
            let off = src.rfind(needle).unwrap();
            let t = classify_target(&index, "C.java", src, off, &resolver, &pt, LangLevel(0))
                .unwrap_or_else(|| panic!("not classified: {want}"));
            assert!(
                matches!(t, RenameTarget::Local { ref name, .. } if name == want),
                "want local {want}, got {t:?}"
            );
        }
        // enhanced-for variable
        assert_local(
            "package p; public class C { void m() { for (String s : x()) { echo(s); } } String[] x(){return null;} void echo(String a){} }",
            "s)",
            "s",
        );
        // catch parameter
        assert_local(
            "package p; public class C { void m() { try { r(); } catch (Exception e) { echo(e); } } void r(){} void echo(Object a){} }",
            "e)",
            "e",
        );
        // try-with-resources variable
        assert_local(
            "package p; public class C { void m() { try (java.io.Reader rd = o()) { echo(rd); } catch (Exception e) {} } java.io.Reader o(){return null;} void echo(Object a){} }",
            "rd)",
            "rd",
        );
    }

    #[test]
    fn goto_version_gated_bindings() {
        // Lambda inferred params, instanceof pattern variables, and record components resolve
        // as locals ONLY at the JDK level that introduced them (a lower level falls through —
        // e.g. so a same-named field can't be mistaken for a "component" in a Java-8 project).
        fn local_at(src: &str, needle: &str, level: LangLevel) -> Option<String> {
            let files = [("C.java", src)];
            let (index, resolver, pt) = index_of(&files);
            let off = src.rfind(needle).unwrap();
            match classify_target(&index, "C.java", src, off, &resolver, &pt, level) {
                Some(RenameTarget::Local { name, .. }) => Some(name),
                _ => None,
            }
        }

        // Lambda inferred parameter `(a, b) -> …` — Java 8+.
        let lam = "package p; public class C { java.util.function.BiFunction<Integer,Integer,Integer> f = (a, b) -> a + b; }";
        assert_eq!(local_at(lam, "a +", LangLevel(8)).as_deref(), Some("a"));
        assert_eq!(local_at(lam, "a +", LangLevel(7)), None);

        // instanceof pattern variable `o instanceof String s` — Java 16+.
        let pat = "package p; public class C { void m(Object o) { if (o instanceof String s) { echo(s); } } void echo(Object a){} }";
        assert_eq!(local_at(pat, "s)", LangLevel(17)).as_deref(), Some("s"));
        assert_eq!(local_at(pat, "s)", LangLevel(11)), None);

        // A record component is NOT a local, at any level. It used to classify as one, and that is
        // what made renaming it produce broken code: a local rename is bounded by the record's own
        // scope, while a component also declares an accessor that callers use as `r.x()`. It is a
        // member, so the member classifier answers for it and the rename reaches the accessor.
        let rec = "package p; public record R(int x) { R { echo(x); } static void echo(int a){} }";
        assert_eq!(local_at(rec, "x)", LangLevel(17)), None);
        assert_eq!(local_at(rec, "x)", LangLevel(11)), None);

        // Unknown level (0) enables everything — never break go-to when the JDK wasn't detected.
        assert_eq!(local_at(pat, "s)", LangLevel(0)).as_deref(), Some("s"));
    }

    #[test]
    fn unresolved_receiver_never_panics() {
        let files = [(
            "X.java",
            "package p; public class X { void m(Unknown u) { u.frob(); } }",
        )];
        let (index, _r, _pt) = index_of(&files);
        let _ = index.declared_with_usages();
    }

    #[test]
    fn incremental_cache_reuses_unchanged_and_rewalks_changed() {
        let key = DeclKey::Method {
            owner: "p/A".into(),
            name: "val".into(),
        };
        let v1 = [
            (
                "A.java",
                "package p; public class A { public int val() { return 1; } }",
            ),
            (
                "B.java",
                "package p; public class B { public int use(A a) { return a.val(); } }",
            ),
        ];
        let (resolver, pt) = SrcResolver::build(&v1);
        let src1: Vec<SourceFile> = v1
            .iter()
            .map(|(p, s)| SourceFile {
                path: p.to_string(),
                source: s.to_string(),
            })
            .collect();

        // First build: no cache → full walk, one usage of A.val (in B), cache produced.
        let b1 = build_reference_index_incremental(&src1, &resolver, &pt, None, &|_, _| {});
        assert_eq!(b1.index.usages_of(&key).len(), 1);
        let cache = b1.cache_to_save.expect("first build yields a cache");

        // Rebuild, nothing changed → nothing re-walked, and no rewrite of the on-disk cache.
        let b2 = build_reference_index_incremental(
            &src1,
            &resolver,
            &pt,
            Some(cache.clone()),
            &|_, _| {},
        );
        assert!(
            b2.cache_to_save.is_none(),
            "unchanged project must not rewrite the cache"
        );
        assert_eq!(b2.index.usages_of(&key).len(), 1);

        // Change B (now calls val() twice); A untouched. Same type set → incremental path:
        // B is re-walked, A reused, and the merged index reflects B's two usages.
        let v2 = [
            (
                "A.java",
                "package p; public class A { public int val() { return 1; } }",
            ),
            (
                "B.java",
                "package p; public class B { public int use(A a) { return a.val() + a.val(); } }",
            ),
        ];
        let src2: Vec<SourceFile> = v2
            .iter()
            .map(|(p, s)| SourceFile {
                path: p.to_string(),
                source: s.to_string(),
            })
            .collect();
        let b3 = build_reference_index_incremental(&src2, &resolver, &pt, Some(cache), &|_, _| {});
        assert!(
            b3.cache_to_save.is_some(),
            "a changed file must refresh the cache"
        );
        assert_eq!(b3.index.usages_of(&key).len(), 2);
    }

    #[test]
    fn project_type_map_seeds_classification() {
        // sanity: the java_index helper produces the same simple→binary shape the walk uses
        let _ = project_type_map(
            std::path::Path::new("."),
            &bennu_project::prelude::EncodingPlan::uniform("UTF-8"),
        );
    }

    #[test]
    fn file_declaring_accepts_the_jvm_spelling_of_a_nested_type() {
        // The project model spells a nested type `p.Outer.Inner`; the JVM spells it
        // `p/Outer$Failure`, and any binary that came back from bytecode carries the `$`.
        // Rejecting that form meant a compiled project's OWN nested type was not recognised as
        // project code: go-to opened a decompiled stub of the user's record instead of the record,
        // and a rename found no source to edit.
        let files = [(
            "Outer.java",
            "package p; public class Outer { private record Failure(String source_path) {} }",
        )];
        let (index, _r, _pt) = index_of(&files);

        assert_eq!(
            index.file_declaring("p/Outer/Failure"),
            Some("Outer.java"),
            "the source form"
        );
        assert_eq!(
            index.file_declaring("p/Outer$Failure"),
            Some("Outer.java"),
            "the JVM form"
        );
        // A type nobody declares is still unknown, whichever way it is spelled.
        assert_eq!(index.file_declaring("p/Outer$Missing"), None);
        assert_eq!(index.file_declaring("java/util/Map$Entry"), None);
    }
}

/// What binds a **simple type name** inside the file the reference walk is reading.
///
/// The order is Java's, and it is the same order every other consumer of
/// [`bennu_java::prelude::resolve_written_type`] uses. This used to try the project-wide
/// simple→binary map FIRST — a map that keeps exactly one binary per simple name — so in a package
/// with a top-level `Builder` and a nested `EqualsBuilder.Builder`, `implements Builder` bound to
/// the nested one and every judgement about the type was made against the wrong contract.
impl bennu_java::prelude::NameScope for FileWalker<'_> {
    fn simple(&self, simple: &str) -> Option<String> {
        bennu_java::prelude::NameScope::simple(&self.names(), simple)
    }

    fn is_type(&self, binary: &str) -> bool {
        bennu_java::prelude::NameScope::is_type(&self.names(), binary)
    }
}

/// What binds a simple type name for the REFERENCE WALK — and for the caret classifier that reads
/// the walk's index back.
///
/// One scope with two users, on purpose. The walk files every use of a type under a binary name,
/// and find-usages, go-to and hover look that key up again from a caret; a key they spell
/// differently is a use nothing will ever find. They used to be two lookups kept in step by a
/// comment — `type_key` asked the project's simple-name map FIRST, where the walk asked the file's
/// own imports first — and they drifted exactly where the map keeps one binary for a name several
/// packages declare. Built from the same four facts about the file, they cannot disagree.
struct WalkNames<'a> {
    /// The types THIS file declares, simple name → binary — see [`file_type_map`].
    file_types: &'a HashMap<String, String>,
    package: Option<&'a str>,
    imports: &'a [bennu_java::prelude::Import],
    project_types: &'a HashMap<String, String>,
    resolver: &'a dyn TypeResolver,
}

impl WalkNames<'_> {
    /// The binary a written type EXPRESSION denotes (`Foo`, `Outer.Inner`, `a.b.C<X>`), or `None`
    /// when nothing bound it — see [`bennu_java::prelude::resolve_written_type`].
    fn binary_of(&self, text: &str) -> Option<String> {
        bennu_java::prelude::resolve_written_type(text, self)
            .resolved()
            .filter(|b| bennu_java::prelude::is_resolved_binary(b, self.resolver))
    }
}

impl bennu_java::prelude::NameScope for WalkNames<'_> {
    fn simple(&self, simple: &str) -> Option<String> {
        // A type declared in THIS file is authoritative — its binary comes off the file itself.
        if let Some(b) = self.file_types.get(simple) {
            return Some(b.clone());
        }
        // A member type inherited from a supertype is in scope with no import (JLS §8.1.5).
        for owner in self.file_types.values() {
            if let Some(b) =
                bennu_java::prelude::inherited_member_type_of(self.resolver, owner, simple)
            {
                return Some(b);
            }
        }
        // What the FILE binds — imports, its own package, wildcards, `java.lang` — through the
        // workspace's one statement of Java's rule, ahead of the project-wide map: that map keeps
        // one binary per simple name, and answered for a wildcard-imported type with whichever
        // class of that name it happened to hold.
        if let Some(bound) = bennu_java::prelude::bind_simple_name(
            simple,
            self.package,
            self.imports,
            &|binary| self.resolver.members_of(binary).is_some(),
        ) {
            return Some(bound);
        }
        if let Some(b) = self.project_types.get(simple) {
            return Some(b.clone());
        }
        // WITH the file's imports: a DEPENDENCY type is reachable by its simple name only through
        // the `import` that named it.
        self.resolver.resolve_simple_name(simple, self.imports)
    }

    fn is_type(&self, binary: &str) -> bool {
        self.resolver.members_of(binary).is_some()
    }
}

/// The types a file declares, simple name → binary: the authoritative first tier of [`WalkNames`].
/// Built in one place so the walk and the caret classifier cannot build it two ways.
fn file_type_map(symbols: &FileSymbols) -> HashMap<String, String> {
    symbols.types.iter().map(|t| (t.name.clone(), t.fqn.replace('.', "/"))).collect()
}

/// The in-session refresh: an edit reaches find-usages without rebuilding the project.
#[cfg(test)]
mod incremental_tests {
    use super::tests::*;
    use super::*;

    fn method_key(owner: &str, name: &str) -> DeclKey {
        DeclKey::Method { owner: owner.into(), name: name.into() }
    }

    /// The reported symptom, end to end: a caller switched from an old method to a new one, and
    /// find-usages kept answering about the project as it was when it opened — nothing for the new
    /// method, the stale call site still there for the old one.
    #[test]
    fn a_caller_that_switched_methods_is_reflected_both_ways() {
        let a = "package p; public class A { public int old() { return 1; } public int fresh() { return 2; } }";
        let before = "package p; public class B { public int u(A a) { return a.old(); } }";
        let after = "package p; public class B { public int u(A a) { return a.fresh(); } }";
        let (mut index, resolver, project_types) =
            index_of(&[("A.java", a), ("B.java", before)]);

        assert_eq!(index.usages_of(&method_key("p/A", "old")).len(), 1);
        assert_eq!(index.usages_of(&method_key("p/A", "fresh")).len(), 0);

        index.refresh_file("B.java", Some(after), &resolver, &project_types);

        assert_eq!(
            index.usages_of(&method_key("p/A", "old")).len(),
            0,
            "the call that went away must go away with it"
        );
        assert_eq!(index.usages_of(&method_key("p/A", "fresh")).len(), 1);
    }

    /// A refresh withdraws only the refreshed file — another file's use of the same method stays.
    #[test]
    fn refreshing_one_file_leaves_the_others_alone() {
        let a = "package p; public class A { public int val() { return 1; } }";
        let b = "package p; public class B { public int u(A a) { return a.val(); } }";
        let c = "package p; public class C { public int u(A a) { return a.val(); } }";
        let (mut index, resolver, project_types) =
            index_of(&[("A.java", a), ("B.java", b), ("C.java", c)]);
        assert_eq!(index.usages_of(&method_key("p/A", "val")).len(), 2);

        let b2 = "package p; public class B { public int u(A a) { return 0; } }";
        index.refresh_file("B.java", Some(b2), &resolver, &project_types);

        let hits = index.usages_of(&method_key("p/A", "val"));
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].file, "C.java");
    }

    /// A deleted file takes its edges with it.
    #[test]
    fn deleting_a_file_withdraws_its_usages() {
        let a = "package p; public class A { public int val() { return 1; } }";
        let b = "package p; public class B { public int u(A a) { return a.val(); } }";
        let (mut index, resolver, project_types) = index_of(&[("A.java", a), ("B.java", b)]);
        index.refresh_file("B.java", None, &resolver, &project_types);
        assert!(index.usages_of(&method_key("p/A", "val")).is_empty());
    }

    /// Refreshing the same file twice must not double-count it — the whole point of withdrawing
    /// first is that absorbing is not additive.
    #[test]
    fn refreshing_twice_does_not_double_count() {
        let a = "package p; public class A { public int val() { return 1; } }";
        let b = "package p; public class B { public int u(A a) { return a.val(); } }";
        let (mut index, resolver, project_types) = index_of(&[("A.java", a), ("B.java", b)]);
        index.refresh_file("B.java", Some(b), &resolver, &project_types);
        index.refresh_file("B.java", Some(b), &resolver, &project_types);
        assert_eq!(index.usages_of(&method_key("p/A", "val")).len(), 1);
    }

    /// The fingerprint is what decides whether the *other* files need re-walking, so it has to be
    /// blind to bodies and awake to signatures.
    #[test]
    fn the_fingerprint_ignores_bodies_and_notices_signatures() {
        let a = "package p; public class A { public int val() { return 1; } }";
        let (index, _r, _pt) = index_of(&[("A.java", a)]);
        let base = index.declaration_fingerprint("A.java");

        let body_changed = "package p; public class A { public int val() { return 99 + 1; } }";
        let (i2, _r, _pt) = index_of(&[("A.java", body_changed)]);
        assert_eq!(i2.declaration_fingerprint("A.java"), base, "a body is nobody else's business");

        let member_added =
            "package p; public class A { public int val() { return 1; } public int extra() { return 2; } }";
        let (i3, _r, _pt) = index_of(&[("A.java", member_added)]);
        assert_ne!(i3.declaration_fingerprint("A.java"), base);

        let renamed = "package p; public class A { public int val2() { return 1; } }";
        let (i4, _r, _pt) = index_of(&[("A.java", renamed)]);
        assert_ne!(i4.declaration_fingerprint("A.java"), base);
    }

    /// `dependents_of` is how the sweep finds the files holding edges into a changed type.
    #[test]
    fn dependents_are_the_files_that_reference_the_type() {
        let a = "package p; public class A { public int val() { return 1; } }";
        let b = "package p; public class B { public int u(A a) { return a.val(); } }";
        let c = "package p; public class C { public int u() { return 0; } }";
        let (index, _r, _pt) = index_of(&[("A.java", a), ("B.java", b), ("C.java", c)]);

        let owners: HashSet<String> = ["p/A".to_string()].into_iter().collect();
        let deps = index.dependents_of(&owners, "A.java");
        assert!(deps.contains(&"B.java".to_string()), "{deps:?}");
        assert!(!deps.contains(&"C.java".to_string()), "C references nothing of A's — {deps:?}");
        assert!(!deps.contains(&"A.java".to_string()), "the changed file is excluded — {deps:?}");
    }

    /// A refreshed file's symbols are refreshed too, since the caret classifier reads them.
    #[test]
    fn a_refresh_replaces_the_files_symbols() {
        let a = "package p; public class A { public int val() { return 1; } }";
        let (mut index, resolver, project_types) = index_of(&[("A.java", a)]);
        let a2 = "package p; public class A { public int val() { return 1; } } class Extra { }";
        index.refresh_file("A.java", Some(a2), &resolver, &project_types);
        let types = index.types_declared_in("A.java");
        assert!(types.contains(&"p/Extra".to_string()), "{types:?}");
    }

    fn site(file: &str, start: usize) -> UsageLocation {
        UsageLocation { file: file.into(), start, end: start + 1, line: 1, col: 1, preview: String::new() }
    }

    /// The hash-set dedupe must record every distinct bucket key exactly once, and still pour every
    /// use site — the `Vec::contains` it replaced did the same, only slower.
    #[test]
    fn pouring_edges_records_each_key_once_and_keeps_every_site() {
        let mut buckets: HashMap<String, Vec<UsageLocation>> = HashMap::new();
        let mut touched: Vec<String> = Vec::new();
        let edges = vec![
            ("a".to_string(), site("F", 1)),
            ("b".to_string(), site("F", 2)),
            ("a".to_string(), site("F", 3)),
            ("a".to_string(), site("F", 4)),
        ];
        pour_edges(&mut buckets, &mut touched, edges);
        touched.sort();
        assert_eq!(touched, vec!["a".to_string(), "b".to_string()]);
        let starts: Vec<usize> = buckets["a"].iter().map(|u| u.start).collect();
        assert_eq!(starts, vec![1, 3, 4], "sites keep the order the walk produced them in");
        assert_eq!(buckets["b"].len(), 1);
    }

    /// The reverse lookups follow the tables they mirror through a refresh and a delete.
    #[test]
    fn the_reverse_lookups_follow_refreshes_and_deletes() {
        let a = "package p; public class A { public int val() { return 1; } }";
        let b = "package p; public class B { public int u(A a) { return a.val(); } }";
        let c = "package p; public class C { public int u(A a) { return a.val(); } }";
        let (mut index, resolver, project_types) =
            index_of(&[("A.java", a), ("B.java", b), ("C.java", c)]);
        let owners: HashSet<String> = ["p/A".to_string()].into_iter().collect();

        assert_eq!(index.file_declaring("p/A"), Some("A.java"));
        assert_eq!(
            index.dependents_of(&owners, "A.java"),
            vec!["B.java".to_string(), "C.java".to_string()],
            "sorted, so a sweep runs in the same order every time"
        );

        // B stops using A: it leaves the dependents. C stays.
        let b2 = "package p; public class B { public int u() { return 0; } }";
        index.refresh_file("B.java", Some(b2), &resolver, &project_types);
        assert_eq!(index.dependents_of(&owners, "A.java"), vec!["C.java".to_string()]);

        // A grows a second type, then is deleted: both declarations are found, then neither.
        let a2 = "package p; public class A { public int val() { return 1; } } class Extra { }";
        index.refresh_file("A.java", Some(a2), &resolver, &project_types);
        assert_eq!(index.file_declaring("p/Extra"), Some("A.java"));
        index.refresh_file("A.java", None, &resolver, &project_types);
        assert_eq!(index.file_declaring("p/A"), None);
        assert_eq!(index.file_declaring("p/Extra"), None);
    }

    /// Walking apart from the index and swapping the result in is the same as refreshing in place —
    /// that equivalence is what lets the engine walk dependents outside its lock.
    #[test]
    fn a_walk_swapped_in_equals_an_in_place_refresh() {
        let a = "package p; public class A { public int val() { return 1; } }";
        let b = "package p; public class B { public int u(A a) { return a.val(); } }";
        let b2 = "package p; public class B { public int u(A a) { return a.val() + a.val(); } }";
        let (mut in_place, resolver, project_types) = index_of(&[("A.java", a), ("B.java", b)]);
        let (mut swapped, _r, _pt) = index_of(&[("A.java", a), ("B.java", b)]);

        in_place.refresh_file("B.java", Some(b2), &resolver, &project_types);
        let walked = walk_file("B.java", b2, &resolver, &project_types);
        swapped.replace_file("B.java", walked);

        let key = method_key("p/A", "val");
        let starts = |i: &ReferenceIndex| -> Vec<usize> { i.usages_of(&key).iter().map(|u| u.start).collect() };
        assert_eq!(starts(&swapped), starts(&in_place));
        assert_eq!(starts(&swapped).len(), 2);
        assert_eq!(swapped.declaration_fingerprint("B.java"), in_place.declaration_fingerprint("B.java"));
    }
}
