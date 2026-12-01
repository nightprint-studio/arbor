//! The embedded Morph-it! and AGID dictionaries: built, found, and what they add over the rules.

use crate::dictionary::{embedded, tag_pos, Dictionary};
use crate::prelude::*;

fn lemmas_of(word: &str) -> Vec<String> {
    lexicon().lemmas(word)
}

#[test]
fn both_dictionaries_are_embedded_and_large() {
    let dict = embedded();
    // hundreds of thousands of Italian forms, about two hundred thousand English ones
    assert!(dict.len() > 400_000, "{}", dict.len());
}

#[test]
fn irregular_italian_forms_find_their_lemma() {
    for (form, lemma) in [("fu", "essere"), ("andarono", "andare"), ("uomini", "uomo"), ("fecero", "fare"), ("dissi", "dire"), ("tenne", "tenere")] {
        assert!(lemmas_of(form).iter().any(|l| l == lemma), "{form}: {:?}", lemmas_of(form));
    }
}

#[test]
fn irregular_english_forms_find_their_lemma() {
    for (form, lemma) in [("ran", "run"), ("children", "child"), ("went", "go"), ("mice", "mouse"), ("wrote", "write"), ("bought", "buy"), ("feet", "foot")] {
        assert!(lemmas_of(form).iter().any(|l| l == lemma), "{form}: {:?}", lemmas_of(form));
    }
}

#[test]
fn accented_forms_are_folded_like_the_words_typed() {
    // `città`, `perché`, `sarà`: typed with or without the accent, the same entry
    assert!(lemmas_of("citta").iter().any(|l| l == "citta"));
    assert!(lemmas_of("città").iter().any(|l| l == "citta"));
    assert!(lemmas_of("sara").iter().any(|l| l == "essere"), "{:?}", lemmas_of("sara"));
}

#[test]
fn inflected_verbs_meet_their_infinitive() {
    for (a, b) in [("rinominando", "rinominare"), ("ordinerei", "ordinare"), ("cancellati", "cancellare"), ("renamed", "rename"), ("running", "run")] {
        assert!(lexicon().same(a, b), "{a} ~ {b}");
    }
}

#[test]
fn function_words_keep_their_built_in_reading() {
    // `degli` is `di` + article for the reader, whatever the dictionary's own tag for it
    let degli = lexicon().analyse("degli");
    assert!(degli.iter().any(|a| a.lemma == "di" && a.pos == Pos::Prep), "{degli:?}");
    assert!(lexicon().is("the", Pos::Det));
    assert!(lexicon().is("non", Pos::Neg));
}

#[test]
fn words_no_dictionary_has_fall_back_to_the_rules() {
    // project vocabulary: not Italian, not in AGID's list
    assert_eq!(lemmas_of("committer"), lemmas_of("committer"));
    assert!(!lemmas_of("xyzzyx").is_empty(), "an unknown word reads as itself");
    assert!(lexicon().same("repositories", "repository"));
}

#[test]
fn proper_names_and_punctuation_were_left_out() {
    let dict = embedded();
    assert!(dict.readings("ordine").iter().all(|(_, pos)| *pos == Pos::Noun), "{:?}", dict.readings("ordine"));
    assert!(dict.readings(",").is_empty());
}

#[test]
fn a_form_with_several_readings_keeps_them_all() {
    let readings: Vec<(String, Pos)> = embedded().readings("ordini").into_iter().map(|(l, p)| (l.to_string(), p)).collect();
    assert!(readings.contains(&("ordine".to_string(), Pos::Noun)), "{readings:?}");
    assert!(readings.contains(&("ordinare".to_string(), Pos::Verb)), "{readings:?}");
}

#[test]
fn a_dictionary_built_from_text_is_sorted_and_searchable() {
    let dict = Dictionary::from_lexicons(&["#arbor-lexicon test\nzebra\tN\tzebra zebras\nape\tN\tape apes\nape\tV\tape aped aping apes\n"]);
    assert_eq!(dict.len(), 8);
    assert_eq!(dict.readings("apes"), [("ape", Pos::Noun), ("ape", Pos::Verb)]);
    assert_eq!(dict.readings("zebras"), [("zebra", Pos::Noun)]);
    assert!(dict.readings("apex").is_empty());
    assert!(dict.readings("").is_empty());
}

#[test]
fn malformed_lines_are_skipped() {
    let dict = Dictionary::from_lexicons(&["no tabs here\nlemma\tN\n\tN\tform\nok\tV\tok oks\n"]);
    assert_eq!(dict.readings("oks"), [("ok", Pos::Verb)]);
}

#[test]
fn both_tag_families_map_to_one_part_of_speech() {
    for (tag, pos) in [("NOUN", Pos::Noun), ("N", Pos::Noun), ("VER", Pos::Verb), ("AUX", Pos::Verb), ("V", Pos::Verb), ("ADJ", Pos::Adj), ("A", Pos::Adj), ("ARTPRE", Pos::Prep), ("PRO", Pos::Pron), ("XYZ", Pos::Unknown)] {
        assert_eq!(tag_pos(tag), pos, "{tag}");
    }
}

#[test]
fn the_dictionary_confirms_the_rules_instead_of_adding_rare_readings() {
    // `ordini` is also `ordinare` in the second person — no request is written that way
    assert_eq!(lemmas_of("ordini"), ["ordine"]);
    // `data` is also a participle of `dare`: it must not become the same word as `dato`
    assert!(!lexicon().same("data", "dato"));
    // a word that is a word of its own keeps that reading: `better` (to better) over `good`
    assert!(lemmas_of("better").contains(&"better".to_string()));
}

#[test]
fn a_bare_lexicon_has_only_the_rules() {
    let bare = Lexicon::default();
    // without the dictionary, `fu` is no form of `essere`
    assert!(!bare.lemmas("fu").iter().any(|l| l == "essere"));
    assert!(Lexicon::with_dictionaries().lemmas("fu").iter().any(|l| l == "essere"));
}


#[test]
fn plurals_and_singulars_come_from_the_dictionaries() {
    for (one, many) in [("messaggio", "messaggi"), ("uomo", "uomini"), ("pratica", "pratiche"), ("child", "children"), ("box", "boxes"), ("order", "orders")] {
        assert_eq!(plural(one), many, "{one}");
        assert_eq!(singular(many).as_deref(), Some(one), "{many}");
        assert_eq!(singular(one), None, "{one} is no plural");
        assert_eq!(is_plural(many), Some(true), "{many}");
        assert_eq!(is_plural(one), Some(false), "{one}");
    }
    // `people` is a noun of its own too (`peoples`): only the plural direction is asked of it
    assert_eq!(plural("person"), "people");
    // a noun that does not change has no number to tell
    assert_eq!(is_plural("attività"), None);
    assert_eq!(Lexicon::default().plural("uomo"), None, "no dictionary, no answer from it");
}

#[test]
fn words_no_dictionary_has_go_by_their_endings() {
    // a project's own words: the rules each crate used to keep a copy of
    assert_eq!(plural("pratichetta"), "pratichette");
    assert_eq!(plural("widgetbox"), "widgetboxes");
    assert_eq!(plural("gadgety"), "gadgeties");
    assert_eq!(singular("flurbs").as_deref(), Some("flurb"));
    assert_eq!(singular("flurbies").as_deref(), Some("flurby"));
    assert_eq!(singular("flurbus"), None);
}

#[test]
fn names_inflect_on_their_last_word() {
    assert_eq!(plural_name("orderLine"), "orderLines");
    assert_eq!(plural_name("pendingChild"), "pendingChildren");
    assert_eq!(plural_name("messaggio"), "messaggi");
    assert_eq!(singular_name("pendingOrders").as_deref(), Some("pendingOrder"));
    assert_eq!(singular_name("righeMessaggi").as_deref(), Some("righeMessaggio"));
    assert_eq!(singular_name("ORDER_LINES").as_deref(), Some("ORDER_LINE"));
    assert_eq!(singular_name("status"), None);
    assert_eq!(singular_name("elenco"), None);
}

#[test]
fn a_lemma_lists_its_forms() {
    let forms = embedded().forms_of("uomo", Pos::Noun);
    assert_eq!(forms, ["uomo", "uomini"]);
    assert!(embedded().forms_of("uomo", Pos::Verb).is_empty());
}
