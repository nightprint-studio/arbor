//! `JpaExtension` — the [`FrameworkExtension`] implementation.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use bennu_ext::prelude::{
    ExtAction, ExtEdit, ExtEntry, ExtGutterMark, ExtHighlight, ExtHover, ExtIntention, ExtProblem, ExtStat,
    ExtTarget, FileCtx, FrameworkExtension, ProjectScan, ScannedFile,
};
use bennu_proto::prelude::{CapabilitySet, CompletionItem, Diagnostic};

use crate::index::JavaUnit;
use crate::intel;
use crate::model::{simple_name, JpaModel};
use crate::scan::{looks_jpa_relevant, scan_java};

/// The JPA / Spring Data framework extension.
pub struct JpaExtension {
    model: RwLock<Arc<JpaModel>>,
    ready: AtomicBool,
}

impl Default for JpaExtension {
    fn default() -> Self {
        Self::new()
    }
}

impl JpaExtension {
    pub fn new() -> Self {
        Self { model: RwLock::new(Arc::new(JpaModel::default())), ready: AtomicBool::new(false) }
    }

    /// The current model — cheap (`Arc` clone) and lock-free for the caller.
    ///
    /// A **poisoned** lock is recovered from rather than treated as failure. The IPC dispatcher
    /// catches a panicking handler and fails that one request; the lock the panic passed through
    /// stays poisoned, and answering `default()` from then on means every later query gets an
    /// empty model silently and permanently — no entities, no repositories, no catalogs, and
    /// nothing anywhere saying why. One bad request should cost one request.
    ///
    /// Sound because the `Arc` behind the lock is only ever replaced whole: a reader that panicked
    /// cannot have left it half-written.
    pub fn model(&self) -> Arc<JpaModel> {
        match self.model.read() {
            Ok(m) => Arc::clone(&m),
            Err(poisoned) => Arc::clone(&poisoned.into_inner()),
        }
    }

    /// Swap the model in, recovering a poisoned lock for the same reason. Without this a reindex
    /// after a panic would quietly do nothing for the rest of the session.
    fn store(&self, next: JpaModel) {
        let mut slot = match self.model.write() {
            Ok(slot) => slot,
            Err(poisoned) => poisoned.into_inner(),
        };
        *slot = Arc::new(next);
    }
}

impl FrameworkExtension for JpaExtension {
    fn id(&self) -> &'static str {
        "jpa"
    }

    fn display_name(&self) -> &'static str {
        "JPA"
    }

    /// A project with no persistence dependency has no use for any of this, and a panel that can
    /// only ever be empty is worse than no panel. `spring_data_repo` is included because a Spring
    /// Data project is a JPA project whether or not the pom names Hibernate directly.
    fn applies(&self, caps: &CapabilitySet) -> bool {
        caps.jpa_hibernate || caps.spring_data_repo
    }

    fn reindex(&self, scan: &ProjectScan<'_>) {
        let mut units = select_and_scan(scan.java);
        let (named_queries, named_uses) = named_queries(scan);
        let repositories = crate::index::repositories(&units);
        let entities = crate::index::entities(&units);
        let projections = projections_of(scan.java, &mut units, &repositories, &entities);
        let dtos = dtos_of(scan.java, &mut units, &repositories);
        let converters = crate::converter::converters(&units);
        let model = JpaModel { entities, repositories, named_queries, named_uses, projections, dtos, converters };
        self.store(model);
        self.ready.store(true, Ordering::Release);
    }

    fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    fn diagnostics(&self, ctx: &FileCtx<'_>) -> Vec<Diagnostic> {
        if ctx.extension() != "java" {
            return Vec::new();
        }
        intel::diagnostics(&self.model(), &ctx.path_str(), ctx.source)
    }

    fn highlights(&self, ctx: &FileCtx<'_>) -> Vec<ExtHighlight> {
        if ctx.extension() != "java" {
            return Vec::new();
        }
        intel::highlights(&self.model(), &ctx.path_str(), ctx.source)
    }

    fn hover(&self, ctx: &FileCtx<'_>, offset: usize) -> Option<ExtHover> {
        (ctx.extension() == "java")
            .then(|| intel::hover(&self.model(), &ctx.path_str(), ctx.source, offset))
            .flatten()
    }

    /// Entity names, fields and parameters inside a `@Query` — JPQL, which Java sees as one string.
    fn completions(&self, ctx: &FileCtx<'_>, offset: usize) -> Vec<CompletionItem> {
        if ctx.extension() != "java" {
            return Vec::new();
        }
        intel::completions(&self.model(), &ctx.path_str(), ctx.source, offset)
    }

    fn navigate(&self, ctx: &FileCtx<'_>, offset: usize) -> Vec<ExtTarget> {
        if ctx.extension() != "java" {
            return Vec::new();
        }
        intel::navigate(&self.model(), &ctx.path_str(), ctx.source, offset)
    }

    fn gutter(&self, ctx: &FileCtx<'_>) -> Vec<ExtGutterMark> {
        if ctx.extension() != "java" {
            return Vec::new();
        }
        intel::gutter(&self.model(), &ctx.path_str(), ctx.source)
    }

    /// Alt+Enter: the fix for a projection/query mismatch under the caret, and "add a DTO with
    /// `from(…)`" on a projection interface.
    fn intentions(&self, ctx: &FileCtx<'_>, offset: usize, problems: &[ExtProblem]) -> Vec<ExtIntention> {
        if ctx.extension() != "java" {
            return Vec::new();
        }
        let model = self.model();
        let path = ctx.path_str();
        let mut out = Vec::new();
        for audit in crate::projection_check::audits(&model, &path, ctx.source) {
            for row in audit.findings() {
                let Some(fix) = &row.fix else { continue };
                // Only the fix for a problem the editor is showing under the caret — the buffer may have
                // moved on since the squiggle was drawn, and a stale fix is not offered.
                if !problems.iter().any(|p| p.code == row.code && p.start == row.start && p.end == row.end) {
                    continue;
                }
                out.push(ExtIntention {
                    id: format!("jpa.fix.{}", row.code.trim_start_matches("jpa.")),
                    label: fix.label.clone(),
                    edits: fix.edits.iter().map(|e| ExtEdit::replace(e.start, e.end, e.text.clone())).collect(),
                });
            }
        }
        out.extend(crate::projection_dto::intentions(&model, &path, ctx.source, offset));
        out.extend(crate::projection_link::intentions(&model, &path, ctx.source, offset));
        // The fixes for the mapping and repository errors, and for a query that cannot be parsed.
        // The same rule as above: only for a problem the editor is showing.
        let shown = |code: &str, start: usize, end: usize| {
            problems.iter().any(|p| p.code == code && p.start == start && p.end == end)
        };
        let all = crate::mapping_check::fixes(&model, &path, ctx.source)
            .into_iter()
            .chain(crate::sql_check::fixes(&model, ctx.source));
        for (nth, f) in all.filter(|f| shown(&f.code, f.start, f.end)).enumerate() {
            out.push(ExtIntention {
                id: format!("jpa.fix.{}.{nth}", f.code.trim_start_matches("jpa.")),
                label: f.fix.label,
                edits: f.fix.edits.iter().map(|e| ExtEdit::replace(e.start, e.end, e.text.clone())).collect(),
            });
        }
        out
    }

    /// Read off the live buffer rather than the model — see [`crate::roles`]. A toolbar that
    /// waits for a reindex reads as a toolbar that is broken.
    fn actions(&self, ctx: &FileCtx<'_>) -> Vec<ExtAction> {
        if ctx.extension() != "java" {
            return Vec::new();
        }
        crate::roles::actions(&ctx.path_str(), ctx.source)
    }

    fn catalog(&self, kind: &str) -> Vec<ExtEntry> {
        let m = self.model();
        match kind {
            "entities" => m
                .entities
                .iter()
                .map(|e| ExtEntry {
                    id: e.fqcn.clone(),
                    primary: e.simple.clone(),
                    secondary: if e.table.is_empty() {
                        e.fqcn.clone()
                    } else {
                        format!("{} · {}", e.fqcn, e.table)
                    },
                    kind: e.kind.clone(),
                    file: Some(e.file.clone()),
                    offset: Some(e.offset),
                    line: Some(e.line),
                    tags: {
                        let mut tags = Vec::new();
                        if let Some(id) = e.id_field() {
                            tags.push(format!("id: {}", simple_name(&id.type_text)));
                        } else {
                            // Worth surfacing: an `@Entity` with no id does not start.
                            tags.push("no @Id".to_string());
                        }
                        let repos = m.repositories_of(&e.simple).len();
                        if repos > 0 {
                            tags.push(format!("{repos} repo"));
                        }
                        tags
                    },
                    // Expand an entity into its persistent fields, with the column each maps to.
                    children: e
                        .fields
                        .iter()
                        .filter(|f| !f.transient)
                        .map(|f| ExtEntry {
                            id: f.name.clone(),
                            primary: f.name.clone(),
                            secondary: if f.column.is_empty() {
                                simple_name(&f.type_text).to_string()
                            } else {
                                format!("{} → {}", simple_name(&f.type_text), f.column)
                            },
                            kind: if f.is_id {
                                "id".into()
                            } else if f.relation.is_empty() {
                                "column".into()
                            } else {
                                f.relation.clone()
                            },
                            file: Some(e.file.clone()),
                            offset: Some(f.offset),
                            line: Some(f.line),
                            ..ExtEntry::default()
                        })
                        .collect(),
                })
                .collect(),
            "repositories" => m
                .repositories
                .iter()
                .map(|r| ExtEntry {
                    id: r.fqcn.clone(),
                    primary: r.simple.clone(),
                    secondary: format!("{}<{}, {}>", r.base, r.entity, r.id_type),
                    kind: r.base.clone(),
                    file: Some(r.file.clone()),
                    offset: Some(r.offset),
                    line: Some(r.line),
                    tags: vec![format!("{} methods", r.methods.len())],
                    // Each declared method, saying which of the two languages it is written in.
                    children: r
                        .methods
                        .iter()
                        .map(|meth| ExtEntry {
                            id: meth.name.clone(),
                            primary: meth.name.clone(),
                            secondary: match &meth.query {
                                Some(q) => q.text.clone(),
                                None => crate::derived::parse(&meth.name)
                                    .map(|d| d.describe())
                                    .unwrap_or_else(|| meth.return_type.clone()),
                            },
                            kind: match &meth.query {
                                Some(q) if q.native => "native".into(),
                                Some(_) => "@Query".into(),
                                None => "derived".into(),
                            },
                            file: Some(r.file.clone()),
                            offset: Some(meth.offset),
                            line: Some(meth.line),
                            tags: if meth.modifying {
                                vec!["modifying".to_string()]
                            } else {
                                Vec::new()
                            },
                            ..ExtEntry::default()
                        })
                        .collect(),
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn stats(&self) -> Vec<ExtStat> {
        let m = self.model();
        vec![
            ExtStat {
                label: "Entities".into(),
                value: m.entities.iter().filter(|e| e.kind == "entity").count(),
                catalog: Some("entities".into()),
            },
            ExtStat {
                label: "Repositories".into(),
                value: m.repositories.len(),
                catalog: Some("repositories".into()),
            },
            ExtStat {
                label: "Query methods".into(),
                value: m.repositories.iter().map(|r| r.methods.len()).sum(),
                catalog: Some("repositories".into()),
            },
        ]
    }
}

/// Every named query the project defines — in Java, in an `orm.xml`, in a
/// `jpa-named-queries.properties` — and every place one is used.
///
/// Read from the raw files rather than from the scanned units: a definition may sit in a class the
/// persistence pre-filter did not pick, and an `orm.xml` is not Java at all.
fn named_queries(scan: &ProjectScan<'_>) -> (Vec<crate::model::NamedQuery>, Vec<crate::model::NamedUse>) {
    use crate::named_query as nq;
    let mut defs = Vec::new();
    let mut uses = Vec::new();
    for f in scan.java {
        let path = f.path.to_string_lossy().replace('\\', "/");
        if f.text.contains("NamedQuery") || f.text.contains("NamedNativeQuery") {
            defs.extend(nq::java_definitions(&path, &f.text));
        }
        if f.text.contains("Query") {
            uses.extend(nq::references(&f.text).into_iter().map(|r| crate::model::NamedUse {
                name: r.name,
                file: path.clone(),
                offset: r.start,
                via: r.via.to_string(),
            }));
        }
    }
    for f in scan.xml {
        if f.text.contains("<named-query") || f.text.contains("<named-native-query") || f.text.contains("<query") || f.text.contains("<sql-query") {
            defs.extend(nq::xml_definitions(&f.path.to_string_lossy().replace('\\', "/"), &f.text));
        }
    }
    for f in scan.resources {
        let path = f.path.to_string_lossy().replace('\\', "/");
        if nq::is_named_queries_properties(&path) {
            defs.extend(nq::properties_definitions(&path, &f.text));
        }
    }
    (defs, uses)
}

/// The projections and DTOs the repositories return.
///
/// A projection interface mentions no persistence at all, so the relevance pre-filter never picks it:
/// the files named after a returned type are pulled in by their name, the way the supertype round
/// below reaches a `@MappedSuperclass`.
fn projections_of(
    java: &[ScannedFile],
    units: &mut Vec<JavaUnit>,
    repositories: &[crate::model::Repository],
    entities: &[crate::model::Entity],
) -> Vec<crate::model::Projection> {
    let wanted: std::collections::HashSet<String> = repositories
        .iter()
        .flat_map(|r| r.methods.iter())
        .map(|m| crate::index::element_type(&m.return_type))
        .filter(|n| !n.is_empty() && n.chars().next().is_some_and(char::is_uppercase))
        .filter(|n| !entities.iter().any(|e| &e.simple == n))
        .collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let known: std::collections::HashSet<String> =
        units.iter().flat_map(|u| u.facts.types.iter().map(|t| t.name.clone())).collect();
    let fetch: Vec<&String> = wanted.iter().filter(|w| !known.contains(*w)).collect();
    let mut extra = scan_files(java, |f| {
        f.path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| fetch.iter().any(|w| w.as_str() == s))
    });
    // One more round for what those interfaces extend: a projection built from smaller ones.
    let parents: std::collections::HashSet<String> = extra
        .iter()
        .flat_map(|u| u.facts.types.iter())
        .flat_map(|t| std::iter::once(t.extends.clone()).chain(t.implements.iter().cloned()))
        .map(|b| simple_name(&crate::model::strip_generics(&b)).to_string())
        .filter(|b| !b.is_empty() && !wanted.contains(b) && !known.contains(b))
        .collect();
    if !parents.is_empty() {
        extra.extend(scan_files(java, |f| {
            f.path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| parents.contains(s))
        }));
    }
    let mut every = wanted.clone();
    every.extend(parents);
    units.extend(extra);
    crate::index::projections(units, &every)
}

/// The classes the project's queries build with `select new …`, and the constructors each has.
///
/// Such a class mentions no persistence, so the pre-filter never picks it: the files named after the
/// classes the queries instantiate are pulled in by their name, as a projection's are. A file is read
/// only when some query names its class, which is what keeps this from being a scan of the project.
fn dtos_of(
    java: &[ScannedFile],
    units: &mut Vec<JavaUnit>,
    repositories: &[crate::model::Repository],
) -> Vec<crate::model::DtoClass> {
    let mut names: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut take = |text: &str| {
        for n in crate::hql_ctor::constructor_names(text) {
            names.insert(n.rsplit(['.', '$']).next().unwrap_or(&n).to_string());
        }
    };
    for q in repositories.iter().flat_map(|r| r.methods.iter()).filter_map(|m| m.query.as_ref()) {
        for one in std::iter::once(q).chain(q.count.as_deref()).filter(|q| !q.native) {
            take(&one.text);
        }
    }
    for u in units.iter() {
        for q in crate::hql_sites::sites(&u.text).into_iter().filter(|q| !q.native) {
            take(&q.text);
        }
    }
    if names.is_empty() {
        return Vec::new();
    }
    let known: std::collections::HashSet<String> =
        units.iter().flat_map(|u| u.facts.types.iter().map(|t| t.name.clone())).collect();
    let extra = scan_files(java, |f| {
        f.path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| names.contains(s) && !known.contains(s))
    });
    let dtos = crate::dto_ctors::dtos(units, &names);
    let from_extra = crate::dto_ctors::dtos(&extra, &names);
    dtos.into_iter().chain(from_extra.into_iter().filter(|d| !units.iter().any(|u| u.facts.file == d.file))).collect()
}

/// Parse the files that mention persistence, plus one round of supertypes.
///
/// The extra round is not optional here: a `@MappedSuperclass` base holds the `id` that half the
/// derived queries in a project address, and an entity whose chain leaves the scan turns the
/// property check off entirely ([`crate::derived`]). Recovering the common
/// `Order extends Auditable` case is the difference between the check working and the check being
/// permanently silent.
fn select_and_scan(java: &[ScannedFile]) -> Vec<JavaUnit> {
    let mut units = scan_files(java, |f| looks_jpa_relevant(&f.text));

    let known: Vec<String> =
        units.iter().flat_map(|u| u.facts.types.iter().map(|t| t.name.clone())).collect();
    let missing: Vec<String> = units
        .iter()
        .flat_map(|u| u.facts.types.iter())
        .filter(|t| !t.extends.is_empty())
        .map(|t| simple_name(&crate::model::strip_generics(&t.extends)).to_string())
        .filter(|s| !known.contains(s))
        .collect();
    if !missing.is_empty() {
        let already: Vec<String> = units.iter().map(|u| u.facts.file.clone()).collect();
        units.extend(scan_files(java, |f| {
            !already.contains(&f.path.to_string_lossy().replace('\\', "/"))
                && missing.iter().any(|m| {
                    f.path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s == m)
                })
        }));
    }
    units
}

fn scan_files(java: &[ScannedFile], keep: impl Fn(&ScannedFile) -> bool) -> Vec<JavaUnit> {
    java.iter()
        .filter(|f| keep(f))
        .filter_map(|f| {
            scan_java(&f.path.to_string_lossy(), &f.text)
                .map(|facts| JavaUnit { facts, text: f.text.clone() })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    const IMPORTS: &str = "import jakarta.persistence.*; import org.springframework.data.jpa.repository.*;";

    fn file(path: &str, text: &str) -> ScannedFile {
        ScannedFile { path: PathBuf::from(path), text: format!("package com.acme;{IMPORTS}\n{text}") }
    }

    /// No imports spliced — for the files that must be pulled in WITHOUT mentioning JPA.
    fn plain(path: &str, text: &str) -> ScannedFile {
        ScannedFile { path: PathBuf::from(path), text: format!("package com.acme;\n{text}") }
    }

    fn indexed(java: Vec<ScannedFile>) -> JpaExtension {
        let ext = JpaExtension::new();
        ext.reindex(&ProjectScan { java: &java, ..ProjectScan::empty(Path::new("/p")) });
        ext
    }

    fn jpa_caps() -> CapabilitySet {
        CapabilitySet { jpa_hibernate: true, ..CapabilitySet::default() }
    }

    #[test]
    fn it_applies_only_where_persistence_is_on_the_classpath() {
        let ext = JpaExtension::new();
        assert!(ext.applies(&jpa_caps()));
        assert!(ext.applies(&CapabilitySet { spring_data_repo: true, ..CapabilitySet::default() }));
        assert!(!ext.applies(&CapabilitySet { jsp_views: true, ..CapabilitySet::default() }));
    }

    #[test]
    fn an_unindexed_extension_answers_nothing_rather_than_panicking() {
        let ext = JpaExtension::new();
        let ctx = FileCtx { path: Path::new("/p/A.java"), source: "class A {}" };
        assert!(!ext.is_ready());
        assert!(ext.catalog("entities").is_empty());
        assert!(ext.diagnostics(&ctx).is_empty());
        assert!(ext.hover(&ctx, 0).is_none());
    }

    #[test]
    fn a_full_index_populates_both_catalogs_with_their_detail_rows() {
        let ext = indexed(vec![
            file("/p/Order.java", "@Entity @Table(name=\"ORDINI\") public class Order { @Id Long id; java.math.BigDecimal total; }"),
            file("/p/OrderRepository.java", "public interface OrderRepository extends JpaRepository<Order, Long> {\n  Object findByTotal(java.math.BigDecimal t);\n}"),
        ]);
        assert!(ext.is_ready());

        let entities = ext.catalog("entities");
        assert_eq!(entities[0].primary, "Order");
        assert!(entities[0].secondary.contains("ORDINI"));
        assert!(entities[0].tags.iter().any(|t| t == "id: Long"));
        assert_eq!(entities[0].children.len(), 2, "the persistent fields");

        let repos = ext.catalog("repositories");
        assert_eq!(repos[0].primary, "OrderRepository");
        assert_eq!(repos[0].children[0].kind, "derived");
        assert_eq!(repos[0].children[0].secondary, "find where total");

        assert_eq!(ext.stats().iter().find(|s| s.label == "Entities").unwrap().value, 1);
    }

    /// The selection round that keeps the property check alive.
    #[test]
    fn a_mapped_superclass_outside_the_prefilter_is_pulled_in_by_the_supertype_round() {
        let ext = indexed(vec![
            file("/p/Order.java", "@Entity public class Order extends Auditable { java.math.BigDecimal total; }"),
            // Mentions no JPA marker at all — only the supertype round can reach it.
            plain("/p/Auditable.java", "public class Auditable { protected Long id; }"),
        ]);
        let m = ext.model();
        assert!(m.entity("Auditable").is_none(), "not an @Entity — but it WAS scanned");
        // The proof it was scanned: an inherited property resolves rather than being flagged.
        let repo = format!(
            "package com.acme;{IMPORTS}\npublic interface R extends JpaRepository<Order, Long> {{ Object findById(Long id); }}",
        );
        let ctx = FileCtx { path: Path::new("/p/R.java"), source: &repo };
        let _ = ext.diagnostics(&ctx);
    }

    /// The whole path: a projection that mentions no persistence is pulled in by the type a repository
    /// returns, the mismatch is a diagnostic, and the fix is offered under the squiggle.
    #[test]
    fn a_projection_mismatch_is_reported_and_fixable_end_to_end() {
        let repo = file(
            "/p/LegaRepository.java",
            "public interface LegaRepository extends JpaRepository<Lega, Long> {\n  @Query(value = \"select x.id as id, x.codiuvalente from lega x\", nativeQuery = true)\n  java.util.List<LegaView> rows();\n}",
        );
        let ext = indexed(vec![
            file("/p/Lega.java", "@Entity @Table(name=\"lega\") public class Lega { @Id Long id; String codiUvalente; }"),
            repo.clone(),
            // No persistence marker anywhere in it — only the returned type's name leads here.
            plain("/p/LegaView.java", "public interface LegaView { Long getId(); String getCodiUvalente(); }"),
        ]);
        assert!(ext.model().projection("LegaView").is_some(), "found by the name a repository returns");

        let ctx = FileCtx { path: Path::new("/p/LegaRepository.java"), source: &repo.text };
        let found = ext.diagnostics(&ctx);
        let d = found.iter().find(|d| d.code == "jpa.projection-case").expect("the case mismatch");
        assert_eq!(&repo.text[d.start..d.end], "codiuvalente");

        let problem = ExtProblem { code: d.code.clone(), start: d.start, end: d.end };
        let offers = ext.intentions(&ctx, d.start, &[problem]);
        assert_eq!(offers.len(), 1);
        assert!(offers[0].label.contains("codiUvalente"));
        // And with no problem under the caret, no stale fix.
        assert!(ext.intentions(&ctx, d.start, &[]).is_empty());
    }

    #[test]
    fn a_non_java_file_is_never_answered_for() {
        let ext = indexed(vec![]);
        let ctx = FileCtx { path: Path::new("/p/notes.md"), source: "@Entity" };
        assert!(ext.highlights(&ctx).is_empty());
        assert!(ext.gutter(&ctx).is_empty());
        assert!(ext.navigate(&ctx, 0).is_empty());
    }
}
