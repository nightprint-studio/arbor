//! Go-to from a word inside a query to what it names: an entity, or — the part that was missing — the
//! **field** it addresses.
//!
//! The only answer a query used to give was the entity it selects from, whatever the caret was on, so
//! a Ctrl+click on `o.customerName` opened `Order.java` at the class and left the reader to find the
//! line. Now the word under the caret decides:
//!
//! | Caret on | Goes to |
//! |---|---|
//! | `o` in `from Order o`, or an entity's name | the entity |
//! | `customerName` in `o.customerName` / `o.customer.name` | that field, in the class (or the mapped superclass) that declares it |
//! | a native `COL_NAME` of `alias.COL_NAME`, or bare | the field whose column that is |
//! | a table or alias of a native query | the entity it maps |
//!
//! A word that names nothing the model knows gives no target here, and the caller falls back to the
//! entity the query selects from, as before.

use bennu_ext::prelude::ExtTarget;

use crate::hql_complete::aliases;
use crate::model::{Entity, EntityField, JpaModel, QueryDef};

/// The dotted word around `at` in `text`: each segment's span, and which one the caret is in.
fn dotted_word(text: &str, at: usize) -> Option<(Vec<(usize, usize)>, usize)> {
    let bytes = text.as_bytes();
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$';
    let at = at.min(bytes.len());
    // The segment under the caret — or just before it, a caret at the end of a word being on it.
    let mut from = at;
    while from > 0 && is_word(bytes[from - 1]) {
        from -= 1;
    }
    let mut to = at;
    while to < bytes.len() && is_word(bytes[to]) {
        to += 1;
    }
    if from == to {
        return None;
    }
    // Segments to the left: `a.b.` before it.
    let mut segments = vec![(from, to)];
    let mut start = from;
    while start >= 2 && bytes[start - 1] == b'.' && is_word(bytes[start - 2]) {
        let end = start - 1;
        let mut s = end;
        while s > 0 && is_word(bytes[s - 1]) {
            s -= 1;
        }
        segments.insert(0, (s, end));
        start = s;
    }
    let caret = segments.len() - 1;
    // And to the right: `.c.d` after it — the path is the whole chain, the caret is in one of them.
    let mut end = to;
    while end + 1 < bytes.len() && bytes[end] == b'.' && is_word(bytes[end + 1]) {
        let s = end + 1;
        let mut e = s;
        while e < bytes.len() && is_word(bytes[e]) {
            e += 1;
        }
        segments.push((s, e));
        end = e;
    }
    Some((segments, caret))
}

/// The class that declares `name` among `entity`'s own fields and its mapped superclasses', with the field.
fn declared<'m>(model: &'m JpaModel, entity: &'m Entity, name: &str) -> Option<(&'m Entity, &'m EntityField)> {
    let mut current = entity;
    for _ in 0..8 {
        if let Some(f) = current.fields.iter().find(|f| f.name == name && !f.transient) {
            return Some((current, f));
        }
        if current.extends.is_empty() {
            return None;
        }
        let parent = model.entity(&current.extends)?;
        if parent.fqcn == current.fqcn {
            return None;
        }
        current = parent;
    }
    None
}

fn entity_target(e: &Entity) -> ExtTarget {
    ExtTarget { file: e.file.clone(), offset: e.offset, label: e.simple.clone(), detail: "@Entity".into() }
}

fn field_target(owner: &Entity, f: &EntityField) -> ExtTarget {
    ExtTarget {
        file: owner.file.clone(),
        offset: f.offset,
        label: format!("{}.{}", owner.simple, f.name),
        detail: if f.relation.is_empty() { f.type_text.clone() } else { format!("{} → {}", f.relation, f.target) },
    }
}

/// Where the word at `offset` (a position in the **file**) of query `q` leads.
pub fn target(model: &JpaModel, q: &QueryDef, offset: usize) -> Option<ExtTarget> {
    if offset < q.start || offset > q.end {
        return None;
    }
    let text = &q.text;
    let (segments, caret) = dotted_word(text, offset - q.start)?;
    let word = |i: usize| &text[segments[i].0..segments[i].1];
    if q.native {
        let qualifier = (caret > 0).then(|| word(caret - 1));
        let (entity, field) = crate::sql_complete::navigate(model, text, qualifier, word(caret))?;
        return Some(match field {
            Some(f) => {
                let (owner, own) = declared(model, entity, &f.name).unwrap_or((entity, f));
                field_target(owner, own)
            }
            None => entity_target(entity),
        });
    }
    let scope = aliases(model, text);
    // The head: an alias of the query, or an entity written by name.
    let mut current: &Entity = match scope.get(word(0)) {
        Some(e) => *e,
        None => model.entity(word(0))?,
    };
    if caret == 0 {
        return Some(entity_target(current));
    }
    for i in 1..=caret {
        let (owner, field) = declared(model, current, word(i))?;
        if i == caret {
            return Some(field_target(owner, field));
        }
        if !field.is_navigable() {
            return None;
        }
        current = model.entity(&field.target)?;
    }
    None
}


/// Every place in query `q` (offsets in the **file**) where `field` of the entity `owner_fqcn` is written —
/// the spans a rename of that field has to rewrite. Resolved exactly as [`target`] resolves them, so a
/// same-named field of another entity, a column of a native query and a word inside a string literal are
/// never touched. A field of a mapped superclass is found through the entities that inherit it.
pub fn field_spans(model: &JpaModel, q: &QueryDef, owner_fqcn: &str, field: &str) -> Vec<(usize, usize)> {
    if q.native {
        return Vec::new();
    }
    let text = &q.text;
    let bytes = text.as_bytes();
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$';
    let scope = aliases(model, text);
    let mut out = Vec::new();
    let (mut i, mut quoted) = (0usize, false);
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' {
            quoted = !quoted;
            i += 1;
            continue;
        }
        // A chain starts at a word that does not continue another one, a parameter or a dotted path.
        let starts = !quoted
            && is_word(b)
            && !b.is_ascii_digit()
            && (i == 0 || !(is_word(bytes[i - 1]) || matches!(bytes[i - 1], b'.' | b':' | b'?')));
        if !starts {
            i += 1;
            continue;
        }
        let Some((segments, _)) = dotted_word(text, i) else {
            i += 1;
            continue;
        };
        let word = |k: usize| &text[segments[k].0..segments[k].1];
        let mut current: Option<&Entity> = match scope.get(word(0)) {
            Some(e) => Some(*e),
            None => model.entity(word(0)),
        };
        for k in 1..segments.len() {
            let Some(entity) = current else { break };
            let Some((declaring, f)) = declared(model, entity, word(k)) else { break };
            if declaring.fqcn == owner_fqcn && f.name == field {
                out.push((q.start + segments[k].0, q.start + segments[k].1));
            }
            current = if f.is_navigable() { model.entity(&f.target) } else { None };
        }
        i = segments.last().map_or(i + 1, |s| s.1.max(i + 1));
    }
    out
}

#[cfg(test)]
mod tests;
