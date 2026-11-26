//! What the Projection modal reads before anything is generated: the columns of a query, the queries the
//! project already has (scoped to the repository the modal was opened on), and the projections an
//! interface can extend.
//!
//! All of it is pure and answers from the model, so the modal asks and renders; it holds no JPA rule.

use crate::model::{simple_name, strip_generics, Entity, JpaModel, Repository};
use crate::projection_query::{shape, unwrap_java};

/// One column of an analysed query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalysedColumn {
    /// The select item as written, without its alias.
    pub source: String,
    /// The property name — the alias, or the last name of the path.
    pub name: String,
    pub type_text: String,
    /// Why the type is `Object`, when it is.
    pub note: Option<String>,
}

/// What reading a query found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analysis {
    pub columns: Vec<AnalysedColumn>,
    /// The entity the query reads (simple name), empty when none the model knows.
    pub entity: String,
    pub native: bool,
    /// The query as read: the Java it was pasted in is gone.
    pub text: String,
}

/// Read `text` — a bare query or a `@Query(…)` pasted from a repository.
///
/// `native_hint` is what the caller knows (the picked query's own flag); the wrapper's
/// `nativeQuery = true` wins over it, and with neither the language is guessed from the `from` clause:
/// a JPQL query names an entity by its exact name, a native one names a table.
pub fn analyse(model: &JpaModel, text: &str, native_hint: Option<bool>) -> Result<Analysis, String> {
    let (bare, wrapped_native) = unwrap_java(text);
    let s = shape(model, &bare)?;
    let jpql_by_name = s.entity.is_some_and(|e| {
        bare.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
            .any(|w| w == e.simple || (!e.entity_name.is_empty() && w == e.entity_name))
    });
    let native = wrapped_native.or(native_hint).unwrap_or(!jpql_by_name);
    Ok(Analysis {
        columns: s
            .columns
            .iter()
            .map(|c| AnalysedColumn { source: c.expr.clone(), name: c.name.clone(), type_text: c.type_text.clone(), note: c.note.clone() })
            .collect(),
        entity: s.entity.map(|e| e.simple.clone()).unwrap_or_default(),
        native,
        text: bare,
    })
}

/// How close a query is to where the modal was opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Written in the repository the modal was opened on.
    Repository,
    /// Another query on the same entity: another repository's, or a named query it carries.
    Entity,
    /// Anywhere else in the project.
    Project,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Repository => "repository",
            Scope::Entity => "entity",
            Scope::Project => "project",
        }
    }
}

/// A query the project already has, offered as the source of a projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuerySource {
    /// `OrderRepository.findOpen`, or the named query's own name.
    pub label: String,
    /// The method of a repository query, empty for a named one.
    pub method: String,
    /// The repository it is written in (fully qualified), empty for a named query.
    pub repository: String,
    /// `@Query`, `@NamedQuery`, …
    pub kind: String,
    pub text: String,
    pub native: bool,
    pub scope: Scope,
    /// The entity its repository manages, empty for a named query.
    pub entity: String,
    pub file: String,
}

fn same_entity(a: &str, b: &str) -> bool {
    !a.is_empty() && simple_name(&strip_generics(a)) == simple_name(&strip_generics(b))
}

/// Every query the model holds the text of, nearest first: the repository's own, then the entity's
/// (other repositories over it, named queries on it), then the rest of the project. Each group keeps
/// the order the project declares them in.
///
/// With neither a repository nor an entity everything is `project` — the modal opened from the palette
/// with no file in front.
pub fn query_sources(model: &JpaModel, repository: Option<&Repository>, entity: Option<&Entity>) -> Vec<QuerySource> {
    let entity_simple = entity.map(|e| e.simple.as_str()).or_else(|| repository.map(|r| r.entity.as_str())).unwrap_or("");
    let mut out: Vec<QuerySource> = Vec::new();
    for repo in &model.repositories {
        for method in &repo.methods {
            let Some(q) = &method.query else { continue };
            let scope = if repository.is_some_and(|r| r.fqcn == repo.fqcn) {
                Scope::Repository
            } else if same_entity(&repo.entity, entity_simple) {
                Scope::Entity
            } else {
                Scope::Project
            };
            out.push(QuerySource {
                label: format!("{}.{}", repo.simple, method.name),
                method: method.name.clone(),
                repository: repo.fqcn.clone(),
                kind: "@Query".to_string(),
                text: q.text.clone(),
                native: q.native,
                scope,
                entity: repo.entity.clone(),
                file: repo.file.clone(),
            });
        }
    }
    for named in model.named_queries.iter().filter(|q| !q.query.trim().is_empty()) {
        let on_entity = entity.is_some_and(|e| named.file == e.file)
            || (!entity_simple.is_empty() && named.name.starts_with(&format!("{entity_simple}.")));
        out.push(QuerySource {
            label: named.name.clone(),
            method: String::new(),
            repository: String::new(),
            kind: named.origin.clone(),
            text: named.query.clone(),
            native: named.native,
            scope: if on_entity { Scope::Entity } else { Scope::Project },
            entity: String::new(),
            file: named.file.clone(),
        });
    }
    // Stable, so the project's own order survives inside each group.
    out.sort_by_key(|q| match q.scope {
        Scope::Repository => 0,
        Scope::Entity => 1,
        Scope::Project => 2,
    });
    out
}

/// A projection interface another one can extend, with everything it exposes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectionSource {
    pub simple: String,
    pub fqcn: String,
    pub package: String,
    /// `(property, type)` — its own getters and everything it inherits.
    pub members: Vec<(String, String)>,
}

/// The getters of the interface `name` and of everything it extends, `(owner, property, type)`.
/// An interface the project does not have contributes nothing (and is not guessed at).
pub fn members_of(model: &JpaModel, name: &str) -> Vec<(String, String, String)> {
    fn walk(model: &JpaModel, name: &str, depth: usize, out: &mut Vec<(String, String, String)>) {
        let Some(p) = model.projection(name) else { return };
        if p.kind != "interface" || depth > 6 {
            return;
        }
        for g in p.getters.iter().filter(|g| !g.open) {
            if !out.iter().any(|(_, prop, _)| *prop == g.property) {
                out.push((p.simple.clone(), g.property.clone(), g.type_text.clone()));
            }
        }
        for parent in &p.extends {
            walk(model, parent, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(model, name, 0, &mut out);
    out
}

/// The interfaces a new projection may extend or implement.
pub fn projection_sources(model: &JpaModel) -> Vec<ProjectionSource> {
    model
        .projections
        .iter()
        .filter(|p| p.kind == "interface")
        .map(|p| ProjectionSource {
            simple: p.simple.clone(),
            fqcn: p.fqcn.clone(),
            package: p.fqcn.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or_default(),
            members: members_of(model, &p.simple).into_iter().map(|(_, prop, ty)| (prop, ty)).collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EntityField, MethodParam, Projection, ProjectionGetter, QueryDef, RepoMethod};

    fn entity(simple: &str, file: &str) -> Entity {
        let f = |name: &str, ty: &str| EntityField { name: name.into(), type_text: ty.into(), ..EntityField::default() };
        Entity {
            fqcn: format!("p.{simple}"),
            simple: simple.into(),
            entity_name: simple.into(),
            table: simple.to_lowercase(),
            kind: "entity".into(),
            file: file.into(),
            fields: vec![f("id", "Long"), f("code", "String")],
            ..Entity::default()
        }
    }

    fn repo(simple: &str, entity: &str, queries: &[(&str, &str, bool)]) -> Repository {
        Repository {
            fqcn: format!("p.{simple}"),
            simple: simple.into(),
            entity: entity.into(),
            file: format!("/p/{simple}.java"),
            methods: queries
                .iter()
                .map(|(name, text, native)| RepoMethod {
                    name: (*name).into(),
                    params: Vec::<MethodParam>::new(),
                    query: Some(QueryDef { text: (*text).into(), native: *native, ..QueryDef::default() }),
                    ..RepoMethod::default()
                })
                .collect(),
            ..Repository::default()
        }
    }

    fn model() -> JpaModel {
        JpaModel {
            entities: vec![entity("Order", "/p/Order.java"), entity("Customer", "/p/Customer.java")],
            repositories: vec![
                repo("CustomerRepository", "Customer", &[("byCode", "select c.id from Customer c", false)]),
                repo("OrderRepository", "Order", &[("open", "select o.id, o.code from Order o", false)]),
                repo("OrderReadRepository", "Order", &[("raw", "select x.id from \"order\" x", true)]),
            ],
            named_queries: vec![crate::model::NamedQuery {
                name: "Order.activity".into(),
                file: "/p/Order.java".into(),
                origin: "@NamedQuery".into(),
                query: "select o.id from Order o".into(),
                ..Default::default()
            }],
            ..JpaModel::default()
        }
    }

    #[test]
    fn queries_come_nearest_first_and_say_how_near() {
        let m = model();
        let r = m.repositories.iter().find(|r| r.simple == "OrderRepository").unwrap();
        let e = m.entity("Order").unwrap();
        let q = query_sources(&m, Some(r), Some(e));
        let order: Vec<(&str, &str)> = q.iter().map(|q| (q.label.as_str(), q.scope.as_str())).collect();
        assert_eq!(
            order,
            [
                ("OrderRepository.open", "repository"),
                ("OrderReadRepository.raw", "entity"),
                ("Order.activity", "entity"),
                ("CustomerRepository.byCode", "project"),
            ]
        );
        assert_eq!(q[0].method, "open");
        assert_eq!(q[0].repository, "p.OrderRepository");
    }

    #[test]
    fn with_nothing_to_scope_by_everything_is_the_project() {
        let q = query_sources(&model(), None, None);
        assert!(q.iter().all(|q| q.scope == Scope::Project), "{q:?}");
    }

    #[test]
    fn analyse_reads_a_pasted_repository_annotation_and_knows_it_is_native() {
        let m = model();
        let a = analyse(&m, "@Query(value = \"select o.id as rid, o.code from \\\"order\\\" o\", nativeQuery = true)", None);
        // The quoted table is not a thing the reader maps, but the wrapper is stripped and the flag read.
        let a = a.unwrap();
        assert!(a.native);
        assert_eq!(a.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["rid", "code"]);
        assert_eq!(a.columns[0].source, "o.id");
    }

    #[test]
    fn the_language_is_guessed_from_the_from_clause() {
        let m = model();
        assert!(!analyse(&m, "select o.id from Order o", None).unwrap().native, "an entity by its exact name is JPQL");
        assert!(analyse(&m, "select o.id from order o", None).unwrap().native, "a lowercase table is SQL");
        assert!(analyse(&m, "select o.id from Order o", Some(true)).unwrap().native, "the caller's word is taken over the guess");
    }

    #[test]
    fn members_include_what_a_parent_exposes() {
        let g = |p: &str, t: &str| ProjectionGetter { method: format!("get{p}"), property: p.into(), type_text: t.into(), ..ProjectionGetter::default() };
        let m = JpaModel {
            projections: vec![
                Projection { simple: "Base".into(), fqcn: "p.Base".into(), kind: "interface".into(), getters: vec![g("id", "Long")], ..Projection::default() },
                Projection {
                    simple: "Child".into(),
                    fqcn: "p.dto.Child".into(),
                    kind: "interface".into(),
                    getters: vec![g("code", "String")],
                    extends: vec!["Base".into()],
                    ..Projection::default()
                },
                Projection { simple: "Dto".into(), fqcn: "p.Dto".into(), kind: "record".into(), ..Projection::default() },
            ],
            ..JpaModel::default()
        };
        let all = projection_sources(&m);
        assert_eq!(all.len(), 2, "a record is not something to extend");
        let child = all.iter().find(|p| p.simple == "Child").unwrap();
        assert_eq!(child.members, [("code".to_string(), "String".to_string()), ("id".to_string(), "Long".to_string())]);
        assert_eq!(child.package, "p.dto");
    }
}
