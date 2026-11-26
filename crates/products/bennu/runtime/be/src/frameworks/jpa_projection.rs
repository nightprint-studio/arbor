//! The verbs behind the Projection modal.
//!
//! Three questions, and the modal asks them as it is used rather than loading everything at once:
//! what is near the place it was opened from (`sources`), what a query's select list holds (`analyse`),
//! and what would be written for the choices made so far (`plan`). Every rule lives in `bennu-jpa`;
//! this only resolves the project's model, reads the repository's live text, and puts the answer on the
//! wire.

use bennu_core::prelude::BennuState;
use bennu_jpa::prelude as jpa;
use bennu_project::prelude::normalize_newlines;
use serde::{Deserialize, Serialize};

use super::{norm, FrameworkService};

const NO_JPA: &str = "this project has no JPA on its classpath";

/// The source root a type lives under: its file's folder minus the package path
/// (`…/src/main/java/com/acme/Order.java` of `com.acme.Order` → `…/src/main/java`).
///
/// Read from where the project's own types are rather than assumed to be `<root>/src/main/java`: a
/// multi-module tree keeps its Java in a module folder, and a guess at the layout is how a file ended
/// up in a folder that did not exist.
fn source_root_for(file: &str, fqcn: &str) -> Option<String> {
    let file = norm(file);
    let dir = file.rsplit_once('/')?.0;
    let package = fqcn.rsplit_once('.').map(|(p, _)| p.replace('.', "/")).unwrap_or_default();
    if package.is_empty() {
        return Some(dir.to_string());
    }
    let root = dir.strip_suffix(package.as_str())?.trim_end_matches('/');
    (!root.is_empty()).then(|| root.to_string())
}

// ── sources ─────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct SourcesArgs {
    pub root: String,
    /// The file the modal was opened from — a repository or an entity, or nothing (the palette).
    #[serde(default)]
    pub file: Option<String>,
    /// An entity to scope by when there is no file.
    #[serde(default)]
    pub entity: Option<String>,
}

#[derive(Serialize, Default)]
pub struct QuerySourceView {
    pub label: String,
    pub method: String,
    pub repository: String,
    pub kind: String,
    pub text: String,
    pub native: bool,
    /// `repository` | `entity` | `project` — how near it is to where the modal was opened.
    pub scope: String,
    pub entity: String,
    pub file: String,
}

#[derive(Serialize, Default)]
pub struct MemberView {
    pub name: String,
    pub type_text: String,
}

#[derive(Serialize, Default)]
pub struct ProjectionSourceView {
    pub simple: String,
    pub fqcn: String,
    pub package: String,
    pub members: Vec<MemberView>,
}

#[derive(Serialize, Default)]
pub struct SourcesView {
    /// The repository the file is (fully qualified), empty when it is not one.
    pub repository: String,
    /// The entity the modal starts from (fully qualified), empty when nothing resolved.
    pub entity: String,
    pub queries: Vec<QuerySourceView>,
    pub projections: Vec<ProjectionSourceView>,
    /// Packages a projection could live in, the entity's own first.
    pub packages: Vec<String>,
    /// The source folder the entity's package sits under — what a package is relative to, and where the
    /// folder picker starts. Empty when it could not be told.
    pub source_root: String,
}

/// What surrounds the place the modal was opened: its queries nearest first, the projections that can be
/// extended, and the packages to write into.
#[arbor_rpc::handler]
fn bennu_jpa_projection_sources(_ctx: &BennuState, args: SourcesArgs) -> Result<SourcesView, String> {
    let Some(ext) = FrameworkService::global().slot(&args.root).and_then(|s| s.jpa.clone()) else {
        return Ok(SourcesView::default());
    };
    let model = ext.model();
    let file = args.file.as_deref().map(|f| f.replace('\\', "/"));
    let repo = file.as_deref().and_then(|f| model.repository_in(f));
    let entity = repo
        .and_then(|r| model.entity(&r.entity))
        .or_else(|| file.as_deref().and_then(|f| model.entities.iter().find(|e| e.file == f)))
        .or_else(|| args.entity.as_deref().and_then(|e| model.entity(e)));

    let queries = jpa::query_sources(&model, repo, entity)
        .into_iter()
        .map(|q| QuerySourceView {
            label: q.label,
            method: q.method,
            repository: q.repository,
            kind: q.kind,
            text: q.text,
            native: q.native,
            scope: q.scope.as_str().to_string(),
            entity: q.entity,
            file: q.file,
        })
        .collect();
    let projections: Vec<ProjectionSourceView> = jpa::projection_sources(&model)
        .into_iter()
        .map(|p| ProjectionSourceView {
            simple: p.simple,
            fqcn: p.fqcn,
            package: p.package,
            members: p.members.into_iter().map(|(name, type_text)| MemberView { name, type_text }).collect(),
        })
        .collect();

    let mut packages: Vec<String> = Vec::new();
    let mut add = |p: String| {
        if !p.is_empty() && !packages.contains(&p) {
            packages.push(p);
        }
    };
    if let Some(e) = entity {
        let own = e.fqcn.rsplit_once('.').map(|(p, _)| p.to_string()).unwrap_or_default();
        add(own.clone());
        add(format!("{own}.dto"));
        add(format!("{own}.projection"));
    }
    for p in &projections {
        add(p.package.clone());
    }
    let source_root = repo
        .and_then(|r| source_root_for(&r.file, &r.fqcn))
        .or_else(|| entity.and_then(|e| source_root_for(&e.file, &e.fqcn)))
        .unwrap_or_default();
    Ok(SourcesView {
        source_root,
        repository: repo.map(|r| r.fqcn.clone()).unwrap_or_default(),
        entity: entity.map(|e| e.fqcn.clone()).unwrap_or_default(),
        queries,
        projections,
        packages,
    })
}

// ── analyse ─────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct AnalyseArgs {
    pub root: String,
    /// The query, bare or pasted with the `@Query(…)` around it.
    pub text: String,
    /// What the caller knows of its language (a picked query's own flag).
    #[serde(default)]
    pub native: Option<bool>,
}

#[derive(Serialize, Default)]
pub struct ColumnView {
    pub source: String,
    pub name: String,
    pub type_text: String,
    pub note: Option<String>,
}

#[derive(Serialize, Default)]
pub struct AnalysisView {
    pub columns: Vec<ColumnView>,
    /// The entity the query reads (simple name), empty when none the model knows.
    pub entity: String,
    pub native: bool,
    /// The query as read — the Java it was pasted in is gone.
    pub text: String,
}

/// The columns of a query, named and typed from the entity it reads. An `Err` is a sentence the modal
/// shows quietly under the query box: a query being typed is not yet wrong.
#[arbor_rpc::handler]
fn bennu_jpa_projection_analyse(_ctx: &BennuState, args: AnalyseArgs) -> Result<AnalysisView, String> {
    let ext = FrameworkService::global().slot(&args.root).and_then(|s| s.jpa.clone()).ok_or(NO_JPA)?;
    let a = jpa::analyse_query(&ext.model(), &args.text, args.native)?;
    Ok(AnalysisView {
        columns: a
            .columns
            .into_iter()
            .map(|c| ColumnView { source: c.source, name: c.name, type_text: c.type_text, note: c.note })
            .collect(),
        entity: a.entity,
        native: a.native,
        text: a.text,
    })
}

// ── plan ────────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize, Default)]
pub struct PropertyArgs {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub type_text: String,
    #[serde(default)]
    pub column: String,
    #[serde(default)]
    pub column_type: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub include: bool,
}

#[derive(Deserialize, Default)]
pub struct QueryArgs {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub native: bool,
    #[serde(default)]
    pub repository: String,
    #[serde(default)]
    pub method: String,
}

#[derive(Deserialize, Default)]
pub struct SpecArgs {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub package: String,
    /// `interface` | `record` | `class`.
    #[serde(default)]
    pub shape: String,
    /// `none` | `value` | `getset` — a class only.
    #[serde(default)]
    pub lombok: String,
    #[serde(default)]
    pub extends: Vec<String>,
    #[serde(default)]
    pub properties: Vec<PropertyArgs>,
    #[serde(default)]
    pub nested: bool,
    #[serde(default)]
    pub dto: bool,
    #[serde(default)]
    pub rewrite_aliases: bool,
    #[serde(default)]
    pub query: Option<QueryArgs>,
    /// An existing DTO (fully qualified) to write `from(<the interface>)` into.
    #[serde(default)]
    pub link_dto: Option<String>,
}

#[derive(Deserialize)]
pub struct PlanArgs {
    pub root: String,
    /// The entity the projection is about — only the fallback when a query names its own.
    pub entity: String,
    /// The repository to nest into / edit, fully qualified or simple.
    #[serde(default)]
    pub repository: Option<String>,
    /// The buffer a file is open in, `[path, live text]`, used instead of the disk copy.
    #[serde(default)]
    pub open: Option<[String; 2]>,
    #[serde(default)]
    pub source_root: Option<String>,
    pub spec: SpecArgs,
}

#[derive(Serialize, Default)]
pub struct PlanFileView {
    pub path: String,
    pub content: String,
}

#[derive(Serialize, Default)]
pub struct PlanInsertionView {
    pub file: String,
    pub offset: usize,
    pub text: String,
}

#[derive(Serialize, Default)]
pub struct PlanEditView {
    pub file: String,
    pub start: usize,
    pub end: usize,
    pub new_text: String,
}

#[derive(Serialize, Default)]
pub struct PlanCheckView {
    /// `error` | `warning` | `info` | `ok`.
    pub level: String,
    pub message: String,
}

#[derive(Serialize, Default)]
pub struct PlanView {
    pub files: Vec<PlanFileView>,
    pub insertion: Option<PlanInsertionView>,
    pub edits: Vec<PlanEditView>,
    pub java: String,
    pub repository: String,
    pub query: String,
    pub checks: Vec<PlanCheckView>,
    pub summary: String,
    pub blocked: bool,
}

/// What the modal would write for the choices made so far — nothing is written.
#[arbor_rpc::handler]
fn bennu_jpa_projection_plan(_ctx: &BennuState, args: PlanArgs) -> Result<PlanView, String> {
    let ext = FrameworkService::global().slot(&args.root).and_then(|s| s.jpa.clone()).ok_or(NO_JPA)?;
    let model = ext.model();
    let entity = model.entity(&args.entity).ok_or_else(|| format!("no entity called `{}`", args.entity))?;
    let repo_for_root = args.repository.as_ref().filter(|r| !r.is_empty()).and_then(|fqcn| model.repositories.iter().find(|r| &r.fqcn == fqcn || &r.simple == fqcn));
    let source_root = args
        .source_root
        .clone()
        .filter(|r| !r.is_empty())
        .or_else(|| repo_for_root.and_then(|r| source_root_for(&r.file, &r.fqcn)))
        .or_else(|| source_root_for(&entity.file, &entity.fqcn))
        .unwrap_or_else(|| format!("{}/src/main/java", norm(&args.root)));

    let text_of = |file: &str| -> Option<String> {
        if let Some([path, text]) = &args.open {
            if norm(path).eq_ignore_ascii_case(&norm(file)) {
                return Some(normalize_newlines(text));
            }
        }
        std::fs::read_to_string(file).ok().map(|t| normalize_newlines(&t))
    };
    let repo = args.repository.as_ref().filter(|r| !r.is_empty()).and_then(|fqcn| {
        let r = model.repositories.iter().find(|r| &r.fqcn == fqcn || &r.simple == fqcn)?;
        Some((r.clone(), text_of(&r.file)?))
    });

    let s = args.spec;
    // The DTO's file: the class index knows where a type is declared; the live buffer wins when it is open.
    let link = match s.link_dto.as_deref().filter(|d| !d.is_empty()) {
        None => None,
        Some(fqcn) => {
            let class = crate::index_service::IndexService::global().all_project_classes().into_iter().find(|c| c.fqcn == fqcn);
            let file = class.ok_or_else(|| format!("no class called `{fqcn}` in the project"))?.file;
            let text = text_of(&file).ok_or_else(|| format!("`{file}` could not be read"))?;
            Some(jpa::DtoLink { file, text, name: fqcn.to_string() })
        }
    };
    let spec = jpa::PlanSpec {
        link,
        name: s.name,
        package: s.package,
        shape: jpa::Shape::parse(&s.shape),
        lombok: jpa::Lombok::parse(&s.lombok),
        extends: s.extends,
        properties: s
            .properties
            .into_iter()
            .map(|p| jpa::PlanProperty {
                source: p.source,
                name: p.name,
                type_text: p.type_text,
                column: p.column,
                column_type: p.column_type,
                path: p.path,
                note: p.note,
                include: p.include,
            })
            .collect(),
        nested: s.nested,
        dto: s.dto,
        rewrite_aliases: s.rewrite_aliases,
        query: s.query.map(|q| jpa::PlanQuery { text: q.text, native: q.native, repository: q.repository, method: q.method }),
    };
    let plan = jpa::projection_plan(&model, entity, &spec, repo.as_ref().map(|(r, t)| (r, t.as_str())), &source_root);
    Ok(PlanView {
        files: plan.files.into_iter().map(|f| PlanFileView { path: f.path, content: f.content }).collect(),
        insertion: plan.insertion.map(|i| PlanInsertionView { file: i.file, offset: i.offset, text: i.text }),
        edits: plan.edits.into_iter().map(|e| PlanEditView { file: e.file, start: e.start, end: e.end, new_text: e.text }).collect(),
        java: plan.java,
        repository: plan.repository,
        query: plan.query,
        checks: plan.checks.into_iter().map(|c| PlanCheckView { level: c.level.to_string(), message: c.message }).collect(),
        summary: plan.summary,
        blocked: plan.blocked,
    })
}

// ── existing DTOs ───────────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct DtosArgs {
    pub root: String,
}

#[derive(Serialize, Default)]
pub struct DtoView {
    pub fqcn: String,
    pub simple: String,
    /// `class` | `record`.
    pub kind: String,
    pub package: String,
}

/// The classes and records of the project a projection could be linked to: everything that is not an
/// entity, a repository or an interface-shaped projection. A candidate list and nothing more — what a
/// type can be built from is read when one is picked, since reading every file here would be a scan of
/// the project to fill a dropdown.
#[arbor_rpc::handler]
fn bennu_jpa_projection_dtos(_ctx: &BennuState, args: DtosArgs) -> Result<Vec<DtoView>, String> {
    let ext = FrameworkService::global().slot(&args.root).and_then(|s| s.jpa.clone()).ok_or(NO_JPA)?;
    let model = ext.model();
    let root = norm(&args.root);
    let mut out: Vec<DtoView> = crate::index_service::IndexService::global()
        .all_project_classes()
        .into_iter()
        .filter(|c| matches!(c.kind.as_str(), "class" | "record"))
        .filter(|c| norm(&c.file).starts_with(&root))
        .filter(|c| !model.entities.iter().any(|e| e.fqcn == c.fqcn))
        .filter(|c| !model.repositories.iter().any(|r| r.fqcn == c.fqcn))
        .filter(|c| !c.simple.ends_with("Test") && !c.simple.ends_with("Tests"))
        .map(|c| DtoView {
            package: c.fqcn.rsplit_once('.').map(|(p, _)| p.to_string()).unwrap_or_default(),
            fqcn: c.fqcn,
            simple: c.simple,
            kind: c.kind,
        })
        .collect();
    // The ones that sound like what is wanted first: `…Dto`, `…Response`, `…View`.
    out.sort_by_key(|d| (!(d.simple.ends_with("Dto") || d.simple.ends_with("DTO") || d.simple.ends_with("Response") || d.simple.ends_with("View")), d.simple.clone()));
    Ok(out)
}
