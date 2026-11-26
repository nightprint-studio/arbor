use super::*;
use crate::model::{Projection, ProjectionGetter};

fn getter(property: &str, ty: &str) -> Getter {
    Getter { property: property.into(), type_text: ty.into(), method: format!("get{}", capitalize(property)) }
}

fn row(fqcn: &str, getters: &[(&str, &str)]) -> LinkSource {
    LinkSource { fqcn: fqcn.into(), getters: getters.iter().map(|(p, t)| getter(p, t)).collect() }
}

fn apply(source: &str, w: &LinkWrite) -> String {
    let mut edits: Vec<_> = w.edits.iter().collect();
    edits.sort_by(|a, b| b.start.cmp(&a.start));
    let mut out = source.to_string();
    for e in edits {
        out.replace_range(e.start..e.end, &e.text);
    }
    out
}

const RECORD: &str = "package app.dto;\n\npublic record OrderDto(Long id, String name) {\n}\n";

#[test]
fn a_record_is_built_through_its_canonical_constructor_and_the_row_is_imported() {
    let src = row("app.repo.OrderRow", &[("id", "Long"), ("name", "String"), ("extra", "int")]);
    let w = write_link("OrderDto.java", RECORD, "OrderDto", &src, "from");
    assert!(!w.blocked(), "{:?}", w.problems);
    let out = apply(RECORD, &w);
    assert!(out.contains("import app.repo.OrderRow;"), "{out}");
    assert!(out.contains("public static OrderDto from(OrderRow row) {"), "{out}");
    assert!(out.contains("return new OrderDto(row.getId(), row.getName());"), "{out}");
    // What the row has and the DTO does not is said, not silently dropped.
    assert!(w.problems.iter().any(|p| p.level == "info" && p.message.contains("extra")), "{:?}", w.problems);
    // And the new text parses back as a DTO that is linked already.
    let again = write_link("OrderDto.java", &out, "OrderDto", &src, "from");
    assert!(again.blocked() && again.problems.iter().any(|p| p.message.contains("already has from")), "{:?}", again.problems);
}

#[test]
fn a_row_of_the_same_package_needs_no_import_and_a_nested_one_is_written_through_its_owner() {
    let same = write_link("OrderDto.java", RECORD, "OrderDto", &row("app.dto.OrderRow", &[("id", "Long"), ("name", "String")]), "from");
    assert!(!apply(RECORD, &same).contains("import"), "{:?}", same.edits);
    let nested = write_link("OrderDto.java", RECORD, "OrderDto", &row("app.repo.OrderRepository.Row", &[("id", "Long"), ("name", "String")]), "from");
    let out = apply(RECORD, &nested);
    assert!(out.contains("import app.repo.OrderRepository;") && out.contains("from(OrderRepository.Row row)"), "{out}");
}

#[test]
fn a_class_is_built_by_the_widest_constructor_made_of_its_fields() {
    let class = "package p;\n\npublic class D {\n    private Long id;\n    private String name;\n\n    public D() {}\n    public D(Long id, String name) {\n        this.id = id;\n        this.name = name;\n    }\n}\n";
    let w = write_link("D.java", class, "D", &row("p.R", &[("id", "Long"), ("name", "String")]), "from");
    assert!(apply(class, &w).contains("return new D(row.getId(), row.getName());"), "{:?}", w.problems);
    // The parameter names are how a getter is matched: a constructor of other names is not guessed
    // at — with a no-arg constructor beside it the DTO falls back to its setters, which it has none of.
    let renamed = class.replace("D(Long id, String name)", "D(Long a, String b)");
    let w = write_link("D.java", &renamed, "D", &row("p.R", &[("id", "Long"), ("name", "String")]), "from");
    assert!(w.blocked(), "{:?}", w.problems);
}

#[test]
fn lombok_value_and_all_args_constructors_are_read_in_field_order() {
    let class = "package p;\n\n@Value\npublic class D {\n    Long id;\n    String name;\n}\n";
    let w = write_link("D.java", class, "D", &row("p.R", &[("name", "String"), ("id", "Long")]), "from");
    assert!(apply(class, &w).contains("new D(row.getId(), row.getName())"), "{:?}", w.problems);
}

#[test]
fn a_setter_class_is_filled_property_by_property_and_a_missing_setter_is_an_error() {
    let class = "package p;\n\npublic class D {\n    private Long id;\n    private String name;\n\n    public void setId(Long id) { this.id = id; }\n    public void setName(String name) { this.name = name; }\n}\n";
    let w = write_link("D.java", class, "D", &row("p.R", &[("id", "Long"), ("name", "String")]), "from");
    let out = apply(class, &w);
    assert!(out.contains("D dto = new D();") && out.contains("dto.setId(row.getId());") && out.contains("dto.setName(row.getName());"), "{out}");
    let no_setter = class.replace("    public void setName(String name) { this.name = name; }\n", "");
    let w = write_link("D.java", &no_setter, "D", &row("p.R", &[("id", "Long"), ("name", "String")]), "from");
    assert!(w.blocked() && w.problems.iter().any(|p| p.message.contains("no setter")), "{:?}", w.problems);
    // Lombok's @Data is a setter for every field.
    let data = "package p;\n\n@Data\npublic class D {\n    private Long id;\n}\n";
    let w = write_link("D.java", data, "D", &row("p.R", &[("id", "Long")]), "from");
    assert!(apply(data, &w).contains("dto.setId(row.getId());"), "{:?}", w.problems);
}

#[test]
fn what_cannot_be_written_for_certain_is_refused_with_the_reason() {
    let r = row("p.R", &[("id", "Long"), ("name", "String")]);
    // A field the row has no getter for, where the constructor needs it.
    let w = write_link("OrderDto.java", RECORD, "OrderDto", &row("p.R", &[("id", "Long")]), "from");
    assert!(w.blocked() && w.problems.iter().any(|p| p.message.contains("`name` has no source")), "{:?}", w.problems);
    // A type that does not fit.
    let w = write_link("OrderDto.java", RECORD, "OrderDto", &row("p.R", &[("id", "String"), ("name", "String")]), "from");
    assert!(w.blocked() && w.problems.iter().any(|p| p.message.contains("`id` is Long")), "{:?}", w.problems);
    // @Builder, and a @Data over final fields, are not guessed at.
    let builder = "package p;\n\n@Builder\npublic class D {\n    Long id;\n    String name;\n}\n";
    assert!(write_link("D.java", builder, "D", &r, "from").blocked());
    let data_final = "package p;\n\n@Data\npublic class D {\n    private final Long id;\n    private final String name;\n}\n";
    assert!(write_link("D.java", data_final, "D", &r, "from").blocked());
    // A one-line declaration has no brace of its own to write before.
    let one_line = "package p;\n\npublic record D(Long id, String name) { }\n";
    assert!(write_link("D.java", one_line, "D", &r, "from").blocked());
}

#[test]
fn a_boxed_value_into_a_primitive_is_a_warning_and_the_other_way_is_fine() {
    let prim = "package p;\n\npublic record D(int n) {\n}\n";
    let w = write_link("D.java", prim, "D", &row("p.R", &[("n", "Integer")]), "from");
    assert!(!w.blocked() && w.problems.iter().any(|p| p.level == "warning"), "{:?}", w.problems);
    let boxed = "package p;\n\npublic record D(Integer n) {\n}\n";
    let w = write_link("D.java", boxed, "D", &row("p.R", &[("n", "int")]), "from");
    assert!(!w.blocked() && !w.problems.iter().any(|p| p.level == "warning"), "{:?}", w.problems);
    // Qualified and unqualified spellings of one type are one type.
    let w = write_link("D.java", "package p;\n\npublic record D(java.util.List<String> l) {\n}\n", "D", &row("p.R", &[("l", "List<String>")]), "from");
    assert!(!w.blocked(), "{:?}", w.problems);
}

fn model_with(projections: Vec<Projection>) -> JpaModel {
    JpaModel { projections, ..JpaModel::default() }
}

fn projection(simple: &str, getters: &[(&str, &str)]) -> Projection {
    Projection {
        fqcn: format!("app.repo.{simple}"),
        simple: simple.into(),
        kind: "interface".into(),
        getters: getters
            .iter()
            .map(|(p, t)| ProjectionGetter { method: format!("get{}", capitalize(p)), property: (*p).into(), type_text: (*t).into(), ..ProjectionGetter::default() })
            .collect(),
        ..Projection::default()
    }
}

#[test]
fn alt_enter_on_a_dto_header_offers_the_projections_that_fit_closest_first() {
    let model = model_with(vec![
        projection("WideRow", &[("id", "Long"), ("name", "String"), ("a", "int"), ("b", "int")]),
        projection("OrderRow", &[("id", "Long"), ("name", "String")]),
        projection("Unrelated", &[("code", "String")]),
        projection("WrongType", &[("id", "String"), ("name", "String")]),
    ]);
    let at = RECORD.find("OrderDto").unwrap();
    let found = intentions(&model, "OrderDto.java", RECORD, at);
    let labels: Vec<_> = found.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels.len(), 2, "{labels:?}");
    assert!(labels[0].contains("OrderRow") && labels[1].contains("WideRow"), "{labels:?}");
    // Only on the header line, and never on an entity.
    assert!(intentions(&model, "OrderDto.java", RECORD, RECORD.len() - 2).is_empty());
    let mut entity_model = model.clone();
    entity_model.entities.push(crate::model::Entity { fqcn: "app.dto.OrderDto".into(), simple: "OrderDto".into(), ..crate::model::Entity::default() });
    assert!(intentions(&entity_model, "OrderDto.java", RECORD, at).is_empty());
}
