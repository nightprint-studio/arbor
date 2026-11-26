use super::*;
use crate::model::Entity;

fn model() -> JpaModel {
    JpaModel {
        entities: vec![Entity {
            fqcn: "p.Order".into(),
            simple: "Order".into(),
            entity_name: "Order".into(),
            kind: "entity".into(),
            ..Entity::default()
        }],
        ..JpaModel::default()
    }
}

/// A repository with one `@Query` whose text is `query` (written as a Java string literal).
fn repo(literal: &str) -> String {
    format!(
        "package p;\nimport org.springframework.data.jpa.repository.*;\nimport java.util.*;\ninterface R extends JpaRepository<Order, Long> {{\n    @Query({literal})\n    List<Object> m();\n}}\n"
    )
}

fn codes(literal: &str) -> Vec<String> {
    check(&model(), &repo(literal)).into_iter().map(|d| d.code.to_string()).collect()
}

fn apply(source: &str, fix: &crate::mapping_fix::Fix) -> String {
    let mut edits: Vec<_> = fix.edits.iter().collect();
    edits.sort_by(|a, b| b.start.cmp(&a.start));
    let mut out = source.to_string();
    for e in edits {
        out.replace_range(e.start..e.end, &e.text);
    }
    out
}

#[test]
fn a_comma_left_by_commented_out_columns_is_an_error_with_a_fix_that_removes_it() {
    let literal = "\"\"\"\n        select g.id as a,\n               g.name as username,\n               -- null as phase\n        from T g\n        \"\"\"";
    let source = repo(literal);
    let found = check(&model(), &source);
    // Two things are wrong: the comma left behind, and the `--` comment, which HQL does not have.
    assert_eq!(found.iter().map(|d| d.code.to_string()).collect::<Vec<_>>(), ["jpa.query-stray-comma", "jpa.hql-line-comment"], "{found:?}");
    let fixes = fixes(&model(), &source);
    assert_eq!(fixes.len(), 2);
    let fixed = apply(&source, &fixes[0].fix);
    assert!(fixed.contains("g.name as username\n"), "{fixed}");
    assert_eq!(codes(literal).len(), 2);
    assert_eq!(check(&model(), &fixed).iter().map(|d| d.code.to_string()).collect::<Vec<_>>(), ["jpa.hql-line-comment"]);
}

#[test]
fn parentheses_and_strings_that_never_close_are_errors() {
    assert_eq!(codes("\"select o from Order o where (o.a = 1\""), ["jpa.query-unbalanced"]);
    assert_eq!(codes("\"select o from Order o where o.a = 1)\""), ["jpa.query-unbalanced"]);
    assert_eq!(codes("\"select o from Order o where o.a = 'x\""), ["jpa.query-unterminated-string"]);
    assert!(codes("\"select o from Order o where (o.a = 1 and (o.b = 2))\"").is_empty());
    // Parentheses inside a string or a comment are not parentheses.
    assert!(codes("\"select o from Order o where o.a = ')' -- (\", nativeQuery = true").is_empty());
}

#[test]
fn a_piece_of_a_concatenated_query_is_not_a_whole_query() {
    assert!(codes("\"select o from Order o where (\" + \"o.a = 1)\"").is_empty());
}

#[test]
fn named_and_positional_parameters_do_not_mix_and_positions_do_not_skip() {
    assert_eq!(codes("\"select o from Order o where o.a = :a and o.b = ?1\""), ["jpa.query-mixed-params"]);
    assert_eq!(codes("\"select o from Order o where o.a = ?1 and o.b = ?3\""), ["jpa.query-positional-gap"]);
    assert!(codes("\"select o from Order o where o.a = ?1 and o.b = ?2 and o.c = ?1\"").is_empty());
    assert!(codes("\"select o from Order o where o.a = ':a' and o.b = :b\"").is_empty());
}

#[test]
fn an_entity_in_the_wrong_case_is_an_error_with_the_right_name_as_the_fix() {
    let source = repo("\"select o from order o where o.a = 1\"");
    let found = check(&model(), &source);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code.as_str(), "jpa.unknown-entity-case");
    let fixes = fixes(&model(), &source);
    assert!(apply(&source, &fixes[0].fix).contains("from Order o"));
    // A name no entity answers to is not judged — it may live in a jar; a path is not an entity.
    assert!(codes("\"select o from Mystery o\"").is_empty());
    assert!(codes("\"select i from Order o join o.items i\"").is_empty());
    // Native SQL names tables, in whatever case the database likes.
    assert!(codes("\"select * from orders\", nativeQuery = true").is_empty());
}

#[test]
fn a_native_query_the_sql_grammar_cannot_read_is_a_warning_and_a_jpql_one_is_never_asked() {
    assert_eq!(codes("\"select a from where b = 1\", nativeQuery = true"), ["jpa.native-syntax"]);
    // What the lexical checks already said is not said twice.
    assert_eq!(codes("\"select a, from orders\", nativeQuery = true"), ["jpa.query-stray-comma"]);
    // JPQL is not SQL: `join fetch` and `new Dto(…)` would be errors to a SQL grammar.
    assert!(codes("\"select new p.Dto(o.id) from Order o join fetch o.items i where o.id = :id\"").is_empty());
    // Placeholders — named, positional, SpEL — are not syntax.
    assert!(codes("\"select * from orders where a = :a and b = :#{#f.b}\", nativeQuery = true").is_empty());
}

#[test]
fn an_aggregate_beside_a_plain_column_needs_a_group_by() {
    assert_eq!(codes("\"select o.status, count(o) from Order o\""), ["jpa.query-missing-group-by"]);
    assert!(codes("\"select o.status, count(o) from Order o group by o.status\"").is_empty());
    assert!(codes("\"select count(o), sum(o.total) from Order o\"").is_empty());
    assert!(codes("\"select o.status from Order o\"").is_empty());
    assert!(codes("\"select o.status, count(o) over (partition by o.status) from Order o\"").is_empty());
    assert!(codes("\"select new p.Dto(o.status, count(o)) from Order o group by o.status\"").is_empty());
    // Literals and calls are not plain columns.
    assert!(codes("\"select 1, count(o) from Order o\"").is_empty());
}

fn model_with_named(names: &[&str]) -> JpaModel {
    let mut m = model();
    m.named_queries = names.iter().map(|n| crate::model::NamedQuery { name: (*n).into(), ..crate::model::NamedQuery::default() }).collect();
    m
}

#[test]
fn a_named_query_nobody_defines_is_an_error_with_the_nearest_name_as_the_fix() {
    let m = model_with_named(&["Order.findOpen", "Order.findAll"]);
    // JPA's call, Hibernate's call, and a name that is not a literal (not read at all).
    let source = "class D { void go() { em.createNamedQuery(\"Order.findOpne\"); session.getNamedQuery(\"Order.findOpen\"); em.createNamedQuery(NAME); } }";
    let found = check(&m, source);
    assert_eq!(found.iter().map(|d| d.code.to_string()).collect::<Vec<_>>(), ["jpa.unknown-named-query"], "{found:?}");
    assert!(found[0].message.contains("Did you mean `Order.findOpen`?"), "{}", found[0].message);
    let fixes = fixes(&m, source);
    assert_eq!(fixes.len(), 1);
    let fixed = apply(source, &fixes[0].fix);
    assert!(fixed.contains("createNamedQuery(\"Order.findOpen\")") && check(&m, &fixed).is_empty(), "{fixed}");
}

#[test]
fn a_name_far_from_every_definition_gets_no_suggestion_and_a_query_attribute_is_judged_too() {
    let m = model_with_named(&["Order.findOpen"]);
    let source = repo("\"select 1\", name = \"Totally.different\"");
    let found = check(&m, &source);
    let named: Vec<_> = found.iter().filter(|d| d.code.as_str() == "jpa.unknown-named-query").collect();
    assert_eq!(named.len(), 1, "{found:?}");
    assert!(!named[0].message.contains("Did you mean"));
    assert!(fixes(&m, &source).iter().all(|f| !f.fix.label.starts_with("Change to")));
}

#[test]
fn a_project_with_no_named_queries_at_all_still_says_so() {
    let found = check(&model(), "class D { void go() { session.getNamedQuery(\"x\"); } }");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code.as_str(), "jpa.unknown-named-query");
}

#[test]
fn a_double_dash_comment_in_hql_is_an_error_with_the_comment_removed_as_the_fix() {
    // The user's query: a `--` line comment inside `select new …(…)`, which Hibernate reads as two minus
    // signs and then fails on the word after it — "missing ')' at 'ed'".
    let literal = "\"\"\"\n        select new p.dto.Row(\n            g.a,\n            NULL,\n\n            -- Campi tecnici ed economici non usati qui\n            NULL\n        ) from T g\n        \"\"\"";
    let source = repo(literal);
    let found = check(&model(), &source);
    let comment: Vec<_> = found.iter().filter(|d| d.code.as_str() == "jpa.hql-line-comment").collect();
    assert_eq!(comment.len(), 1, "{found:?}");
    assert_eq!(&source[comment[0].start..comment[0].end], "-- Campi tecnici ed economici non usati qui");
    assert_eq!(comment[0].severity.as_str(), "error");
    let fix = fixes(&model(), &source).into_iter().find(|f| f.fix.label == "Remove the comment").expect("a fix");
    let fixed = apply(&source, &fix.fix);
    assert!(!fixed.contains("--") && fixed.contains("NULL,\n\n            NULL\n"), "{fixed}");
    assert!(check(&model(), &fixed).iter().all(|d| d.code.as_str() != "jpa.hql-line-comment"));
}

#[test]
fn a_comment_after_code_takes_only_itself_and_dashes_in_a_string_or_a_native_query_are_fine() {
    let source = repo("\"\"\"\n        select g.a, -- the id\n               g.b\n        from T g\n        \"\"\"");
    let fix = fixes(&model(), &source).into_iter().find(|f| f.fix.label == "Remove the comment").expect("a fix");
    let fixed = apply(&source, &fix.fix);
    assert!(fixed.contains("select g.a,\n               g.b"), "{fixed}");
    // A string literal's dashes, and a native query's comments (SQL has them).
    assert!(codes("\"select o from Order o where o.a = '--' and o.b = 1\"").is_empty());
    assert!(codes("\"select * from orders -- all of them\", nativeQuery = true").is_empty());
    // The one-line form ends the comment at the `\n` escape.
    let one_line = codes("\"select o from Order o -- x\\n where o.a = 1\"");
    assert_eq!(one_line, ["jpa.hql-line-comment"]);
}
