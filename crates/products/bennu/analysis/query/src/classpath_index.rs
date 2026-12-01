//! [`ClasspathIndex`] — the two-tier member index the completion/validation resolver runs over: a
//! shared, cross-session **JDK tier** plus an optional per-project **dependency tier**.
//!
//! The JDK bytecode is identical for every project on a machine, so its decoded members are memoized
//! in ONE shared file keyed by the resolved JDK ([`JdkMemberIndex::persistent`]). A project's
//! dependency jars (`~/.m2`, resolved by Maven) are project-specific, so they get their OWN memo file
//! keyed by the project + its resolved jar set — never mixed into the shared JDK cache (which
//! [`crate::jdk`]'s `positive_snapshot` deliberately keeps bounded to the JDK surface, so a
//! dependency type of project A can't leak into project B's shared JDK memo).
//!
//! `members_of` consults the JDK tier FIRST (the genuine `java.*`/`javax.*` core wins over any shaded
//! copy bundled in a dependency), then the dependency tier. Both tiers reuse the same memoizing,
//! `Send + Sync`, persistent [`JdkMemberIndex`] mechanism — the only difference is the classpath
//! source behind each and the memo file it persists to. A JDK-only [`ClasspathIndex`] (a project with
//! no resolvable dependencies, or dependency indexing turned off / failed) degrades resolution to
//! exactly JDK + project, as before dependency indexing existed.

use std::path::PathBuf;
use std::sync::Arc;

use bennu_classpath::prelude::{ClassAnnotations, ClassMembers, ClassSource, MemberIndex};

use crate::jdk::JdkMemberIndex;
use crate::shared_jars::JarBlocks;

/// A JDK member tier + an optional dependency member tier, unified behind one
/// [`MemberIndex`](bennu_classpath::prelude::MemberIndex) so the [`IndexResolver`](crate::resolver::IndexResolver)
/// resolves JDK **and** library types through a single `members_of`.
pub struct ClasspathIndex {
    /// The shared, cross-session JDK tier (persistent memo keyed by the resolved JDK).
    ///
    /// Behind an `Arc` so two classpath views can share ONE decoded JDK: the full one completion
    /// and validation resolve against, and a JDK-only one for the reference walk. Sharing is the
    /// point — a second `JdkMemberIndex` would re-open the jimage and re-decode every class the
    /// first had already decoded, and would race the first for the same persistent memo file.
    jdk: Arc<JdkMemberIndex>,
    /// The optional per-project dependency tier (persistent memo keyed by the project + jar set).
    /// `None` for a project with no resolvable dependencies.
    deps: Option<DepTier>,
}

/// What a project's dependency jars were handed over as.
pub enum DepInput {
    /// One source over all the jars, with the memo file of this project alone.
    Source(Box<dyn ClassSource>, PathBuf),
    /// One block per jar, shared on disk by every project that depends on it.
    Blocks(JarBlocks),
}

impl DepInput {
    /// Every class name the jars hold.
    pub fn class_names(&self) -> Vec<String> {
        match self {
            DepInput::Source(source, _) => source.class_names(),
            DepInput::Blocks(blocks) => blocks.class_names(),
        }
    }
}

/// The dependency tier: one index over all the jars, or one block per jar.
pub enum DepTier {
    Single(JdkMemberIndex),
    Blocks(JarBlocks),
}

impl DepTier {
    pub fn memory_estimate(&self) -> (usize, usize) {
        match self {
            DepTier::Single(i) => i.memory_estimate(),
            DepTier::Blocks(b) => b.memory_estimate(),
        }
    }

    fn origin(&self, binary_name: &str) -> Option<PathBuf> {
        match self {
            DepTier::Single(i) => i.origin(binary_name),
            DepTier::Blocks(b) => b.origin(binary_name),
        }
    }

    fn members_unmemoized(&self, binary_name: &str) -> Option<ClassMembers> {
        match self {
            DepTier::Single(i) => i.members_unmemoized(binary_name),
            DepTier::Blocks(b) => b.members_unmemoized(binary_name),
        }
    }

    fn flush(&self) {
        match self {
            DepTier::Single(i) => i.flush(),
            DepTier::Blocks(b) => b.flush(),
        }
    }
}

impl MemberIndex for DepTier {
    fn members_of(&self, binary_name: &str) -> Option<ClassMembers> {
        match self {
            DepTier::Single(i) => i.members_of(binary_name),
            DepTier::Blocks(b) => b.members_of(binary_name),
        }
    }

    fn class_annotations(&self, binary_name: &str) -> Option<ClassAnnotations> {
        match self {
            DepTier::Single(i) => i.class_annotations(binary_name),
            DepTier::Blocks(b) => b.class_annotations(binary_name),
        }
    }

    fn constant_value(&self, binary_name: &str, field: &str) -> Option<String> {
        match self {
            DepTier::Single(i) => i.constant_value(binary_name, field),
            DepTier::Blocks(b) => b.constant_value(binary_name, field),
        }
    }

    fn enum_values(&self, binary_name: &str) -> Vec<(String, Vec<String>)> {
        match self {
            DepTier::Single(i) => i.enum_values(binary_name),
            DepTier::Blocks(b) => b.enum_values(binary_name),
        }
    }

    fn package_exists(&self, package: &str) -> Option<bool> {
        match self {
            DepTier::Single(i) => i.package_exists(package),
            DepTier::Blocks(b) => b.package_exists(package),
        }
    }
}

impl ClasspathIndex {
    /// A JDK-only classpath index (no dependency tier). Resolution degrades to JDK + project — the
    /// behavior before dependency indexing, and the fallback when a project has no resolvable
    /// dependencies or dependency resolution failed.
    pub fn jdk_only(jdk: Arc<JdkMemberIndex>) -> Self {
        Self { jdk, deps: None }
    }

    /// The dependency tier, when the project has one.
    pub fn deps_tier(&self) -> Option<&DepTier> {
        self.deps.as_ref()
    }

    /// The dependency jar `binary_name` came out of, when a dependency declares it.
    ///
    /// The **dependency** tier only, and deliberately: the JDK is not a Maven artifact, so naming
    /// the jimage or `rt.jar` as the origin of `java.util.List` would answer a question nobody
    /// asked with something that is not a coordinate.
    pub fn origin_of(&self, binary_name: &str) -> Option<std::path::PathBuf> {
        self.deps.as_ref()?.origin(binary_name)
    }

    /// The decoded JDK tier, to hand to a second classpath view.
    ///
    /// Sharing is the whole reason this field is an `Arc` — see its doc. A second
    /// [`JdkMemberIndex`] re-opens the JVM image, re-enumerates it and re-decodes every class the
    /// first already holds, and on a Mac it costs the file descriptors to match: the image, plus
    /// every dependency jar held open beside the first view's.
    ///
    /// Shared means a memory report must count it once, not once per view that holds it.
    pub fn jdk_tier(&self) -> Arc<JdkMemberIndex> {
        Arc::clone(&self.jdk)
    }

    /// [`members_of`](MemberIndex::members_of) for a sweep: the same JDK-then-dependencies order,
    /// but nothing decoded is remembered — see [`JdkMemberIndex::members_unmemoized`].
    pub fn members_unmemoized(&self, binary_name: &str) -> Option<ClassMembers> {
        self.jdk
            .members_unmemoized(binary_name)
            .or_else(|| self.deps.as_ref().and_then(|d| d.members_unmemoized(binary_name)))
    }

    /// Whether the dotted `fqn` is a library class the module being resolved in does not depend on
    /// — declared only by jars another reactor module brings in. Such a name must not be offered for
    /// completion or import. `false` outside a module, and for anything that is not a dependency
    /// class.
    ///
    /// Dotted, because that is how the class-name index lists names, and a dotted name does not say
    /// where the package ends and a nested class begins: each split is tried, innermost last.
    pub fn is_hidden_fqn(&self, fqn: &str) -> bool {
        let Some(DepTier::Blocks(blocks)) = &self.deps else { return false };
        if !blocks.scoped() {
            return false;
        }
        let mut binary = fqn.replace('.', "/");
        // Three levels of nesting is more than any library declares.
        for _ in 0..4 {
            if blocks.hidden(&binary) {
                return self.jdk.origin(&binary).is_none();
            }
            match binary.rfind('/') {
                Some(at) => binary.replace_range(at..=at, "$"),
                None => break,
            }
        }
        false
    }

    /// Whether this view carries a dependency tier at all — "can this resolver see the project's
    /// libraries, or only the JDK". The honest source for anything that would otherwise infer it
    /// from a jar list that is written at a different moment.
    pub fn has_dependency_tier(&self) -> bool {
        self.deps.is_some()
    }

    /// A JDK tier plus a dependency tier built from the given dep-jars `source`.
    ///
    /// The dependency tier is **in-memory only** (its referenced classes are decoded lazily and
    /// memoized for the session, never flushed to disk). A persistent dep memo re-serialized the
    /// WHOLE growing dep map every 128 newly-decoded classes — O(K²) CPU + disk churn across the
    /// whole-project validation warm-up (the CPU-pegging regression; same pattern the shared JDK
    /// memo was fixed for). Re-decoding a project's referenced dep classes on the next open is
    /// linear and cheap by comparison, so the trade is worth it; the shared JDK tier stays
    /// persistent. `_dep_memo_path` is accepted (the be layer computes it) but intentionally unused
    /// now — kept so re-enabling a *deferred* (flush-once) persistence later is a one-line change.
    pub fn with_deps(
        jdk: Arc<JdkMemberIndex>,
        dep_source: Box<dyn ClassSource>,
        _dep_memo_path: PathBuf,
    ) -> Self {
        Self {
            jdk,
            deps: Some(DepTier::Single(JdkMemberIndex::new(dep_source))),
        }
    }

    /// The same, from either way the jars can be handed over — see [`DepInput`].
    ///
    /// With [`DepInput::Blocks`] each jar keeps a block of its own on disk, shared by every project, so what one project decoded
    /// of a library is read back by the next instead of decoded again.
    pub fn with_dep_input(jdk: Arc<JdkMemberIndex>, input: DepInput) -> Self {
        match input {
            DepInput::Source(source, memo) => Self::with_deps(jdk, source, memo),
            DepInput::Blocks(blocks) => Self { jdk, deps: Some(DepTier::Blocks(blocks)) },
        }
    }

    /// Whether a dependency tier is present (a project with resolvable dep jars).
    pub fn has_deps(&self) -> bool {
        self.deps.is_some()
    }

    /// Persist both tiers' memos now (best-effort; each is a no-op when nothing changed). Called at a
    /// checkpoint (project close / warm-up finish) so a session's warmed JDK **and** dependency
    /// classes survive to the next session.
    pub fn flush(&self) {
        self.jdk.flush();
        if let Some(d) = &self.deps {
            d.flush();
        }
    }
}

impl MemberIndex for ClasspathIndex {
    fn members_of(&self, binary_name: &str) -> Option<ClassMembers> {
        // JDK first (the real core wins over a shaded copy in a dependency), then the dependency tier.
        self.jdk
            .members_of(binary_name)
            .or_else(|| self.deps.as_ref().and_then(|d| d.members_of(binary_name)))
    }

    fn class_annotations(
        &self,
        binary_name: &str,
    ) -> Option<bennu_classpath::prelude::ClassAnnotations> {
        self.jdk
            .class_annotations(binary_name)
            .or_else(|| self.deps.as_ref().and_then(|d| d.class_annotations(binary_name)))
    }

    fn constant_value(&self, binary_name: &str, field: &str) -> Option<String> {
        self.jdk
            .constant_value(binary_name, field)
            .or_else(|| self.deps.as_ref().and_then(|d| d.constant_value(binary_name, field)))
    }

    fn enum_values(&self, binary_name: &str) -> Vec<(String, Vec<String>)> {
        let from_jdk = self.jdk.enum_values(binary_name);
        if !from_jdk.is_empty() {
            return from_jdk;
        }
        self.deps.as_ref().map(|d| d.enum_values(binary_name)).unwrap_or_default()
    }

    fn module_scoped(&self) -> bool {
        matches!(&self.deps, Some(DepTier::Blocks(b)) if b.scoped())
    }

    /// The dependency jar an unscoped lookup reads `binary_name` from — `None` when the JDK has it
    /// (the JDK answers first, and every module sees it).
    fn gating_jar(&self, binary_name: &str) -> Option<usize> {
        let Some(DepTier::Blocks(blocks)) = &self.deps else { return None };
        let jar = blocks.first_holder(binary_name)?;
        self.jdk.members_of(binary_name).is_none().then_some(jar)
    }

    fn sees_jar(&self, jar: usize) -> bool {
        match &self.deps {
            Some(DepTier::Blocks(blocks)) => blocks.sees(jar),
            _ => true,
        }
    }

    /// Present in either tier is present. Absent needs every tier to have enumerated and found
    /// nothing — one tier that cannot list its classes leaves the question open.
    fn package_exists(&self, package: &str) -> Option<bool> {
        let jdk = self.jdk.package_exists(package);
        let deps = match &self.deps {
            Some(d) => d.package_exists(package),
            None => Some(false),
        };
        match (jdk, deps) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (Some(false), Some(false)) => Some(false),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `ClassSource` that serves exactly one class's bytes (any real `.class` file's bytes), keyed
    /// by binary name — enough to prove tier precedence and fall-through without a live JDK.
    struct OneClass {
        binary: &'static str,
        bytes: Vec<u8>,
    }
    impl ClassSource for OneClass {
        fn class_bytes(&self, binary_name: &str) -> Result<Option<Vec<u8>>, String> {
            Ok((binary_name == self.binary).then(|| self.bytes.clone()))
        }
    }

    /// The bytes of a minimal valid class `p/T` (compiled once and embedded) would be ideal, but the
    /// decode path is already covered in `bennu-classpath`. Here we only need to prove the COMPOSITION:
    /// a `None` source for a name means "ask the other tier". A source that returns `Ok(None)` for a
    /// name never resolves, so `members_of` for an absent name is `None` regardless of tiers.
    #[test]
    fn absent_name_resolves_to_none_across_both_tiers() {
        let jdk = JdkMemberIndex::new(Box::new(OneClass {
            binary: "java/lang/X",
            bytes: vec![],
        }));
        let deps = JdkMemberIndex::new(Box::new(OneClass {
            binary: "dep/Y",
            bytes: vec![],
        }));
        let idx = ClasspathIndex {
            jdk: Arc::new(jdk),
            deps: Some(DepTier::Single(deps)),
        };
        // Neither tier has `p/Z`, and the one-class sources return empty (undecodable) bytes for their
        // own name → every lookup is a definitive miss. The point: composition never panics and a
        // miss stays a miss.
        assert!(idx.members_of("p/Z").is_none());
        assert!(idx.has_deps());
    }

    #[test]
    fn jdk_only_has_no_dep_tier() {
        let jdk = JdkMemberIndex::new(Box::new(OneClass {
            binary: "java/lang/X",
            bytes: vec![],
        }));
        let idx = ClasspathIndex::jdk_only(Arc::new(jdk));
        assert!(!idx.has_deps());
        assert!(idx.members_of("dep/Y").is_none());
    }
}
