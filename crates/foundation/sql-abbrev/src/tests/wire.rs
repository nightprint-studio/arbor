//! The JSON shapes, asserted as the contract they are.
//!
//! `Statement` and `CursorContext` cross an IPC boundary to a TypeScript
//! frontend. Renaming a variant or a field is a breaking change to code this
//! crate cannot see, so the spellings are pinned here — a rename that was meant
//! fails one assertion and gets updated deliberately; one that was not, does not
//! reach the frontend at all.

use super::fixture::schema;
use crate::prelude::*;
use serde_json::{json, Value as Json};

fn json_of(input: &str) -> Json {
    serde_json::to_value(expand(input, &schema()).expect("expands")).expect("serialises")
}

#[test]
fn a_select_is_tagged_by_its_verb() {
    let json = json_of("s#localstrings(keycode)[keycode='ita']");
    assert_eq!(json["verb"], "select");
    assert_eq!(json["tables"][0]["name"], "LOCALSTRINGS");
    // A select entry is what it computes plus its alias — a column, or an aggregate.
    assert_eq!(
        json["columns"][0],
        json!({ "expr": { "kind": "column", "column": { "name": "KEYCODE", "table": "LOCALSTRINGS", "kind": "text" } } })
    );
    // A plain query carries none of the query-only parts.
    for absent in ["groupBy", "group_by", "having", "orderBy", "order_by", "limit"] {
        assert!(json.get(absent).is_none(), "{absent}");
    }
    assert_eq!(
        json["predicates"][0],
        json!({
            "column": { "name": "KEYCODE", "table": "LOCALSTRINGS", "kind": "text" },
            "op": "eq",
            "value": { "form": "quoted", "text": "ita" }
        })
    );
    // An absent alias is absent, not `null`: the frontend's `alias?: string`
    // reads the two the same way only by luck.
    assert!(json["tables"][0].get("alias").is_none());
}

#[test]
fn a_join_carries_indices_into_the_table_list() {
    let json = json_of("s#ordini>prodotti");
    assert_eq!(json["tables"][1], json!({ "name": "PRODOTTI", "alias": "P" }));
    assert_eq!(json["joins"][0]["to"], 0);
    assert_eq!(json["joins"][0]["table"], 1);
    assert_eq!(json["joins"][0]["on"][0]["left"]["name"], "ID_PRODOTTO");
    assert_eq!(json["joins"][0]["on"][0]["right"]["name"], "ID");
}

#[test]
fn a_supplied_insert_value_and_a_missing_one_look_different_on_the_wire() {
    let json = json_of("i#localstrings(keycode='ita',value)*2");
    assert_eq!(json["verb"], "insert");
    // Rows, not a count: `*2` and a `{…}` template both land here, and a host
    // that read a number would have nowhere to put the numbered values.
    assert_eq!(json["rows"].as_array().map(Vec::len), Some(2));
    assert_eq!(json["rows"][0][0], json!({ "form": "quoted", "text": "ita" }));
    assert!(json["rows"][0][1].is_null(), "a placeholder carries no value at all");
}

#[test]
fn a_numbered_template_reaches_the_wire_as_finished_values() {
    // The `$` is resolved **here**, not by the host: a host that received the
    // template would need this crate's numbering rules to use it, which is the
    // opposite of what "the crate returns an intent" means.
    let json = json_of("i#localstrings(keycode,value)*3{'k$$', 'v$'}");
    assert_eq!(json["rows"][0][0], json!({ "form": "quoted", "text": "k01" }));
    assert_eq!(json["rows"][2][1], json!({ "form": "quoted", "text": "v3" }));
}

#[test]
fn the_writing_verbs_are_tagged_too() {
    assert_eq!(json_of("u#localstrings(value='x')[keycode='ita']")["verb"], "update");
    assert_eq!(json_of("d#localstrings[keycode='ita']")["verb"], "delete");
    assert_eq!(json_of("u#localstrings(value='x')[keycode='ita']")["assignments"][0]["value"]["form"], "quoted");
    assert_eq!(json_of("s#ordini[quantita=15]")["predicates"][0]["value"], json!({ "form": "bare", "text": "15" }));
}

#[test]
fn a_statement_survives_the_round_trip() {
    let statement = expand("s#ordini>clienti:id_cliente(codice,nome)[quantita>=5]", &schema())
        .expect("expands");
    let json = serde_json::to_string(&statement).expect("serialises");
    let back: Statement = serde_json::from_str(&json).expect("deserialises");
    assert_eq!(back, statement);
}

#[test]
fn a_cursor_context_is_tagged_by_where_it_is() {
    let cases = [
        ("s#lo", json!({ "at": "table", "prefix": "lo" })),
        ("s", json!({ "at": "verb", "prefix": "s" })),
        ("s#ordini>cl", json!({ "at": "joinTable", "from": "ordini", "prefix": "cl" })),
        ("s#ordini>clienti:id", json!({ "at": "joinColumn", "from": "ordini", "to": "clienti", "prefix": "id" })),
        ("i#ordini(cod", json!({ "at": "column", "tables": ["ordini"], "prefix": "cod" })),
        ("i#ordini*2", json!({ "at": "multiplier", "prefix": "2" })),
        ("s#ordini[codice='a']", json!({ "at": "none" })),
    ];
    for (input, expected) in cases {
        let context = context_at(input, input.len());
        assert_eq!(serde_json::to_value(&context).unwrap(), expected, "{input}");
    }
}

#[test]
fn a_predicate_value_names_the_column_it_belongs_to() {
    let context = context_at("s#ordini[codice='a", 18);
    assert_eq!(
        serde_json::to_value(&context).unwrap(),
        json!({ "at": "predicateValue", "tables": ["ordini"], "column": "codice", "prefix": "a" })
    );
}

#[test]
fn a_schema_view_can_be_handed_over_as_json() {
    // A host on the far side of a seam builds one and sends it; the shapes are
    // plain enough that it can.
    let view: SchemaView = serde_json::from_value(json!({
        "tables": [{
            "name": "T",
            "columns": [{ "name": "N", "kind": "number" }, { "name": "X" }],
            "foreignKeys": [{ "columns": ["A"], "referencedTable": "U", "referencedColumns": ["B"] }]
        }]
    }))
    .expect("reads");
    let table = view.table("t").expect("found");
    assert_eq!(table.column("n").unwrap().kind, ValueKind::Number);
    assert_eq!(table.column("x").unwrap().kind, ValueKind::Other, "unclassified is the default");
    assert_eq!(table.foreign_keys[0].referenced_table, "U");
}
