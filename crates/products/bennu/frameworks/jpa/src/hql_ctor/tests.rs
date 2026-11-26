use super::*;
use crate::model::{Ctor, Entity, EntityField};

fn field(name: &str, ty: &str) -> EntityField {
    EntityField { name: name.into(), type_text: ty.into(), ..EntityField::default() }
}

fn entity(simple: &str, fields: Vec<EntityField>) -> Entity {
    Entity {
        fqcn: format!("p.{simple}"),
        simple: simple.into(),
        entity_name: simple.into(),
        kind: "entity".into(),
        fields,
        ..Entity::default()
    }
}

fn dto(simple: &str, ctors: &[&[&str]], complete: bool) -> DtoClass {
    DtoClass {
        fqcn: format!("p.dto.{simple}"),
        simple: simple.into(),
        ctors: ctors.iter().map(|c| Ctor { params: c.iter().map(|s| s.to_string()).collect() }).collect(),
        complete,
        file: String::new(),
    }
}

fn model() -> JpaModel {
    let customer = EntityField { relation: "ManyToOne".into(), target: "Customer".into(), ..field("customer", "Customer") };
    JpaModel {
        entities: vec![
            entity(
                "Order",
                vec![field("id", "Long"), field("name", "String"), field("total", "java.math.BigDecimal"), field("paid", "boolean"), field("count", "int"), customer],
            ),
            entity("Customer", vec![field("name", "String")]),
        ],
        dtos: vec![
            dto("Row", &[&["Long", "String"]], true),
            dto("Wide", &[&["Long", "String"], &["Long", "String", "BigDecimal"]], true),
            dto("Flags", &[&["boolean", "int"]], true),
            dto("Part", &[&["Long"]], false),
            dto("Twin", &[&["Long", "String"], &["String", "Long"]], true),
        ],
        ..JpaModel::default()
    }
}

fn problems(q: &str) -> Vec<Problem> {
    check(&model(), q)
}

fn only(q: &str) -> Problem {
    let p = problems(q);
    assert_eq!(p.len(), 1, "{p:?}");
    p.into_iter().next().unwrap()
}

#[test]
fn arguments_that_fit_a_constructor_say_nothing() {
    assert!(problems("select new p.dto.Row(o.id, o.name) from Order o").is_empty());
    assert!(problems("select new Row(o.id, o.customer.name) from Order o").is_empty());
    assert!(problems("select new Row(o.id, o.name as label) from Order o").is_empty());
    assert!(problems("select new Wide(o.id, o.name, o.total) from Order o").is_empty());
    // A comment between the arguments is not an argument.
    assert!(problems("select new Row(\n  o.id,\n  -- the name\n  o.name\n) from Order o").is_empty());
}

#[test]
fn the_number_of_arguments_is_judged_against_every_constructor() {
    let p = only("select new Row(o.id) from Order o");
    assert_eq!(p.level, "error");
    assert!(p.message.contains("`Row` has no constructor taking 1 argument") && p.message.contains("takes 2"), "{}", p.message);
    let q = "select new Wide(o.id) from Order o";
    let p = only(q);
    assert!(p.message.contains("takes 2 or 3"), "{}", p.message);
    assert_eq!(&q[p.start..p.end], "Wide", "reported on the class name");
}

#[test]
fn an_incomplete_list_of_constructors_is_not_a_reason_to_say_one_is_missing() {
    assert!(problems("select new Part(o.id, o.name) from Order o").is_empty());
}

#[test]
fn a_type_that_does_not_fit_is_reported_on_the_argument() {
    let q = "select new Row(o.name, o.name) from Order o";
    let p = only(q);
    assert_eq!(p.level, "error");
    assert_eq!(&q[p.start..p.end], "o.name");
    assert!(p.message.starts_with("Argument 1") && p.message.contains("`String`") && p.message.contains("`Long`"), "{}", p.message);
    // A boolean where a number is wanted, and a string literal where a number is.
    assert_eq!(only("select new Row(true, o.name) from Order o").level, "error");
    assert_eq!(only("select new Row('x', o.name) from Order o").level, "error");
}

#[test]
fn between_two_numeric_types_it_is_a_warning_because_the_providers_rule_has_moved() {
    let p = only("select new Row(o.count, o.name) from Order o");
    assert_eq!(p.level, "warning");
    assert!(p.message.contains("`Integer`"), "{}", p.message);
}

#[test]
fn null_fits_a_reference_and_never_a_primitive() {
    assert!(problems("select new Row(null, null) from Order o").is_empty());
    let q = "select new Flags(null, o.count) from Order o";
    let p = only(q);
    assert_eq!(&q[p.start..p.end], "null");
    assert!(p.message.contains("`NULL`") && p.message.contains("primitive"), "{}", p.message);
}

#[test]
fn a_case_is_typed_by_what_its_branches_agree_on() {
    assert!(problems("select new Flags(case when o.id = 1 then true else false end, o.count) from Order o").is_empty());
    assert!(problems("select new Flags(CASE WHEN o.id = 1 THEN TRUE ELSE FALSE END AS paid, o.count) from Order o").is_empty());
    // A NULL branch does not change what the rest say.
    assert!(problems("select new Row(o.id, case when o.id = 1 then o.name else null end) from Order o").is_empty());
    let p = only("select new Row(case when o.id = 1 then true else false end, o.name) from Order o");
    assert!(p.message.contains("`Boolean`"), "{}", p.message);
    // Branches that disagree say nothing certain.
    assert!(problems("select new Row(case when o.id = 1 then o.name else o.total end, o.name) from Order o").is_empty());
}

#[test]
fn what_cannot_be_typed_is_not_judged() {
    // Arithmetic, an aggregate over a column, an entity: no verdict on the position.
    assert!(problems("select new Row(o.id + 1, o.name) from Order o").is_empty());
    assert!(problems("select new Row(sum(o.total), o.name) from Order o").is_empty());
    assert!(problems("select new Row(o.customer, o.name) from Order o").is_empty());
    assert!(problems("select new Row(o.nope, o.name) from Order o").is_empty());
    // `count(…)` is a Long, a string function a String.
    assert!(problems("select new Row(count(o.id), upper(o.name)) from Order o").is_empty());
    assert_eq!(only("select new Row(count(o.id), count(o.id)) from Order o").level, "error");
}

#[test]
fn with_two_constructors_of_one_size_it_is_reported_only_when_neither_fits() {
    assert!(problems("select new Twin(o.id, o.name) from Order o").is_empty());
    assert!(problems("select new Twin(o.name, o.id) from Order o").is_empty());
    let p = only("select new Twin(o.total, o.total) from Order o");
    assert!(p.message.contains("None of the constructors of `Twin`"), "{}", p.message);
}

#[test]
fn a_class_this_crate_has_not_read_is_left_alone() {
    assert!(problems("select new com.elsewhere.Thing(o.id) from Order o").is_empty());
    assert!(problems("select new map(o.id as a) from Order o").is_empty());
    // A simple name two classes share is not guessed between; a qualified one is exact.
    let mut m = model();
    m.dtos.push(DtoClass { fqcn: "q.dto.Row".into(), ..dto("Row", &[&["String"]], true) });
    assert!(check(&m, "select new Row(o.id) from Order o").is_empty());
    assert_eq!(check(&m, "select new q.dto.Row(o.id, o.name) from Order o").len(), 1);
}

#[test]
fn a_constructor_of_twenty_four_arguments_is_counted_whatever_they_are() {
    let args = (0..24).map(|i| if i % 3 == 0 { "null" } else { "o.id" }).collect::<Vec<_>>().join(",\n  ");
    let q = format!("select new Big(\n  {args}\n) from Order o");
    let mut m = model();
    let twenty_four: Vec<&str> = vec!["Object"; 24];
    m.dtos.push(dto("Big", &[&twenty_four], true));
    assert!(check(&m, &q).is_empty());
    let twenty_six: Vec<&str> = vec!["Object"; 26];
    let last = m.dtos.len() - 1;
    m.dtos[last] = dto("Big", &[&twenty_six], true);
    let p = check(&m, &q);
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].message.contains("taking 24 arguments") && p[0].message.contains("takes 26"), "{}", p[0].message);
}

#[test]
fn the_classes_a_query_instantiates_are_named() {
    assert_eq!(constructor_names("select new p.dto.Row(o.id), new Other(1) from Order o"), ["p.dto.Row", "Other"]);
    assert!(constructor_names("select o from Order o").is_empty());
}
