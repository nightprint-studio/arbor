//! What the dictionaries let the reader take on: relative clauses with a verb (`clienti che hanno
//! ordinato più di 5 volte`, `customers who never paid`), chains of states (`ordini spediti ma non
//! pagati`), and typing errors read as the word they were meant as.

use super::{Bound, Cond, Correction, Op, Phrase, Reader};
use crate::dictionary::{ENGLISH, ITALIAN};
use crate::identifier::is_project_name;
use crate::lexicon::{lexicon, Pos};
use crate::text::{Shape, Token};
use crate::time;
use crate::vocab;

/// States a row is commonly in, read as a condition when written after the subject even without the
/// dictionary's say-so.
const STATES: &[&str] = &["attivo", "evaso", "consegnato", "annullato", "pagato", "aperto", "chiuso", "cancellato", "venduto", "scaduto"];

/// Words a relative clause opens with.
const RELATIVE: &[&str] = &["che", "who", "that", "which"];

/// The auxiliaries and clitics between the relative and its verb: `che hanno`, `che si sono`, `who have
/// been`, `that did`.
const AUXILIARIES: &[&str] = &[
    "hanno", "ha", "abbiano", "abbia", "avevano", "aveva", "avranno", "sono", "è", "e", "siano", "sia", "erano", "era", "stati", "state",
    "stato", "stata", "si", "have", "has", "had", "did", "do", "does", "were", "was", "been", "is", "are", "ever", "already", "già", "gia",
];

/// The Italian ones among them, after which the verb must be a participle.
const ITALIAN_AUXILIARIES: &[&str] = &["hanno", "ha", "abbiano", "abbia", "avevano", "aveva", "avranno", "sono", "è", "siano", "sia", "erano", "era"];

/// What a number after the verb counts: times, or money.
const TIMES: &[&str] = &["volte", "volta", "times", "time"];
const MONEY: &[&str] = &["euro", "eur", "€", "dollari", "dollaro", "dollars", "dollar", "usd", "$"];

/// Typing errors made right in place, before anything reads the tokens: only lowercase words no
/// dictionary knows, that are no name of the project's own, and one clear edit from a real word.
pub(super) fn correct_typos(tokens: &mut [Token]) -> Vec<Correction> {
    let languages = request_languages(tokens);
    let mut out = Vec::new();
    for t in tokens.iter_mut().filter(|t| t.shape == Shape::Word) {
        // a capitalised word is a value or a name: `Milano`, `ACME`
        if t.raw.chars().next().is_some_and(char::is_uppercase) || !vocab::concept_of(&t.norm).is_empty() {
            continue;
        }
        // only towards a word of the request's language: in Italian, `codfisc` is a name, not `codfish`
        let Some(to) = lexicon().correct_in(&t.norm, languages) else { continue };
        out.push(Correction { from: t.raw.clone(), to: to.clone() });
        t.norm = to.clone();
        t.raw = to;
    }
    out
}

/// The language a request is written in, as lexicon bits: the one more of its words belong to only,
/// both when they are as many.
fn request_languages(tokens: &[Token]) -> u8 {
    let (mut italian, mut english) = (0, 0);
    for t in tokens.iter().filter(|t| t.shape == Shape::Word) {
        match lexicon().languages(&t.norm) {
            ITALIAN => italian += 1,
            ENGLISH => english += 1,
            _ => {}
        }
    }
    match italian.cmp(&english) {
        std::cmp::Ordering::Greater => ITALIAN,
        std::cmp::Ordering::Less => ENGLISH,
        std::cmp::Ordering::Equal => ITALIAN | ENGLISH,
    }
}

/// The forms a state word is listed under: itself, its lemmas, and — for a participle — its masculine singular
/// (`annullati` → `annullato`), which the dictionary files under the verb (`annullare`).
fn state_forms(w: &str) -> Vec<String> {
    let mut out = vec![w.to_string()];
    out.extend(lexicon().lemmas(w));
    for (plural, singular) in [("ati", "ato"), ("ate", "ato"), ("ata", "ato"), ("iti", "ito"), ("ite", "ito"), ("ita", "ito"), ("uti", "uto"), ("ute", "uto"), ("uta", "uto"), ("si", "so"), ("se", "so"), ("sa", "so")] {
        if let Some(stem) = w.strip_suffix(plural) {
            out.push(format!("{stem}{singular}"));
        }
    }
    out
}

impl Reader {
    // ── relative clauses ─────────────────────────────────────────────────────────────────────────

    /// `che hanno ordinato più di 5 volte`, `che non hanno mai pagato`, `che si sono registrati nel 2024`,
    /// `who ordered in the last month`, `che hanno speso più di 1000 euro`: a [`Cond::Did`].
    pub(super) fn relative(&mut self, i: usize) -> Option<usize> {
        if !self.is_word(i, RELATIVE) {
            return None;
        }
        let mut j = i + 1;
        let mut negated = false;
        let mut italian_auxiliary = false;
        loop {
            if self.is_word(j, &["non", "not", "never", "mai", "n't"]) {
                // `non … mai` is one negation, not two
                negated = true;
                j += 1;
            } else if self.is_word(j, AUXILIARIES) {
                italian_auxiliary |= self.is_word(j, ITALIAN_AUXILIARIES);
                j += 1;
            } else {
                break;
            }
        }
        // after `hanno` / `sono` an Italian verb is a participle (`hanno ordinato`): `che hanno ordini` is
        // a presence of orders, not the verb `ordinare` in its second person
        if !self.is_clause_verb(j) || (italian_auxiliary && !self.is_participle(j) && !self.irregular_participle(j, true)) {
            return None;
        }
        // `che hanno fatto ordini`, `who placed more than 5 orders`: a verb that says nothing of its own
        // leaves its object to say it — a count or a presence of related rows
        if self.is_generic_verb(j) {
            return self.object_of_generic(i, j + 1, negated);
        }
        let verb = Phrase::of(&[&self.tokens[j]]);
        let (mut times, mut amount, mut span) = (None, None, None);
        let mut k = j + 1;
        loop {
            if let Some((s, used)) = time::read(&self.tokens, k).filter(|(_, used)| !self.used[k..k + used].iter().any(|u| *u)) {
                span = Some(s);
                k += used;
                continue;
            }
            // `almeno una volta`, `at least once`, `once`
            let once = if self.is_word(k, &["once"]) {
                1
            } else if self.is_word(k, &["at"]) && self.is_word(k + 1, &["least"]) && self.is_word(k + 2, &["once"]) {
                3
            } else if self.is_word(k, &["almeno"]) && self.is_word(k + 1, &["una"]) && self.is_word(k + 2, &["volta"]) {
                3
            } else {
                0
            };
            if once > 0 {
                times = Some(Bound { op: Op::Ge, value: 1.0 });
                k += once;
                continue;
            }
            if let Some((op, used)) = self.comparator(k).filter(|(op, _)| !matches!(op, Op::Eq | Op::Ne | Op::Contains | Op::StartsWith | Op::EndsWith | Op::Between)) {
                let Some((value, vused)) = self.number_at(k + used) else { break };
                let after = k + used + vused;
                let bound = Some(Bound { op, value });
                if self.is_word(after, TIMES) {
                    times = bound;
                    k = after + 1;
                } else if self.is_word(after, MONEY) {
                    amount = bound;
                    k = after + 1;
                } else if self.phrase_from(after).1.is_some() {
                    // `che hanno fatto più di 5 ordini`: a count of related rows, whatever the verb
                    let (end, what) = self.phrase_from(after);
                    let what = what.expect("checked");
                    self.take(i, end);
                    let cond = Cond::CountOf { what, op, value };
                    self.conds.push(if negated { Cond::Not { cond: Box::new(cond) } } else { cond });
                    return Some(end);
                } else {
                    amount = bound;
                    k = after;
                }
                continue;
            }
            break;
        }
        self.take(i, k);
        let cond = Cond::Did { verb, times, amount, span };
        self.conds.push(if negated { Cond::Not { cond: Box::new(cond) } } else { cond });
        Some(k)
    }

    /// A verb that can carry a relative clause: a participle, or a word the dictionary reads as a verb
    /// — never an auxiliary, a comparison (`che contiene`), or a name of the project.
    fn is_clause_verb(&self, i: usize) -> bool {
        let Some(t) = self.tokens.get(i) else { return false };
        if t.shape != Shape::Word || self.used[i] || self.is_function(i) || self.comparator(i).is_some() || is_project_name(&t.norm) {
            return false;
        }
        // the dictionary's own readings, unconfirmed: after a relative, the context says it is a verb
        let lx = lexicon();
        let readings = lx.analyse(&t.norm).into_iter().chain(lx.dictionary_readings(&t.norm));
        self.is_participle(i) || readings.into_iter().any(|a| a.pos == Pos::Verb && !matches!(a.lemma.as_str(), "essere" | "avere" | "be" | "have"))
    }

    /// `fatto`, `effettuato`, `placed`, `made`: a verb whose object is the whole meaning.
    fn is_generic_verb(&self, i: usize) -> bool {
        let lx = lexicon();
        let w = self.w(i);
        lx.analyse(&w).into_iter().chain(lx.dictionary_readings(&w)).any(|a| a.pos == Pos::Verb && matches!(a.lemma.as_str(), "fare" | "effettuare" | "eseguire" | "do" | "make" | "place"))
    }

    /// After a generic verb: `più di 5 ordini` is a count, `ordini` a presence.
    fn object_of_generic(&mut self, i: usize, at: usize, negated: bool) -> Option<usize> {
        let (end, cond) = self.condition(at, false)?;
        let cond = match cond {
            // `fatto ordini`: the related rows exist
            Cond::Compare { field: Some(what), op: Op::Eq, value: crate::query::Val::Text { .. } } if end == at + 1 => Cond::Has { what },
            other => other,
        };
        self.take(i, end);
        self.conds.push(if negated { Cond::Not { cond: Box::new(cond) } } else { cond });
        Some(end)
    }

    /// A participle the suffix rule does not see — `emesse`, `chiuso`, `scritti`, `presi` — known to the
    /// dictionary as a form of a verb. `raw`: from every reading the dictionary has, where the context
    /// already wants a verb (`che hanno fatto`); else from the confirmed ones only, or `prodotti` would be
    /// read as `produrre`.
    pub(super) fn irregular_participle(&self, i: usize, raw: bool) -> bool {
        let w = self.w(i);
        let shaped = ["sso", "ssa", "ssi", "sse", "so", "sa", "si", "se", "tto", "tta", "tti", "tte", "rto", "rta", "rti", "rte"].iter().any(|e| w.ends_with(e));
        let lx = lexicon();
        let unconfirmed = if raw { lx.dictionary_readings(&w) } else { Vec::new() };
        shaped && w.chars().count() > 4 && lx.analyse(&w).into_iter().chain(unconfirmed).any(|a| a.pos == Pos::Verb && a.lemma != w && a.lemma.ends_with("re"))
    }

    // ── states ───────────────────────────────────────────────────────────────────────────────────

    /// A word that says what state a row is in: a participle (`evasi`, `shipped`), a known state, or
    /// what the dictionary reads as an adjective (`disponibili`, `italiani`) — not one of the reader's
    /// own words (`recenti`). An adjective after the subject is a condition, and an honest one: left in
    /// the subject's phrase it was simply dropped by the binder, and every row came back.
    fn is_state(&self, i: usize) -> bool {
        let Some(t) = self.tokens.get(i) else { return false };
        if t.shape != Shape::Word || self.is_function(i) || self.is_marker(i) {
            return false;
        }
        let w = self.w(i);
        let known = state_forms(&w).into_iter().any(|l| STATES.contains(&l.as_str()) || vocab::concept_of(&l).iter().any(|c| STATES.contains(c)));
        if known || self.is_participle(i) {
            return true;
        }
        let readings = lexicon().analyse(&w);
        let ordering_word = [vocab::NEWEST, vocab::OLDEST, vocab::HIGH, vocab::LOW, vocab::DESC, vocab::ASC].iter().any(|l| self.is(i, l));
        lexicon().has_dictionary()
            && lexicon().knows(&w)
            && !ordering_word
            && vocab::concept_of(&w).is_empty()
            && readings.iter().any(|a| a.pos == Pos::Adj)
    }

    /// Whether the state at `i` is a known state rather than only shaped like a participle — a state
    /// stays a condition even before a span of time.
    fn is_known_state(&self, i: usize) -> bool {
        let w = self.w(i);
        state_forms(&w).into_iter().any(|l| STATES.contains(&l.as_str()) || vocab::concept_of(&l).iter().any(|c| STATES.contains(c)))
    }

    /// `ordini evasi`, `clienti non attivi`, `ordini spediti ma non pagati`, `prodotti disponibili o
    /// in arrivo`: the subject's states, joined by `e`/`ma` (all) or `o` (any).
    pub(super) fn flag(&mut self, i: usize) -> Option<usize> {
        let negated = self.is_word(i, &["non", "not"]);
        let at = if negated { i + 1 } else { i };
        // Only after the subject (some content word read before it), or negated.
        let after_subject = (0..i).rev().find(|&k| !self.used[k] || k + 1 == i).is_some_and(|k| !self.is_function(k));
        if !self.is_state(at) || !(after_subject || negated) {
            return None;
        }
        // `create negli ultimi 7 giorni`: the participle names the date of the span after it.
        if !self.is_known_state(at) && time::read(&self.tokens, at + 1).is_some() {
            return None;
        }
        let one = |r: &Self, at: usize, negated: bool| {
            let c = Cond::Flag { word: Phrase::of(&[&r.tokens[at]]) };
            if negated { Cond::Not { cond: Box::new(c) } } else { c }
        };
        let mut list = vec![one(self, at, negated)];
        let mut any = false;
        let mut end = at + 1;
        // `… e/ma [non] X`, `… o [non] X`
        loop {
            let joins_all = self.is_word(end, &["e", "ed", "ma", "and", "but"]);
            let joins_any = self.is_word(end, &["o", "oppure", "or"]);
            if !(joins_all || joins_any) {
                break;
            }
            let neg = self.is_word(end + 1, &["non", "not"]);
            let next = end + 1 + usize::from(neg);
            if self.used.get(next).copied().unwrap_or(true) || !self.is_state(next) || (!self.is_known_state(next) && time::read(&self.tokens, next + 1).is_some()) {
                break;
            }
            any |= joins_any;
            list.push(one(self, next, neg));
            end = next + 1;
        }
        self.take(i, end);
        self.conds.push(match list.len() {
            1 => list.pop().expect("one"),
            _ if any => Cond::Any { of: list },
            _ => Cond::All { of: list },
        });
        Some(end)
    }
}
