//! Generate repository: what the dialog opens on, and the file written through the project's
//! `repository` template.
//!
//! Every decision is `bennu-jpa`'s ([`jpa::repository_plan`]): the package the project's convention
//! gives, the base, the id type, each derived method's signature and the imports. This resolves the
//! model, picks the template the project uses for the kind, and renders the plan with it — so a
//! repository from the dialog and one previewed in Settings › Templates are the same text.

use bennu_core::prelude::BennuState;
use bennu_jpa::prelude as jpa;
use bennu_project::prelude::normalize_newlines;
use bennu_templates::prelude::{
    render_code, render_with, Directives, RepositoryContext, RepositoryEntity, RepositoryMethodContext, Template,
    TemplateKind,
};
use serde::{Deserialize, Serialize};

use super::jpa_projection::source_root_for;
use super::{norm, FrameworkService};
use crate::templates_render::{RenderArgs, Rendered};

const NO_JPA: &str = "this project has no JPA on its classpath";

#[derive(Deserialize)]
pub struct DefaultsArgs {
    pub root: String,
    /// By fully-qualified or simple name.
    pub entity: String,
}

#[derive(Serialize)]
pub struct SuggestedMethodView {
    pub name: String,
    pub why: String,
}

#[derive(Serialize)]
pub struct BaseView {
    pub name: String,
    /// How many of the project's repositories extend it.
    pub uses: usize,
}

#[derive(Serialize)]
pub struct RepositoryDefaultsView {
    pub package: String,
    pub package_why: String,
    /// The folder a package is relative to: where the entity's own package sits.
    pub source_root: String,
    pub base: String,
    /// Every base the dialog offers, with how many repositories extend each.
    pub bases: Vec<BaseView>,
    pub id_type: String,
    pub id_field: String,
    pub suggestions: Vec<SuggestedMethodView>,
    /// The entity's properties, for completing a derived method's name.
    pub properties: Vec<String>,
}

/// What Generate repository opens on for `entity`: the project's answers before anything is chosen.
#[arbor_rpc::handler]
fn bennu_jpa_repository_defaults(_ctx: &BennuState, args: DefaultsArgs) -> Result<RepositoryDefaultsView, String> {
    let ext = FrameworkService::global().slot(&args.root).and_then(|s| s.jpa.clone()).ok_or(NO_JPA)?;
    let model = ext.model();
    let entity = model.entity(&args.entity).ok_or_else(|| format!("no entity called `{}`", args.entity))?;
    let d = jpa::repository_defaults(&model, entity);
    let bases = jpa::REPOSITORY_BASES
        .iter()
        .map(|b| BaseView { name: b.to_string(), uses: d.bases_in_use.iter().find(|(n, _)| n == b).map_or(0, |(_, n)| *n) })
        .collect();
    Ok(RepositoryDefaultsView {
        source_root: source_root_for(&entity.file, &entity.fqcn).unwrap_or_else(|| format!("{}/src/main/java", norm(&args.root))),
        package: d.package,
        package_why: d.package_why,
        base: d.base,
        bases,
        id_type: d.id_type,
        id_field: d.id_field,
        suggestions: d.suggestions.into_iter().map(|s| SuggestedMethodView { name: s.name, why: s.why }).collect(),
        properties: model.fields_of(entity).into_iter().filter(|f| !f.transient).map(|f| f.name.clone()).collect(),
    })
}

/// The derived method a name implies, or why it cannot be one — for the dialog to check a name as
/// it is typed.
#[derive(Deserialize)]
pub struct DerivedArgs {
    pub root: String,
    pub entity: String,
    pub name: String,
}

#[arbor_rpc::handler]
fn bennu_jpa_derived_method(_ctx: &BennuState, args: DerivedArgs) -> Result<String, String> {
    let ext = FrameworkService::global().slot(&args.root).and_then(|s| s.jpa.clone()).ok_or(NO_JPA)?;
    let model = ext.model();
    let entity = model.entity(&args.entity).ok_or_else(|| format!("no entity called `{}`", args.entity))?;
    jpa::derived_method(&model, entity, args.name.trim()).map(|m| m.declaration)
}

/// The template context of a plan.
fn context_of(plan: jpa::RepositoryPlan) -> RepositoryContext {
    RepositoryContext {
        name: plan.name,
        package: plan.package,
        imports: plan.imports,
        entity: RepositoryEntity { name: plan.entity, fqcn: plan.entity_fqcn, id_type: plan.id_type },
        base: plan.base,
        specification: plan.specification,
        annotate: plan.annotate,
        methods: plan.methods.into_iter().map(|m| RepositoryMethodContext { name: m.name, declaration: m.declaration }).collect(),
        ..RepositoryContext::default()
    }
    .dated()
}

/// `plan` written with `template`: the text and the path. The template's `bennu.file` names the file
/// inside the plan's folder; without one it is the plan's own name.
fn written(root: &str, plan: jpa::RepositoryPlan, template: &Template, parameters: Option<&serde_json::Value>) -> Result<(String, String, Vec<String>), String> {
    let notes = plan.notes.clone();
    let path = plan.path.clone();
    let context = context_of(plan);
    let facts = crate::templates_facts::facts_at(root, &path);
    let output = render_code(&template.text, &context, &facts, parameters)?;
    let path = match Directives::read(&template.text).get("file") {
        Some(pattern) => {
            let file = render_with(pattern, &context, &facts, parameters)?.trim().to_string();
            match path.rsplit_once('/') {
                Some((dir, _)) => format!("{dir}/{}", file.trim_start_matches('/')),
                None => file,
            }
        }
        None => path,
    };
    let text = crate::templates_imports::with_imports(&path, output.text, &output.imports);
    Ok((text, path, notes))
}

/// The repository Generate repository writes, through the template the project uses for the kind.
pub(super) fn generate(
    root: &str,
    model: &jpa::JpaModel,
    entity: &jpa::Entity,
    options: &jpa::RepositoryOptions,
    source_root: &str,
    text_of: &dyn Fn(&str) -> Option<String>,
) -> Result<jpa::Generated, String> {
    let plan = jpa::repository_plan(model, entity, options, source_root, text_of)?;
    let name = crate::templates::project_choice(root, TemplateKind::Repository)
        .ok_or("There is no repository template to use")?;
    let template = crate::templates::load(TemplateKind::Repository, &name)?;
    let (text, path, _) = written(root, plan, &template, None)?;
    Ok(jpa::Generated {
        file: Some(jpa::GeneratedFile { path, content: text.clone() }),
        insertion: None,
        preview: text,
    })
}

/// A `repository` template rendered for the entity in `args.file` (or the one named `args.class`),
/// with the project's defaults — what Settings › Templates previews.
pub(crate) fn render(args: &RenderArgs, template: &Template) -> Result<Rendered, String> {
    let ext = FrameworkService::global().slot(&args.root).and_then(|s| s.jpa.clone()).ok_or(NO_JPA)?;
    let model = ext.model();
    let entity = match (&args.class, &args.file) {
        (Some(class), _) => model.entity(class),
        (None, Some(file)) => model.entities.iter().find(|e| norm(&e.file).eq_ignore_ascii_case(&norm(file))),
        (None, None) => None,
    }
    .ok_or("Open an @Entity class to preview a repository for it")?;
    let source_root = source_root_for(&entity.file, &entity.fqcn).unwrap_or_else(|| format!("{}/src/main/java", norm(&args.root)));
    let text_of = |file: &str| std::fs::read_to_string(file).ok().map(|t| normalize_newlines(&t));
    let plan = jpa::repository_plan(&model, entity, &jpa::RepositoryOptions::default(), &source_root, &text_of)?;
    let (text, path, notes) = written(&args.root, plan, template, args.parameters.as_ref())?;
    Ok(Rendered::file(&template.name, text, path, notes))
}
