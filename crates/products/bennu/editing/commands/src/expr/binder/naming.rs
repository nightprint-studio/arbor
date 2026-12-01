//! How the command's words name a slot: its whole name, each word of a name of several, an alias, or — roughly — a
//! synonym, a start, one letter off.

use super::{Binder, Bound, SlotDef};
use crate::expr::values::{constants_for, is_bool, negating};
use crate::words::{self, names, subwords, NEGATIONS};

/// How many command words starting at `at` name `slot`: its whole name in one word (`stato` → `status`), or each word of a
/// name of several (`data creazione` → `dataCreazione`, `partial name` → `partialName`). `0` when they do not.
/// [`naming`] on a slot, its aliases included: one of them said names it.
pub(super) fn named_by(words: &[String], at: usize, slot: &SlotDef) -> usize {
    let by_name = naming(words, at, &slot.name);
    if by_name == 0 && slot.aliases.iter().any(|a| names(&words[at], a)) {
        1
    } else {
        by_name
    }
}

fn naming(words: &[String], at: usize, slot: &str) -> usize {
    let parts = subwords(slot);
    if parts.len() > 1 && at + parts.len() <= words.len() && parts.iter().zip(&words[at..]).all(|(p, w)| names(w, p)) {
        return parts.len();
    }
    // Italian puts the head first: `data creazione` for `creationDate`
    if parts.len() == 2 && at + 2 <= words.len() && names(&words[at], &parts[1]) && names(&words[at + 1], &parts[0]) {
        return 2;
    }
    if names(&words[at], slot) {
        return 1;
    }
    // a name written as one word (`username`) is named by its head (`user`, `utente`): the word or what it means starts it
    let lower = slot.to_lowercase();
    let w = &words[at];
    usize::from(parts.len() == 1 && lower.chars().count() >= 6 && words::meanings(w).iter().any(|m| m.chars().count() >= 4 && lower.starts_with(m.as_str()) && lower.len() > m.len()))
}

/// Of several slots a word fits, the ones it most likely means: inside the object just named, else on the first level,
/// else all of them.
pub(in crate::expr) fn preferred(slots: &[SlotDef], cands: Vec<usize>, inside: Option<usize>) -> Vec<usize> {
    if let Some(p) = inside {
        let within: Vec<usize> = cands.iter().copied().filter(|k| slots[*k].parent == Some(p)).collect();
        if !within.is_empty() {
            return within;
        }
    }
    let top: Vec<usize> = cands.iter().copied().filter(|k| slots[*k].parent.is_none()).collect();
    if top.is_empty() { cands } else { top }
}

/// The fields a word names only roughly.
pub(super) enum Rough {
    None,
    One(usize),
    /// Several, by name: the chips to choose from.
    Many(Vec<String>),
}

impl Binder<'_> {
    /// The field the word at `at` names roughly ([`words::names_roughly`]): a synonym, a start, one letter off. Never a word
    /// that is a value (a constant, a flag's adjective), never while a text is being read, never a field already filled.
    pub(super) fn roughly_named(&self, slots: &[SlotDef], words: &[String], at: usize, inside: Option<usize>, b: &Bound) -> Rough {
        let w = &words[at];
        if w.chars().count() < 2 || w.chars().any(|c| c.is_ascii_digit()) || constants_for(self.decls, words, at).0 > 0 {
            return Rough::None;
        }
        if slots.iter().any(|s| is_bool(&s.ty) && names(w, &s.name)) {
            return Rough::None;
        }
        let cands: Vec<usize> = (0..slots.len())
            .filter(|k| !negating(&slots[*k].name) && !b.set.contains_key(k))
            .filter(|k| {
                subwords(&slots[*k].name).iter().chain(&slots[*k].aliases).any(|p| words::names_roughly(w, p))
                    // a word of no language (`tipcom`) written for the whole name: `tipologiaComunicazione`
                    || (arbor_phrase::prelude::is_project_name(w) && arbor_phrase::prelude::names_identifier(w, &slots[*k].name))
            })
            .collect();
        let cands = preferred(slots, cands, inside);
        match cands.as_slice() {
            [] => Rough::None,
            [one] => Rough::One(*one),
            many => Rough::Many(many.iter().map(|k| slots[*k].name.clone()).collect()),
        }
    }
}

/// A word that glues a command and says nothing of a value: a verb, a filler, a negation.
pub(super) fn glue(w: &str) -> bool {
    words::is_verb(w) || words::is_filler(w) || NEGATIONS.contains(&w)
}
