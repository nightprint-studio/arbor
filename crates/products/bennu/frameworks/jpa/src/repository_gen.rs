//! A repository interface for an entity — every **decision** it takes, and none of its layout.
//!
//! Where it goes, what it extends, the type of the id, and the signature of each derived method
//! are worked out here, from the model and from the repositories the project already has. How the
//! file is written is a template's (the `repository` kind of `bennu-templates`), so a project can
//! change the look of every generated repository without being able to make one that is wrong:
//! a template only lays out what this module decided.

use crate::derived;
use crate::generate::{imports_for, package_of, parameters_of, return_type_of, Condition, QuerySpec, ReturnShape};
use crate::model::{capitalize, strip_generics, Entity, EntityField, JpaModel, Repository};

/// The interfaces a generated repository can extend, the commonest first.
pub const REPOSITORY_BASES: &[&str] = &["JpaRepository", "ListCrudRepository", "CrudRepository", "PagingAndSortingRepository"];

/// What the dialog chose. Every field left empty takes the project's own answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepositoryOptions {
    /// One of [`REPOSITORY_BASES`]; empty for the one the project's repositories extend most.
    pub base: String,
    /// Empty for the package the project's convention gives ([`repository_defaults`]).
    pub package: String,
    /// Empty for `<Entity>Repository`.
    pub name: String,
    /// Extend `JpaSpecificationExecutor` too.
    pub specification: bool,
    /// Put `@Repository` on it — Spring Data does not need it, some houses write it anyway.
    pub annotate: bool,
    /// Derived query methods, by name (`findByCodeAndStatus`).
    pub methods: Vec<String>,
}

/// A derived method, with the signature its name implies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryMethod {
    pub name: String,
    /// `Optional<Order> findByCode(String code);`
    pub declaration: String,
}

/// A method worth offering for an entity, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestedMethod {
    pub name: String,
    pub why: String,
}

/// What the dialog opens on: the project's answers, before anything is chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryDefaults {
    pub package: String,
    /// Why that package — `beside the entity`, `like 12 repositories`.
    pub package_why: String,
    pub base: String,
    /// The bases the project's repositories extend, with how many do.
    pub bases_in_use: Vec<(String, usize)>,
    /// The id type, as the repository writes it (`Long`, `WConfig.Key`).
    pub id_type: String,
    /// The field the id type was read from; empty when the entity has none.
    pub id_field: String,
    pub suggestions: Vec<SuggestedMethod>,
}

/// Everything a repository template is rendered with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryPlan {
    pub package: String,
    pub name: String,
    /// The entity's simple name and its fully-qualified one.
    pub entity: String,
    pub entity_fqcn: String,
    pub id_type: String,
    pub base: String,
    pub specification: bool,
    pub annotate: bool,
    pub methods: Vec<RepositoryMethod>,
    /// Sorted, none from the package itself or `java.lang`.
    pub imports: Vec<String>,
    /// Where the file goes, forward slashes.
    pub path: String,
    /// What the dialog should say — a guessed id type.
    pub notes: Vec<String>,
}

/// The project's answers for a new repository of `entity`.
pub fn repository_defaults(model: &JpaModel, entity: &Entity) -> RepositoryDefaults {
    let (package, package_why) = repository_package(model, entity);
    let bases_in_use = bases_in_use(model);
    let base = bases_in_use.first().map_or_else(|| REPOSITORY_BASES[0].to_string(), |(b, _)| b.clone());
    let id = entity.id_field();
    RepositoryDefaults {
        package,
        package_why,
        base,
        bases_in_use,
        id_type: id.map_or_else(|| "Long".to_string(), |f| written_type(&f.type_text)),
        id_field: id.map(|f| f.name.clone()).unwrap_or_default(),
        suggestions: suggested_methods(model, entity),
    }
}

/// Everything decided for the repository `options` describes. Fails on a method name that is not a
/// derived query of `entity` — writing it would fail the application at start-up.
pub fn repository_plan(
    model: &JpaModel,
    entity: &Entity,
    options: &RepositoryOptions,
    source_root: &str,
    entity_source: &dyn Fn(&str) -> Option<String>,
) -> Result<RepositoryPlan, String> {
    let defaults = repository_defaults(model, entity);
    let package = non_empty(&options.package).unwrap_or(defaults.package);
    let name = non_empty(&options.name).unwrap_or_else(|| format!("{}Repository", entity.simple));
    let base = non_empty(&options.base).unwrap_or(defaults.base);
    let mut seen: Vec<&str> = Vec::new();
    let mut methods = Vec::new();
    for method in &options.methods {
        let method = method.trim();
        if method.is_empty() || seen.contains(&method) {
            continue;
        }
        seen.push(method);
        methods.push(derived_method(model, entity, method)?);
    }

    // Everything the template will name, for the imports it needs.
    let mut code = format!("{base} {} {}", entity.simple, defaults.id_type);
    if options.specification {
        code.push_str(" JpaSpecificationExecutor");
    }
    if options.annotate {
        code.push_str(" Repository");
    }
    for m in &methods {
        code.push(' ');
        code.push_str(&m.declaration);
    }
    let imports = imports_for(model, Some(entity), &package, &code, entity_source);

    let mut notes = Vec::new();
    if defaults.id_field.is_empty() {
        notes.push(format!("{} has no @Id field the model could read — the id type is a guess (Long).", entity.simple));
    }
    let folder = package.replace('.', "/");
    let root = source_root.replace('\\', "/");
    let root = root.trim_end_matches('/');
    let path = if folder.is_empty() { format!("{root}/{name}.java") } else { format!("{root}/{folder}/{name}.java") };
    Ok(RepositoryPlan {
        package,
        name,
        entity: entity.simple.clone(),
        entity_fqcn: entity.fqcn.clone(),
        id_type: defaults.id_type,
        base,
        specification: options.specification,
        annotate: options.annotate,
        methods,
        imports,
        path,
        notes,
    })
}

/// The signature a derived method name implies on `entity`: its return type from the subject, one
/// parameter per bound argument, typed from the property it compares.
pub fn derived_method(model: &JpaModel, entity: &Entity, name: &str) -> Result<RepositoryMethod, String> {
    let parsed = derived::parse(name).ok_or_else(|| {
        format!("`{name}` is not a derived query — it starts with find…By, count…By, exists…By or delete…By")
    })?;
    if parsed.predicates.is_empty() && parsed.order_by.is_empty() {
        return Err(format!("`{name}` has no By — name a property to query on"));
    }
    let (resolved, issues) = derived::resolve(model, entity, &parsed);
    if let Some(issue) = issues.first() {
        return Err(issue.message.clone());
    }
    let subject = resolved.subject.as_str();
    let conditions: Vec<Condition> = resolved
        .predicates
        .iter()
        .map(|p| Condition {
            path: p.path.join("."),
            keyword: p.keyword.clone(),
            ignore_case: p.ignore_case,
            or: p.or,
            value: None,
        })
        .collect();
    let single = resolved.limit == Some(1)
        || (!conditions.is_empty()
            && conditions.iter().all(|c| !c.or && c.keyword.is_empty() && unique_path(model, entity, &c.path)));
    let returns = if name.starts_with("stream") {
        ReturnShape::Stream
    } else if single {
        ReturnShape::Optional
    } else {
        ReturnShape::List
    };
    let spec = QuerySpec { subject: subject.to_string(), conditions, returns, ..QuerySpec::default() };
    let params = parameters_of(model, Some(entity), &spec, false);
    let declaration = format!("{} {name}({});", return_type_of(&spec, &entity.simple), params.join(", "));
    Ok(RepositoryMethod { name: name.to_string(), declaration })
}

/// The type as a repository writes it: without its package, but keeping the outer class of a
/// nested one (`it.acme.WConfig.Key` → `WConfig.Key`).
fn written_type(type_text: &str) -> String {
    let bare = strip_generics(type_text);
    let segments: Vec<&str> = bare.split('.').collect();
    let first_type = segments.iter().position(|s| s.starts_with(|c: char| c.is_uppercase())).unwrap_or(segments.len() - 1);
    segments[first_type..].join(".")
}

fn non_empty(text: &str) -> Option<String> {
    let t = text.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// Whether a property can hold one row only: the id, a `@NaturalId`, or a name that is a key by
/// convention. A heuristic for the return type only — `Optional` when wrong is still correct code.
fn looks_unique(field: &EntityField) -> bool {
    const KEY_NAMES: &[&str] = &["uuid", "code", "codice", "email", "username", "slug", "isbn"];
    field.is_id
        || field.annotations.iter().any(|a| a == "NaturalId")
        || KEY_NAMES.contains(&field.name.to_lowercase().as_str())
}

fn unique_path(model: &JpaModel, entity: &Entity, path: &str) -> bool {
    !path.contains('.') && model.fields_of(entity).into_iter().any(|f| f.name == path && looks_unique(f))
}

/// The finders worth offering: by each key-like property, and by each owning relation.
fn suggested_methods(model: &JpaModel, entity: &Entity) -> Vec<SuggestedMethod> {
    let mut out = Vec::new();
    for f in model.fields_of(entity) {
        if f.transient || f.is_id || f.embedded {
            continue;
        }
        let prop = capitalize(&f.name);
        if f.relation.is_empty() && looks_unique(f) {
            out.push(SuggestedMethod { name: format!("findBy{prop}"), why: format!("one row per {}", f.name) });
            out.push(SuggestedMethod { name: format!("existsBy{prop}"), why: "a check before an insert".to_string() });
        } else if f.relation == "ManyToOne" {
            out.push(SuggestedMethod { name: format!("findBy{prop}"), why: format!("the rows of one {}", f.target) });
        }
    }
    out.truncate(6);
    out
}

/// The bases the project's repositories extend, the commonest first.
fn bases_in_use(model: &JpaModel) -> Vec<(String, usize)> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for r in &model.repositories {
        let base = strip_generics(&r.base);
        if base.is_empty() {
            continue;
        }
        match counts.iter_mut().find(|(b, _)| *b == base) {
            Some((_, n)) => *n += 1,
            None => counts.push((base, 1)),
        }
    }
    // Stable: equal counts keep the order they were seen in.
    counts.sort_by(|a, b| b.1.cmp(&a.1));
    counts
}

/// How an existing repository's package relates to its entity's — what the project's convention
/// is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RepositoryPlace {
    /// In the entity's own package.
    Same,
    /// In a sibling of it: same parent, this last segment (`x.entity` → `x.repository`).
    Sibling(String),
    /// Somewhere unrelated: this package, shared by the repositories that live there.
    Fixed(String),
}

/// Where this project keeps the repository of `entity`, and why.
///
/// Learned from the pairs that exist, as a **relation** between an entity's package and its
/// repository's rather than as a package: a project split by domain keeps `imprese.entity` next to
/// `imprese.repository` and `utenti.entity` next to `utenti.repository`, and the package holding the
/// most repositories is then the wrong answer for every domain but one. The relation most pairs
/// follow is applied to this entity's package; a project with no pair to learn from gets the
/// entity's own package.
fn repository_package(model: &JpaModel, entity: &Entity) -> (String, String) {
    let own = package_of(&entity.fqcn);
    let mut votes: Vec<(RepositoryPlace, usize)> = Vec::new();
    for r in &model.repositories {
        let Some(place) = place_of(model, r) else { continue };
        match votes.iter_mut().find(|(p, _)| *p == place) {
            Some((_, n)) => *n += 1,
            None => votes.push((place, 1)),
        }
    }
    // Ties go to the first seen: stable, and no answer is better than another on equal evidence.
    let winner = votes.into_iter().fold(None::<(RepositoryPlace, usize)>, |best, (p, n)| match best {
        Some((_, m)) if m >= n => best,
        _ => Some((p, n)),
    });
    let like = |n: usize| if n == 1 { "like the other repository".to_string() } else { format!("like {n} repositories") };
    match winner {
        None => (own, "beside the entity — no repository to learn from".to_string()),
        Some((RepositoryPlace::Same, n)) => (own, format!("beside the entity, {}", like(n))),
        Some((RepositoryPlace::Sibling(segment), n)) => match own.rsplit_once('.') {
            Some((parent, _)) => (format!("{parent}.{segment}"), format!("beside the entity’s package, {}", like(n))),
            // An entity in a one-segment package has no parent to put a sibling under.
            None => (own, "beside the entity".to_string()),
        },
        Some((RepositoryPlace::Fixed(pkg), n)) => (pkg, format!("where the repositories are, {}", like(n))),
    }
}

/// The relation between `repo`'s package and the package of the entity it manages, when both are
/// known. A repository whose entity the model did not resolve says nothing about the convention.
fn place_of(model: &JpaModel, repo: &Repository) -> Option<RepositoryPlace> {
    let repo_pkg = package_of(&repo.fqcn);
    if repo_pkg.is_empty() {
        return None;
    }
    let entity = model.entities.iter().find(|e| e.simple == repo.entity || e.fqcn == repo.entity)?;
    let entity_pkg = package_of(&entity.fqcn);
    if entity_pkg == repo_pkg {
        return Some(RepositoryPlace::Same);
    }
    match (entity_pkg.rsplit_once('.'), repo_pkg.rsplit_once('.')) {
        (Some((ep, _)), Some((rp, segment))) if ep == rp => Some(RepositoryPlace::Sibling(segment.to_string())),
        _ => Some(RepositoryPlace::Fixed(repo_pkg)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, ty: &str) -> EntityField {
        EntityField { name: name.into(), type_text: ty.into(), is_id: name == "id", ..EntityField::default() }
    }

    fn entity_in(fqcn: &str) -> Entity {
        let simple = fqcn.rsplit('.').next().unwrap().to_string();
        Entity {
            fqcn: fqcn.into(),
            entity_name: simple.clone(),
            simple,
            fields: vec![field("id", "Long"), field("uuid", "java.util.UUID"), field("status", "String")],
            ..Entity::default()
        }
    }

    fn repository_of(fqcn: &str, entity: &str) -> Repository {
        Repository {
            fqcn: fqcn.into(),
            simple: fqcn.rsplit('.').next().unwrap().into(),
            entity: entity.into(),
            base: "JpaRepository".into(),
            ..Repository::default()
        }
    }

    fn package_for(m: &JpaModel, entity: &str) -> String {
        repository_defaults(m, m.entity(entity).unwrap()).package
    }

    fn no_source(_: &str) -> Option<String> {
        None
    }

    /// A project split by domain: every repository sits beside its own domain's entities, so a new
    /// domain's repository goes beside its entity — not into the domain that happens to have most.
    #[test]
    fn a_project_split_by_domain_gets_the_repository_beside_the_entity() {
        let m = JpaModel {
            entities: vec![
                entity_in("it.acme.imprese.entity.Impresa"),
                entity_in("it.acme.imprese.entity.Sede"),
                entity_in("it.acme.gare.entity.Gara"),
                entity_in("it.acme.utenti.entity.WUuid"),
            ],
            repositories: vec![
                repository_of("it.acme.imprese.repository.ImpresaRepository", "Impresa"),
                repository_of("it.acme.imprese.repository.SedeRepository", "Sede"),
                repository_of("it.acme.gare.repository.GaraRepository", "Gara"),
            ],
            ..JpaModel::default()
        };
        assert_eq!(package_for(&m, "WUuid"), "it.acme.utenti.repository");
    }

    #[test]
    fn repositories_kept_with_their_entities_stay_with_them() {
        let m = JpaModel {
            entities: vec![entity_in("it.acme.imprese.Impresa"), entity_in("it.acme.utenti.Utente")],
            repositories: vec![repository_of("it.acme.imprese.ImpresaRepository", "Impresa")],
            ..JpaModel::default()
        };
        assert_eq!(package_for(&m, "Utente"), "it.acme.utenti");
    }

    #[test]
    fn a_central_repository_package_is_followed() {
        let m = JpaModel {
            entities: vec![entity_in("it.acme.model.imprese.Impresa"), entity_in("it.acme.model.utenti.Utente")],
            repositories: vec![repository_of("it.acme.data.ImpresaRepository", "Impresa")],
            ..JpaModel::default()
        };
        assert_eq!(package_for(&m, "Utente"), "it.acme.data");
    }

    #[test]
    fn with_no_repositories_to_learn_from_the_entitys_own_package_is_used() {
        let m = JpaModel { entities: vec![entity_in("com.acme.domain.Order")], ..JpaModel::default() };
        let d = repository_defaults(&m, m.entity("Order").unwrap());
        assert_eq!(d.package, "com.acme.domain");
        assert_eq!(d.base, "JpaRepository");
        assert_eq!(d.id_type, "Long");
    }

    #[test]
    fn the_plan_imports_what_the_file_names_and_nothing_of_its_own_package() {
        let m = JpaModel {
            entities: vec![entity_in("com.acme.domain.Order")],
            repositories: vec![repository_of("com.acme.repo.CustomerRepository", "Customer")],
            ..JpaModel::default()
        };
        let options = RepositoryOptions {
            base: "CrudRepository".into(),
            package: "com.acme.repo".into(),
            specification: true,
            annotate: true,
            methods: vec!["findByUuid".into(), "findByStatus".into()],
            ..RepositoryOptions::default()
        };
        let plan = repository_plan(&m, m.entity("Order").unwrap(), &options, "/p/src/main/java/", &no_source).unwrap();
        assert_eq!(plan.path, "/p/src/main/java/com/acme/repo/OrderRepository.java");
        assert_eq!(
            plan.imports,
            [
                "com.acme.domain.Order",
                "java.util.List",
                "java.util.Optional",
                "java.util.UUID",
                "org.springframework.data.jpa.repository.JpaSpecificationExecutor",
                "org.springframework.data.repository.CrudRepository",
                "org.springframework.stereotype.Repository",
            ]
        );
        assert_eq!(plan.methods[0].declaration, "Optional<Order> findByUuid(UUID uuid);");
        assert_eq!(plan.methods[1].declaration, "List<Order> findByStatus(String status);");
    }

    #[test]
    fn a_method_naming_no_property_is_refused() {
        let m = JpaModel { entities: vec![entity_in("a.Order")], ..JpaModel::default() };
        let e = m.entity("Order").unwrap();
        assert!(derived_method(&m, e, "findByNothing").unwrap_err().contains("not a property"));
        assert!(derived_method(&m, e, "loadEverything").is_err());
        assert_eq!(derived_method(&m, e, "existsByUuid").unwrap().declaration, "boolean existsByUuid(UUID uuid);");
        assert_eq!(derived_method(&m, e, "countByStatus").unwrap().declaration, "long countByStatus(String status);");
    }

    #[test]
    fn a_nested_id_type_keeps_its_outer_class() {
        assert_eq!(written_type("it.acme.WConfig.Key"), "WConfig.Key");
        assert_eq!(written_type("java.lang.Long"), "Long");
        assert_eq!(written_type("Long"), "Long");
    }

    #[test]
    fn the_key_like_properties_are_offered_as_finders() {
        let m = JpaModel { entities: vec![entity_in("a.Order")], ..JpaModel::default() };
        let names: Vec<String> = suggested_methods(&m, m.entity("Order").unwrap()).into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["findByUuid", "existsByUuid"]);
    }
}
