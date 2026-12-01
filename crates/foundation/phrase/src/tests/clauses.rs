//! What the dictionaries let the reader take on: relative clauses, chains of states, typing errors and
//! the project's own names.

use crate::prelude::*;

/// The conditions of a request, flattened out of `All`.
fn conds(text: &str) -> Vec<Cond> {
    let q = read(text);
    assert!(q.unread.is_empty(), "«{text}» left {:?} unread: {q:#?}", q.unread);
    match q.filter {
        Some(Cond::All { of }) => of,
        Some(c) => vec![c],
        None => Vec::new(),
    }
}

fn did(c: &Cond) -> Option<(&str, Option<Bound>, Option<Bound>, Option<&TimeSpan>)> {
    match c {
        Cond::Did { verb, times, amount, span } => Some((verb.text.as_str(), *times, *amount, span.as_ref())),
        _ => None,
    }
}

fn not_did(c: &Cond) -> Option<&str> {
    match c {
        Cond::Not { cond } => did(cond).map(|d| d.0),
        _ => None,
    }
}

// ── relative clauses ─────────────────────────────────────────────────────────────────────────────

#[test]
fn a_relative_clause_counts_what_the_rows_did() {
    let c = conds("clienti che hanno ordinato più di 5 volte");
    let (verb, times, amount, span) = did(&c[0]).unwrap_or_else(|| panic!("{c:?}"));
    assert_eq!(verb, "ordinato");
    assert_eq!(times, Some(Bound { op: Op::Gt, value: 5.0 }));
    assert!(amount.is_none() && span.is_none());
    assert_eq!(read("clienti che hanno ordinato più di 5 volte").subject.map(|s| s.text), Some("clienti".to_string()));
}

#[test]
fn a_relative_clause_with_a_period() {
    let c = conds("clienti che hanno ordinato nell'ultimo mese");
    let (verb, times, _, span) = did(&c[0]).unwrap_or_else(|| panic!("{c:?}"));
    assert_eq!(verb, "ordinato");
    assert!(times.is_none());
    assert!(matches!(span, Some(TimeSpan::Last { n: 1, unit: TimeUnit::Month })), "{span:?}");
}

#[test]
fn never_is_one_negation() {
    for text in ["clienti che non hanno mai ordinato", "clienti che non hanno ordinato", "customers who never ordered", "customers who did not order"] {
        let c = conds(text);
        assert!(not_did(&c[0]).is_some(), "{text}: {c:?}");
    }
}

#[test]
fn money_spent_is_an_amount() {
    let c = conds("clienti che hanno speso più di 1000 euro");
    let (verb, times, amount, _) = did(&c[0]).unwrap_or_else(|| panic!("{c:?}"));
    assert_eq!(verb, "speso");
    assert!(times.is_none());
    assert_eq!(amount, Some(Bound { op: Op::Gt, value: 1000.0 }));
}

#[test]
fn a_reflexive_verb_with_a_year() {
    let c = conds("utenti che si sono registrati nel 2024");
    let (verb, _, _, span) = did(&c[0]).unwrap_or_else(|| panic!("{c:?}"));
    assert_eq!(verb, "registrati");
    assert!(span.is_some());
}

#[test]
fn english_relative_clauses() {
    let c = conds("customers who ordered more than 5 times");
    assert_eq!(did(&c[0]).map(|d| (d.0, d.1)), Some(("ordered", Some(Bound { op: Op::Gt, value: 5.0 }))), "{c:?}");
    let c = conds("customers who ordered at least once");
    assert_eq!(did(&c[0]).and_then(|d| d.1), Some(Bound { op: Op::Ge, value: 1.0 }), "{c:?}");
}

#[test]
fn a_count_of_things_stays_a_count_whatever_the_verb() {
    let c = conds("clienti che hanno fatto più di 5 ordini");
    assert!(matches!(&c[0], Cond::CountOf { what, op: Op::Gt, .. } if what.text == "ordini"), "{c:?}");
}

#[test]
fn what_was_read_before_still_is() {
    // `che hanno` + a noun: has / count, as before; `che contiene`: a comparison
    assert!(matches!(&conds("clienti che hanno ordini")[0], Cond::Has { .. }));
    assert!(matches!(&conds("clienti che hanno più di 5 ordini")[0], Cond::CountOf { .. }));
    assert!(matches!(&conds("prodotti il cui nome contiene 'vite'")[0], Cond::Compare { op: Op::Contains, .. }));
}

// ── states ───────────────────────────────────────────────────────────────────────────────────────

fn flag_text(c: &Cond) -> Option<(bool, String)> {
    match c {
        Cond::Flag { word } => Some((false, word.text.clone())),
        Cond::Not { cond } => match cond.as_ref() {
            Cond::Flag { word } => Some((true, word.text.clone())),
            _ => None,
        },
        _ => None,
    }
}

#[test]
fn states_joined_by_but_and_not() {
    let c = conds("ordini spediti ma non pagati");
    let flags: Vec<(bool, String)> = c.iter().filter_map(flag_text).collect();
    assert_eq!(flags, [(false, "spediti".to_string()), (true, "pagati".to_string())], "{c:?}");
}

#[test]
fn states_joined_by_or() {
    let q = read("ordini evasi o annullati");
    assert!(matches!(&q.filter, Some(Cond::Any { of }) if of.len() == 2), "{q:#?}");
    let q = read("orders shipped but not paid");
    let c = match q.filter { Some(Cond::All { of }) => of, other => panic!("{other:?}") };
    assert_eq!(c.iter().filter_map(flag_text).map(|f| f.0).collect::<Vec<_>>(), [false, true]);
}

#[test]
fn an_adjective_the_dictionary_knows_is_a_state() {
    let c = conds("prodotti disponibili");
    assert_eq!(c.iter().filter_map(flag_text).collect::<Vec<_>>(), [(false, "disponibili".to_string())], "{c:?}");
}

#[test]
fn an_adjective_after_the_subject_is_never_dropped() {
    // `italiani` is a noun too, but after the subject it describes it: a condition the binder binds or
    // refuses — never a word quietly left out of the subject's name
    let q = read("clienti italiani");
    assert_eq!(q.subject.as_ref().map(|s| s.text.as_str()), Some("clienti"));
    assert!(matches!(q.filter, Some(Cond::Flag { .. })), "{q:#?}");
}

#[test]
fn two_participles_each_with_its_period() {
    let c = conds("fatture emesse a marzo e saldate ad aprile");
    let fields: Vec<String> = c
        .iter()
        .filter_map(|c| match c {
            Cond::Time { field: Some(f), .. } => Some(f.text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(fields, ["emesse", "saldate"], "{c:?}");
}

// ── typing errors ────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_typo_is_read_as_the_word_it_was_meant_as() {
    let q = read("clineti di Milano");
    assert_eq!(q.subject.as_ref().map(|s| s.text.as_str()), Some("clienti"), "{q:#?}");
    assert_eq!(q.corrected, [Correction { from: "clineti".into(), to: "clienti".into() }]);
    let q = read("fattrue degli utlimi 30 giorni");
    assert_eq!(q.subject.as_ref().map(|s| s.text.as_str()), Some("fatture"), "{q:#?}");
    assert!(matches!(q.filter, Some(Cond::Time { .. })), "{q:#?}");
}

#[test]
fn names_values_and_short_words_are_not_corrected() {
    // a project's name, a capitalised value, a short word: as written
    for text in ["pratiche con codfisc 'X'", "clienti di Milnao", "ordini con iva"] {
        assert!(read(text).corrected.is_empty(), "{text}: {:?}", read(text).corrected);
    }
}

#[test]
fn the_corrector_prefers_a_swap_and_refuses_a_doubt() {
    let lx = lexicon();
    assert_eq!(lx.correct("ordnie").as_deref(), Some("ordine"));
    assert_eq!(lx.correct("clienti"), None, "a real word");
    // in an Italian request a name stays a name; in any language it is one letter from `codfish`
    assert_eq!(lx.correct_in("codfisc", crate::dictionary::ITALIAN), None);
    assert_eq!(lx.correct("codfisc").as_deref(), Some("codfish"));
    assert_eq!(Lexicon::default().correct("clineti"), None, "no dictionary, no correction");
}

// ── the project's own names ──────────────────────────────────────────────────────────────────────

#[test]
fn a_word_no_dictionary_knows_is_a_project_name() {
    for name in ["codfisc", "idpratica", "sosp", "cdc"] {
        assert!(is_project_name(name), "{name}");
    }
    for word in ["clienti", "ordini", "customers", "data", "trenta", "dieci", "il", "12"] {
        assert!(!is_project_name(word), "{word}");
    }
}

#[test]
fn a_name_written_as_one_word_names_an_identifier() {
    assert!(names_identifier("codfisc", "COD_FISCALE"));
    assert!(names_identifier("codfisc", "CODICE_FISCALE"));
    assert!(names_identifier("codfiscale", "codFiscale"));
    assert!(names_identifier("idprat", "idPratica"));
    assert!(names_identifier("dtins", "DT_INSERIMENTO"));
    assert!(!names_identifier("codfisc", "COD_FATTURA"));
    assert!(!names_identifier("cf", "CODICE_FISCALE"), "too short to be the first part's start");
    assert!(!names_identifier("fiscale", "CODICE_FISCALE"), "not from the first part");
    assert_eq!(identifier_parts("HTTPServerName"), ["http", "server", "name"]);
}



