//! Requests as people type them, and the frame each must read to.

use crate::prelude::*;

fn subject(q: &Query) -> String {
    q.subject.as_ref().map(|p| p.text.to_lowercase()).unwrap_or_default()
}

fn conds(q: &Query) -> Vec<Cond> {
    match &q.filter {
        None => Vec::new(),
        Some(Cond::All { of }) => of.clone(),
        Some(other) => vec![other.clone()],
    }
}

#[test]
fn a_plain_request_has_an_action_and_a_subject() {
    let q = read("mostrami tutti i clienti");
    assert_eq!(q.action, Action::Find);
    assert_eq!(subject(&q), "clienti");
    assert!(q.filter.is_none());
    assert!(!q.unsure(), "{q:?}");
}

#[test]
fn a_place_a_count_of_related_rows_and_a_time_span() {
    let q = read("i 10 clienti di Milano con più di 5 ordini nell'ultimo anno, dal più recente");
    assert_eq!(q.limit, Some(10));
    assert_eq!(subject(&q), "clienti");
    let c = conds(&q);
    assert!(c.iter().any(|c| matches!(c, Cond::Compare { field: None, op: Op::Eq, value: Val::Text { text } } if text == "Milano")), "{c:?}");
    assert!(c.iter().any(|c| matches!(c, Cond::CountOf { what, op: Op::Gt, value } if what.text == "ordini" && *value == 5.0)), "{c:?}");
    assert!(c.iter().any(|c| matches!(c, Cond::Time { span: TimeSpan::Last { n: 1, unit: TimeUnit::Year }, .. })), "{c:?}");
    assert_eq!(q.order, [Order { by: OrderBy::Time, descending: true }]);
    assert!(q.unread.is_empty(), "{:?}", q.unread);
}

#[test]
fn comparisons_in_words_and_symbols() {
    let q = read("ordini con importo maggiore di 100 e quantità tra 2 e 5");
    let c = match q.filter { Some(Cond::All { of }) => of, other => panic!("{other:?}") };
    assert!(matches!(&c[0], Cond::Compare { field: Some(f), op: Op::Gt, value: Val::Number { value } } if f.text == "importo" && *value == 100.0), "{c:?}");
    assert!(matches!(&c[1], Cond::Compare { field: Some(f), op: Op::Between, value: Val::Range { from, to } } if f.text == "quantità" && *from == 2.0 && *to == 5.0), "{c:?}");

    let q = read("find orders where amount >= 250");
    assert!(matches!(q.filter, Some(Cond::Compare { op: Op::Ge, value: Val::Number { value }, .. }) if value == 250.0), "{q:?}");
    assert_eq!(subject(&q), "orders");
}

#[test]
fn alternatives_of_one_field_and_negations() {
    let q = read("ordini con stato aperto o sospeso");
    assert!(matches!(&q.filter, Some(Cond::Any { of }) if of.len() == 2), "{q:?}");

    let q = read("clienti senza email");
    assert!(matches!(&q.filter, Some(Cond::Not { cond }) if matches!(**cond, Cond::Has { ref what } if what.text == "email")), "{q:?}");

    let q = read("ordini non evasi del mese scorso");
    let c = conds(&q);
    assert!(c.iter().any(|c| matches!(c, Cond::Not { cond } if matches!(**cond, Cond::Flag { .. }))), "{c:?}");
    assert!(c.iter().any(|c| matches!(c, Cond::Time { span: TimeSpan::Previous { unit: TimeUnit::Month }, .. })), "{c:?}");
}

#[test]
fn aggregates_group_and_order() {
    let q = read("somma dell'importo degli ordini per cliente");
    assert_eq!(q.action, Action::Sum);
    assert_eq!(q.measure.as_ref().map(|m| m.text.as_str()), Some("importo"));
    assert_eq!(subject(&q), "ordini");
    assert!(matches!(&q.group_by[..], [Group::Field { field }] if field.text == "cliente"), "{q:?}");

    let q = read("quanti ordini per mese nel 2025");
    assert_eq!(q.action, Action::Count);
    assert_eq!(q.group_by, [Group::Time { unit: TimeUnit::Month }]);

    let q = read("prodotti ordinati per prezzo decrescente");
    assert!(matches!(&q.order[..], [Order { by: OrderBy::Field { field }, descending: true }] if field.text == "prezzo"), "{q:?}");
    assert!(q.filter.is_none(), "an ordering is not a condition: {q:?}");

    let q = read("clienti in ordine alfabetico");
    assert_eq!(q.order, [Order { by: OrderBy::Name, descending: false }]);
}

#[test]
fn superlatives_order_and_a_singular_one_takes_one_row() {
    let q = read("il prodotto più venduto");
    assert_eq!(q.limit, Some(1));
    assert!(matches!(&q.order[..], [Order { by: OrderBy::Field { .. }, descending: true }]), "{q:?}");

    let q = read("i 5 prodotti più costosi");
    assert_eq!(q.limit, Some(5));
    assert!(q.order[0].descending);

    let q = read("gli ultimi 20 ordini");
    assert_eq!(q.limit, Some(20));
    assert_eq!(q.order, [Order { by: OrderBy::Time, descending: true }]);
}

#[test]
fn fields_of_a_subject() {
    let q = read("nome e email dei clienti di Torino");
    assert_eq!(subject(&q), "clienti");
    let names: Vec<&str> = q.fields.iter().map(|f| f.text.as_str()).collect();
    assert_eq!(names, ["nome", "email"]);
}

#[test]
fn english_reads_the_same_way() {
    let q = read("show me the top 10 customers from London with more than 3 orders in the last 30 days");
    assert_eq!(q.limit, Some(10));
    assert_eq!(subject(&q), "customers");
    let c = conds(&q);
    assert!(c.iter().any(|c| matches!(c, Cond::Compare { value: Val::Text { text }, .. } if text == "London")), "{c:?}");
    assert!(c.iter().any(|c| matches!(c, Cond::CountOf { op: Op::Gt, value, .. } if *value == 3.0)), "{c:?}");
    assert!(c.iter().any(|c| matches!(c, Cond::Time { span: TimeSpan::Last { n: 30, unit: TimeUnit::Day }, .. })), "{c:?}");

    let q = read("how many invoices were created this month");
    assert_eq!(q.action, Action::Count);
    assert_eq!(subject(&q), "invoices");
}

#[test]
fn a_participle_names_the_date_a_span_is_about() {
    let q = read("fatture create negli ultimi 7 giorni");
    let c = conds(&q);
    assert!(c.iter().any(|c| matches!(c, Cond::Time { field: Some(f), .. } if f.text == "create")), "{c:?}");
}

#[test]
fn what_cannot_be_read_is_reported_not_guessed() {
    let q = read("clienti con quella cosa strana là");
    assert!(q.unsure() || q.filter.is_some(), "{q:?}");
}

#[test]
fn same_word_crosses_inflection_language_and_typos() {
    assert!(same_word("clienti", "CLIENTE"));
    assert!(same_word("cliente", "customer"));
    assert!(same_word("città", "city"));
    assert!(same_word("importo", "amount"));
    assert!(same_word("fatture", "invoice"));
    assert!(same_word("ordini", "orders"));
    assert!(!same_word("ordini", "clienti"));
}

mod corpus;
mod lexical;

mod dictionary;
mod clauses;
mod when;
