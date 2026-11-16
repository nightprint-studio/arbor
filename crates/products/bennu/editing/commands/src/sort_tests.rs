//! Sorting as it is asked in a real method: the list a `val` holds, a list named by a part of its name, the key inside an
//! embedded id, «for» / «per» / «x», descending, two keys, an algorithm, a list held in a field.

use crate::decl::Decls;
use crate::engine::answer_in;
use crate::habits::NoHabits;
use crate::outcome::{fill, Outcome};
use crate::templates::{Site, Templates};

const PROJECT: &[(&str, &str)] = &[
    ("OrdId.java", "package shop;\n@Getter\npublic class OrdId {\n    private Long idord;\n    private Integer anno;\n}"),
    ("OrdState.java", "package shop;\npublic enum OrdState { BOZZA, CHIUSO }"),
    ("WOrdEntity.java", "package shop;\nimport java.time.LocalDate;\n@Getter\npublic class WOrdEntity {\n    private OrdId id;\n    private String code;\n    private LocalDate data;\n    private OrdState stato;\n}"),
    ("OrdiniService.java", "package shop;\nimport java.util.List;\npublic interface OrdiniService {\n    List<WOrdEntity> lista_ordini(OrdFilter filter);\n}"),
];

fn sorted(here: &str, cmd: &str) -> String {
    let d = Decls::from_sources(PROJECT.iter().copied());
    let t = Templates::from_sources(&d, std::iter::empty());
    let offset = here.find("CARET").unwrap();
    match answer_in(&d, &t, &here.replace("CARET", ""), offset, cmd, &[], &NoHabits, Site::default()).map(|r| r.outcome) {
        Some(Outcome::Code(c)) => fill(&c.template, &c.asks, &[]),
        Some(Outcome::Silent(s)) => format!("silent: {}", s.why),
        o => format!("{o:?}"),
    }
}

const WITH_VAL: &str = "package shop;\nimport java.util.List;\npublic class Screen {\n    private OrdiniService ordiniService;\n    void show(OrdFilter filter) {\n        val lista_ord = ordiniService.lista_ordini(filter);\n        CARET\n    }\n}\n";
const WITH_FIELD: &str = "package shop;\nimport java.util.List;\npublic class Screen {\n    private List<WOrdEntity> ordini;\n    void show() {\n        CARET\n    }\n}\n";

#[test]
fn a_val_list_named_by_a_short_part_of_its_name_by_a_key_in_its_id() {
    assert_eq!(sorted(WITH_VAL, "sort ord per idord"), "lista_ord.sort(Comparator.comparing((WOrdEntity o) -> o.getId().getIdord()));");
}

#[test]
fn for_and_x_lead_to_the_key() {
    assert_eq!(sorted(WITH_VAL, "sort ord for code"), "lista_ord.sort(Comparator.comparing(WOrdEntity::getCode));");
    assert_eq!(sorted(WITH_VAL, "ordina ord x code"), "lista_ord.sort(Comparator.comparing(WOrdEntity::getCode));");
}

#[test]
fn the_list_named_by_the_call_that_filled_it() {
    assert_eq!(sorted(WITH_VAL, "ordina ordini per code"), "lista_ord.sort(Comparator.comparing(WOrdEntity::getCode));");
}

#[test]
fn descending_and_two_keys() {
    assert_eq!(sorted(WITH_VAL, "ordina ord per data decrescente"), "lista_ord.sort(Comparator.comparing(WOrdEntity::getData).reversed());");
    assert_eq!(sorted(WITH_VAL, "ordina ord per stato e code"), "lista_ord.sort(Comparator.comparing(WOrdEntity::getStato).thenComparing(WOrdEntity::getCode));");
}

#[test]
fn an_algorithm_writes_its_helper_and_calls_it() {
    let got = sorted(WITH_VAL, "quicksort ord per code");
    assert!(got.starts_with("List<WOrdEntity> sortedLista_ord = quickSort(lista_ord, Comparator.comparing(WOrdEntity::getCode));"), "{got}");
}

#[test]
fn a_list_held_in_a_field_and_the_only_list_at_hand() {
    assert_eq!(sorted(WITH_FIELD, "ordina ordini per code"), "ordini.sort(Comparator.comparing(WOrdEntity::getCode));");
    assert_eq!(sorted(WITH_FIELD, "ordina per anno"), "ordini.sort(Comparator.comparing((WOrdEntity o) -> o.getId().getAnno()));");
}

#[test]
fn an_algorithm_alone_asks_for_the_key() {
    assert!(sorted(WITH_VAL, "mergesort").starts_with("silent: ordinare WOrdEntity per cosa?"));
}
