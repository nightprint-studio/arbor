//! The everyday phrasings a command meets and the ways they went wrong: a list asked for and the call of one written, «tutte
//! le …» for «lista», a singular subject read as a filter, an enum said by the value it carries, a field said by a synonym.

use crate::decl::tests::sandbox;
use crate::decl::Decls;
use crate::engine::answer;
use crate::habits::NoHabits;
use crate::outcome::{fill, Outcome, Silent};

/// A project of communications: a single search (`Optional`), a list, a paged search with a wrapper of its own, enums whose
/// constants carry codes, a filter whose fields are named longer than a command says them.
fn comunicazioni() -> Decls {
    let mut d = sandbox();
    d.add_source("StatoComunicazione.java", "package demo;\npublic enum StatoComunicazione { BOZZA(\"B\"), INVIATA(\"I\") }");
    d.add_source(
        "TipoComunicazione.java",
        "package demo;\npublic enum TipoComunicazione { AMMINISTRATIVA(\"XXX\", \"Comunicazione amministrativa\"), TECNICA(\"TEC\") }",
    );
    d.add_source("Comunicazione.java", "package demo;\n@Entity\npublic class Comunicazione { private Long id; private StatoComunicazione stato; }");
    d.add_source("PagedResult.java", "package demo;\npublic class PagedResult<T> { private java.util.List<T> items; private long total; }");
    d.add_source(
        "ComunicazioneFilter.java",
        "package demo;\nimport lombok.Builder;\nimport java.time.LocalDate;\n@Builder\npublic class ComunicazioneFilter { private StatoComunicazione stato; private TipoComunicazione tipologiaComunicazione; private LocalDate dataCreazione; private LocalDate dataInvio; }",
    );
    d.add_source(
        "ComunicazioneService.java",
        "package demo;\nimport java.util.*;\npublic interface ComunicazioneService {\n  Optional<Comunicazione> findOne(ComunicazioneFilter filter);\n  List<Comunicazione> findAll(ComunicazioneFilter filter);\n  PagedResult<Comunicazione> ricercaPaginata(ComunicazioneFilter filter);\n}",
    );
    d
}

const SCREEN: &str = "package demo;\npublic class Screen {\n    private final ComunicazioneService comunicazioneService;\n    void show() {\n        var x = CARET;\n    }\n}\n";

fn outcome(cmd: &str) -> Outcome {
    let offset = SCREEN.find("CARET").unwrap();
    answer(&comunicazioni(), &SCREEN.replace("CARET", ""), offset, cmd, &[], &NoHabits).expect("a reply").outcome
}

fn written(cmd: &str) -> String {
    match outcome(cmd) {
        Outcome::Code(c) => fill(&c.template, &c.asks, &[]),
        other => panic!("«{cmd}» gave {other:?}"),
    }
}

fn silent(cmd: &str) -> Silent {
    match outcome(cmd) {
        Outcome::Silent(s) => s,
        other => panic!("«{cmd}» should stay silent, gave {other:?}"),
    }
}

#[test]
fn lista_wants_a_collection_not_the_optional_of_one() {
    let w = written("lista comunicazioni in bozza");
    assert!(w.starts_with("comunicazioneService.findAll("), "{w}");
    assert!(w.contains(".stato(StatoComunicazione.BOZZA)"), "{w}");
}

#[test]
fn elenca_and_a_list_verb_want_a_collection_even_with_a_singular_noun() {
    assert!(written("elenca comunicazione in bozza").starts_with("comunicazioneService.findAll("));
}

#[test]
fn tutte_le_is_lista() {
    assert_eq!(written("tutte le comunicazioni in bozza"), written("lista comunicazioni in bozza"));
    assert!(written("tutte le comunicazioni").starts_with("comunicazioneService.findAll("));
}

#[test]
fn a_verb_said_keeps_tutti_as_a_word() {
    assert_eq!(crate::words::all_means_list(crate::words::tokens("elimina tutti i messaggi")), ["elimina", "tutti", "i", "messaggi"]);
    assert_eq!(crate::words::all_means_list(crate::words::tokens("tutte le pratiche"))[0], "lista");
}

#[test]
fn a_singular_subject_is_one_result_and_no_filter_is_invented() {
    let w = written("comunicazione in bozza");
    assert!(w.starts_with("comunicazioneService.findOne("), "{w}");
    let alone = written("trova comunicazione");
    assert!(alone.starts_with("comunicazioneService.findOne("), "{alone}");
    assert!(!alone.contains("tipologia") && !alone.contains("AMMINISTRATIVA"), "the subject named in a constant's label is no filter: {alone}");
}

#[test]
fn a_paged_call_without_a_page_asked_steps_aside() {
    assert!(!written("lista comunicazioni").contains("ricercaPaginata"));
    assert_eq!(crate::templates::returns_many("PagedResult<Comunicazione>"), Some(true));
    assert_eq!(crate::templates::returns_many("Optional<Comunicazione>"), Some(false));
    assert_eq!(crate::templates::returns_many("ComunicazioneDto"), Some(false));
}

#[test]
fn an_enum_is_found_by_the_value_it_carries() {
    assert!(written("lista comunicazioni xxx").contains(".tipologiaComunicazione(TipoComunicazione.AMMINISTRATIVA)"));
    assert!(written("lista comunicazioni XXX").contains("TipoComunicazione.AMMINISTRATIVA"));
    assert!(written("lista comunicazioni tipo tec").contains(".tipologiaComunicazione(TipoComunicazione.TECNICA)"), "a short code after its field");
    // a code of one letter is too short to be told from a word: it is not indexed
    assert!(comunicazioni().constants().by_value.get("b").is_none());
}

#[test]
fn a_field_said_by_a_synonym_or_misspelt_is_the_real_one() {
    assert!(written("lista comunicazioni tipo xxx").contains(".tipologiaComunicazione(TipoComunicazione.AMMINISTRATIVA)"));
    assert!(written("lista comunicazioni tipolgia tecnica").contains(".tipologiaComunicazione(TipoComunicazione.TECNICA)"));
}

#[test]
fn a_name_of_the_projects_own_written_as_one_word_is_the_field() {
    // `tipcom`: no word of a language, the starts of `tipologia` and `Comunicazione`
    assert!(written("lista comunicazioni tipcom tec").contains(".tipologiaComunicazione(TipoComunicazione.TECNICA)"), "{}", written("lista comunicazioni tipcom tec"));
}

#[test]
fn a_word_roughly_naming_two_fields_is_asked() {
    let s = silent("lista comunicazioni data");
    assert!(s.chips.contains(&"dataCreazione".to_string()) && s.chips.contains(&"dataInvio".to_string()), "{s:?}");
}

#[test]
fn rough_names_are_words_of_the_field_not_of_anything() {
    use crate::words::names_roughly;
    assert!(names_roughly("tipo", "tipologia"));
    assert!(names_roughly("desc", "descrizione"));
    assert!(names_roughly("tipolgia", "tipologia"));
    assert!(names_roughly("cod", "codice"));
    assert!(!names_roughly("bozza", "tipologia"));
    assert!(!names_roughly("ora", "orario"), "three letters reach a field only through a synonym");
}
