//! The constructs a command writes around what is in scope, from Bennu's catalog: an object made or changed, a list in scope
//! filtered, grouped, counted, summed; a value that may be absent; a guard; a loop over pages, a batch, a retry.
//!
//! What is written is the catalog's; what is read here is only which list, which entity, which field and which values the
//! words say. Each reader answers `None` when the words are not for it, and the call templates read them next.

// `se l'ordine è evaso … allora …`, `valida che …`: a condition on an object in scope.
mod conditional;
mod flow;
mod objects;
// A whole request on a list, read as one sentence: filtered, sorted, cut, summed.
pub(crate) mod pipeline;
mod reuse;
mod streams;

use crate::decl::{Class, Decls, Kind};
use crate::expr::{Ctx, Mode, Part};
use crate::habits::Habits;
use crate::templates::{Site, Templates};
use crate::words::{self, lower_camel, names, subwords};

/// What a construct reads with.
pub(crate) struct Here<'a> {
    pub decls: &'a Decls,
    pub templates: &'a Templates,
    pub ctx: &'a Ctx,
    pub habits: &'a dyn Habits,
    pub mode: Mode,
    pub site: Site<'a>,
}

/// The construct the words ask for, if any.
pub(crate) fn read(here: &Here, words: &[String]) -> Option<Part> {
    conditional::conditional(here, words)
        .or_else(|| conditional::validate(here, words))
        .or_else(|| flow::throw(here, words))
        .or_else(|| flow::absent(here, words))
        .or_else(|| flow::retry(here, words))
        .or_else(|| flow::pages(here, words))
        .or_else(|| flow::batch(here, words))
        .or_else(|| flow::guard(here, words))
        .or_else(|| objects::create(here, words))
        .or_else(|| objects::set(here, words))
        // a list in scope asked about in a whole sentence; in a new method the project's own calls are asked first (`expr::run`)
        .or_else(|| (here.mode == Mode::Expr).then(|| pipeline::read_first(here, words)).flatten())
        .or_else(|| streams::read(here, words))
}

/// `List<Message>` → `Message`.
pub(crate) fn element_of(ty: &str) -> Option<&str> {
    ["List<", "Set<", "Collection<", "Iterable<"].iter().find_map(|p| ty.strip_prefix(p)?.strip_suffix('>'))
}

/// A verb with the pronoun attached (`filtrali`, `raggruppale`): it acts on the list just computed.
pub(crate) fn pronoun(words: &[String]) -> bool {
    words.iter().any(|w| w.len() > 4 && (w.ends_with("li") || w.ends_with("le")) && (words::is_verb(w) || crate::catalog::Catalog::bennu().knows(w)))
}

/// The list in scope the words mean: named by its own name or its element's, else — with a pronoun — the last one.
pub(crate) fn list_meant(here: &Here, words: &[String]) -> Option<(String, String)> {
    let lists: Vec<(String, String)> = here.ctx.vars.iter().chain(&here.ctx.fields).filter_map(|(t, n)| Some((element_of(t)?.to_string(), n.clone()))).collect();
    let said = |w: &str| words.iter().any(|t| names(t, w));
    // by its name, or by the words of the call that filled it
    let filled = |n: &str| here.ctx.var_words.iter().any(|(v, ws)| v == n && ws.iter().any(|w| w.chars().count() > 3 && said(w)));
    let by_name: Vec<&(String, String)> = lists.iter().filter(|(_, n)| subwords(n).iter().all(|p| said(p)) || filled(n)).collect();
    if let [one] = by_name.as_slice() {
        return Some((*one).clone());
    }
    let by_element: Vec<&(String, String)> = lists.iter().filter(|(e, _)| subwords(e).last().is_some_and(|p| said(p))).collect();
    match by_element.as_slice() {
        [one] => return Some((*one).clone()),
        [_, ..] => return by_element.last().map(|l| (*l).clone()),
        [] => {}
    }
    if pronoun(words) {
        return here.ctx.vars.iter().rev().find_map(|(t, n)| Some((element_of(t)?.to_string(), n.clone())));
    }
    None
}

/// The class a construct works on: not a service, an enum or an interface — a thing with fields.
pub(crate) fn entity<'a>(decls: &'a Decls, name: &str) -> Option<&'a Class> {
    decls.class(name).filter(|c| !c.is_enum() && c.kind != Kind::Interface && !c.fields.is_empty())
}

/// The field a word names: by its name, by the last word of a short name (`data` for `createdDate`), or by its type
/// (`data` for a `LocalDate`).
pub(crate) fn field_named<'a>(entity: &'a Class, w: &str) -> Option<&'a (String, String)> {
    entity
        .fields
        .iter()
        .find(|(_, n)| names(w, n) || subwords(n).last().is_some_and(|l| names(w, l) && subwords(n).len() <= 2))
        .or_else(|| entity.fields.iter().find(|(t, _)| t != "String" && subwords(t).iter().any(|s| names(w, s))))
}

/// The fields after «per» / «by»: what a list is grouped, summed, sorted by.
pub(crate) fn fields_after_by<'a>(entity: &'a Class, words: &[String]) -> Vec<&'a (String, String)> {
    let Some(at) = words.iter().position(|w| w == "per" || w == "by") else { return Vec::new() };
    let mut out: Vec<&(String, String)> = Vec::new();
    for w in &words[at + 1..] {
        if let Some(f) = field_named(entity, w) {
            if !out.contains(&f) {
                out.push(f);
            }
        }
    }
    out
}

/// The lambda's variable for an element of `entity`: its name, unless a variable already has it.
pub(crate) fn item_for(ctx: &Ctx, entity: &str) -> String {
    let name = lower_camel(entity);
    if ctx.vars.iter().chain(&ctx.fields).any(|(_, n)| *n == name) {
        name.chars().next().map(String::from).unwrap_or(name)
    } else {
        name
    }
}

/// `item.getSender()` from `Message::getSender`.
pub(crate) fn read_on(item: &str, reference: &str) -> String {
    format!("{item}.{}()", reference.rsplit("::").next().unwrap_or(reference))
}

/// A number said in the words (`primi 10`, `a blocchi di 500`).
pub(crate) fn number_in(words: &[String]) -> Option<u32> {
    words.iter().find_map(|w| w.parse::<u32>().ok())
}

/// A primitive's box, for a map's key.
pub(crate) fn boxed(ty: &str) -> String {
    match ty {
        "long" => "Long",
        "int" => "Integer",
        "double" => "Double",
        "float" => "Float",
        "boolean" => "Boolean",
        "short" => "Short",
        "byte" => "Byte",
        "char" => "Character",
        other => other,
    }
    .to_string()
}

#[cfg(test)]
mod tests;
