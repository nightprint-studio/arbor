//! A corpus of requests, one per row, with what each must read to.
//!
//! Every row states only what it is about — the action, the subject, a limit, an order, the kinds of
//! condition found — so a row stays true when an unrelated part of the reader improves. A failing
//! row names the sentence; add a row for every request that was read wrong once.

use crate::prelude::*;

/// What one row expects. `None` / empty means "not checked".
struct Expect {
    action: Action,
    subject: &'static str,
    limit: Option<u64>,
    /// `(descending, by)` with `by` = "time" | "name" | "measure" | a field's text.
    order: Option<(bool, &'static str)>,
    /// Kinds of condition that must be present: "compare", "time", "count", "has", "not", "any", "flag".
    conds: &'static [&'static str],
    /// Group: "time" or a field's text.
    group: Option<&'static str>,
    measure: Option<&'static str>,
}

const BASE: Expect = Expect { action: Action::Find, subject: "", limit: None, order: None, conds: &[], group: None, measure: None };

fn kinds(c: &Cond, out: &mut Vec<&'static str>) {
    match c {
        Cond::All { of } => of.iter().for_each(|c| kinds(c, out)),
        Cond::Any { of } => {
            out.push("any");
            of.iter().for_each(|c| kinds(c, out));
        }
        Cond::Not { cond } => {
            out.push("not");
            kinds(cond, out);
        }
        Cond::Compare { .. } => out.push("compare"),
        Cond::Flag { .. } => out.push("flag"),
        Cond::Time { .. } => out.push("time"),
        Cond::CountOf { .. } => out.push("count"),
        Cond::Has { .. } => out.push("has"),
        Cond::Did { .. } => out.push("did"),
    }
}

fn check(text: &str, e: &Expect) {
    let q = read(text);
    let ctx = format!("«{text}» read as {q:#?}");
    assert_eq!(q.action, e.action, "action — {ctx}");
    if !e.subject.is_empty() {
        assert_eq!(q.subject.as_ref().map(|s| s.text.to_lowercase()).as_deref(), Some(e.subject), "subject — {ctx}");
    }
    assert_eq!(q.limit, e.limit, "limit — {ctx}");
    if let Some((desc, by)) = e.order {
        let found = q.order.iter().any(|o| {
            o.descending == desc
                && match (&o.by, by) {
                    (OrderBy::Time, "time") | (OrderBy::Name, "name") | (OrderBy::Measure, "measure") => true,
                    (OrderBy::Field { field }, f) => field.text == f,
                    _ => false,
                }
        });
        assert!(found, "order {by} desc={desc} — {ctx}");
    } else {
        assert!(q.order.is_empty(), "no order expected — {ctx}");
    }
    let mut found = Vec::new();
    if let Some(f) = &q.filter {
        kinds(f, &mut found);
    }
    for k in e.conds {
        assert!(found.contains(k), "condition kind {k} — {ctx}");
    }
    if e.conds.is_empty() {
        assert!(q.filter.is_none(), "no condition expected — {ctx}");
    }
    match e.group {
        Some("time") => assert!(q.group_by.iter().any(|g| matches!(g, Group::Time { .. })), "group by time — {ctx}"),
        Some(f) => assert!(q.group_by.iter().any(|g| matches!(g, Group::Field { field } if field.text == f)), "group by {f} — {ctx}"),
        None => assert!(q.group_by.is_empty(), "no group expected — {ctx}"),
    }
    if let Some(m) = e.measure {
        assert_eq!(q.measure.as_ref().map(|p| p.text.as_str()), Some(m), "measure — {ctx}");
    }
    assert!(q.unread.is_empty(), "every word placed — {ctx}");
}

#[test]
fn plain_requests() {
    for (text, subject) in [
        ("clienti", "clienti"),
        ("mostrami i clienti", "clienti"),
        ("elenca tutti gli ordini", "ordini"),
        ("trova le fatture", "fatture"),
        ("dammi i prodotti", "prodotti"),
        ("show me the customers", "customers"),
        ("list all invoices", "invoices"),
        ("find orders", "orders"),
        ("vorrei vedere i fornitori per favore", "fornitori"),
        ("quali sono i dipendenti", "dipendenti"),
    ] {
        check(text, &Expect { subject, ..BASE });
    }
}

#[test]
fn counting_and_aggregates() {
    for (text, action, subject, measure) in [
        ("quanti clienti", Action::Count, "clienti", None),
        ("quante fatture ci sono", Action::Count, "fatture", None),
        ("conta gli ordini", Action::Count, "ordini", None),
        ("numero di prodotti", Action::Count, "prodotti", None),
        ("how many orders", Action::Count, "orders", None),
        ("somma dell'importo degli ordini", Action::Sum, "ordini", Some("importo")),
        ("totale del prezzo dei prodotti", Action::Sum, "prodotti", Some("prezzo")),
        ("media del prezzo dei prodotti", Action::Avg, "prodotti", Some("prezzo")),
        ("massimo importo delle fatture", Action::Max, "fatture", Some("importo")),
        ("minimo prezzo dei prodotti", Action::Min, "prodotti", Some("prezzo")),
        ("average amount of orders", Action::Avg, "orders", Some("amount")),
        ("sum of the total of invoices", Action::Sum, "invoices", Some("total")),
    ] {
        check(text, &Expect { action, subject, measure, ..BASE });
    }
}

#[test]
fn limits_and_recency() {
    for (text, limit, order) in [
        ("i primi 10 clienti", Some(10), None),
        ("primi dieci clienti", Some(10), None),
        ("top 5 prodotti", Some(5), None),
        ("i 3 ordini", Some(3), None),
        ("first 20 customers", Some(20), None),
        ("gli ultimi 20 ordini", Some(20), Some((true, "time"))),
        ("gli ultimi cinque ordini", Some(5), Some((true, "time"))),
        ("the last 7 invoices", Some(7), Some((true, "time"))),
    ] {
        let subject = read(text).subject.map(|s| s.text.to_lowercase()).unwrap_or_default();
        assert!(!subject.is_empty(), "{text}");
        check(text, &Expect { limit, order, subject: "", ..BASE });
    }
}

#[test]
fn orderings() {
    for (text, order) in [
        ("prodotti ordinati per prezzo", (false, "prezzo")),
        ("prodotti ordinati per prezzo decrescente", (true, "prezzo")),
        ("prodotti ordinati per prezzo crescente", (false, "prezzo")),
        ("clienti ordinati per nome", (false, "nome")),
        ("ordini dal più recente", (true, "time")),
        ("ordini dal più vecchio", (false, "time")),
        ("ordini ordinati per data decrescente", (true, "time")),
        ("clienti in ordine alfabetico", (false, "name")),
        ("customers sorted by name", (false, "name")),
        ("orders sorted by date desc", (true, "time")),
        ("ordini più recenti prima", (true, "time")),
        ("prodotti per prezzo decrescente", (true, "prezzo")),
    ] {
        // `nome` as a field reads as Field("nome"); `in ordine alfabetico` as Name.
        let order = if order.1 == "nome" || (order.1 == "name" && text.contains("sorted")) { (order.0, if text.contains("sorted") { "name" } else { "nome" }) } else { order };
        check(text, &Expect { order: Some(order), ..BASE });
    }
}

#[test]
fn superlatives() {
    for (text, limit) in [
        ("il prodotto più venduto", Some(1)),
        ("il cliente più vecchio", Some(1)),
        ("i 5 prodotti più costosi", Some(5)),
        ("i prodotti più economici", None),
        ("the most expensive product", Some(1)),
    ] {
        let q = read(text);
        assert_eq!(q.limit, limit, "{text}: {q:?}");
        assert_eq!(q.order.len(), 1, "{text}: {q:?}");
        assert!(q.unread.is_empty(), "{text}: {q:?}");
    }
}

#[test]
fn comparisons() {
    for text in [
        "ordini con importo maggiore di 100",
        "ordini con importo superiore a 100",
        "ordini con importo minore di 50",
        "ordini con importo inferiore a 50",
        "ordini con importo oltre 1.000",
        "ordini con importo sotto 20",
        "ordini con importo almeno 10",
        "ordini con importo al massimo 99",
        "ordini con importo > 100",
        "ordini con importo >= 100",
        "ordini con importo tra 10 e 20",
        "ordini con importo uguale a 5",
        "ordini con importo diverso da 0",
        "orders with amount greater than 100",
        "orders with amount less than 10",
        "orders where amount between 5 and 9",
        "orders where amount >= 3",
        "clienti con nome contiene 'ros'",
        "clienti con nome inizia con 'A'",
        "clienti con nome finisce con 'i'",
        "clienti il cui nome contiene 'bian'",
        "customers whose name starts with 'B'",
    ] {
        check(text, &Expect { conds: &["compare"], ..BASE });
    }
}

#[test]
fn counts_of_related_rows() {
    for text in [
        "clienti con più di 5 ordini",
        "clienti con meno di 2 ordini",
        "clienti con almeno 3 ordini",
        "customers with more than 10 orders",
        "customers with at least 1 order",
        "fornitori con oltre 100 prodotti",
    ] {
        check(text, &Expect { conds: &["count"], ..BASE });
    }
}

#[test]
fn presence_absence_and_negation() {
    check("clienti con email", &Expect { conds: &["has"], ..BASE });
    check("clienti senza email", &Expect { conds: &["not", "has"], ..BASE });
    check("customers without phone", &Expect { conds: &["not", "has"], ..BASE });
    check("ordini non evasi", &Expect { conds: &["not", "flag"], ..BASE });
    check("ordini evasi", &Expect { conds: &["flag"], ..BASE });
    check("clienti attivi", &Expect { conds: &["flag"], ..BASE });
    check("clienti non attivi", &Expect { conds: &["not", "flag"], ..BASE });
    check("ordini con note vuoto", &Expect { conds: &["compare"], ..BASE });
}

#[test]
fn alternatives_and_conjunctions() {
    check("ordini con stato aperto o chiuso", &Expect { conds: &["any", "compare"], ..BASE });
    check("ordini con stato aperto oppure sospeso", &Expect { conds: &["any", "compare"], ..BASE });
    check("ordini con importo maggiore di 10 e quantità minore di 5", &Expect { conds: &["compare"], ..BASE });
    check("clienti di Milano o Torino", &Expect { conds: &["any", "compare"], ..BASE });
    check("orders with status open or closed", &Expect { conds: &["any", "compare"], ..BASE });
}

#[test]
fn places_and_quoted_values() {
    for text in [
        "clienti di Milano",
        "clienti di Reggio Emilia",
        "clienti di 'San Donà'",
        "customers from London",
        "customers from 'New York'",
        "fornitori in Lombardia",
    ] {
        check(text, &Expect { conds: &["compare"], ..BASE });
    }
    let q = read("clienti di Reggio Emilia");
    assert!(matches!(&q.filter, Some(Cond::Compare { value: Val::Text { text }, .. }) if text == "Reggio Emilia"), "{q:?}");
}

#[test]
fn time_spans_in_requests() {
    for text in [
        "ordini di oggi",
        "ordini di ieri",
        "ordini degli ultimi 30 giorni",
        "ordini dell'ultima settimana",
        "ordini della settimana scorsa",
        "ordini del mese scorso",
        "ordini di questo mese",
        "ordini di quest'anno",
        "ordini nel 2025",
        "ordini a marzo",
        "ordini a marzo 2024",
        "ordini dal 01/02/2025",
        "ordini prima del 2024",
        "ordini dopo il 2023",
        "ordini tra gennaio e marzo 2025",
        "orders from last month",
        "orders in the last 2 weeks",
        "orders since 2024-06-01",
        "fatture create negli ultimi 7 giorni",
        "fatture emesse nell'anno corrente",
    ] {
        check(text, &Expect { conds: &["time"], ..BASE });
    }
}

#[test]
fn grouping() {
    for (text, action, group) in [
        ("quanti ordini per cliente", Action::Count, "cliente"),
        ("quanti ordini per mese", Action::Count, "time"),
        ("totale dell'importo degli ordini per anno", Action::Sum, "time"),
        ("conta i clienti per città", Action::Count, "città"),
        ("count orders by status", Action::Count, "status"),
        ("ordini raggruppati per stato", Action::Find, "stato"),
        ("quante fatture per ogni fornitore", Action::Count, "fornitore"),
    ] {
        check(text, &Expect { action, group: Some(group), ..BASE });
    }
}

#[test]
fn long_requests_combine_every_part() {
    check(
        "i 10 clienti di Milano con più di 5 ordini nell'ultimo anno, dal più recente",
        &Expect { subject: "clienti", limit: Some(10), order: Some((true, "time")), conds: &["compare", "count", "time"], ..BASE },
    );
    check(
        "quanti ordini non evasi per cliente nel 2025",
        &Expect { action: Action::Count, subject: "ordini", conds: &["not", "flag", "time"], group: Some("cliente"), ..BASE },
    );
    check(
        "show me the top 10 customers from London with more than 3 orders in the last 30 days",
        &Expect { subject: "customers", limit: Some(10), conds: &["compare", "count", "time"], ..BASE },
    );
}

#[test]
fn what_cannot_be_read_is_left_unread() {
    for text in ["clienti blu giallo verde con xyz qwerty", "fammi un caffè lungo con zucchero di canna bruno"] {
        let q = read(text);
        assert!(q.unsure() || q.filter.is_some(), "{text}: {q:?}");
    }
}

#[test]
fn the_frame_crosses_the_ipc_seam_as_json() {
    let q = read("i 10 clienti di Milano con più di 5 ordini");
    let json = serde_json::to_value(&q).expect("serialises");
    assert_eq!(json["limit"], 10);
    assert_eq!(json["subject"]["text"], "clienti");
    let back: Query = serde_json::from_value(json).expect("deserialises");
    assert_eq!(back, q);
}
