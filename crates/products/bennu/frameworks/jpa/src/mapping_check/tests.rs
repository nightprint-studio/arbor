use super::*;
use crate::scan::scan_java;

const IMPORTS: &str = "import jakarta.persistence.*; import org.springframework.data.jpa.repository.*; \
    import org.springframework.data.domain.*; import java.util.*; import java.time.*; import lombok.*;";

fn unit(path: &str, body: &str) -> JavaUnit {
    let text = format!("package p;{IMPORTS}\n{body}");
    JavaUnit { facts: scan_java(path, &text).expect("parses"), text }
}

/// The model of `files`, then the diagnostics for the first one.
fn run(files: &[&str]) -> Vec<(String, String)> {
    let units: Vec<JavaUnit> = files.iter().enumerate().map(|(i, b)| unit(&format!("/p/F{i}.java"), b)).collect();
    let model = JpaModel {
        entities: index::entities(&units),
        repositories: index::repositories(&units),
        converters: crate::converter::converters(&units),
        ..JpaModel::default()
    };
    check(&model, &units[0])
        .into_iter()
        .map(|d| (d.code.to_string(), d.message.to_string()))
        .collect()
}

fn codes(files: &[&str]) -> Vec<String> {
    run(files).into_iter().map(|(c, _)| c).collect()
}

const OK: &str = "@Entity class Order { @Id Long id; }";

#[test]
fn a_sound_entity_and_repository_say_nothing() {
    assert!(codes(&[OK, "interface R extends JpaRepository<Order, Long> { Page<Order> all(Pageable p); }"]).is_empty());
}

#[test]
fn an_entity_with_no_id_is_an_error_but_an_inherited_one_is_fine() {
    assert_eq!(codes(&["@Entity class Order { String name; }"]), ["jpa.no-id"]);
    assert!(codes(&["@Entity class Order extends Base { }", "@MappedSuperclass class Base { @Id Long id; }"]).is_empty());
    // The superclass is somewhere we cannot see: nothing is claimed.
    assert!(codes(&["@Entity class Order extends Elsewhere { }"]).is_empty());
    assert!(codes(&["@Entity class Order { @EmbeddedId OrderKey key; }"]).is_empty());
}

#[test]
fn a_record_cannot_be_an_entity() {
    assert_eq!(codes(&["@Entity record Order(Long id) { }"]), ["jpa.entity-kind"]);
}

#[test]
fn two_entities_with_one_name_are_both_refused_and_a_renamed_one_is_not() {
    let a = "@Entity class Order { @Id Long id; }";
    assert_eq!(codes(&[a, "@Entity class Other { @Id Long id; }"]), Vec::<String>::new());
    let b = "@Entity(name = \"Order\") class Other { @Id Long id; }";
    assert_eq!(codes(&[a, b]), ["jpa.duplicate-entity-name"]);
}

#[test]
fn the_constructor_hibernate_needs_must_exist_by_hand_or_by_lombok() {
    // A constructor with arguments switches the implicit one off.
    assert_eq!(codes(&["@Entity class Order { @Id Long id; Order(Long id) { this.id = id; } }"]), ["jpa.no-default-constructor"]);
    assert!(codes(&["@Entity class Order { @Id Long id; Order() {} Order(Long id) { this.id = id; } }"]).is_empty());
    assert!(codes(&["@Entity class Order { @Id Long id; protected Order() {} }"]).is_empty());
    assert!(codes(&["@Entity class Order { @Id Long id; }"]).is_empty(), "no constructor at all is the implicit no-arg one");
    // Lombok: all-args alone is the trap; with `@NoArgsConstructor` it is fine.
    assert_eq!(codes(&["@Entity @AllArgsConstructor class Order { @Id Long id; }"]), ["jpa.no-default-constructor"]);
    assert_eq!(codes(&["@Entity @Builder class Order { @Id Long id; }"]), ["jpa.no-default-constructor"]);
    assert!(codes(&["@Entity @NoArgsConstructor @AllArgsConstructor class Order { @Id Long id; }"]).is_empty());
    assert!(codes(&["@Entity @Getter @Setter class Order { @Id Long id; }"]).is_empty());
}

#[test]
fn mapped_by_must_name_a_relation_of_the_other_side() {
    let one = "@Entity class Order { @Id Long id; @OneToMany(mappedBy = \"ordr\") List<Line> lines; }";
    let line = "@Entity class Line { @Id Long id; @ManyToOne Order order; String note; }";
    let got = run(&[one, line]);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].0, "jpa.mapped-by-unknown");
    assert!(got[0].1.contains("`ordr`") && got[0].1.contains("Line"), "{}", got[0].1);

    let right = "@Entity class Order { @Id Long id; @OneToMany(mappedBy = \"order\") List<Line> lines; }";
    assert!(codes(&[right, line]).is_empty());
    // Pointing at a plain column is no better than pointing at nothing.
    let plain = "@Entity class Order { @Id Long id; @OneToMany(mappedBy = \"note\") List<Line> lines; }";
    assert_eq!(codes(&[plain, line]), ["jpa.mapped-by-unknown"]);
    // A target whose parents we cannot see may have it up there.
    let hidden = "@Entity class Line extends Elsewhere { @Id Long id; }";
    assert!(codes(&[one, hidden]).is_empty());
}

#[test]
fn a_relation_has_to_match_its_field_type() {
    let line = "@Entity class Line { @Id Long id; }";
    assert_eq!(codes(&["@Entity class Order { @Id Long id; @OneToMany Line lines; }", line]), ["jpa.relation-type"]);
    assert_eq!(codes(&["@Entity class Order { @Id Long id; @ManyToOne List<Line> line; }", line]), ["jpa.relation-type"]);
    assert!(codes(&["@Entity class Order { @Id Long id; @OneToMany Set<Line> lines; @ManyToOne Line main; }", line]).is_empty());
    // A type nobody scanned is not judged to be a non-collection.
    assert!(codes(&["@Entity class Order { @Id Long id; @OneToMany Mystery lines; }"]).is_empty());
}

#[test]
fn a_scale_on_a_floating_point_column_is_refused_but_precision_and_decimals_are_not() {
    let bad = |ty: &str| format!("@Entity class Order {{ @Id Long id; @Column(precision = 10, scale = 2) {ty} price; }}");
    for ty in ["Double", "double", "Float", "float"] {
        assert_eq!(codes(&[&bad(ty)]), ["jpa.scale-on-floating-point"], "{ty}");
    }
    assert!(codes(&[&bad("BigDecimal")]).is_empty());
    assert!(codes(&["@Entity class Order { @Id Long id; @Column(precision = 10) Double price; }"]).is_empty());
    assert!(codes(&["@Entity class Order { @Id Long id; @Column(scale = 0) Double price; }"]).is_empty());
}

#[test]
fn removing_the_scale_keeps_the_other_arguments() {
    let fix = |args: &str| {
        let src = format!("@Entity class Order {{ @Id Long id; @Column({args}) Double price; }}");
        let text = fixed(&[&src], "jpa.scale-on-floating-point", 0);
        text[text.find("@Column").unwrap()..text.find("Double price").unwrap()].trim().to_string()
    };
    assert_eq!(fix("scale = 2"), "@Column");
    assert_eq!(fix("scale = 2, precision = 9"), "@Column(precision = 9)");
    assert_eq!(fix("name = \"a,b\", scale = 2, precision = 9"), "@Column(name = \"a,b\", precision = 9)");
    assert_eq!(fix("precision = 9, scale = 2"), "@Column(precision = 9)");
}

#[test]
fn temporal_belongs_to_the_old_date_types_only() {
    assert_eq!(codes(&["@Entity class Order { @Id Long id; @Temporal(TemporalType.DATE) LocalDate day; }"]), ["jpa.temporal-on-java-time"]);
    assert!(codes(&["@Entity class Order { @Id Long id; @Temporal(TemporalType.DATE) Date day; }"]).is_empty());
}

#[test]
fn a_column_mapped_twice_is_refused_unless_one_side_only_reads_it() {
    let twice = "@Entity class Order { @Id Long id; @Column(name = \"CUST\") Long a; @Column(name = \"cust\") Long b; }";
    assert_eq!(codes(&[twice]), ["jpa.repeated-column"]);
    let read_only = "@Entity class Order { @Id Long id; @Column(name = \"CUST\") Long a; @Column(name = \"CUST\", insertable = false, updatable = false) Long b; }";
    assert!(codes(&[read_only]).is_empty());
    // The usual shape: the id beside the relation that reads it.
    let pair = "@Entity class Order { @Id Long id; @Column(name = \"cust_id\", insertable = false, updatable = false) Long custId; @ManyToOne @JoinColumn(name = \"cust_id\") Order cust; }";
    assert!(codes(&[pair]).is_empty());
}

#[test]
fn the_repositorys_id_type_is_the_entitys() {
    let repo = "interface R extends JpaRepository<Order, String> { }";
    let got = run(&[repo, OK]);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].0, "jpa.id-type-mismatch");
    assert!(codes(&["interface R extends JpaRepository<Order, Long> { }", OK]).is_empty());
    // `long` on the entity and `Long` on the repository are the same id.
    assert!(codes(&["interface R extends JpaRepository<Order, Long> { }", "@Entity class Order { @Id long id; }"]).is_empty());
}

#[test]
fn paging_needs_a_pageable_and_a_write_needs_modifying() {
    let repo = "interface R extends JpaRepository<Order, Long> { Page<Order> all(); Slice<Order> some(Pageable p); }";
    assert_eq!(codes(&[repo, OK]), ["jpa.page-without-pageable"]);

    let writes = "interface R extends JpaRepository<Order, Long> { @Query(\"update Order o set o.x = 1\") int bump(); \
        @Modifying @Query(\"delete from Order o\") void clear(); }";
    assert_eq!(codes(&[writes, OK]), ["jpa.modifying-missing"]);

    let wrong = "interface R extends JpaRepository<Order, Long> { @Modifying @Query(\"select o from Order o\") int nope(); }";
    assert_eq!(codes(&[wrong, OK]), ["jpa.modifying-on-select"]);
}

// ── The fixes ───────────────────────────────────────────────────────────────────────────────

/// Apply the first fix offered for `code` to the first file, and say what the file reads afterwards.
fn fixed(files: &[&str], code: &str, nth: usize) -> String {
    let units: Vec<JavaUnit> = files.iter().enumerate().map(|(i, b)| unit(&format!("/p/F{i}.java"), b)).collect();
    let model = JpaModel {
        entities: index::entities(&units),
        repositories: index::repositories(&units),
        ..JpaModel::default()
    };
    let mut offered: Vec<_> = fixes(&model, "/p/F0.java", &units[0].text).into_iter().filter(|f| f.code == code).collect();
    assert!(offered.len() > nth, "no fix #{nth} for {code}: {} offered", offered.len());
    let fix = offered.remove(nth).fix;
    let mut edits: Vec<_> = fix.edits.iter().collect();
    edits.sort_by(|a, b| b.start.cmp(&a.start));
    let mut text = units[0].text.clone();
    for e in edits {
        text.replace_range(e.start..e.end, &e.text);
    }
    text
}

/// What is wrong with `text` after a fix, given the other files.
fn after(text: &str, others: &[&str]) -> Vec<String> {
    let mut all = vec![text.to_string()];
    all.extend(others.iter().map(|s| s.to_string()));
    let units: Vec<JavaUnit> = all
        .iter()
        .enumerate()
        .map(|(i, t)| JavaUnit { facts: scan_java(&format!("/p/F{i}.java"), t).unwrap(), text: t.clone() })
        .collect();
    let model = JpaModel { entities: index::entities(&units), repositories: index::repositories(&units), ..JpaModel::default() };
    check(&model, &units[0]).into_iter().map(|d| d.code.to_string()).collect()
}

#[test]
fn the_repository_fixes_leave_nothing_to_report() {
    let page = "interface R extends JpaRepository<Order, Long> { Page<Order> all(); }";
    let text = fixed(&[page, OK], "jpa.page-without-pageable", 0);
    assert!(text.contains("all(Pageable pageable)") && text.contains("org.springframework.data.domain.Pageable") || text.contains("import org.springframework.data.domain.*"), "{text}");
    assert!(after(&text, &[OK]).is_empty(), "{:?}\n{text}", after(&text, &[OK]));

    let write = "interface R extends JpaRepository<Order, Long> {\n    @Query(\"delete from Order o\")\n    void clear();\n}";
    let text = fixed(&[write, OK], "jpa.modifying-missing", 0);
    assert!(text.contains("@Modifying\n    @Query"), "{text}");
    assert!(after(&text, &[OK]).is_empty(), "{:?}\n{text}", after(&text, &[OK]));

    let wrong = "interface R extends JpaRepository<Order, Long> {\n    @Modifying\n    @Query(\"select o from Order o\")\n    int nope();\n}";
    let text = fixed(&[wrong, OK], "jpa.modifying-on-select", 0);
    assert!(!text.contains("@Modifying\n"), "{text}");
    assert!(after(&text, &[OK]).is_empty());

    let id = "interface R extends JpaRepository<Order, String> { }";
    let text = fixed(&[id, OK], "jpa.id-type-mismatch", 0);
    assert!(text.contains("JpaRepository<Order, Long>"), "{text}");
    assert!(after(&text, &[OK]).is_empty());
}

#[test]
fn the_entity_fixes_leave_nothing_to_report() {
    let ctor = "@Entity class Order {\n    @Id Long id;\n    Order(Long id) { this.id = id; }\n}";
    let text = fixed(&[ctor], "jpa.no-default-constructor", 0);
    assert!(text.contains("protected Order() {"), "{text}");
    assert!(after(&text, &[]).is_empty(), "{:?}\n{text}", after(&text, &[]));

    // Lombok is offered second, and only where the file already imports it.
    let lombok = "@Entity\n@AllArgsConstructor\nclass Order {\n    @Id Long id;\n}";
    let text = fixed(&[lombok], "jpa.no-default-constructor", 1);
    assert!(text.contains("@NoArgsConstructor\n@Entity"), "{text}");
    assert!(after(&text, &[]).is_empty(), "{:?}\n{text}", after(&text, &[]));

    let temporal = "@Entity class Order {\n    @Id Long id;\n    @Temporal(TemporalType.DATE)\n    LocalDate day;\n}";
    let text = fixed(&[temporal], "jpa.temporal-on-java-time", 0);
    assert!(!text.contains("@Temporal"), "{text}");
    assert!(after(&text, &[]).is_empty());

    let twice = "@Entity class Order {\n    @Id Long id;\n    @Column(name = \"CUST\") Long a;\n    @Column(name = \"CUST\") Long b;\n}";
    let text = fixed(&[twice], "jpa.repeated-column", 0);
    assert!(text.contains("@Column(name = \"CUST\", insertable = false, updatable = false) Long b;"), "{text}");
    assert!(after(&text, &[]).is_empty(), "{:?}\n{text}", after(&text, &[]));
}

#[test]
fn a_wrong_mapped_by_offers_the_fields_that_point_back() {
    let one = "@Entity class Order { @Id Long id; @OneToMany(mappedBy = \"ordr\") List<Line> lines; }";
    let line = "@Entity class Line { @Id Long id; @ManyToOne Order order; @ManyToOne Order previous; }";
    let first = fixed(&[one, line], "jpa.mapped-by-unknown", 0);
    let second = fixed(&[one, line], "jpa.mapped-by-unknown", 1);
    assert!(first.contains("mappedBy = \"order\"") && second.contains("mappedBy = \"previous\""), "{first}\n{second}");
    assert!(after(&first, &[line]).is_empty());
}

#[test]
fn a_positional_parameter_past_the_methods_parameters_is_an_error() {
    let repo = "interface R extends JpaRepository<Order, Long> { @Query(\"select o from Order o where o.a = ?1 and o.b = ?2\") List<Order> m(String a); \
                @Query(\"select o from Order o where o.a = ?1\") Page<Order> p(String a, Pageable pg); }";
    let got = codes(&[repo, OK]);
    assert_eq!(got, ["jpa.positional-out-of-range", "jpa.page-without-pageable"].iter().take(1).map(|s| s.to_string()).collect::<Vec<_>>(), "{got:?}");
}

const FLAG_CONVERTER: &str = "@Converter class FlagConverter implements AttributeConverter<Boolean, String> { }";

#[test]
fn a_converter_for_another_type_is_refused_and_the_right_one_is_not() {
    let entity = |ty: &str| format!("@Entity class Order {{ @Id Long id; @Convert(converter = FlagConverter.class) {ty} flag; }}");
    assert_eq!(codes(&[&entity("String"), FLAG_CONVERTER]), ["jpa.convert-type-mismatch"]);
    assert_eq!(codes(&[&entity("LocalDate"), FLAG_CONVERTER]), ["jpa.convert-type-mismatch"]);
    assert!(codes(&[&entity("Boolean"), FLAG_CONVERTER]).is_empty());
    assert!(codes(&[&entity("boolean"), FLAG_CONVERTER]).is_empty());
}

#[test]
fn a_converter_is_judged_only_when_it_and_the_field_are_known_value_types() {
    let entity = "@Entity class Order { @Id Long id; @Convert(converter = FlagConverter.class) Status flag; }";
    // A project class or enum: the converter may well be for it under another spelling.
    assert!(codes(&[entity, FLAG_CONVERTER]).is_empty());
    // A converter the model has not seen.
    let unknown = "@Entity class Order { @Id Long id; @Convert(converter = Elsewhere.class) String flag; }";
    assert!(codes(&[unknown]).is_empty());
    // `attributeName` reaches into an embedded value; `disableConversion` switches it off.
    let inside = "@Entity class Order { @Id Long id; @Convert(converter = FlagConverter.class, attributeName = \"x\") String flag; }";
    assert!(codes(&[inside, FLAG_CONVERTER]).is_empty());
    let off = "@Entity class Order { @Id Long id; @Convert(disableConversion = true, converter = FlagConverter.class) String flag; }";
    assert!(codes(&[off, FLAG_CONVERTER]).is_empty());
}

#[test]
fn a_converter_the_sources_do_not_declare_is_listed_for_the_backend_to_judge() {
    let entity = "@Entity class Order { @Id Long id; @Convert(converter = org.lib.IntBool.class) @Column(name = \"rti\") Integer rti; \
                  @Convert(converter = FlagConverter.class) String own; @Convert(converter = Lib2.class, attributeName = \"x\") String inner; }";
    let units = vec![unit("/p/F0.java", entity), unit("/p/F1.java", FLAG_CONVERTER)];
    let model = JpaModel {
        entities: index::entities(&units),
        converters: crate::converter::converters(&units),
        ..JpaModel::default()
    };
    let uses = external_convert_uses(&model, &units[0]);
    assert_eq!(uses.len(), 1, "{uses:?}");
    assert_eq!((uses[0].field.as_str(), uses[0].converter.as_str(), uses[0].field_type.as_str()), ("rti", "org.lib.IntBool", "Integer"));
}
