//! Words, numbers and spans of time, one row per case.

use crate::prelude::*;

#[test]
fn italian_plurals_meet_their_singular() {
    for (plural, singular) in [
        ("clienti", "cliente"),
        ("ordini", "ordine"),
        ("prodotti", "prodotto"),
        ("fatture", "fattura"),
        ("banche", "banca"),
        ("righe", "riga"),
        ("cataloghi", "catalogo"),
        ("parchi", "parco"),
        ("negozi", "negozio"),
        ("utenti", "utente"),
        ("fornitori", "fornitore"),
        ("categorie", "categoria"),
        ("spedizioni", "spedizione"),
        ("pagamenti", "pagamento"),
        ("città", "città"),
        ("quantità", "quantità"),
    ] {
        assert!(lexicon().same(plural, singular), "{plural} ~ {singular}: {:?}", lexicon().lemmas(plural));
    }
}

#[test]
fn different_words_stay_different() {
    for (a, b) in [("ordini", "clienti"), ("prezzo", "prezioso"), ("data", "dato"), ("stato", "stati_uniti"), ("nome", "numero")] {
        assert!(!lexicon().same(a, b), "{a} !~ {b}");
    }
}

#[test]
fn verbs_reach_their_infinitive() {
    for (form, infinitive) in [
        ("trova", "trovare"),
        ("trovami", "trovare"),
        ("mostra", "mostrare"),
        ("mostrami", "mostrare"),
        ("elenca", "elencare"),
        ("elencameli", "elencare"),
        ("ordinati", "ordinare"),
        ("ordinate", "ordinare"),
        ("raggruppati", "raggruppare"),
        ("creati", "creare"),
        ("creato", "creare"),
        ("spediti", "spedire"),
        ("venduti", "vendere"),
        ("ordinando", "ordinare"),
        ("leggendo", "leggere"),
        ("filtrare", "filtrare"),
    ] {
        assert!(lexicon().lemmas(form).iter().any(|l| l == infinitive), "{form} → {infinitive}: {:?}", lexicon().lemmas(form));
    }
}

#[test]
fn english_inflection() {
    for (form, base) in [
        ("orders", "order"),
        ("customers", "customer"),
        ("companies", "company"),
        ("boxes", "box"),
        ("matches", "match"),
        ("sorted", "sort"),
        ("created", "create"),
        ("modified", "modify"),
        ("sorting", "sort"),
        ("running", "run"),
    ] {
        assert!(lexicon().same(form, base), "{form} ~ {base}: {:?}", lexicon().lemmas(form));
    }
    for invariant in ["status", "address", "analysis"] {
        assert!(lexicon().lemmas(invariant).contains(&invariant.to_string()), "{invariant}");
    }
}

#[test]
fn function_words_have_their_part_of_speech() {
    for (w, pos) in [
        ("il", Pos::Det),
        ("gli", Pos::Det),
        ("the", Pos::Det),
        ("ogni", Pos::Det),
        ("di", Pos::Prep),
        ("degli", Pos::Prep),
        ("nella", Pos::Prep),
        ("sull'", Pos::Prep),
        ("col", Pos::Prep),
        ("with", Pos::Prep),
        ("e", Pos::Conj),
        ("oppure", Pos::Conj),
        ("or", Pos::Conj),
        ("non", Pos::Neg),
        ("senza", Pos::Neg),
        ("without", Pos::Neg),
        ("quali", Pos::Pron),
        ("which", Pos::Pron),
    ] {
        assert!(lexicon().is(w, pos), "{w} is {pos:?}: {:?}", lexicon().analyse(w));
    }
}

#[test]
fn a_dictionary_adds_irregular_forms() {
    let mut lx = Lexicon::default();
    let taken = lx.load_morphit("uomini\tuomo\tNOUN-M:p\nfecero\tfare\tVER:ind+past+3+p\nmalformata\n\tvuota\tNOUN\n");
    assert_eq!(taken, 3, "the malformed line is skipped");
    assert_eq!(lx.lemmas("uomini"), ["uomo"]);
    assert!(lx.is("fecero", Pos::Verb));
    assert_eq!(lx.loaded_forms(), 3);
    // a form already loaded with a reading is not duplicated
    lx.load_morphit("uomini\tuomo\tNOUN-M:p\n");
    assert_eq!(lx.lemmas("uomini"), ["uomo"]);
}

#[test]
fn same_word_through_the_data_vocabulary() {
    for (a, b) in [
        ("cliente", "customer"),
        ("clienti", "customers"),
        ("ordini", "order"),
        ("importo", "amount"),
        ("prezzo", "price"),
        ("città", "city"),
        ("indirizzo", "address"),
        ("fornitore", "supplier"),
        ("fattura", "invoice"),
        ("quantità", "qty"),
        ("data", "date"),
        ("autore", "author"),
        ("creato", "created"),
        ("attivo", "active"),
        ("telefono", "phone"),
    ] {
        assert!(same_word(a, b), "{a} ~ {b}");
        assert!(same_word(b, a), "{b} ~ {a}");
    }
    for (a, b) in [("cliente", "fornitore"), ("prezzo", "quantità"), ("ordine", "fattura")] {
        assert!(!same_word(a, b), "{a} !~ {b}");
    }
}

#[test]
fn same_word_forgives_one_typo_in_a_long_word() {
    for (typo, word) in [("clinete", "cliente"), ("fatura", "fattura"), ("fornitroe", "fornitore"), ("indirizo", "indirizzo")] {
        assert!(same_word(typo, word), "{typo} ~ {word}");
    }
    for (typo, word) in [("ora", "ore"), ("id", "it"), ("cod1", "cod2")] {
        assert!(!same_word(typo, word), "{typo} !~ {word}");
    }
}

#[test]
fn italian_numbers_one_to_a_thousand_and_more() {
    for (word, value) in [
        ("uno", 1), ("due", 2), ("tre", 3), ("quattro", 4), ("cinque", 5), ("sei", 6), ("sette", 7), ("otto", 8),
        ("nove", 9), ("dieci", 10), ("undici", 11), ("dodici", 12), ("quindici", 15), ("diciannove", 19),
        ("venti", 20), ("ventuno", 21), ("ventidue", 22), ("ventotto", 28), ("trenta", 30), ("trentuno", 31),
        ("quaranta", 40), ("cinquanta", 50), ("cinquantacinque", 55), ("sessanta", 60), ("settanta", 70),
        ("ottanta", 80), ("novanta", 90), ("novantanove", 99), ("cento", 100), ("centouno", 101),
        ("duecento", 200), ("cinquecento", 500), ("novecentonovantanove", 999), ("mille", 1000),
        ("milleduecento", 1200), ("duemila", 2000), ("tremilacinquecento", 3500), ("duemilaventisei", 2026),
    ] {
        assert_eq!(italian_number(word), Some(value), "{word}");
    }
    for not_a_number in ["centro", "settembre", "nonno", "tredicesimo", "decina", "seicentesco", "milano"] {
        assert_eq!(italian_number(not_a_number), None, "{not_a_number}");
    }
}

#[test]
fn english_numbers() {
    for (words, value, used) in [
        (&["one"][..], 1, 1),
        (&["twelve"][..], 12, 1),
        (&["twenty", "two"][..], 22, 2),
        (&["forty-five"][..], 45, 1),
        (&["three", "hundred"][..], 300, 2),
        (&["two", "thousand"][..], 2000, 2),
        (&["a", "hundred"][..], 100, 2),
        (&["a", "dozen", "orders"][..], 12, 2),
    ] {
        assert_eq!(english_number(words), Some((value, used)), "{words:?}");
    }
    assert_eq!(english_number(&["orders"]), None);
    assert_eq!(english_number(&["an", "order"]), None);
}

#[test]
fn numbers_in_digits_both_conventions() {
    for (raw, value) in [("10", 10.0), ("3,5", 3.5), ("3.5", 3.5), ("1.000", 1000.0), ("12.500", 12500.0), ("1.000.000", 1_000_000.0), ("0", 0.0)] {
        assert_eq!(parse_number(raw), Some(value), "{raw}");
    }
}

#[test]
fn time_spans_one_per_row() {
    let span = |t: &str| read_time_span(&tokenize(t, false), 0).map(|(s, _)| s);
    let d = |y: i32, m: Option<u32>, day: Option<u32>| DateParts { year: y, month: m, day };
    for (text, want) in [
        ("oggi", TimeSpan::Current { unit: TimeUnit::Day }),
        ("ieri", TimeSpan::Previous { unit: TimeUnit::Day }),
        ("today", TimeSpan::Current { unit: TimeUnit::Day }),
        ("yesterday", TimeSpan::Previous { unit: TimeUnit::Day }),
        ("negli ultimi 30 giorni", TimeSpan::Last { n: 30, unit: TimeUnit::Day }),
        ("negli ultimi dieci giorni", TimeSpan::Last { n: 10, unit: TimeUnit::Day }),
        ("nelle ultime 2 settimane", TimeSpan::Last { n: 2, unit: TimeUnit::Week }),
        ("negli ultimi 6 mesi", TimeSpan::Last { n: 6, unit: TimeUnit::Month }),
        ("nell'ultimo anno", TimeSpan::Last { n: 1, unit: TimeUnit::Year }),
        ("nell'ultima ora", TimeSpan::Last { n: 1, unit: TimeUnit::Hour }),
        ("in the last 3 days", TimeSpan::Last { n: 3, unit: TimeUnit::Day }),
        ("past 2 years", TimeSpan::Last { n: 2, unit: TimeUnit::Year }),
        ("last week", TimeSpan::Previous { unit: TimeUnit::Week }),
        ("last year", TimeSpan::Previous { unit: TimeUnit::Year }),
        ("la settimana scorsa", TimeSpan::Previous { unit: TimeUnit::Week }),
        ("il mese scorso", TimeSpan::Previous { unit: TimeUnit::Month }),
        ("l'anno scorso", TimeSpan::Previous { unit: TimeUnit::Year }),
        ("l'anno passato", TimeSpan::Previous { unit: TimeUnit::Year }),
        ("lo scorso mese", TimeSpan::Previous { unit: TimeUnit::Month }),
        ("questa settimana", TimeSpan::Current { unit: TimeUnit::Week }),
        ("questo mese", TimeSpan::Current { unit: TimeUnit::Month }),
        ("quest'anno", TimeSpan::Current { unit: TimeUnit::Year }),
        ("l'anno in corso", TimeSpan::Current { unit: TimeUnit::Year }),
        ("this month", TimeSpan::Current { unit: TimeUnit::Month }),
        ("nel 2025", TimeSpan::Within { date: d(2025, None, None) }),
        ("in 2023", TimeSpan::Within { date: d(2023, None, None) }),
        ("a marzo 2024", TimeSpan::Within { date: d(2024, Some(3), None) }),
        ("in march 2024", TimeSpan::Within { date: d(2024, Some(3), None) }),
        ("il 3 marzo 2025", TimeSpan::Within { date: d(2025, Some(3), Some(3)) }),
        ("il 2025-03-03", TimeSpan::Within { date: d(2025, Some(3), Some(3)) }),
        ("a dicembre", TimeSpan::MonthOfThisYear { month: 12 }),
        ("dal 01/02/2025", TimeSpan::Since { date: d(2025, Some(2), Some(1)), inclusive: true }),
        ("dal 2024", TimeSpan::Since { date: d(2024, None, None), inclusive: true }),
        ("dopo il 2023", TimeSpan::Since { date: d(2023, None, None), inclusive: false }),
        ("since 2024-06-01", TimeSpan::Since { date: d(2024, Some(6), Some(1)), inclusive: true }),
        ("after 2020", TimeSpan::Since { date: d(2020, None, None), inclusive: false }),
        ("prima del 2024", TimeSpan::Until { date: d(2024, None, None), inclusive: false }),
        ("before 2024", TimeSpan::Until { date: d(2024, None, None), inclusive: false }),
        ("fino al 31/12/2024", TimeSpan::Until { date: d(2024, Some(12), Some(31)), inclusive: true }),
        ("tra gennaio e marzo 2025", TimeSpan::Between { from: d(2025, Some(1), None), to: d(2025, Some(3), None) }),
        ("between 2022 and 2024", TimeSpan::Between { from: d(2022, None, None), to: d(2024, None, None) }),
        ("dal 01/01/2025 al 31/03/2025", TimeSpan::Between { from: d(2025, Some(1), Some(1)), to: d(2025, Some(3), Some(31)) }),
    ] {
        assert_eq!(span(text), Some(want), "{text}");
    }
    for not_time in ["clienti", "più di 5 ordini", "per cliente", "del giorno", "ordine 2025a"] {
        assert_eq!(span(not_time), None, "{not_time}");
    }
}

#[test]
fn period_ends_handle_month_and_leap_boundaries() {
    let d = |y: i32, m: Option<u32>, day: Option<u32>| DateParts { year: y, month: m, day };
    for (date, start, after) in [
        (d(2025, None, None), "2025-01-01", "2026-01-01"),
        (d(2025, Some(1), None), "2025-01-01", "2025-02-01"),
        (d(2025, Some(12), None), "2025-12-01", "2026-01-01"),
        (d(2024, Some(2), Some(28)), "2024-02-28", "2024-02-29"),
        (d(2024, Some(2), Some(29)), "2024-02-29", "2024-03-01"),
        (d(2023, Some(2), Some(28)), "2023-02-28", "2023-03-01"),
        (d(2025, Some(4), Some(30)), "2025-04-30", "2025-05-01"),
        (d(2025, Some(12), Some(31)), "2025-12-31", "2026-01-01"),
    ] {
        assert_eq!(date.iso_start(), start, "{date:?}");
        assert_eq!(date.iso_after(), after, "{date:?}");
    }
}

#[test]
fn tokens_keep_their_shape_and_span() {
    let text = "dell'ordine 'Via Roma' >= 3,5 il 01/02/2025";
    let t = tokenize(text, false);
    let shapes: Vec<Shape> = t.iter().map(|t| t.shape).collect();
    assert_eq!(shapes, [Shape::Elided, Shape::Word, Shape::Quoted, Shape::Symbol, Shape::Number, Shape::Word, Shape::Date]);
    for token in &t {
        // a span points back at the text the token came from
        assert!(text[token.start..token.end].contains(token.raw.as_str()) || token.shape == Shape::Elided, "{token:?}");
    }
    assert_eq!(fold("Città Perché"), "Citta Perche");
}

#[test]
fn what_a_word_does_in_a_sentence() {
    for a in ["il", "l'", "l", "un", "the"] {
        assert!(is_article(a), "{a}");
    }
    assert!(joins_all("e") && joins_all("ed") && joins_all("and") && !joins_all("o"));
    assert!(joins_any("o") && joins_any("oppure") && joins_any("or") && !joins_any("e"));
    for c in ["è", "sia", "siano", "sono", "is", "are"] {
        assert!(is_copula(c), "{c}");
    }
    assert!(!is_copula("e"), "the conjunction is not the verb");
    assert!(is_having("ha") && is_having("abbia") && is_having("has") && !is_having("hanno_no"));
}

#[test]
fn articulated_prepositions_carry_their_article() {
    assert!(is_article("del") && is_article("della") && is_article("dell'"), "the article inside `del`");
    assert!(!is_article("di") && !is_article("con"), "a bare preposition is no article");
}

#[test]
fn the_verb_is_never_the_conjunction() {
    assert!(!joins_all("è") && joins_all("e"));
    assert!(is_copula("è") && !is_copula("e"));
}
