//! `? clienti che hanno ordinato più di 5 volte`, `? clienti che hanno speso più di 1000 euro`,
//! `? utenti che si sono registrati nel 2024` — what the rows *did*, bound to the schema.
//!
//! The verb says where to look, in this order:
//!
//! 1. **a table linked to the subject** that the verb names (`ordinato` → `ORDINI`, `spedito` →
//!    `SPEDIZIONI`, `ordered` → `ORDERS`): the rows did it when such rows exist — counted for `volte`,
//!    summed on its amount column for `euro`, within the period on its date column;
//! 2. **a column of the subject** the verb names (`registrati` → `DATA_REGISTRAZIONE`, `pagato` →
//!    `PAGATO`): a period on it if it is a date, a comparison if a number, else it is set.
//!
//! Neither is a refusal that says so — never a guess at a table that only resembles the verb.

use arbor_phrase::prelude::{same_word, verb_stems, Bound, Phrase, TimeSpan, AMOUNT_FIELDS, DATE_FIELDS};
use arbor_sql_abbrev::prelude::{keys_between, ColumnMeta, TableMeta, ValueKind};

use crate::nl_sql::{number, op_sql, words_of, Binder};


pub(crate) fn did(b: &mut Binder<'_>, verb: &Phrase, times: Option<Bound>, amount: Option<Bound>, span: Option<&TimeSpan>) -> Result<String, String> {
    if let Some(table) = table_of_verb(b, verb)? {
        return through_table(b, table, verb, times, amount, span);
    }
    // `che hanno speso più di 1000 euro`: no table is called like `spendere`, but money is spent where
    // an amount is kept — when one linked table keeps one
    if amount.is_some() {
        if let Some(table) = the_linked_table_with_an_amount(b) {
            return through_table(b, table, verb, times, amount, span);
        }
    }
    on_own_column(b, verb, times, amount, span)
}

fn the_linked_table_with_an_amount<'v>(b: &Binder<'v>) -> Option<&'v TableMeta> {
    let subject = b.subject().meta;
    let with: Vec<&'v TableMeta> = b
        .view
        .tables
        .iter()
        .filter(|t| t.name != subject.name && keys_between(subject, t).len() == 1 && amount_of(t).is_ok())
        .collect();
    match with.as_slice() {
        [one] => Some(one),
        _ => None,
    }
}

/// The one table linked to the subject (by a single foreign key) whose name the verb names.
fn table_of_verb<'v>(b: &Binder<'v>, verb: &Phrase) -> Result<Option<&'v TableMeta>, String> {
    let word = verb.head();
    let stems = verb_stems(word);
    if stems.is_empty() {
        return Ok(None);
    }
    let subject = b.subject().meta;
    let named: Vec<&'v TableMeta> = b
        .view
        .tables
        .iter()
        .filter(|t| t.name != subject.name && keys_between(subject, t).len() == 1)
        .filter(|t| words_of(&t.name).iter().any(|part| stems.iter().any(|s| part.starts_with(s.as_str())) || same_word(part, word)))
        .collect();
    match named.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some(one)),
        many => Err(format!(
            "`{}` could be done through {} — name the table: `con <tabella>`",
            verb.text,
            many.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// The rows did it through `table`: exist, counted, or summed — within `span`.
fn through_table(b: &mut Binder<'_>, table: &TableMeta, verb: &Phrase, times: Option<Bound>, amount: Option<Bound>, span: Option<&TimeSpan>) -> Result<String, String> {
    let (from, on) = b.correlate(table)?;
    let mut filter = on;
    if let Some(span) = span {
        let date = date_of(table, verb)?;
        filter = format!("{filter} AND {}", b.time(&format!("z.{}", date.name), span));
    }
    Ok(match (times, amount) {
        (_, Some(amount)) => {
            let money = amount_of(table)?;
            format!("(SELECT COALESCE(SUM(z.{}), 0) FROM {from} z WHERE {filter}) {} {}", money.name, op_sql(amount.op), number(amount.value))
        }
        (Some(times), None) => format!("(SELECT COUNT(*) FROM {from} z WHERE {filter}) {} {}", op_sql(times.op), number(times.value)),
        (None, None) => format!("EXISTS (SELECT 1 FROM {from} z WHERE {filter})"),
    })
}

/// The date of `table`'s rows: the only date column, the one named like the verb (`DATA_SPEDIZIONE`
/// for `spedite`), or the one named like a date.
fn date_of<'t>(table: &'t TableMeta, verb: &Phrase) -> Result<&'t ColumnMeta, String> {
    let dates: Vec<&ColumnMeta> = table.columns.iter().filter(|c| c.kind == ValueKind::Date).collect();
    if let [one] = dates.as_slice() {
        return Ok(one);
    }
    let stems = verb_stems(verb.head());
    let by_verb: Vec<&&ColumnMeta> = dates.iter().filter(|c| words_of(&c.name).iter().any(|p| stems.iter().any(|s| p.starts_with(s.as_str())))).collect();
    if let [one] = by_verb.as_slice() {
        return Ok(one);
    }
    let by_name: Vec<&&ColumnMeta> = dates.iter().filter(|c| words_of(&c.name).iter().any(|p| DATE_FIELDS.iter().any(|d| same_word(p, d)))).collect();
    match by_name.as_slice() {
        [one] => Ok(one),
        _ if dates.is_empty() => Err(format!("{} has no date column to apply the period to", table.name)),
        _ => Err(format!(
            "{} has several date columns ({}) — say which",
            table.name,
            dates.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// The column of `table` an amount is kept in: the one number column named like an amount.
fn amount_of(table: &TableMeta) -> Result<&ColumnMeta, String> {
    let money: Vec<&ColumnMeta> = table
        .columns
        .iter()
        .filter(|c| c.kind == ValueKind::Number && words_of(&c.name).iter().any(|p| AMOUNT_FIELDS.iter().any(|a| same_word(p, a))))
        .collect();
    match money.as_slice() {
        [one] => Ok(one),
        [] => Err(format!("{} has no amount column to add up", table.name)),
        many => Err(format!("{} has several amounts ({}) — say which", table.name, many.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

/// No table: a column of the subject the verb names.
fn on_own_column(b: &mut Binder<'_>, verb: &Phrase, times: Option<Bound>, amount: Option<Bound>, span: Option<&TimeSpan>) -> Result<String, String> {
    let nowhere = |b: &Binder<'_>| format!("`{}`: no table linked to {} is named like it, nor a column of it", verb.text, b.subject().meta.name);
    // the verb's stems name a column as well as its own form does: `registrati` → `DATA_REGISTRAZIONE`
    let named = |b: &mut Binder<'_>, kind: Option<ValueKind>| -> Option<String> {
        if let Ok(c) = b.column(verb, kind) {
            return Some(c);
        }
        let subject = b.subject();
        let stems = verb_stems(verb.head());
        let hits: Vec<&ColumnMeta> = subject
            .meta
            .columns
            .iter()
            .filter(|c| kind.map_or(true, |k| c.kind == k))
            .filter(|c| words_of(&c.name).iter().any(|p| stems.iter().any(|s| s.chars().count() >= 4 && p.starts_with(s.as_str()))))
            .collect();
        match hits.as_slice() {
            [one] => Some(format!("{}.{}", subject.alias, one.name)),
            _ => None,
        }
    };
    if let Some(span) = span {
        let column = named(b, Some(ValueKind::Date)).ok_or_else(|| nowhere(b))?;
        return Ok(b.time(&column, span));
    }
    if let Some(bound) = amount.or(times) {
        let column = named(b, Some(ValueKind::Number)).ok_or_else(|| nowhere(b))?;
        return Ok(format!("{column} {} {}", op_sql(bound.op), number(bound.value)));
    }
    if let Ok(flag) = b.flag(verb) {
        return Ok(flag);
    }
    let column = named(b, None).ok_or_else(|| nowhere(b))?;
    Ok(match b.kind_of(&column) {
        ValueKind::Boolean => format!("{column} = TRUE"),
        _ => format!("{column} IS NOT NULL"),
    })
}
