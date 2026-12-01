//! A sentence read into a [`ProjectQuery`]: Italian or English, typed in a hurry.
//!
//! Left to right, each word is offered to the recognizers of the pieces a question is made of — what it asks (`conta`,
//! `quali`), what about (`interfacce`), the filters (`nel package X`, `senza @Y`, `che estendono Z`, `pubblici`), a
//! grouping (`per package`), an order (`i più lunghi`), a cut (`i primi 10`) — and a recognizer takes the words it
//! reads. A word none takes, that is not one that only glues the sentence, is a word the layer does not understand: the
//! sentence is then not read at all, and the readers after this one have it. Never a question that quietly drops a word.

mod filters;
mod measures;
mod places;

use super::model::{Entity, Filter, Kind, Limit, Op, Order, ProjectQuery, Tests, GroupKey};
use super::vocab::{self, ENTITIES, ROLES};
use crate::tok::{self, Shape, Tok};
use crate::vocab::{ARTICLES, COUNT, FIND, PREPOSITIONS};

/// What a sentence was read as: the question, and the words read as others (typos).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    pub query: ProjectQuery,
    pub corrected: Vec<(String, String)>,
}

/// The question a sentence asks about the project's structure, if it asks one this layer reads whole.
pub fn read(text: &str) -> Option<ProjectQuery> {
    read_with(text).map(|r| r.query)
}

/// [`read`], with the words it corrected.
pub fn read_with(text: &str) -> Option<Reading> {
    let toks = tok::tokens(text);
    if toks.is_empty() || toks.len() > 30 {
        return None;
    }
    Reader::new(toks, text.contains('?')).read()
}

/// The words of a question about the project's structure that the layer could not read — what to say again otherwise
/// (`quali classi usano Lombok` → `usano`, `lombok`). Nothing when the sentence names nothing of the structure, or is
/// read whole.
pub fn unread(text: &str) -> Vec<String> {
    let toks = tok::tokens(text);
    if toks.is_empty() || toks.len() > 30 {
        return Vec::new();
    }
    let mut r = Reader::new(toks, text.contains('?'));
    r.opening();
    r.walk();
    if r.entity.is_none() {
        return Vec::new();
    }
    r.leftovers()
}

/// Words that open a request politely, before it says what it wants.
const OPENING: &[&str] = &[
    "per", "favore", "piacere", "puoi", "potresti", "riesci", "a", "mi", "ci", "dici", "dirmi", "sai", "vorrei", "voglio", "volevo", "sapere", "please",
    "can", "could", "would", "you", "kindly", "let", "me", "i", "want", "to", "know", "do", "we", "have",
];

/// Words that glue a question and say nothing of it: `ci sono`, `esistono`, `nel progetto`, `are there`.
const GLUE: &[&str] = &[
    "ci", "c'", "ce", "ne", "e", "ed", "and", "e'", "sono", "sia", "siano", "esistono", "esiste", "esistenti", "presenti", "present", "there", "are",
    "is", "be", "do", "does", "have", "has", "ha", "hanno", "abbiamo", "ho", "hai", "che", "that", "which", "who", "whose", "tutti", "tutte", "tutto",
    "tutta", "all", "every", "any", "totale", "totali", "total", "progetto", "project", "codice", "code", "java", "dichiarati", "dichiarate",
    "dichiarato", "dichiarata", "declared", "definiti", "definite", "defined", "lista", "elenco", "list", "numero", "number", "quale", "quali", "what",
    "my", "our", "its", "their", "this", "these", "those", "please", "ora", "adesso", "now", "anche", "also", "pls", "me", "mi", "us", "we", "you",
    "esattamente", "insieme",
];

pub(super) struct Reader {
    pub(super) t: Vec<Tok>,
    pub(super) used: Vec<bool>,
    pub(super) asked: bool,
    pub(super) op: Option<Op>,
    pub(super) entity: Option<Entity>,
    pub(super) entity_at: Option<usize>,
    /// The entity said in the singular (`il metodo più lungo`): one is wanted.
    pub(super) singular: bool,
    pub(super) kinds: Vec<Kind>,
    pub(super) filters: Vec<Filter>,
    pub(super) group: Option<GroupKey>,
    pub(super) order: Option<Order>,
    pub(super) limit: Option<Limit>,
    pub(super) tests: Option<Tests>,
    pub(super) corrected: Vec<(String, String)>,
    /// A `non` / `not` waiting for what it negates.
    pub(super) negated: bool,
    /// Whether anything said narrows the question (a filter, a group, an order, a cut): with none and no verb, a noun
    /// alone is no question.
    pub(super) explicit_all: bool,
    /// The size word an order was said with (`più grandi`), measured once the noun is known.
    pub(super) size_order: Option<super::vocab::Size>,
}

impl Reader {
    fn new(t: Vec<Tok>, asked: bool) -> Self {
        let n = t.len();
        Reader {
            t,
            used: vec![false; n],
            asked,
            op: None,
            entity: None,
            entity_at: None,
            singular: false,
            kinds: Vec::new(),
            filters: Vec::new(),
            group: None,
            order: None,
            limit: None,
            tests: None,
            corrected: Vec::new(),
            negated: false,
            explicit_all: false,
            size_order: None,
        }
    }

    // ── the words ───────────────────────────────────────────────────────────────────────────────────────────────────

    pub(super) fn key(&self, i: usize) -> &str {
        self.t.get(i).map_or("", |t| t.key.as_str())
    }

    pub(super) fn shape(&self, i: usize) -> Option<Shape> {
        self.t.get(i).map(|t| t.shape)
    }

    pub(super) fn free(&self, i: usize) -> bool {
        i < self.t.len() && !self.used[i]
    }

    pub(super) fn is(&self, i: usize, words: &[&str]) -> bool {
        self.free(i) && words.contains(&self.key(i))
    }

    pub(super) fn take(&mut self, from: usize, to: usize) {
        for u in self.used.iter_mut().take(to.min(self.t.len())).skip(from) {
            *u = true;
        }
    }

    /// The first word from `i` that is not an article (or, with `prepositions`, a preposition).
    pub(super) fn skip_articles(&self, mut i: usize, prepositions: bool) -> usize {
        while i < self.t.len() && self.shape(i) == Some(Shape::Word) && (ARTICLES.contains(&self.key(i)) || prepositions && PREPOSITIONS.contains(&self.key(i))) {
            i += 1;
        }
        i
    }

    /// A word of `table`, exactly or through a typo (which is remembered, to say).
    pub(super) fn sense<T: Copy + PartialEq>(&mut self, i: usize, table: &'static [(&'static str, T)]) -> Option<T> {
        if !self.free(i) || !matches!(self.shape(i), Some(Shape::Word | Shape::Name)) {
            return None;
        }
        // a word some list knows is that word, never a typo of another one
        let key = self.key(i);
        if !table.iter().any(|(w, _)| *w == key) && vocab::known(key) {
            return None;
        }
        let (v, fixed) = vocab::lookup(table, key)?;
        if let Some(to) = fixed {
            self.corrected.push((self.t[i].raw.clone(), to.to_string()));
        }
        Some(v)
    }

    /// Whether the word at `i` is one of `verbs`, exactly or misspelt (the correction is remembered, to say) — never a
    /// real word that only looks like one (`nostra` is no `mostra`, `prova` no `trova`).
    fn verb_in(&mut self, i: usize, verbs: &[&'static str]) -> bool {
        let k = self.key(i);
        if verbs.contains(&k) {
            return true;
        }
        if self.shape(i) != Some(Shape::Word) {
            return false;
        }
        // cheapest first: most words are near no verb at all
        let Some(to) = arbor_phrase::prelude::unique_near(k, verbs.iter().copied()) else { return false };
        if vocab::known(k) || arbor_phrase::prelude::lexicon().knows(k) {
            return false;
        }
        self.corrected.push((self.t[i].raw.clone(), to.to_string()));
        true
    }

    /// The value at `i` as typed, when it can be one: not an article nor a preposition. After a word that announces a
    /// value (`package`, `cartella`, `estendono`) anything else is one (`nella cartella test`); after a bare `in`, a word
    /// that only glues a sentence is not (`in totale`).
    pub(super) fn value_at(&self, i: usize, announced: bool) -> Option<String> {
        let t = self.t.get(i).filter(|_| self.free(i))?;
        let k = t.key.as_str();
        if matches!(t.shape, Shape::Word) && (ARTICLES.contains(&k) || PREPOSITIONS.contains(&k) || !announced && GLUE.contains(&k)) {
            return None;
        }
        Some(t.value())
    }

    /// The number at `i`, in digits or in words, and how many words it took.
    pub(super) fn number_at(&self, i: usize) -> Option<(u64, usize)> {
        let t = self.t.get(i).filter(|_| self.free(i))?;
        if let Ok(n) = t.key.parse::<u64>() {
            return Some((n, 1));
        }
        if t.shape != Shape::Word || matches!(t.key.as_str(), "un" | "una" | "uno" | "a" | "an") {
            return None;
        }
        if let Some(n) = arbor_phrase::prelude::italian_number(&t.key) {
            return Some((n, 1));
        }
        let words: Vec<&str> = self.t[i..].iter().take(3).map(|t| t.key.as_str()).collect();
        arbor_phrase::prelude::english_number(&words)
    }

    // ── the reading ─────────────────────────────────────────────────────────────────────────────────────────────────

    fn read(mut self) -> Option<Reading> {
        self.opening();
        self.walk();
        self.finish()
    }

    /// Every word offered to the recognizers, left to right.
    fn walk(&mut self) {
        let mut i = 0;
        while i < self.t.len() {
            if self.used[i] {
                i += 1;
                continue;
            }
            match self.at(i) {
                Some(next) => i = next.max(i + 1),
                None => i += 1,
            }
        }
    }

    /// The words no recognizer took that are not glue, as typed.
    fn leftovers(&self) -> Vec<String> {
        (0..self.t.len())
            .filter(|&i| !self.used[i])
            .filter(|&i| {
                let k = self.key(i);
                !(self.shape(i) == Some(Shape::Word) && (GLUE.contains(&k) || ARTICLES.contains(&k) || PREPOSITIONS.contains(&k)))
            })
            .map(|i| self.t[i].raw.clone())
            .collect()
    }

    /// The politeness before a question, and the verb that says what it asks.
    fn opening(&mut self) {
        let mut i = 0;
        while i < self.t.len() && i < 6 {
            if self.is(i, OPENING) && !(self.key(i) == "per" && !matches!(self.key(i + 1), "favore" | "piacere" | "cortesia")) {
                self.used[i] = true;
                i += 1;
                continue;
            }
            // `fammi vedere`, `show me`
            if self.is(i, &["fammi", "mostrami", "dammi", "dimmi"]) {
                self.op.get_or_insert(Op::List);
                self.used[i] = true;
                i += 1;
                continue;
            }
            break;
        }
    }

    /// The recognizers, in the order a word is offered to them: the ones that read a lead and its value first, so a
    /// value is never read as a word of its own (`nel package service` is a place, not the role).
    fn at(&mut self, i: usize) -> Option<usize> {
        self.op_word(i)
            .or_else(|| self.limit(i))
            .or_else(|| self.tests_scope(i))
            .or_else(|| self.library(i))
            .or_else(|| self.here(i))
            .or_else(|| self.group(i))
            .or_else(|| self.order(i))
            .or_else(|| self.comparison(i))
            .or_else(|| self.name_match(i))
            .or_else(|| self.with_or_without(i))
            .or_else(|| self.annotated(i))
            .or_else(|| self.supertype(i))
            .or_else(|| self.typed(i))
            .or_else(|| self.place(i))
            .or_else(|| self.marks(i))
            .or_else(|| self.negation(i))
            .or_else(|| self.modifier(i))
            .or_else(|| self.facet_adjective(i))
            .or_else(|| self.entity_word(i))
            .or_else(|| self.role_after(i))
            .or_else(|| self.owner_by_name(i))
    }

    /// `conta`, `quanti`, `how many`, `il numero di`, `elenca`, `quali` — only before what is asked about: after it, the
    /// verb belongs to a sentence about something else (`metodo che conta i messaggi`).
    fn op_word(&mut self, i: usize) -> Option<usize> {
        if self.entity.is_some() || !self.free(i) {
            return None;
        }
        let k = self.key(i).to_string();
        // `how many`, `number of`, `il numero di`, `il totale delle`
        if (k == "how" && self.key(i + 1) == "many") || (matches!(k.as_str(), "numero" | "number" | "conteggio" | "totale" | "quantita") && self.is(i + 1, PREPOSITIONS)) {
            self.op = Some(Op::Count);
            self.take(i, i + 2);
            return Some(i + 2);
        }
        if self.verb_in(i, COUNT) {
            self.op = Some(Op::Count);
            self.take(i, i + 1);
            return Some(i + 1);
        }
        if self.verb_in(i, FIND) || matches!(k.as_str(), "elenco" | "visualizzami" | "fammi") {
            if self.op.is_none() {
                self.op = Some(Op::List);
            }
            self.take(i, i + 1);
            return Some(i + 1);
        }
        None
    }

    /// What the question is about: `interfacce`, `metodi`, `i service`, `i test`, `i jsp` — and a second kind joined to the
    /// first (`classi e interfacce`).
    fn entity_word(&mut self, i: usize) -> Option<usize> {
        if let Some((entity, kind)) = self.sense(i, ENTITIES) {
            match self.entity {
                None => {
                    self.entity = Some(entity);
                    self.entity_at = Some(i);
                    // the article says the number of a noun that does not (`il file`, `i file`)
                    self.singular = match i.checked_sub(1).map(|p| self.key(p)) {
                        Some("il" | "lo" | "la" | "l'" | "un" | "una" | "uno" | "un'") => true,
                        Some("i" | "gli" | "le") => false,
                        _ => is_singular(self.key(i)),
                    };
                    self.kinds.extend(kind);
                }
                // `classi e interfacce`, `classi o enum`: one more kind
                Some(Entity::Types) if entity == Entity::Types && kind.is_some() && i > 0 && matches!(self.key(i - 1), "e" | "o" | "and" | "or" | "oppure" | "ed") => {
                    self.kinds.extend(kind);
                    self.take(i - 1, i);
                }
                _ => return None,
            }
            self.take(i, i + 1);
            return Some(i + 1);
        }
        if self.entity.is_some() {
            return None;
        }
        if let Some(role) = self.sense(i, ROLES) {
            self.entity = Some(Entity::Types);
            self.entity_at = Some(i);
            self.filters.push(Filter::Role { role });
            self.take(i, i + 1);
            return Some(i + 1);
        }
        if self.is(i, &["test", "tests"]) {
            self.entity = Some(Entity::Types);
            self.entity_at = Some(i);
            self.tests = Some(Tests::Only);
            self.take(i, i + 1);
            return Some(i + 1);
        }
        // `i jsp`, `quanti xml`: files of that extension
        if self.free(i) && self.shape(i) == Some(Shape::Word) && vocab::EXTENSIONS.contains(&self.key(i)) && self.key(i) != "java" {
            self.entity = Some(Entity::Files);
            self.entity_at = Some(i);
            self.filters.push(Filter::Extension { ext: self.key(i).to_string() });
            self.take(i, i + 1);
            return Some(i + 1);
        }
        None
    }

    /// A role said after what is asked about: `metodi pubblici nei service`, `campi dei controller`.
    fn role_after(&mut self, i: usize) -> Option<usize> {
        self.entity?;
        let role = self.sense(i, ROLES)?;
        let f = Filter::Role { role };
        self.push(f);
        self.take(i, i + 1);
        Some(i + 1)
    }

    /// A filter, negated when a `non` waits for it.
    pub(super) fn push(&mut self, f: Filter) {
        let f = if std::mem::take(&mut self.negated) { f.not() } else { f };
        if !self.filters.contains(&f) {
            self.filters.push(f);
        }
    }

    /// `non`, `not`: what follows is negated.
    fn negation(&mut self, i: usize) -> Option<usize> {
        if !self.is(i, &["non", "not", "nessun", "nessuna", "nessuno"]) {
            return None;
        }
        self.negated = !self.negated;
        self.take(i, i + 1);
        Some(i + 1)
    }

    /// The question, once every word is read — or nothing, when a word was not.
    fn finish(mut self) -> Option<Reading> {
        // what is left must be glue
        for i in 0..self.t.len() {
            if !self.used[i] {
                let k = self.key(i);
                let glue = self.shape(i) == Some(Shape::Word) && (GLUE.contains(&k) || ARTICLES.contains(&k) || PREPOSITIONS.contains(&k));
                if !glue {
                    return None;
                }
                if matches!(k, "tutti" | "tutte" | "tutto" | "tutta" | "all" | "every" | "lista" | "elenco" | "list") {
                    self.explicit_all = true;
                }
            }
        }
        if self.negated {
            return None;
        }
        let entity = self.entity?;
        // `metodo che restituisce …`, `campo stringa note`: one thing described, with no question asked — something to
        // write, not to look for (a question asks for several, or for the one with the most of something)
        if self.singular && self.op.is_none() && self.order.is_none() && self.limit.is_none() {
            return None;
        }
        // an order said before the noun (`the largest files`) measures what the noun is
        if let Some(size) = self.size_order {
            let measure = self.measure_of(size);
            if let Some(o) = self.order.as_mut() {
                o.measure = Some(measure);
            }
        }
        let narrowed =!self.filters.is_empty() || self.group.is_some() || self.order.is_some() || self.limit.is_some() || self.tests.is_some() || self.kinds.len() > 1;
        let op = match self.op {
            Some(op) => op,
            None if narrowed || self.explicit_all || self.asked => Op::List,
            // a noun alone (`metodi`, `interfacce`) is no question: the learned reading decides whether it is one
            None if asked_about_project(&self.t) => Op::List,
            None => return None,
        };
        // `il metodo più lungo`: one is wanted
        if self.singular && self.order.is_some() && self.limit.is_none() {
            self.limit = Some(Limit { n: 1, last: false });
        }
        let mut filters = Vec::new();
        if !self.kinds.is_empty() {
            let mut kinds = self.kinds.clone();
            kinds.dedup();
            filters.push(Filter::Kinds { kinds });
        }
        filters.extend(self.filters.drain(..));
        // a file is a file, test or not; a class of the tests counts only when asked for
        let default = if matches!(entity, Entity::Files | Entity::Folders) { Tests::Include } else { Tests::Exclude };
        let tests = self.tests.unwrap_or_else(|| if filters.iter().any(names_tests) { Tests::Include } else { default });
        let query = ProjectQuery { entity, op, filters, group: self.group, order: self.order, limit: self.limit, tests };
        if !super::fits::fits(&query) {
            return None;
        }
        Some(Reading { query, corrected: self.corrected })
    }
}

/// A place that names the test sources (`in src/test`, `nel package test`): the tests count then.
fn names_tests(f: &Filter) -> bool {
    match f {
        Filter::Folder { path } | Filter::Within { name: path } | Filter::Module { name: path } | Filter::Package { name: path } => {
            path.split(['/', '\\', '.']).any(|s| s.eq_ignore_ascii_case("test") || s.eq_ignore_ascii_case("tests"))
        }
        Filter::File { name } => name.ends_with("Test.java") || name.ends_with("Tests.java"),
        _ => false,
    }
}

/// A noun in the singular: one thing is wanted (`il metodo più lungo`).
fn is_singular(key: &str) -> bool {
    matches!(
        key,
        "classe" | "class" | "interfaccia" | "interface" | "metodo" | "method" | "costruttore" | "constructor" | "campo" | "field" | "attributo"
            | "attribute" | "costante" | "constant" | "cartella" | "folder" | "directory" | "pacchetto" | "rotta" | "route"
    )
}

/// Whether a sentence with no verb and nothing narrowing it is still a question about the project, by the learned
/// reading of whole sentences: `le interfacce del progetto` is, `metodi` alone is not.
fn asked_about_project(toks: &[Tok]) -> bool {
    let text: String = toks.iter().map(|t| t.raw.as_str()).collect::<Vec<_>>().join(" ");
    let p = crate::intent::classify(&text);
    toks.len() >= 3 && p.intent == crate::intent::Intent::Project && p.confidence >= 0.6
}
