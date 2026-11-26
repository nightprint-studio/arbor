use super::*;
use crate::model::{EntityField, Projection, ProjectionGetter, QueryDef, RepoMethod};

fn lega() -> Entity {
    let f = |name: &str, ty: &str| EntityField { name: name.into(), type_text: ty.into(), ..EntityField::default() };
    Entity {
        fqcn: "com.acme.Lega".into(),
        simple: "Lega".into(),
        entity_name: "Lega".into(),
        table: "lega".into(),
        kind: "entity".into(),
        fields: vec![f("id", "long"), f("codiUvalente", "String"), f("createdAt", "java.time.LocalDateTime")],
        ..Entity::default()
    }
}

fn base() -> Projection {
    let g = |p: &str, t: &str| ProjectionGetter { method: getter(p), property: p.into(), type_text: t.into(), ..ProjectionGetter::default() };
    Projection { simple: "Auditable".into(), fqcn: "com.acme.Auditable".into(), kind: "interface".into(), getters: vec![g("id", "Long")], ..Projection::default() }
}

fn model() -> JpaModel {
    JpaModel { entities: vec![lega()], projections: vec![base()], ..JpaModel::default() }
}

fn col(source: &str, name: &str, ty: &str) -> PlanProperty {
    PlanProperty { source: source.into(), name: name.into(), type_text: ty.into(), column: name.into(), column_type: ty.into(), include: true, ..PlanProperty::default() }
}

fn spec(shape: Shape, props: Vec<PlanProperty>, query: Option<&str>, native: bool) -> PlanSpec {
    PlanSpec {
        name: "LegaRow".into(),
        shape,
        properties: props,
        rewrite_aliases: true,
        query: query.map(|q| PlanQuery { text: q.into(), native, ..PlanQuery::default() }),
        ..PlanSpec::default()
    }
}

fn run(spec: &PlanSpec) -> Plan {
    plan(&model(), &lega(), spec, None, "/p/src/main/java")
}

#[test]
fn an_interface_is_a_file_with_the_imports_its_getters_need() {
    let s = spec(
        Shape::Interface,
        vec![col("x.id", "id", "Long"), col("x.created_at", "createdAt", "java.time.LocalDateTime")],
        Some("select x.id, x.created_at as createdAt from lega x"),
        true,
    );
    let p = run(&s);
    assert!(!p.blocked, "{:?}", p.checks);
    assert_eq!(p.files.len(), 1);
    assert_eq!(p.files[0].path, "/p/src/main/java/com/acme/LegaRow.java");
    let c = &p.files[0].content;
    assert!(c.contains("import java.time.LocalDateTime;"), "{c}");
    assert!(c.contains("public interface LegaRow {") && c.contains("Long getId();") && c.contains("LocalDateTime getCreatedAt();"), "{c}");
    assert!(p.summary.contains("Creates LegaRow.java"));
}

#[test]
fn a_record_over_a_native_query_gets_the_interface_spring_can_build() {
    let s = spec(
        Shape::Record,
        vec![col("x.id", "id", "Long"), col("x.codiuvalente", "code", "String")],
        Some("select x.id, x.codiuvalente as code from lega x"),
        true,
    );
    let p = run(&s);
    assert_eq!(
        p.files.iter().map(|f| f.path.rsplit('/').next().unwrap()).collect::<Vec<_>>(),
        ["LegaRow.java", "LegaRowProjection.java"]
    );
    assert!(p.java.contains("public record LegaRow(Long id, String code)"), "{}", p.java);
    assert!(p.java.contains("public static LegaRow from(LegaRowProjection p)"), "{}", p.java);
    assert!(p.java.contains("return new LegaRow(p.getId(), p.getCode());"), "{}", p.java);
    assert!(p.java.contains("interface LegaRowProjection"), "{}", p.java);
    assert!(p.checks.iter().any(|c| c.message.contains("cannot build a class from a native result")));
}

#[test]
fn a_class_is_plain_or_lombok_as_asked() {
    let mut s = spec(Shape::Class, vec![col("l.id", "id", "Long")], Some("select l.id from Lega l"), false);
    let plain = run(&s).java;
    assert!(
        plain.contains("private final Long id;") && plain.contains("public LegaRow(Long id)") && plain.contains("public Long getId() { return id; }"),
        "{plain}"
    );
    s.lombok = Lombok::Value;
    let value = run(&s);
    assert!(
        value.java.contains("@Value\npublic class LegaRow") && value.java.contains("import lombok.Value;") && !value.java.contains("getId"),
        "{}",
        value.java
    );
    s.lombok = Lombok::GetSet;
    let gs = run(&s).java;
    assert!(gs.contains("@Getter") && gs.contains("@AllArgsConstructor") && !gs.contains("public LegaRow("), "{gs}");
}

#[test]
fn extending_a_projection_brings_its_getters_and_bridges_a_record() {
    let mut s = spec(
        Shape::Interface,
        vec![col("x.id", "id", "Long"), col("x.code", "code", "String")],
        Some("select x.id, x.code from lega x"),
        true,
    );
    s.extends = vec!["Auditable".into()];
    let p = run(&s);
    assert!(p.java.contains("interface LegaRow extends Auditable"), "{}", p.java);
    assert!(!p.java.contains("Long getId()"), "a getter the parent declares is not written again: {}", p.java);
    assert!(p.checks.iter().any(|c| c.level == "info" && c.message.contains("already declared by Auditable")));
    s.shape = Shape::Record;
    let r = run(&s).java;
    assert!(r.contains("record LegaRow(Long id, String code) implements Auditable"), "{r}");
    assert!(r.contains("@Override") && r.contains("public Long getId() { return id; }"), "{r}");
}

#[test]
fn a_property_that_disagrees_with_a_parent_is_an_error() {
    let mut s = spec(Shape::Interface, vec![col("x.id", "id", "String")], Some("select x.id from lega x"), true);
    s.extends = vec!["Auditable".into()];
    let p = run(&s);
    assert!(p.blocked && p.checks.iter().any(|c| c.level == "error" && c.message.contains("`id`")), "{:?}", p.checks);
}

#[test]
fn a_dto_with_from_is_written_beside_the_interface() {
    let mut s = spec(
        Shape::Interface,
        vec![col("x.id", "id", "Long"), col("x.code", "code", "String")],
        Some("select x.id, x.code from lega x"),
        true,
    );
    s.dto = true;
    let p = run(&s);
    assert_eq!(p.files.len(), 2);
    assert!(p.java.contains("public record LegaRowDto(Long id, String code)"), "{}", p.java);
    assert!(
        p.java.contains("public static LegaRowDto from(LegaRow p)") && p.java.contains("return new LegaRowDto(p.getId(), p.getCode());"),
        "{}",
        p.java
    );
    assert!(p.summary.contains("LegaRowDto.java"), "{}", p.summary);
}

#[test]
fn nested_writes_one_insertion_with_the_types_qualified() {
    let repo = Repository { fqcn: "com.acme.LegaRepository".into(), simple: "LegaRepository".into(), file: "/p/LegaRepository.java".into(), ..Repository::default() };
    let text = "package com.acme;\n\npublic interface LegaRepository {\n}\n";
    let mut s = spec(
        Shape::Interface,
        vec![col("x.created_at", "createdAt", "java.time.LocalDateTime")],
        Some("select x.created_at as createdAt from lega x"),
        true,
    );
    s.nested = true;
    let p = plan(&model(), &lega(), &s, Some((&repo, text)), "/p/src/main/java");
    assert!(p.files.is_empty());
    let ins = p.insertion.expect("an insertion");
    assert_eq!(ins.file, "/p/LegaRepository.java");
    assert!(ins.text.contains("    interface LegaRow {") && ins.text.contains("java.time.LocalDateTime getCreatedAt();"), "{}", ins.text);
    assert!(p.summary.contains("Adds LegaRow to LegaRepository"), "{}", p.summary);
}

#[test]
fn a_renamed_column_is_respelled_in_the_query_and_in_the_file() {
    let src = "package com.acme;\nimport org.springframework.data.jpa.repository.Query;\npublic interface LegaRepository {\n  @Query(\"select l.id as ident, l.codiUvalente from Lega l\")\n  java.util.List<Object[]> rows();\n}\n";
    let text = "select l.id as ident, l.codiUvalente from Lega l";
    let start = src.find(text).unwrap();
    let repo = Repository {
        fqcn: "com.acme.LegaRepository".into(),
        simple: "LegaRepository".into(),
        file: "/p/LegaRepository.java".into(),
        methods: vec![RepoMethod {
            name: "rows".into(),
            query: Some(QueryDef { text: text.into(), start, end: start + text.len(), ..QueryDef::default() }),
            ..RepoMethod::default()
        }],
        ..Repository::default()
    };
    let mut id = col("l.id", "id", "Long");
    id.column = "ident".into();
    let mut s = spec(Shape::Interface, vec![id, col("l.codiUvalente", "codiUvalente", "String")], Some(text), false);
    s.query.as_mut().unwrap().repository = repo.fqcn.clone();
    s.query.as_mut().unwrap().method = "rows".into();
    let p = plan(&model(), &lega(), &s, Some((&repo, src)), "/p");
    assert_eq!(p.query, "select l.id as id, l.codiUvalente from Lega l", "{}", p.query);
    assert_eq!(p.edits.len(), 1, "{:?}", p.edits);
    let e = &p.edits[0];
    assert_eq!((&src[e.start..e.end], e.text.as_str()), ("ident", "id"));
    // Without the rewrite the getter would read nothing: the projection becomes open instead, and says so.
    s.rewrite_aliases = false;
    let open = plan(&model(), &lega(), &s, Some((&repo, src)), "/p");
    assert!(open.edits.is_empty() && open.java.contains("@Value(\"#{target.ident}\")"), "{}", open.java);
    assert!(open.checks.iter().any(|c| c.level == "warning" && c.message.contains("open")));
}

#[test]
fn a_native_alias_with_capitals_is_quoted_so_the_database_keeps_it() {
    let prop = PlanProperty { column: "createdat".into(), ..col("x.created_at", "createdAt", "String") };
    let s = spec(Shape::Interface, vec![prop], Some("select x.created_at as createdat from lega x"), true);
    let p = run(&s);
    assert_eq!(p.query, "select x.created_at as \"createdAt\" from lega x", "{}", p.query);
}

#[test]
fn entity_paths_nest_in_an_interface_and_flatten_in_a_record() {
    let prop = |path: &str, name: &str, ty: &str| PlanProperty {
        source: path.into(),
        path: path.into(),
        name: name.into(),
        type_text: ty.into(),
        include: true,
        ..PlanProperty::default()
    };
    let props = vec![prop("id", "id", "Long"), prop("customer.name", "customerName", "String")];
    let p = run(&spec(Shape::Interface, props.clone(), None, false));
    assert!(
        p.java.contains("CustomerInfo getCustomer();") && p.java.contains("interface CustomerInfo {") && p.java.contains("String getName();"),
        "{}",
        p.java
    );
    assert!(p.query.contains("select l.id, l.customer"), "{}", p.query);
    let r = run(&spec(Shape::Record, props, None, false));
    assert!(r.java.contains("record LegaRow(Long id, String customerName)"), "{}", r.java);
    assert!(r.query.contains("select new com.acme.LegaRow("), "{}", r.query);
}

#[test]
fn checks_name_what_is_wrong() {
    let mut s = spec(
        Shape::Interface,
        vec![col("x.id", "id", "Object"), col("x.id2", "id", "Long")],
        Some("select x.id, x.id2 from lega x"),
        true,
    );
    s.name = "Lega".into();
    let p = run(&s);
    let errors: Vec<&str> = p.checks.iter().filter(|c| c.level == "error").map(|c| c.message.as_str()).collect();
    assert!(errors.iter().any(|m| m.contains("`Lega` already exists")), "{errors:?}");
    assert!(errors.iter().any(|m| m.contains("two properties are called `id`")), "{errors:?}");
    assert!(p.checks.iter().any(|c| c.level == "warning" && c.message.contains("has no type")));
    s.name = "class".into();
    assert!(run(&s).checks.iter().any(|c| c.message.contains("not a name a Java type can have")));
    let mut empty = spec(Shape::Interface, vec![], None, false);
    empty.name = "X".into();
    let e = run(&empty);
    assert!(e.blocked && e.checks.iter().any(|c| c.message.contains("no properties")));
}

#[test]
fn a_type_that_does_not_fit_the_column_is_a_warning() {
    let mut p1 = col("x.id", "id", "String");
    p1.column_type = "Long".into();
    let p = run(&spec(Shape::Interface, vec![p1], Some("select x.id from lega x"), true));
    assert!(p.checks.iter().any(|c| c.level == "warning" && c.message.contains("text read as a number")), "{:?}", p.checks);
    // A wider number behind a narrower getter is converted by Spring and is left alone.
    let mut ok = col("x.id", "id", "Long");
    ok.column_type = "java.math.BigDecimal".into();
    let p = run(&spec(Shape::Interface, vec![ok], Some("select x.id from lega x"), true));
    assert!(!p.checks.iter().any(|c| c.level == "warning"), "{:?}", p.checks);
}
