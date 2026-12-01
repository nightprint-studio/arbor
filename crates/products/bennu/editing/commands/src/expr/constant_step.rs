//! The binder's step for a constant the words name (`bozza`, `a 11`, `FS11`): which slots it can be a value of, the one it
//! goes to, the question when it could go to several, the exclusion when it is negated.

use super::binder::{preferred, Binder, SlotDef, Walk, TEXT_ONLY};
use super::values::{constants_for, negating, written_owner};
use super::{silent, Part};
use crate::decl::Class;
use crate::outcome::{reason, slot, Ask, Opt};
use crate::words::{camel_of_constant, names, same, subwords, NEGATIONS};

/// The words of a class's name that say it is a bag of constants, not what they are values of.
const BAGS: &[&str] = &["constants", "costanti", "constant", "costante", "labels", "label", "values", "valori", "keys", "codes", "codici", "util", "utils", "messages", "messaggi"];

impl Binder<'_> {
    /// Whether constant `h` can be a value of slot `k`. An enum's constant is a value of its type wherever it goes; a text or
    /// a number kept in a constant (`Labels.EXPIRED = "Scaduto"`) only of a field it speaks of, of the field the command
    /// named, or of a slot the project already passes that owner's constants to — anywhere else it is a guess said with
    /// confidence.
    fn speaks_of(&self, slots: &[SlotDef], words: &[String], named_now: Option<usize>, k: usize, h: &(&Class, String, String, bool)) -> bool {
        if h.0.is_enum() {
            return true;
        }
        // a slot the project fills with texts only, never with a constant: a text it stays
        if self.hints.get(k).is_some_and(|q| q == TEXT_ONLY) {
            return false;
        }
        if named_now == Some(k) {
            return true;
        }
        // the field named anywhere in the command (`tipo … edilizia`), by its name or the words it is said with
        let named_anywhere = subwords(&slots[k].name).iter().all(|p| words.iter().any(|w| names(w, p))) || slots[k].aliases.iter().any(|a| words.iter().any(|w| same(w, &a.to_lowercase())));
        if named_anywhere {
            return true;
        }
        if self.hints.get(k).is_some_and(|q| !q.is_empty() && q.rsplit('.').next() == Some(h.0.name.as_str())) {
            return true;
        }
        let field = subwords(&slots[k].name);
        let mut about: Vec<String> = subwords(&h.1);
        about.extend(self.decls.aliases_of(&h.0.name, &h.1).iter().flat_map(|a| a.split(|c: char| !c.is_alphanumeric()).map(str::to_lowercase)));
        // its class's name says what it is a value of (`StatiCliente.ATTIVO` is a state), unless it is a bag of constants by
        // its name (`Constants`, `Costanti`, `Labels`)
        about.extend(subwords(&h.0.name).into_iter().filter(|w| !BAGS.contains(&w.as_str())));
        about.retain(|w| w.chars().count() > 2);
        field.iter().any(|f| about.iter().any(|w| same(w, f)))
    }

    /// The slots a constant the words name fits, as `(slot, Owner.CONSTANT)`: the ones it speaks of, the constants named in
    /// full before the ones only ending with the word, the ones whose name or class names their field first
    /// (`STATO_BOZZA`, `StatoPratica.BOZZA` → `stato`), inside the object just named first.
    fn fits_of(&self, st: &mut Walk, slots: &[SlotDef], words: &[String], hits: &[(&Class, String, String, bool)]) -> Vec<(usize, String)> {
        let named_now = st.pending;
        let all_fits: Vec<(usize, String, bool)> = slots
            .iter()
            .enumerate()
            .filter(|(_, s)| !negating(&s.name))
            .flat_map(|(k, s)| hits.iter().filter(move |h| h.2 == s.ty && self.speaks_of(slots, words, named_now, k, h)).map(move |h| (k, format!("{}.{}", written_owner(h.0), h.1), h.3)))
            .collect();
        let any_full = all_fits.iter().any(|f| f.2);
        let all_fits: Vec<(usize, String)> = all_fits.into_iter().filter(|f| f.2 || !any_full).map(|f| (f.0, f.1)).collect();
        let related = |f: &(usize, String)| {
            let said: Vec<String> = subwords(&f.1);
            subwords(&slots[f.0].name).iter().all(|p| said.iter().any(|w| same(w, p)))
        };
        let is_related = all_fits.iter().any(related);
        let all_fits: Vec<(usize, String)> = if is_related { all_fits.into_iter().filter(related).collect() } else { all_fits };
        st.b.related += usize::from(is_related);
        let keep = preferred(slots, all_fits.iter().map(|f| f.0).collect(), st.inside);
        all_fits.into_iter().filter(|f| keep.contains(&f.0)).collect()
    }

    /// A constant the words name (`bozza`, `a 11`, `FS11`): put in the one slot it fits, asked between the slots or the
    /// constants it could be, excluded when negated.
    pub(super) fn constant_step(&self, st: &mut Walk, slots: &[SlotDef], words: &[String], i: usize) -> Result<Option<usize>, Part> {
        let w = &words[i];
        let (len, hits) = constants_for(self.decls, words, i);
        // of several constants the words name, the ones the project writes: a constant nobody uses is rarely meant
        let used = |h: &(&Class, String, String, bool)| self.habits.uses(&h.0.name, &h.1) > 0;
        let hits = if hits.iter().any(used) && !hits.iter().all(used) { hits.into_iter().filter(used).collect() } else { hits };
        // a word of a field's name (`byte` of `byteValue`) is no value when only a constant ending with it would take it
        let part_of_a_name = hits.iter().all(|h| !h.3) && slots.iter().any(|x| subwords(&x.name).len() > 1 && subwords(&x.name).iter().any(|p| names(w, p)));
        if len > 0 && part_of_a_name {
            return Ok(Some(i + 1));
        }
        if len == 0 {
            return Ok(None);
        }
        let said = words[i..i + len].join(" ");
        let fits = self.fits_of(st, slots, words, &hits);
        let not = st.negated.contains(&i) || std::mem::take(&mut st.pending_not);
        // a field named before the value: only its own constants (several of them are still a question)
        let named_field = st.pending.take();
        let fits: Vec<(usize, String)> = match named_field {
            Some(k) => {
                let own: Vec<(usize, String)> = fits.into_iter().filter(|(f, _)| *f == k).collect();
                if own.is_empty() {
                    // a wrapper no factory is known for: say so, it is what to fix
                    let why = match slots[k].ty.split_once('<') {
                        Some((w, inner)) if slots[k].wrap.is_none() => format!(
                            "«{said}» non è un valore di «{}»: prende un {w}<{inner}, e nessuna factory statica nota costruisce un {w} da un valore (cercata nelle classi del progetto, negli import static e nel package di {w})",
                            slots[k].name
                        ),
                        _ => format!("«{said}» non è un valore di «{}»", slots[k].name),
                    };
                    return Err(silent(why));
                }
                own
            }
            None => fits,
        };
        // of several constants of that name in one slot, the owner the project writes there
        let fits: Vec<(usize, String)> = match fits.first().map(|f| f.0) {
            Some(k) if fits.len() > 1 && fits.iter().all(|f| f.0 == k) && self.hints.get(k).is_some_and(|h| !h.is_empty()) => {
                let hint = self.hints[k].rsplit('.').next().unwrap_or("");
                let own: Vec<(usize, String)> = fits.iter().filter(|f| f.1.rsplit('.').nth(1) == Some(hint)).cloned().collect();
                if own.is_empty() { fits } else { own }
            }
            _ => fits,
        };
        let one_slot = fits.iter().all(|f| f.0 == fits[0].0);
        let chosen = match fits.as_slice() {
            [one] => {
                if named_field.is_none() {
                    st.b.why.push(reason(format!("«{said}» messo in {} per il suo tipo", slots[one.0].label(slots)), 0.95));
                }
                one.clone()
            }
            [] => return Err(silent(format!("«{said}» non è un valore di questo filtro"))),
            many if many.iter().any(|(k, _)| slots[*k].parent.is_some()) => {
                let where_: Vec<String> = many.iter().map(|(k, _)| slots[*k].label(slots)).collect();
                return Err(silent(format!("«{said}» vale per {}: nomina il campo", where_.join(" / "))));
            }
            many if self.builder && !not => {
                self.ask_between(st, slots, many, &said, one_slot, &hits[0].1);
                return Ok(Some(i + len));
            }
            many if one_slot => {
                self.ask_constant(st, slots, many, &said, &hits[0].1)?;
                return Ok(Some(i + len));
            }
            _ => return Err(silent(format!("«{said}» vale per più parametri"))),
        };
        let constant = chosen.1.rsplit('.').next().unwrap_or("").to_string();
        let chosen = if not {
            st.excluded += 1;
            let (k, arg, why) = self.exclusion(slots, chosen.0, &chosen.1).map_err(|p| match p {
                Part::Silent(mut s, at) => {
                    // the chips replace the negated words
                    let from = (0..i).rev().find(|&j| NEGATIONS.contains(&words[j].as_str())).unwrap_or(i);
                    s.replace = words[from..i + len].join(" ");
                    let between = (from + 1..i).find(|&j| slots.iter().any(|x| names(&words[j], &x.name)));
                    s.into = between.map_or("{chip}".to_string(), |j| format!("{} {{chip}}", words[j]));
                    Part::Silent(s, at)
                }
                other => other,
            })?;
            st.b.why.extend(why);
            st.b.values.push(format!("Not{}", camel_of_constant(&constant)));
            st.b.told.push(format!("{} ≠ {constant}", slots[chosen.0].name));
            (k, arg)
        } else {
            st.b.values.push(camel_of_constant(&constant));
            st.b.told.push(format!("{} = {constant}", slots[chosen.0].label(slots)));
            chosen
        };
        if st.b.set.insert(chosen.0, chosen.1).is_some() {
            return Err(silent(format!("due valori per «{}»: uno per campo", slots[chosen.0].name)));
        }
        st.b.used += 1;
        Ok(Some(i + len))
    }

    /// A value a builder can take in several setters, or as several constants: the question — the whole `setter(value)` is
    /// its slot, since the setter changes with the answer — unless «Ricorda» settled it.
    fn ask_between(&self, st: &mut Walk, slots: &[SlotDef], many: &[(usize, String)], said: &str, one_slot: bool, first_constant: &str) {
        let key = format!("value:{said}@{}", self.owner);
        // two fields: the field is the choice; one field and several constants: the constant is
        let label_of = |k: usize, v: &str| if one_slot { v.to_string() } else { slots[k].name.clone() };
        let labels: Vec<String> = many.iter().map(|(k, v)| label_of(*k, v)).collect();
        let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let opts: Vec<Opt> = many
            .iter()
            .map(|(k, v)| Opt { label: label_of(*k, v), detail: format!("{} = {}", slots[*k].name, v.rsplit('.').next().unwrap_or("")), fragment: format!("{}({v})", slots[*k].name) })
            .collect();
        let first = many[0].0;
        if let Some(label) = self.remembered(&key, &label_refs, &mut st.b, &format!("«{said}» messo in")) {
            let (k, v) = many.iter().find(|(k, v)| label_of(*k, v) == label).cloned().unwrap_or_else(|| many[0].clone());
            st.b.set.insert(k, v.clone());
            st.b.told.push(format!("{} = {}", slots[k].name, v.rsplit('.').next().unwrap_or("")));
        } else {
            let preselect = self.habits.choice(&key).and_then(|(l, _)| labels.iter().position(|x| *x == l)).unwrap_or(0);
            let question = if one_slot { format!("«{said}»: quale costante?") } else { format!("«{said}» vale per più campi del filtro") };
            st.b.asks.push(Ask { key, question, options: opts, preselect, remember: format!("Ricorda: «{said}» è {}", labels[preselect]) });
            st.b.set.insert(first, format!("\u{0}{}", slot(st.b.asks.len() - 1)));
            st.b.why.push(reason("scelta tua fra due campi", 0.9));
            st.b.told.push(format!("{said} = ?"));
        }
        st.b.values.push(camel_of_constant(first_constant));
        st.b.used += 1;
    }

    /// One parameter, several constants of that name: which one is the question, unless «Ricorda» settled it.
    fn ask_constant(&self, st: &mut Walk, slots: &[SlotDef], many: &[(usize, String)], said: &str, first_constant: &str) -> Result<(), Part> {
        let key = format!("value:{said}@{}", slots[many[0].0].name);
        let labels: Vec<&str> = many.iter().map(|f| f.1.as_str()).collect();
        let k = many[0].0;
        let v = match self.remembered(&key, &labels, &mut st.b, &format!("«{said}» è")) {
            Some(v) => v,
            None => {
                let preselect = self.habits.choice(&key).and_then(|(l, _)| labels.iter().position(|x| *x == l)).unwrap_or(0);
                let opts: Vec<Opt> = many.iter().map(|(_, v)| Opt { label: v.clone(), detail: String::new(), fragment: v.clone() }).collect();
                st.b.asks.push(Ask { key, question: format!("«{said}»: quale costante?"), options: opts, preselect, remember: format!("Ricorda: «{said}» è {}", labels[preselect]) });
                slot(st.b.asks.len() - 1)
            }
        };
        st.b.told.push(format!("{} = {said}", slots[k].name));
        st.b.values.push(camel_of_constant(first_constant));
        if st.b.set.insert(k, v).is_some() {
            return Err(silent(format!("due valori per «{}»: uno per campo", slots[k].name)));
        }
        st.b.used += 1;
        Ok(())
    }

}
