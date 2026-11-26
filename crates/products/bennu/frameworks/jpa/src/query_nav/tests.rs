use super::*;

fn field(name: &str, ty: &str, offset: usize) -> EntityField {
    EntityField { name: name.into(), type_text: ty.into(), offset, ..EntityField::default() }
}

fn model() -> JpaModel {
    let customer_ref = EntityField { relation: "ManyToOne".into(), target: "Customer".into(), owns_column: true, ..field("customer", "Customer", 310) };
    let order = Entity {
        fqcn: "p.Order".into(),
        simple: "Order".into(),
        entity_name: "Order".into(),
        kind: "entity".into(),
        table: "ORDERS".into(),
        extends: "Base".into(),
        file: "/p/Order.java".into(),
        offset: 40,
        fields: vec![
            field("total", "BigDecimal", 300),
            EntityField { column: "TOTAL_AMOUNT".into(), ..field("amount", "BigDecimal", 305) },
            customer_ref,
        ],
        ..Entity::default()
    };
    let customer = Entity {
        fqcn: "p.Customer".into(),
        simple: "Customer".into(),
        entity_name: "Customer".into(),
        kind: "entity".into(),
        file: "/p/Customer.java".into(),
        offset: 30,
        fields: vec![field("name", "String", 200)],
        ..Entity::default()
    };
    let base = Entity {
        fqcn: "p.Base".into(),
        simple: "Base".into(),
        entity_name: "Base".into(),
        kind: "mapped-superclass".into(),
        file: "/p/Base.java".into(),
        offset: 20,
        fields: vec![field("id", "Long", 120)],
        ..Entity::default()
    };
    JpaModel { entities: vec![order, customer, base], ..JpaModel::default() }
}

const AT: usize = 1000;

fn query(text: &str, native: bool) -> QueryDef {
    QueryDef { text: text.into(), start: AT, end: AT + text.len(), native, ..QueryDef::default() }
}

/// Where a go-to from the first occurrence of `needle` (one character into it) lands.
fn from(q: &str, native: bool, needle: &str) -> Option<ExtTarget> {
    let at = AT + q.find(needle).expect("needle") + 1;
    target(&model(), &query(q, native), at)
}

#[test]
fn a_field_goes_to_its_line_and_an_alias_or_entity_to_the_class() {
    let q = "select o.total from Order o where o.customer.name = :n";
    let t = from(q, false, "total").expect("a target");
    assert_eq!((t.file.as_str(), t.offset, t.label.as_str()), ("/p/Order.java", 300, "Order.total"));
    // A relation's field, and a field past it, in the class it reaches.
    let t = from(q, false, "customer").expect("customer");
    assert_eq!((t.file.as_str(), t.offset), ("/p/Order.java", 310));
    assert!(t.detail.contains("ManyToOne"), "{}", t.detail);
    let t = from(q, false, "name").expect("name");
    assert_eq!((t.file.as_str(), t.offset, t.label.as_str()), ("/p/Customer.java", 200, "Customer.name"));
    // The alias and the entity written by name are the class.
    assert_eq!(from(q, false, "o.total").expect("alias").offset, 40);
    let t = from(q, false, "Order o").expect("entity");
    assert_eq!((t.file.as_str(), t.offset), ("/p/Order.java", 40));
}

#[test]
fn a_field_of_a_mapped_superclass_goes_to_the_superclass() {
    let t = from("select o.id from Order o", false, "id").expect("id");
    assert_eq!((t.file.as_str(), t.offset, t.label.as_str()), ("/p/Base.java", 120, "Base.id"));
}

#[test]
fn a_word_the_model_does_not_know_goes_nowhere_here() {
    assert!(from("select o.nope from Order o", false, "nope").is_none());
    assert!(from("select o.total from Order o where o.total > 1", false, "where").is_none());
    // Outside the query's text.
    assert!(target(&model(), &query("select o from Order o", false), AT + 500).is_none());
}

#[test]
fn a_native_column_goes_to_the_field_that_owns_it_and_a_table_or_alias_to_the_entity() {
    let q = "select o.TOTAL_AMOUNT, o.TOTAL, ID from ORDERS o";
    // An explicit `@Column` name, and the derived one (`total` → `TOTAL`), case-insensitively.
    assert_eq!(from(q, true, "TOTAL_AMOUNT").expect("amount").offset, 305);
    assert_eq!(from("select o.total from ORDERS o", true, "total").expect("derived").offset, 300);
    // A bare column of a table the query reads, from the mapped superclass.
    let t = from(q, true, "ID").expect("id");
    assert_eq!((t.file.as_str(), t.offset), ("/p/Base.java", 120));
    // The table and its alias are the entity; a column the entity does not have is nothing.
    assert_eq!(from(q, true, "ORDERS").expect("table").offset, 40);
    assert_eq!(from(q, true, "o.TOTAL").expect("alias").offset, 40);
    assert!(from("select o.MISSING from ORDERS o", true, "MISSING").is_none());
}

#[test]
fn the_word_around_the_caret_is_read_whole() {
    let (segments, caret) = dotted_word("a.bc.def", 5).expect("a word");
    assert_eq!(segments, [(0, 1), (2, 4), (5, 8)]);
    assert_eq!(caret, 2);
    assert!(dotted_word("a + b", 2).is_none(), "the caret is on a space");
}

fn spans_of(q: &str, native: bool, owner: &str, field: &str) -> Vec<String> {
    field_spans(&model(), &query(q, native), owner, field)
        .into_iter()
        .map(|(s, e)| q[s - AT..e - AT].to_string())
        .collect()
}

#[test]
fn a_renamed_field_is_found_wherever_the_query_writes_it() {
    let q = "select o.total, o.customer.name from Order o where o.total > 1 and o.customer.name = :n order by o.total";
    assert_eq!(spans_of(q, false, "p.Order", "total").len(), 3);
    // Only that entity's field: `name` is Customer's.
    assert!(spans_of(q, false, "p.Order", "name").is_empty());
    assert_eq!(spans_of(q, false, "p.Customer", "name").len(), 2);
    // Through a relation, and the relation itself.
    assert_eq!(spans_of(q, false, "p.Order", "customer").len(), 2);
}

#[test]
fn a_field_of_a_mapped_superclass_is_found_through_the_entity_that_inherits_it() {
    let q = "select o.id from Order o where o.id = :id";
    assert_eq!(spans_of(q, false, "p.Base", "id").len(), 2);
    assert!(spans_of(q, false, "p.Order", "id").is_empty());
}

#[test]
fn a_word_in_a_string_a_parameter_a_native_query_or_a_foreign_alias_is_left_alone() {
    assert!(spans_of("select o from Order o where o.customer.name = 'o.total'", false, "p.Order", "total").is_empty());
    assert!(spans_of("select o from Order o where o.total = :total", false, "p.Order", "total").len() == 1);
    assert!(spans_of("select o.total from ORDERS o", true, "p.Order", "total").is_empty());
    assert!(spans_of("select x.total from Unknown x", false, "p.Order", "total").is_empty());
}

#[test]
fn the_entity_name_written_as_the_head_counts_as_the_path_start() {
    assert_eq!(spans_of("select Order.total from Order", false, "p.Order", "total").len(), 1);
}
