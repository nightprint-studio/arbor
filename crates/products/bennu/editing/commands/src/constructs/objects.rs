//! An object made or changed from the words: `crea messaggio bozza mittente mario` → its builder when it has one, else `new`
//! and a setter per field said; `imposta stato inviato su messaggio` → the setters on the variable in scope.

#![allow(clippy::result_large_err)] // a refusal is the `Err` of reading: built once per command, its size costs nothing

use std::collections::HashSet;

use super::{entity, Here};
use crate::catalog::{render, Catalog};
use crate::decl::{subject_of, Class};
use crate::expr::{bind_builder, bind_fields, silent, Part, Step, NOT};
use crate::outcome::reason;
use crate::sort::entity_named;
use crate::words::{capital, lower_camel, names, subwords};

/// Whether the class has a setter for `field`: its own, or Lombok's.
fn setter_of(c: &Class, field: &str) -> Option<String> {
    let name = format!("set{}", capital(field));
    let lombok = c.annotations.iter().any(|a| matches!(a.as_str(), "Data" | "Setter"));
    (lombok || c.methods.iter().any(|m| m.name == name && m.params.len() == 1)).then_some(name)
}

/// The words without the ones that asked for the construct.
fn without(words: &[String], id: &str) -> Vec<String> {
    let e = Catalog::bennu().get(id);
    words.iter().filter(|w| !e.words.contains(w)).cloned().collect()
}

/// One `var.setField(value);` per field the binding set.
fn setters(c: &Class, var: &str, set: &std::collections::BTreeMap<usize, String>) -> Result<Vec<String>, Part> {
    let mut lines = Vec::new();
    for (k, value) in set {
        let field = &c.fields[*k].1;
        if value.starts_with(NOT) {
            return Err(silent(format!("«{field}»: un valore negato non si assegna")));
        }
        let Some(setter) = setter_of(c, field) else { return Err(silent(format!("{} non ha un setter per «{field}»", c.name))) };
        lines.push(render("object.set", &[("var", var), ("setter", &setter), ("value", value)]));
    }
    Ok(lines)
}

pub(super) fn create(here: &Here, words: &[String]) -> Option<Part> {
    let asks = Catalog::bennu().get("object.create");
    if !words.iter().any(|w| asks.words.contains(w)) {
        return None;
    }
    // the class whose whole name is said, the longest one (`customer ref` is CustomerRef, not Customer)
    let said = |p: &String| words.iter().any(|w| names(w, p));
    let c = here.decls.all().filter(|c| entity(here.decls, &c.name).is_some() && subwords(&c.name).iter().all(said)).max_by_key(|c| subwords(&c.name).len()).or_else(|| entity_named(here.decls, here.ctx, words).filter(|c| entity(here.decls, &c.name).is_some()))?;
    let rest = without(words, "object.create");
    let subject: HashSet<String> = subwords(&c.name).into_iter().chain(subject_of(&c.name)).collect();
    let name_of = |values: &[String]| lower_camel(&format!("{}{}", values.concat(), c.name));
    if here.decls.builder_setters(&c.name).is_some() {
        let (expr, b) = match bind_builder(here.decls, here.ctx, here.habits, here.mode, &c.name, &rest, &subject) {
            Ok(x) => x,
            Err(p) => return Some(p),
        };
        let mut why = b.why;
        why.insert(0, reason(format!("{} ha un builder: lo uso", c.name), 0.95));
        return Some(Part::Code(Step { key: "object.create".into(), asks: b.asks, name: Some(name_of(&b.values)), expr, ret: c.name.clone(), entity: c.name.clone(), values: b.values, params: b.params, why, understood: vec![format!("nuovo {}", c.name)], ..Default::default() }));
    }
    let b = match bind_fields(here.decls, here.ctx, here.habits, &c.name, &c.fields, &rest, &subject) {
        Ok(b) => b,
        Err(p) => return Some(p),
    };
    let var = name_of(&b.values);
    let mut lines = vec![render("statement.declare", &[("type", &here.ctx.local(&c.name)), ("name", &var), ("expr", &render("object.new", &[("type", &c.name)]))])];
    match setters(c, &var, &b.set) {
        Ok(more) => lines.extend(more),
        Err(p) => return Some(p),
    }
    let mut why = b.why;
    why.insert(0, reason(format!("{} non ha un builder: new e un setter per campo", c.name), 0.9));
    Some(Part::Code(Step { key: "object.create".into(), asks: b.asks, expr: lines.join("\n"), block: true, name: Some(var), ret: c.name.clone(), entity: c.name.clone(), values: b.values, why, understood: vec![format!("nuovo {}", c.name)], ..Default::default() }))
}

pub(super) fn set(here: &Here, words: &[String]) -> Option<Part> {
    let asks = Catalog::bennu().get("object.set");
    if !words.iter().any(|w| asks.words.contains(w)) {
        return None;
    }
    // the variable changed: named by its name or its type's, else the only object in scope
    let objects: Vec<(&Class, &String)> = here.ctx.vars.iter().chain(&here.ctx.fields).filter_map(|(t, n)| Some((entity(here.decls, t)?, n))).collect();
    let said = |w: &str| words.iter().any(|t| names(t, w));
    let named: Vec<&(&Class, &String)> = objects.iter().filter(|(c, n)| subwords(n).iter().all(|p| said(p)) || subject_of(&c.name).iter().all(|p| said(p))).collect();
    let (c, var) = match named.as_slice() {
        [one] => **one,
        _ if objects.len() == 1 => objects[0],
        _ => return None,
    };
    let rest = without(words, "object.set");
    let subject: HashSet<String> = subwords(var).into_iter().chain(subwords(&c.name)).collect();
    let b = bind_fields(here.decls, here.ctx, here.habits, &c.name, &c.fields, &rest, &subject).ok().filter(|b| !b.set.is_empty())?;
    let lines = setters(c, var, &b.set).ok()?;
    let mut why = b.why;
    why.insert(0, reason(format!("l’oggetto è «{var}»"), 0.95));
    Some(Part::Code(Step { key: "object.set".into(), asks: b.asks, expr: lines.join("\n"), block: true, entity: c.name.clone(), values: b.values, why, understood: vec![format!("imposta {}", b.told.join(", "))], ..Default::default() }))
}
