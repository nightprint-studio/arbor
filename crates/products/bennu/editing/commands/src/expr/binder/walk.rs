//! The walk over a command's words: each word offered, left to right, to the steps a value is read by — a date said in
//! words, a field named, a text, a number, a constant, a flag's adjective.

use std::collections::HashSet;

use super::naming::{glue, named_by, preferred, Rough};
use super::{Binder, Bound, SlotDef, Walk, AFTER, TEXT_ONLY, WRAPPED};
use crate::expr::values::{constants_for, date_said, is_bool, is_date, negating, number_literal, RANGE_START};
use crate::expr::{silent, Part};
use crate::outcome::{reason, Silent};
use crate::words::{self, capital, names, same, subwords, NEGATIONS, PAGED};

impl Binder<'_> {
    /// Binds the command's words to `slots`. `subject` words name the service and are skipped.
    ///
    /// Left to right, each word is offered to the steps a value is read by — a date said in words, a field named (what
    /// follows is its value), a text for the text field just named, a number for a numeric one, a constant, a flag's
    /// adjective — and the first that takes it says where the next word is. A word none takes stops the binding: the
    /// refusal says which, so a correction can be tried on it.
    pub(in crate::expr) fn bind(&self, slots: &[SlotDef], words: &[String], subject: &HashSet<String>) -> Result<Bound, Part> {
        let mut st = Walk::default();
        // a negation applies to the word after it, fillers skipped
        for at in (0..words.len()).filter(|&i| NEGATIONS.contains(&words[i].as_str())) {
            match (at + 1..words.len()).find(|&j| !words::is_filler(&words[j])) {
                Some(j) => {
                    st.negated.insert(j);
                }
                None => return Err(silent(format!("«{}» non esclude niente: manca il valore dopo", words[at]))),
            }
        }
        let mut i = 0;
        while i < words.len() {
            if let Some(next) = self.date_step(&mut st, slots, words, i) {
                i = next;
                continue;
            }
            if self.skips(slots, words, subject, i) {
                i += 1;
                continue;
            }
            let next = match self.field_step(&mut st, slots, words, i)? {
                Some(next) => Some(next),
                None => match self.text_step(&mut st, slots, words, i)? {
                    Some(next) => Some(next),
                    None => match self.number_step(&mut st, slots, words, i) {
                        Some(next) => Some(next),
                        None => match self.constant_step(&mut st, slots, words, i)? {
                            Some(next) => Some(next),
                            None => self.flag_step(&mut st, slots, words, i),
                        },
                    },
                },
            };
            match next {
                Some(next) => i = next,
                None => return Err(self.not_understood(&st, slots, words, i)),
            }
        }
        let mut b = st.b;
        if let Some(k) = st.pending {
            if st.pending_not {
                return Err(silent(format!("«{}» è negato, ma non c’è un valore da escludere", slots[k].name)));
            }
            let v = self.fill_missing(&slots[k], &mut b)?;
            b.set.insert(k, v);
            b.used += 1;
        }
        if st.excluded < st.negated.len() {
            return Err(silent("una negazione che non esclude nessun valore"));
        }
        Ok(b)
    }

    /// A date said in words (`ultimi 7 giorni`, `oggi`) goes to the date field it fits: the one just named, else the one
    /// that says where a range starts (`createdFrom`), else the only one.
    fn date_step(&self, st: &mut Walk, slots: &[SlotDef], words: &[String], i: usize) -> Option<usize> {
        let (len, entry, n) = date_said(words, i)?;
        let dates: Vec<usize> = (0..slots.len()).filter(|k| is_date(&slots[*k].ty) && !st.b.set.contains_key(k)).collect();
        let k = st
            .pending
            .filter(|k| is_date(&slots[*k].ty))
            .or_else(|| dates.iter().copied().find(|k| subwords(&slots[*k].name).iter().any(|p| RANGE_START.contains(&p.as_str()))))
            .or_else(|| (dates.len() == 1).then(|| dates[0]))?;
        if st.pending == Some(k) {
            st.pending = None;
        }
        let value = entry.render(&[("type", &slots[k].ty), ("n", &n)]);
        st.b.told.push(format!("{} = {}", slots[k].label(slots), words[i..i + len].join(" ")));
        st.b.why.push(reason(format!("«{}» è una data per {}", words[i..i + len].join(" "), slots[k].name), 0.9));
        st.b.set.insert(k, if self.negatable { format!("{AFTER}{value}") } else { value });
        st.b.used += 1;
        Some(i + len)
    }

    /// A word that says nothing of a value: a verb, a filler, a negation (read already), a paging word that names no slot,
    /// a word of the service's subject (unless it starts a field's name: `header name` on `HttpHeaders`).
    fn skips(&self, slots: &[SlotDef], words: &[String], subject: &HashSet<String>, i: usize) -> bool {
        let w = &words[i];
        let starts_value = constants_for(self.decls, words, i).0 == 2;
        let paging = PAGED.contains(&w.as_str()) && !slots.iter().any(|x| named_by(words, i, x) > 0);
        let starts_name = slots.iter().any(|x| named_by(words, i, x) > 1);
        !starts_value && (glue(w) || paging || (!starts_name && subject.iter().any(|s| names(w, s))))
    }

    /// A field named — by its words, the longest name said winning (`data creazione` over `data`), or roughly (`tipo` for
    /// `tipologia`): a flag is set by it, an object with fields of its own is looked into, any other waits for its value.
    fn field_step(&self, st: &mut Walk, slots: &[SlotDef], words: &[String], i: usize) -> Result<Option<usize>, Part> {
        let w = &words[i];
        let lens: Vec<usize> = slots.iter().map(|x| if negating(&x.name) { 0 } else { named_by(words, i, x) }).collect();
        let mut longest = lens.iter().copied().max().unwrap_or(0);
        let mut named: Vec<usize> = (0..slots.len()).filter(|&k| longest > 0 && lens[k] == longest).collect();
        // no field named exactly: one named roughly, when the word is no value and only one fits
        if named.is_empty() && !st.pending.is_some_and(|k| slots[k].ty == "String") {
            match self.roughly_named(slots, words, i, st.inside, &st.b) {
                Rough::One(k) => {
                    st.b.why.push(reason(format!("«{w}» letto come il campo {}", slots[k].label(slots)), 0.85));
                    named = vec![k];
                    longest = 1;
                }
                Rough::Many(names) => {
                    return Err(Part::Silent(Silent::with_chips(format!("«{w}» può essere più campi: nominane uno"), "Quale campo?", names, w.clone()), None));
                }
                Rough::None => {}
            }
        }
        let Some(&k) = preferred(slots, named, st.inside).first() else { return Ok(None) };
        let next = i + longest;
        // a field named again (`direction snake direction south`, `message test message`): the same field
        if st.b.set.contains_key(&k) && !slots.iter().any(|x| x.parent == Some(k)) {
            return Ok(Some(next));
        }
        if let Some(p) = st.pending.take().filter(|p| *p != k) {
            let v = self.fill_missing(&slots[p], &mut st.b)?;
            st.b.set.insert(p, v);
        }
        // an object with fields of its own: not a value to wait for, a place to look in
        if slots.iter().any(|x| x.parent == Some(k)) {
            st.inside = Some(k);
            return Ok(Some(next));
        }
        if is_bool(&slots[k].ty) {
            let not = st.negated.contains(&i);
            st.excluded += usize::from(not);
            st.b.values.push(format!("{}{}", if not { "Not" } else { "" }, capital(&slots[k].name)));
            st.b.told.push(format!("{} = {}", slots[k].name, !not));
            st.b.set.insert(k, (!not).to_string());
            st.b.used += 1;
        } else {
            st.pending = Some(k);
            st.pending_not = st.negated.contains(&i);
        }
        Ok(Some(next))
    }

    /// Whether the word at `i` is a `String` constant meant as one (`stato bozza` with `Costanti.STATO_BOZZA` is that
    /// constant, not the text): when the constant names the field just named, or nothing but it follows — a constant word
    /// inside a longer text is text (`natale a tutti`).
    fn string_constant_at(&self, st: &Walk, slots: &[SlotDef], words: &[String], i: usize) -> bool {
        let (len, hits) = constants_for(self.decls, words, i);
        let named_field = |k: usize| hits.iter().any(|h| h.2 == "String" && subwords(&slots[k].name).iter().all(|p| subwords(&h.1).iter().any(|w| same(w, p))));
        let next = (i + len..words.len()).find(|&j| !words::is_filler(&words[j]));
        let alone = next.map_or(true, |j| words::is_verb(&words[j]) || slots.iter().any(|s| named_by(words, j, s) > 0) || constants_for(self.decls, words, j).0 > 0);
        let text_only = st.pending.is_some_and(|k| self.hints.get(k).is_some_and(|h| h == TEXT_ONLY));
        !text_only && hits.iter().any(|h| h.2 == "String") && (st.pending.map_or(true, named_field) || alone)
    }

    /// The text of the text field just named: its words run to the next word the engine knows (`codice like A1` and
    /// `codice contiene A1` a part of the text, through the wrapper's «like» factory).
    fn text_step(&self, st: &mut Walk, slots: &[SlotDef], words: &[String], i: usize) -> Result<Option<usize>, Part> {
        let Some(k) = st.pending.filter(|&k| slots[k].ty == "String") else { return Ok(None) };
        if self.string_constant_at(st, slots, words, i) {
            return Ok(None);
        }
        if st.pending_not {
            return Err(silent(format!("escludere un testo da «{}» non si può", slots[k].name)));
        }
        let like = slots[k].wrap_like.clone().filter(|_| matches!(words[i].as_str(), "like" | "contiene" | "contenente" | "simile" | "contains" | "containing"));
        let start = if like.is_some() { i + 1 } else { i };
        // the first word after the field is its text even if it is also a constant elsewhere (`text promemoria`); the next
        // ones until a word that means something else — a constant ends it only when another free slot can take it
        let takes_constant = |j: usize| {
            let hits = constants_for(self.decls, words, j).1;
            (0..slots.len()).any(|o| o != k && !st.b.set.contains_key(&o) && hits.iter().any(|h| h.2 == slots[o].ty))
        };
        let mut j = start;
        while j < words.len() && !glue(&words[j]) && (j == start || !takes_constant(j)) && !slots.iter().any(|s| named_by(words, j, s) > 0) {
            j += 1;
        }
        if j == start {
            // nothing to take as text: the field's value from what is at hand, and the word read again for what it is
            let v = self.fill_missing(&slots[k], &mut st.b)?;
            st.b.set.insert(k, v);
            st.pending = None;
            return Ok(Some(start));
        }
        let txt = words[start..j].iter().map(|w| words::cased(w)).collect::<Vec<_>>().join(" ");
        st.b.why.push(reason(format!("«{txt}» preso come testo per {}", slots[k].name), 0.9));
        st.b.told.push(format!("{} = \"{txt}\"", slots[k].label(slots)));
        st.b.set.insert(k, match &like {
            Some(f) => format!("{WRAPPED}{f}(\"{txt}\")"),
            None => format!("\"{txt}\""),
        });
        st.b.used += 1;
        st.pending = None;
        Ok(Some(j))
    }

    /// A number for the numeric field just named (`id 5`, `priorità 3`): the literal its type takes.
    fn number_step(&self, st: &mut Walk, slots: &[SlotDef], words: &[String], i: usize) -> Option<usize> {
        let w = &words[i];
        let lit = st.pending.filter(|_| !st.pending_not).and_then(|k| number_literal(w, &slots[k].ty))?;
        let k = st.pending.take().expect("filtered");
        st.b.why.push(reason(format!("«{w}» preso come numero per {}", slots[k].name), 0.95));
        st.b.told.push(format!("{} = {lit}", slots[k].label(slots)));
        st.b.set.insert(k, lit);
        st.b.used += 1;
        Some(i + 1)
    }

    /// A boolean slot by its adjective (`attivi`), negated by a `non` before it.
    fn flag_step(&self, st: &mut Walk, slots: &[SlotDef], words: &[String], i: usize) -> Option<usize> {
        let w = &words[i];
        let flags: Vec<usize> = (0..slots.len()).filter(|&k| is_bool(&slots[k].ty) && names(w, &slots[k].name)).collect();
        let &k = preferred(slots, flags, st.inside).first()?;
        let not = st.negated.contains(&i);
        st.excluded += usize::from(not);
        st.b.why.push(reason(format!("«{w}» letto come {} = {}", slots[k].name, !not), 0.95));
        st.b.values.push(format!("{}{}", if not { "Not" } else { "" }, capital(&slots[k].name)));
        st.b.told.push(format!("{} = {}", slots[k].name, !not));
        st.b.set.insert(k, (!not).to_string());
        st.b.used += 1;
        Some(i + 1)
    }

    /// Why the word at `i` stopped the binding: not a value of the enum field just named (its values offered), or not
    /// understood at all.
    fn not_understood(&self, st: &Walk, slots: &[SlotDef], words: &[String], i: usize) -> Part {
        let w = &words[i];
        let hint = st.pending.and_then(|k| self.decls.class(&slots[k].ty)).filter(|c| c.is_enum()).map(|c| (c.name.clone(), c.constants.iter().map(|k| k.to_lowercase()).collect::<Vec<_>>()));
        match hint {
            Some((e, values)) => Part::Silent(Silent::with_chips(format!("«{w}» non è un valore di {e}"), format!("{e} accetta:"), values, w.clone()), Some(i)),
            None => Part::Silent(Silent::plain(format!("non capito: «{w}»")), Some(i)),
        }
    }
}
