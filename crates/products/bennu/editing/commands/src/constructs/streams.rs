//! A list in scope, streamed: `filtra messaggi priorità alta`, `raggruppa messaggi per mittente`, `conta messaggi per stato`,
//! `indicizza messaggi per id`, `somma importi`, `primo messaggio bozza`, `messaggio più recente`, `distinti per mittente`,
//! `primi 10 per data`. The operation is the catalog's entry its word asks for; the field is the one after «per», else the
//! one named; the conditions are the values said, on the entity's fields, read with the binder.

#![allow(clippy::result_large_err)] // a refusal is the `Err` of reading: built once per command, its size costs nothing

use std::collections::HashSet;

use super::{boxed, entity, field_named, fields_after_by, item_for, list_meant, number_in, read_on, Here};
use crate::catalog::{render, Catalog};
use crate::decl::{subject_of, Class};
use crate::expr::{bind_fields, silent, Part, Step, AFTER, NOT};
use crate::grammar::Action;
use crate::outcome::{reason, Silent};
use crate::sort::{accessor, comparator};
use crate::words::{self, capital, lower_camel, subwords};

/// Words that ask for the most recent, latest, highest: the order is reversed (or the max taken).
const RECENT: &[&str] = &["recente", "recenti", "ultimo", "ultimi", "latest", "newest", "recent", "decrescente", "desc"];

pub(super) fn read(here: &Here, words: &[String]) -> Option<Part> {
    let catalog = Catalog::bennu();
    let at = words.iter().position(|w| catalog.for_word("stream", w).is_some());
    let asked = at.and_then(|i| catalog.for_word("stream", &words[i])).map(|e| e.id.as_str());
    // a search verb before it makes it a value of a search (`lista messaggi priorità media`), unless it picks one of a list
    let searched = at.is_some_and(|i| words[..i].iter().any(|w| words::verb(w).is_some()));
    let asked = asked.filter(|op| !searched || matches!(*op, "stream.first" | "stream.max" | "stream.min" | "stream.top"));
    let count_by = words.iter().any(|w| words::verb(w) == Some(Action::Count)) && words.iter().any(|w| w == "per" || w == "by");
    let op = match (asked, count_by) {
        (Some(op), _) => op,
        (None, true) => "stream.countby",
        _ => return None,
    };
    // a list in scope is the caller's: a new method has none of its own
    if here.mode == crate::expr::Mode::Method {
        return None;
    }
    let (elem, list) = list_meant(here, words)?;
    // «conta … per …» is a service's count unless the list is the one meant by name or by a pronoun
    if op == "stream.countby" && asked.is_none() && !super::pronoun(words) && !subwords(&list).iter().all(|p| words.iter().any(|w| words::names(w, p))) {
        return None;
    }
    let entity = entity(here.decls, &elem)?;
    let item = item_for(here.ctx, &elem);
    let close = here.habits.stream_close();
    let by = fields_after_by(entity, words);
    let mut step = Step { entity: elem.clone(), key: op.to_string(), ..Default::default() };
    match op {
        "stream.filter" => {
            let (cond, values) = match conditions(here, entity, &item, words, &list) {
                Ok(Some(c)) => c,
                Ok(None) => return Some(Part::Silent(chips("filtrare per cosa?", entity), None)),
                Err(p) => return Some(p),
            };
            step.expr = render("stream.filter", &[("list", &list), ("item", &item), ("cond", &cond), ("close", close)]);
            step.ret = format!("List<{elem}>");
            step.name = Some(lower_camel(&format!("{}{elem}s", values.concat())));
            step.understood.push(format!("filtra {list}: {cond}"));
        }
        "stream.group" | "stream.countby" | "stream.index" | "stream.distinct" => {
            let Some(key) = by.first().copied().or_else(|| field_said(entity, words, &list)) else { return Some(Part::Silent(chips("per quale campo?", entity), None)) };
            let (r, _) = accessor(entity, &key.1, &key.0)?;
            step.expr = render(op, &[("list", &list), ("ref", &r)]);
            let k = boxed(&key.0);
            let field = capital(&key.1);
            let (ret, name) = match op {
                "stream.group" => (format!("Map<{k}, List<{elem}>>"), format!("{}sBy{field}", lower_camel(&elem))),
                "stream.countby" => (format!("Map<{k}, Long>"), format!("{}CountBy{field}", lower_camel(&elem))),
                "stream.index" => (format!("Map<{k}, {elem}>"), format!("{}By{field}", lower_camel(&elem))),
                _ => (format!("Collection<{elem}>"), format!("distinct{elem}sBy{field}")),
            };
            step.ret = ret;
            step.name = Some(name);
            step.understood.push(format!("{} {list} per {}", op.trim_start_matches("stream."), key.1));
        }
        "stream.sum" | "stream.average" => {
            let Some(field) = by.first().copied().or_else(|| field_said(entity, words, &list)).filter(|f| numeric(&f.0)) else {
                return Some(Part::Silent(chips("sommare quale campo numerico?", entity), None));
            };
            let (r, kind) = accessor(entity, &field.1, &field.0)?;
            let decimal = field.0 == "BigDecimal";
            let kind = if kind.is_empty() { boxed_kind(&field.0) } else { kind };
            step.expr = match (op, decimal) {
                ("stream.sum", true) => render("stream.sum.decimal", &[("list", &list), ("ref", &r)]),
                _ => render(op, &[("list", &list), ("ref", &r), ("kind", kind)]),
            };
            step.ret = match (op, decimal) {
                ("stream.average", _) => "double".into(),
                (_, true) => "BigDecimal".into(),
                _ => kind.to_lowercase(),
            };
            step.name = Some(format!("{}{}", if op == "stream.sum" { "total" } else { "average" }, capital(&field.1)));
            step.understood.push(format!("{} di {} in {list}", if op == "stream.sum" { "somma" } else { "media" }, field.1));
        }
        "stream.first" => {
            let filter = match conditions(here, entity, &item, words, &list) {
                Ok(Some((cond, _))) => render("stream.where", &[("item", &item), ("cond", &cond)]),
                Ok(None) => String::new(),
                Err(p) => return Some(p),
            };
            step.expr = render("stream.first", &[("list", &list), ("filter", &filter)]);
            step.ret = format!("Optional<{elem}>");
            step.name = Some(format!("first{elem}"));
            step.understood.push(format!("il primo di {list}"));
        }
        "stream.max" | "stream.min" => {
            let key = by.first().copied().or_else(|| field_said(entity, words, &list)).or_else(|| entity.fields.iter().find(|(t, _)| t.contains("Date") || t.contains("Time") || t == "Instant"));
            let Some(key) = key else { return Some(Part::Silent(chips("rispetto a quale campo?", entity), None)) };
            let cmp = match comparator(entity, std::slice::from_ref(key), false) {
                Ok(c) => c,
                Err(why) => return Some(silent(why)),
            };
            step.expr = render(op, &[("list", &list), ("comparator", &cmp)]);
            step.ret = format!("Optional<{elem}>");
            step.name = Some(format!("{}{elem}", if op == "stream.max" { "latest" } else { "earliest" }));
            step.understood.push(format!("{} di {list} per {}", if op == "stream.max" { "il massimo" } else { "il minimo" }, key.1));
        }
        "stream.top" => {
            let n = number_in(words).unwrap_or(10).to_string();
            let reversed = words.iter().any(|w| RECENT.contains(&w.as_str()));
            let keys: Vec<(String, String)> = by.iter().map(|f| (*f).clone()).collect();
            let sorted = if keys.is_empty() {
                String::new()
            } else {
                match comparator(entity, &keys, reversed) {
                    Ok(c) => render("stream.sorted", &[("comparator", &c)]),
                    Err(why) => return Some(silent(why)),
                }
            };
            step.expr = render("stream.top", &[("list", &list), ("sorted", &sorted), ("n", &n), ("close", close)]);
            step.ret = format!("List<{elem}>");
            step.name = Some(format!("top{n}{elem}s"));
            step.understood.push(format!("i primi {n} di {list}"));
        }
        _ => return None,
    }
    step.why.push(reason(format!("la lista è «{list}»"), 0.95));
    Some(Part::Code(step))
}

/// A field named in the words other than the list's own.
fn field_said<'a>(entity: &'a Class, words: &[String], list: &str) -> Option<&'a (String, String)> {
    let skip: HashSet<String> = subwords(list).into_iter().chain(subject_of(&entity.name)).collect();
    words.iter().filter(|w| !skip.iter().any(|s| words::names(w, s))).find_map(|w| field_named(entity, w))
}

fn numeric(ty: &str) -> bool {
    matches!(ty, "long" | "int" | "double" | "float" | "short" | "Long" | "Integer" | "Double" | "Float" | "BigDecimal")
}

fn boxed_kind(ty: &str) -> &'static str {
    match ty {
        "Long" => "Long",
        "Integer" | "Short" => "Int",
        _ => "Double",
    }
}

fn chips(why: &str, entity: &Class) -> Silent {
    Silent::with_chips(why, format!("Campi di {}:", entity.name), entity.fields.iter().map(|f| f.1.clone()).collect(), "")
}

/// The conditions the values in the words make on the entity's fields, joined: `item.getStatus() == MessageStatus.DRAFT &&
/// item.isActive()`. `None` when the words give no value.
pub(super) fn conditions(here: &Here, entity: &Class, item: &str, words: &[String], list: &str) -> Result<Option<(String, Vec<String>)>, Part> {
    let catalog = Catalog::bennu();
    let rest: Vec<String> = words.iter().filter(|w| catalog.for_word("stream", w).is_none() && w.as_str() != "per" && w.as_str() != "by").cloned().collect();
    let subject: HashSet<String> = subwords(list).into_iter().chain(subject_of(&entity.name)).collect();
    let b = bind_fields(here.decls, here.ctx, here.habits, &entity.name, &entity.fields, &rest, &subject)?;
    if b.set.is_empty() {
        return Ok(None);
    }
    if !b.asks.is_empty() {
        return Err(silent("un valore vale per più campi: nomina il campo"));
    }
    let mut conds: Vec<String> = Vec::new();
    for (k, value) in &b.set {
        let (ty, name) = &entity.fields[*k];
        let Some((r, _)) = accessor(entity, name, ty) else { return Err(silent(format!("{} non ha un getter per «{name}»", entity.name))) };
        let get = read_on(item, &r);
        let (not, value) = match value.strip_prefix(NOT) {
            Some(v) => (true, v),
            None => (false, value.as_str()),
        };
        let cond = if let Some(date) = value.strip_prefix(AFTER) {
            render("cond.after", &[("get", &get), ("value", date)])
        } else if ty == "boolean" || ty == "Boolean" {
            let flag = render("cond.flag", &[("get", &get)]);
            if (value == "true") != not { flag } else { render("cond.not", &[("cond", &flag)]) }
        } else if ty == "String" || value.starts_with('"') || boxed(ty) == *ty && !here.decls.class(ty).is_some_and(|c| c.is_enum()) {
            let eq = render("cond.equals.object", &[("get", &get), ("value", value)]);
            if not { render("cond.not", &[("cond", &eq)]) } else { eq }
        } else {
            render(if not { "cond.not.equals" } else { "cond.equals" }, &[("get", &get), ("value", value)])
        };
        conds.push(cond);
    }
    Ok(Some((conds.join(&render("cond.and", &[])), b.values)))
}
