//! The query side of the language: what a `SELECT` returns, how its rows are grouped, ordered and
//! cut, and joins whose `ON` the user writes.

use super::fixture::schema;
use crate::prelude::*;

fn sql(input: &str) -> String {
    render(&expand(input, &schema()).unwrap_or_else(|e| panic!("{input}: {e}")), &RenderStyle::default())
}

fn refusal(input: &str) -> String {
    expand(input, &schema()).expect_err(input).to_string()
}

#[test]
fn an_aggregate_with_an_alias_groups_by_the_plain_columns_beside_it() {
    assert_eq!(
        sql("s#ordini>clienti:id_cliente(clienti.nome,count(*):n)"),
        "SELECT C.NOME, COUNT(*) AS n FROM ORDINI O JOIN CLIENTI C ON O.ID_CLIENTE = C.ID GROUP BY C.NOME"
    );
}

#[test]
fn every_aggregate_takes_a_column_and_count_also_distinct_and_star() {
    assert_eq!(
        sql("s#ordini(sum(quantita):tot,max(data),count(distinct codice))"),
        "SELECT SUM(QUANTITA) AS tot, MAX(DATA), COUNT(DISTINCT CODICE) FROM ORDINI"
    );
}

#[test]
fn a_condition_on_an_aggregates_alias_goes_in_having_as_the_aggregate_itself() {
    assert_eq!(
        sql("s#ordini(codice,count(*):n)[evaso=false,n>5]"),
        "SELECT CODICE, COUNT(*) AS n FROM ORDINI WHERE EVASO = false GROUP BY CODICE HAVING COUNT(*) > 5"
    );
}

#[test]
fn order_takes_columns_and_aliases_and_a_minus_sorts_descending() {
    assert_eq!(
        sql("s#ordini(codice,count(*):n)^-n,codice!10"),
        "SELECT CODICE, COUNT(*) AS n FROM ORDINI GROUP BY CODICE ORDER BY n DESC, CODICE FETCH FIRST 10 ROWS ONLY"
    );
    assert_eq!(sql("s#ordini^-data"), "SELECT * FROM ORDINI ORDER BY DATA DESC");
}

#[test]
fn a_question_mark_makes_the_join_a_left_join() {
    assert_eq!(
        sql("s#ordini>?prodotti(codice,prodotti.nome)"),
        "SELECT O.CODICE, P.NOME FROM ORDINI O LEFT JOIN PRODOTTI P ON O.ID_PRODOTTO = P.ID"
    );
}

#[test]
fn values_in_at_brackets_narrow_the_foreign_key_join() {
    // On a left join this is not the same as a WHERE: the orders with no matching product stay.
    assert_eq!(
        sql("s#ordini>?prodotti@[nome='vite']"),
        "SELECT * FROM ORDINI O LEFT JOIN PRODOTTI P ON O.ID_PRODOTTO = P.ID AND P.NOME = 'vite'"
    );
}

#[test]
fn columns_in_at_brackets_write_the_join_and_the_left_side_is_the_table_already_there() {
    // Two keys between ORDINI and CLIENTI: written out, the ambiguity is gone.
    assert_eq!(
        sql("s#ordini>clienti@[id_cliente_fatturazione=id]"),
        "SELECT * FROM ORDINI O JOIN CLIENTI C ON O.ID_CLIENTE_FATTURAZIONE = C.ID"
    );
    // Written the other way round, it still reads with the earlier table on the left.
    assert_eq!(
        sql("s#ordini>clienti@[clienti.id<ordini.id_cliente]"),
        "SELECT * FROM ORDINI O JOIN CLIENTI C ON O.ID_CLIENTE > C.ID"
    );
}

#[test]
fn a_written_join_needs_no_foreign_key_at_all() {
    assert_eq!(
        sql("s#ordini>log@[codice=riga]"),
        "SELECT * FROM ORDINI O JOIN LOG L ON O.CODICE = L.RIGA"
    );
}

#[test]
fn the_users_full_example_reads_as_one_statement() {
    assert_eq!(
        sql("s#ordini>?clienti@[id_cliente=id](clienti.nome,count(*):n)[evaso=false]^-n!10"),
        "SELECT C.NOME, COUNT(*) AS n FROM ORDINI O LEFT JOIN CLIENTI C ON O.ID_CLIENTE = C.ID \
         WHERE O.EVASO = false GROUP BY C.NOME ORDER BY n DESC FETCH FIRST 10 ROWS ONLY"
    );
}

#[test]
fn the_new_parts_are_refused_where_they_mean_nothing() {
    assert!(refusal("s#ordini(somma(quantita))").contains("not an aggregate"));
    assert!(refusal("s#ordini(sum(*))").contains("only `count(*)`"));
    assert!(refusal("s#ordini!0").contains("not a row count"));
    assert!(refusal("d#ordini[id=1]^id").contains("only make sense in a query"));
    assert!(refusal("u#ordini(evaso=true)[id=1]!5").contains("only make sense in a query"));
    assert!(refusal("s#ordini>log@[codice=nessuna]").contains("quote it"));
    assert!(refusal("s#ordini>clienti@[id_cliente=id").contains("never closed"));
    assert!(refusal("s#ordini(count(*)").contains("never closed"));
}

#[test]
fn completion_works_inside_the_new_places() {
    match context_at("s#ordini>clienti@[nom", "s#ordini>clienti@[nom".len()) {
        CursorContext::PredicateColumn { tables, prefix } => {
            assert_eq!(tables, ["ordini", "clienti"]);
            assert_eq!(prefix, "nom");
        }
        other => panic!("{other:?}"),
    }
    match context_at("s#ordini(count(qua", "s#ordini(count(qua".len()) {
        CursorContext::Column { prefix, .. } => assert_eq!(prefix, "qua"),
        other => panic!("{other:?}"),
    }
    match context_at("s#ordini^-da", "s#ordini^-da".len()) {
        CursorContext::Column { prefix, .. } => assert_eq!(prefix, "da"),
        other => panic!("{other:?}"),
    }
}
