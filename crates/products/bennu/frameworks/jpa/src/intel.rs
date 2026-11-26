//! The editor's answers over the JPA model.
//!
//! Everything here parses the **live buffer** and then consults the indexed model, the same
//! division `bennu-spring` uses: spans must match what is on screen, meaning must come from the
//! whole project.

use bennu_ext::prelude::{ExtGutterMark, ExtHighlight, ExtHover, ExtTarget};
use bennu_proto::prelude::Diagnostic;

use crate::index::JavaUnit;
use crate::model::{simple_name, strip_generics, JpaModel};
use crate::scan::scan_java;

fn unit(path: &str, source: &str) -> Option<JavaUnit> {
    Some(JavaUnit { facts: scan_java(path, source)?, text: source.to_string() })
}

/// Colour the inside of every `@Query` — the string that Java shows as one flat literal.
pub fn highlights(model: &JpaModel, path: &str, source: &str) -> Vec<ExtHighlight> {
    let mut out = named_query_highlights(model, path, source);
    let Some(u) = unit(path, source) else { return out };
    for r in crate::index::repositories(std::slice::from_ref(&u)) {
        for m in &r.methods {
            let Some(q) = &m.query else { continue };
            push_query_highlights(q, &mut out);
            // The query a page's total is counted with is the same language and reads the same.
            if let Some(count) = &q.count {
                push_query_highlights(count, &mut out);
            }
        }
    }
    // The strings outside a repository: `createNativeQuery`, `@NamedNativeQuery`, and anything a
    // `// language=sql` comment names. A repository's own `@Query` is never one of these.
    for q in crate::hql_sites::sites(source) {
        if !out.iter().any(|h| h.start == q.start) {
            push_query_highlights(&q, &mut out);
        }
    }
    out
}

/// The name of a named query that leads somewhere: a reference whose definition exists, a
/// definition something uses. A name that goes nowhere is left plain, so the underline means
/// "this can be followed".
fn named_query_highlights(model: &JpaModel, path: &str, source: &str) -> Vec<ExtHighlight> {
    use crate::named_query::{java_definitions, references};
    let mut out = Vec::new();
    let mut push = |start: usize, end: usize| {
        out.push(ExtHighlight { start, end, kind: "jpa.named-query".into() });
    };
    for r in references(source) {
        if !model.named_query(&r.name).is_empty() {
            push(r.start, r.end);
        }
    }
    for d in java_definitions(path, source) {
        if !model.uses_of_named_query(&d.name).is_empty() {
            push(d.offset, d.offset + d.name.len());
        }
    }
    out
}

/// Go-to on a named query's name: a reference leads to its definition, a definition to its uses.
fn named_query_targets(model: &JpaModel, path: &str, source: &str, offset: usize) -> Vec<ExtTarget> {
    use crate::named_query::{java_definitions, references};
    if let Some(r) = references(source).into_iter().find(|r| (r.start..=r.end).contains(&offset)) {
        return model
            .named_query(&r.name)
            .into_iter()
            .map(|q| ExtTarget {
                file: q.file.clone(),
                offset: q.offset,
                label: q.name.clone(),
                detail: q.origin.clone(),
            })
            .collect();
    }
    let Some(d) = java_definitions(path, source)
        .into_iter()
        .find(|d| (d.offset..=d.offset + d.name.len()).contains(&offset))
    else {
        return Vec::new();
    };
    model
        .uses_of_named_query(&d.name)
        .into_iter()
        .map(|u| ExtTarget {
            file: u.file.clone(),
            offset: u.offset,
            label: u.file.rsplit('/').next().unwrap_or(&u.file).to_string(),
            detail: u.via.clone(),
        })
        .collect()
}

/// Hover on a reference to a named query: what it runs.
fn named_query_hover(model: &JpaModel, source: &str, offset: usize) -> Option<ExtHover> {
    let r = crate::named_query::references(source).into_iter().find(|r| (r.start..=r.end).contains(&offset))?;
    let found = model.named_query(&r.name);
    let q = found.first()?;
    let language = if q.native { "Native SQL" } else { "JPQL" };
    Some(ExtHover {
        title: q.name.clone(),
        signature: q.query.clone(),
        doc: format!("{language} · {} · {}:{}", q.origin, q.file.rsplit('/').next().unwrap_or(&q.file), q.line),
    })
}

/// Every native SQL string in `source` — a repository's `@Query(nativeQuery = true)` and its count
/// query, plus the ones outside a repository (`createNativeQuery`, `@NamedNativeQuery`, a
/// `// language=sql` string). What a database can be asked to check; spans are in the live buffer.
pub fn native_sites(path: &str, source: &str) -> Vec<crate::model::QueryDef> {
    let mut out: Vec<crate::model::QueryDef> = Vec::new();
    if let Some(u) = unit(path, source) {
        for r in crate::index::repositories(std::slice::from_ref(&u)) {
            for m in &r.methods {
                let Some(q) = m.query.as_ref().filter(|q| q.native) else { continue };
                out.push(q.clone());
                if let Some(count) = &q.count {
                    out.push((**count).clone());
                }
            }
        }
    }
    for q in crate::hql_sites::sites(source) {
        if q.native && !out.iter().any(|o| o.start == q.start) {
            out.push(q);
        }
    }
    out
}

/// The whole query gets a tint, so it reads as a different language at a glance; the kind carries
/// whether it is JPQL or SQL, because they are not the same thing and the theme is entitled to say so.
///
/// Only the span and the language: the tokens inside it are cut by the editor with the lexer Picus
/// shares, so a query is coloured the same wherever it is written.
fn push_query_highlights(q: &crate::model::QueryDef, out: &mut Vec<ExtHighlight>) {
    out.push(ExtHighlight {
        start: q.start,
        end: q.end,
        kind: if q.native { "jpa.query.native".into() } else { "jpa.query".into() },
    });
}

/// What can be typed at `offset` when it is inside a JPQL string: a repository method's `@Query`,
/// a `@NamedQuery`, or the argument of `createQuery`.
pub fn completions(
    model: &JpaModel,
    path: &str,
    source: &str,
    offset: usize,
) -> Vec<bennu_proto::prelude::CompletionItem> {
    // Found from the text around the caret, so it works in any file — an entity, a service, a DAO.
    if let Some(q) = crate::hql_sites::query_at(source, offset) {
        return crate::hql_complete::completions(model, &[], &q, source, offset);
    }
    let Some(u) = unit(path, source) else { return Vec::new() };
    for r in crate::index::repositories(std::slice::from_ref(&u)) {
        for m in &r.methods {
            let Some(q) = &m.query else { continue };
            if (q.start..=q.end).contains(&offset) {
                return crate::hql_complete::completions(model, &m.params, q, source, offset);
            }
            if let Some(count) = q.count.as_deref().filter(|c| (c.start..=c.end).contains(&offset)) {
                return crate::hql_complete::completions(model, &m.params, count, source, offset);
            }
        }
    }
    Vec::new()
}

/// A mark beside every entity and every repository, pointing at the other end.
pub fn gutter(model: &JpaModel, path: &str, source: &str) -> Vec<ExtGutterMark> {
    let Some(u) = unit(path, source) else { return Vec::new() };
    let mut out = Vec::new();
    for e in crate::index::entities(std::slice::from_ref(&u)) {
        let repos = model.repositories_of(&e.simple);
        if repos.is_empty() {
            continue;
        }
        out.push(ExtGutterMark {
            line: e.line,
            kind: "entity".into(),
            tooltip: match repos.len() {
                1 => format!("Managed by {}", repos[0].simple),
                n => format!("Managed by {n} repositories"),
            },
            targets: repos
                .iter()
                .map(|r| ExtTarget {
                    file: r.file.clone(),
                    offset: r.offset,
                    label: r.simple.clone(),
                    detail: format!("extends {}", r.base),
                })
                .collect(),
        });
    }
    for r in crate::index::repositories(std::slice::from_ref(&u)) {
        let Some(e) = model.entity(&r.entity) else { continue };
        out.push(ExtGutterMark {
            line: r.line,
            kind: "repository".into(),
            tooltip: format!("Manages {}", e.simple),
            targets: vec![ExtTarget {
                file: e.file.clone(),
                offset: e.offset,
                label: e.simple.clone(),
                detail: if e.table.is_empty() { "@Entity".into() } else { format!("table {}", e.table) },
            }],
        });
    }
    out
}

/// Hover: what a repository method actually asks the database.
pub fn hover(model: &JpaModel, path: &str, source: &str, offset: usize) -> Option<ExtHover> {
    if let Some(h) = named_query_hover(model, source, offset) {
        return Some(h);
    }
    let u = unit(path, source)?;
    // A repository method name.
    for r in crate::index::repositories(std::slice::from_ref(&u)) {
        for m in &r.methods {
            if offset < m.offset || offset > m.offset + m.name.len() {
                continue;
            }
            let entity = model.entity(&r.entity);
            if let Some(q) = &m.query {
                let mut doc = String::new();
                if !q.named_params.is_empty() {
                    doc.push_str(&format!("Binds :{}\n", q.named_params.join(", :")));
                }
                doc.push_str(if q.native {
                    "Native SQL — sent to the database as written, so it is the schema's names \
                     in here, not the entity's."
                } else {
                    "JPQL — resolved against the entity model by the provider."
                });
                return Some(ExtHover {
                    title: m.name.clone(),
                    signature: q.text.clone(),
                    doc,
                });
            }
            // A derived name: the interesting case, because the query is invisible.
            let derived = crate::derived::parse(&m.name)?;
            let (resolved, _) = match entity {
                Some(e) => crate::derived::resolve(model, e, &derived),
                None => (derived, Vec::new()),
            };
            let expected = resolved.expected_args();
            let doc = format!(
                "Derived query — Spring Data builds it from the name at startup.\nTakes {expected} \
                 bound argument{}.",
                if expected == 1 { "" } else { "s" },
            );
            return Some(ExtHover {
                title: m.name.clone(),
                signature: resolved.describe(),
                doc,
            });
        }
    }
    // An entity type name.
    for e in crate::index::entities(std::slice::from_ref(&u)) {
        if offset < e.offset || offset > e.offset + e.simple.len() {
            continue;
        }
        let repos = model.repositories_of(&e.simple);
        return Some(ExtHover {
            title: e.simple.clone(),
            signature: if e.table.is_empty() {
                format!("{} · table defaulted", e.kind)
            } else {
                format!("{} · table {}", e.kind, e.table)
            },
            doc: match repos.len() {
                0 => "No repository manages this entity.".to_string(),
                n => format!(
                    "Managed by {}",
                    repos.iter().take(n.min(3)).map(|r| r.simple.as_str()).collect::<Vec<_>>().join(", "),
                ),
            },
        });
    }
    None
}

/// Go-to: from a repository to its entity, from a `@Query`'s `from Entity` to the entity.
pub fn navigate(model: &JpaModel, path: &str, source: &str, offset: usize) -> Vec<ExtTarget> {
    let named = named_query_targets(model, path, source, offset);
    if !named.is_empty() {
        return named;
    }
    let Some(u) = unit(path, source) else { return Vec::new() };
    // A word inside a query goes to what it names — a field to its line, an alias or entity to its class —
    // in the strings outside a repository (`createQuery("…")`, `@NamedQuery`) …
    for q in crate::hql_sites::sites(source) {
        if let Some(t) = crate::query_nav::target(model, &q, offset) {
            return vec![t];
        }
    }
    for r in crate::index::repositories(std::slice::from_ref(&u)) {
        for m in &r.methods {
            let Some(q) = &m.query else { continue };
            // … and in a repository's `@Query` and its count query.
            if let Some(t) = std::iter::once(q).chain(q.count.as_deref()).find_map(|one| crate::query_nav::target(model, one, offset)) {
                return vec![t];
            }
            if offset < q.start || offset > q.end {
                continue;
            }
            // Inside a query, on a word that names nothing it knows: the entity it selects from.
            let Some(name) = crate::hql::from_entity(&q.text) else { return Vec::new() };
            return model
                .entity(&name)
                .map(|e| {
                    vec![ExtTarget {
                        file: e.file.clone(),
                        offset: e.offset,
                        label: e.simple.clone(),
                        detail: "@Entity".into(),
                    }]
                })
                .unwrap_or_default();
        }
        if offset >= r.offset && offset <= r.offset + r.simple.len() {
            if let Some(e) = model.entity(&r.entity) {
                return vec![ExtTarget {
                    file: e.file.clone(),
                    offset: e.offset,
                    label: e.simple.clone(),
                    detail: "@Entity".into(),
                }];
            }
        }
    }
    Vec::new()
}

fn push_unknown_fields(model: &JpaModel, q: &crate::model::QueryDef, out: &mut Vec<Diagnostic>) {
    for bad in crate::hql_check::unknown_fields(model, &q.text) {
        out.push(Diagnostic {
            start: q.start + bad.start,
            end: q.start + bad.end,
            severity: "error".into(),
            message: bad.message,
            code: "jpa.unknown-field".into(),
            ..Diagnostic::default()
        });
    }
}

/// The checks. Each gated so silence is the default.
pub fn diagnostics(model: &JpaModel, path: &str, source: &str) -> Vec<Diagnostic> {
    let Some(u) = unit(path, source) else { return Vec::new() };
    let mut out = Vec::new();
    // What cannot be parsed in any query this file holds — a stray comma, parentheses that do not close,
    // `:name` beside `?1`, an entity in the wrong case — JPQL and native alike. Before the field check,
    // which is JPQL only.
    out.extend(crate::sql_check::check(model, source));
    // JPQL outside a repository: `createQuery("…")`, `@NamedQuery`, a `// language=jpaql` string.
    for q in crate::hql_sites::sites(source).into_iter().filter(|q| !q.native) {
        push_unknown_fields(model, &q, &mut out);
    }
    for r in crate::index::repositories(std::slice::from_ref(&u)) {
        let Some(entity) = model.entity(&r.entity) else { continue };
        for m in &r.methods {
            match &m.query {
                // A declared query: every `:name` it binds must exist among the parameters.
                // Checkable without knowing anything about the schema, and a mismatch is a
                // guaranteed startup failure.
                Some(q) => {
                    // A JPQL query (and its count query) addressing a field the entity does not have.
                    for jpql in std::iter::once(q).chain(q.count.as_deref()).filter(|q| !q.native) {
                        push_unknown_fields(model, jpql, &mut out);
                    }
                    for name in &q.named_params {
                        if m.params.iter().any(|p| p.effective_name() == name) {
                            continue;
                        }
                        let at = crate::hql::placeholders(&q.text)
                            .into_iter()
                            .find(|p| &p.name == name)
                            .map(|p| (q.start + p.start, q.start + p.end))
                            .unwrap_or((q.start, q.end));
                        out.push(Diagnostic {
                            start: at.0,
                            end: at.1,
                            severity: "error".into(),
                            message: format!(
                                "`:{name}` is not bound — no parameter is called `{name}`. Add \
                                 `@Param(\"{name}\")` to the one that should be.",
                            ),
                            code: "jpa.unbound-param".into(),
                            ..Diagnostic::default()
                        });
                    }
                }
                // A derived name: every segment must be a real property path.
                None => {
                    let Some(derived) = crate::derived::parse(&m.name) else { continue };
                    let (resolved, issues) = crate::derived::resolve(model, entity, &derived);
                    for issue in issues {
                        out.push(Diagnostic {
                            start: m.offset,
                            end: m.offset + m.name.len(),
                            severity: "error".into(),
                            message: issue.message,
                            code: "jpa.unknown-property".into(),
                            ..Diagnostic::default()
                        });
                    }
                    // The arity check runs only when the name resolved cleanly — otherwise it
                    // would pile a second, derived complaint on top of the first.
                    let expected = resolved.expected_args();
                    let declared = m.params.iter().filter(|p| !is_special(&p.type_text)).count();
                    if out.iter().all(|d| d.start != m.offset) && declared != expected {
                        out.push(Diagnostic {
                            start: m.offset,
                            end: m.offset + m.name.len(),
                            severity: "warning".into(),
                            message: format!(
                                "This name asks for {expected} bound argument{}, but {declared} \
                                 {} declared.",
                                if expected == 1 { "" } else { "s" },
                                if declared == 1 { "is" } else { "are" },
                            ),
                            code: "jpa.argument-count".into(),
                            ..Diagnostic::default()
                        });
                    }
                }
            }
        }
    }
    // Mapping and repository errors the provider only reports at start-up: no `@Id`, a `mappedBy` that
    // names nothing, a `Page` with no `Pageable`, an update with no `@Modifying`, and the like.
    out.extend(crate::mapping_check::check(model, &u));
    // A query against the projection it is returned as: a getter with no column, a re-spelled alias.
    for audit in crate::projection_check::audits(model, path, source) {
        for row in audit.findings() {
            out.push(Diagnostic {
                start: row.start,
                end: row.end.max(row.start),
                severity: row.level.as_str().into(),
                message: row.message.clone(),
                code: row.code.into(),
                ..Diagnostic::default()
            });
        }
    }
    out
}

/// Parameters Spring Data supplies itself — they are not bindings and must not be counted.
fn is_special(type_text: &str) -> bool {
    matches!(
        simple_name(&strip_generics(type_text)),
        "Pageable" | "Sort" | "Limit" | "ScrollPosition"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::JavaUnit;

    const IMPORTS: &str = "import jakarta.persistence.*; import org.springframework.data.jpa.repository.*; import org.springframework.data.repository.query.Param;";

    fn src(body: &str) -> String {
        format!("package p;{IMPORTS}\n{body}")
    }

    fn model_of(sources: &[String]) -> JpaModel {
        let units: Vec<JavaUnit> = sources
            .iter()
            .map(|s| JavaUnit { facts: scan_java("/p/T.java", s).unwrap(), text: s.clone() })
            .collect();
        JpaModel {
            entities: crate::index::entities(&units),
            repositories: crate::index::repositories(&units),
            ..JpaModel::default()
        }
    }

    /// A model that knows the named queries and uses found in `sources` (path, text).
    fn named_model(sources: &[(&str, &str)]) -> JpaModel {
        use crate::model::NamedUse;
        let mut m = JpaModel::default();
        for (path, text) in sources {
            m.named_queries.extend(crate::named_query::java_definitions(path, text));
            m.named_uses.extend(crate::named_query::references(text).into_iter().map(|r| NamedUse {
                name: r.name,
                file: path.to_string(),
                offset: r.start,
                via: r.via.to_string(),
            }));
        }
        m
    }

    const NAMED_ENTITY: &str = "@Entity\n@NamedNativeQuery(name = \"V.get\", query = \"select 1\")\nclass V {}\n";
    const NAMED_REPO: &str = "interface R {\n  @Query(name = \"V.get\", nativeQuery = true) Object get();\n  @Query(name = \"V.gone\") Object gone();\n}\n";

    #[test]
    fn a_named_query_reference_goes_to_its_definition_and_back() {
        let m = named_model(&[("/p/V.java", NAMED_ENTITY), ("/p/R.java", NAMED_REPO)]);
        let at = NAMED_REPO.find("V.get").unwrap() + 2;
        let to = navigate(&m, "/p/R.java", NAMED_REPO, at);
        assert_eq!(to.len(), 1);
        assert_eq!(to[0].file, "/p/V.java");
        assert_eq!(&NAMED_ENTITY[to[0].offset..to[0].offset + 5], "V.get");

        let back_at = NAMED_ENTITY.find("V.get").unwrap() + 2;
        let back = navigate(&m, "/p/V.java", NAMED_ENTITY, back_at);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].file, "/p/R.java");
    }

    #[test]
    fn only_a_name_that_leads_somewhere_is_highlighted() {
        let m = named_model(&[("/p/V.java", NAMED_ENTITY), ("/p/R.java", NAMED_REPO)]);
        let hs = highlights(&m, "/p/R.java", NAMED_REPO);
        let marked: Vec<&str> =
            hs.iter().filter(|h| h.kind == "jpa.named-query").map(|h| &NAMED_REPO[h.start..h.end]).collect();
        assert_eq!(marked, ["V.get"], "V.gone has no definition, so it is left plain");
        let defs = highlights(&m, "/p/V.java", NAMED_ENTITY);
        assert_eq!(defs.iter().filter(|h| h.kind == "jpa.named-query").count(), 1, "the definition something uses");
    }

    #[test]
    fn hovering_a_named_query_reference_shows_the_query() {
        let m = named_model(&[("/p/V.java", NAMED_ENTITY), ("/p/R.java", NAMED_REPO)]);
        let h = hover(&m, "/p/R.java", NAMED_REPO, NAMED_REPO.find("V.get").unwrap() + 1).unwrap();
        assert_eq!(h.title, "V.get");
        assert_eq!(h.signature, "select 1");
    }

    const ORDER: &str = "@Entity class Order { @Id Long id; java.math.BigDecimal total; }\n";

    #[test]
    fn an_unbound_named_parameter_is_an_error_pointing_at_the_placeholder() {
        let repo = src("interface R extends JpaRepository<Order, Long> {\n  @Query(\"select o from Order o where o.total > :min\") Object m(int other);\n}\n");
        let m = model_of(&[src(ORDER), repo.clone()]);
        let d = diagnostics(&m, "/p/R.java", &repo);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "jpa.unbound-param");
        assert_eq!(&repo[d[0].start..d[0].end], ":min", "the squiggle is on the placeholder");
    }

    #[test]
    fn a_bound_parameter_is_silent_whether_named_by_param_or_by_position() {
        let repo = src("interface R extends JpaRepository<Order, Long> {\n  @Query(\"select o from Order o where o.total > :min\") Object a(@Param(\"min\") int x);\n  @Query(\"select o from Order o where o.total > :total\") Object b(int total);\n}\n");
        let m = model_of(&[src(ORDER), repo.clone()]);
        assert!(diagnostics(&m, "/p/R.java", &repo).is_empty());
    }

    #[test]
    fn a_typo_in_a_derived_name_is_reported() {
        let repo = src("interface R extends JpaRepository<Order, Long> {\n  Object findByTotl(int t);\n}\n");
        let m = model_of(&[src(ORDER), repo.clone()]);
        let d = diagnostics(&m, "/p/R.java", &repo);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "jpa.unknown-property");
    }

    #[test]
    fn the_argument_count_is_checked_against_what_the_name_asks_for() {
        let repo = src("interface R extends JpaRepository<Order, Long> {\n  Object findByTotalBetween(int a);\n}\n");
        let m = model_of(&[src(ORDER), repo.clone()]);
        let d = diagnostics(&m, "/p/R.java", &repo);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "jpa.argument-count");
        assert!(d[0].message.contains("2 bound arguments"));
    }

    /// `Pageable` is supplied by Spring, not bound — counting it makes every paged finder wrong.
    #[test]
    fn a_pageable_is_not_a_bound_argument() {
        let repo = src("interface R extends JpaRepository<Order, Long> {\n  Object findByTotal(int t, org.springframework.data.domain.Pageable page);\n}\n");
        let m = model_of(&[src(ORDER), repo.clone()]);
        assert!(diagnostics(&m, "/p/R.java", &repo).is_empty());
    }

    /// The gate: an entity we never scanned means no checking at all.
    #[test]
    fn a_repository_over_an_unknown_entity_is_not_checked() {
        let repo = src("interface R extends JpaRepository<Ghost, Long> {\n  Object findByAnything(int x);\n}\n");
        let m = model_of(&[repo.clone()]);
        assert!(diagnostics(&m, "/p/R.java", &repo).is_empty());
    }

    #[test]
    fn completions_work_inside_a_text_block_query() {
        // A repository with a text block @Query("""...""") — the byte offsets of the inner content
        // must land correctly so the completion engine can resolve the caret position.
        let order = src(ORDER);
        let repo = src(
            "interface R extends JpaRepository<Order, Long> {\n\
             @Query(\"\"\"\n\
             SELECT o FROM Order o WHERE o.total\n\
             \"\"\")\n\
             Object m();\n\
             }\n",
        );
        let model = model_of(&[order, repo.clone()]);
        // Position the caret just after `o.` (before `total`) inside the text block.
        let caret = repo.find("o.total").map(|i| i + "o.".len()).unwrap();
        let items = completions(&model, "/p/R.java", &repo, caret);
        let labels: Vec<&str> = items.iter().map(|c| c.label.as_str()).collect();
        assert!(labels.contains(&"total"), "field completion must work inside a text block @Query; got: {labels:?}");
    }

    #[test]
    fn a_native_query_completes_tables_and_columns_from_the_mapping() {
        let order = src(ORDER);
        let repo = src(
            "interface R extends JpaRepository<Order, Long> {\n\
             @Query(value = \"select * from ord\", nativeQuery = true)\n\
             Object a();\n\
             @Query(value = \"\"\"\n\
             select o.total from ORDER o where o.\n\
             \"\"\", nativeQuery = true)\n\
             Object b();\n\
             }\n",
        );
        let model = model_of(&[order, repo.clone()]);
        let labels = |caret: usize| -> Vec<String> {
            completions(&model, "/p/R.java", &repo, caret).into_iter().map(|c| c.label).collect()
        };
        // A table named by the mapping, completed in a one-line native query…
        assert_eq!(labels(repo.find("from ord").unwrap() + "from ord".len()), ["order"]);
        // …and its columns after an alias, inside a text block.
        let caret = repo.find("where o.").unwrap() + "where o.".len();
        assert_eq!(labels(caret), ["id", "total"]);
    }

    #[test]
    fn a_query_is_coloured_and_says_which_language_it_is() {
        let repo = src("interface R extends JpaRepository<Order, Long> {\n  @Query(\"select o from Order o\") Object a();\n  @Query(value = \"select * from ORDINI\", nativeQuery = true) Object b();\n}\n");
        let hs = highlights(&JpaModel::default(), "/p/R.java", &repo);
        assert!(hs.iter().any(|h| h.kind == "jpa.query"));
        assert!(hs.iter().any(|h| h.kind == "jpa.query.native"));
        // The tokens inside are the editor's to cut; the backend states only where and in what language.
        assert!(hs.iter().all(|h| h.kind.starts_with("jpa.query") && !h.kind.ends_with("keyword")));
    }

    #[test]
    fn hover_on_a_derived_name_says_what_it_asks_for() {
        let repo = src("interface R extends JpaRepository<Order, Long> {\n  Object findByTotalGreaterThan(int t);\n}\n");
        let m = model_of(&[src(ORDER), repo.clone()]);
        let at = repo.find("findByTotalGreaterThan").unwrap() + 3;
        let h = hover(&m, "/p/R.java", &repo, at).unwrap();
        assert_eq!(h.signature, "find where total greater than");
        assert!(h.doc.contains("1 bound argument"));
    }

    #[test]
    fn the_gutter_links_an_entity_to_the_repositories_that_manage_it() {
        let order = src(ORDER);
        let repo = src("interface R extends JpaRepository<Order, Long> {}\n");
        let m = model_of(&[order.clone(), repo]);
        let marks = gutter(&m, "/p/Order.java", &order);
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].kind, "entity");
        assert_eq!(marks[0].targets[0].label, "R");
    }
}
