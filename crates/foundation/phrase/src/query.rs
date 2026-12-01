//! A request read into a query frame: what to find, filtered how, grouped, ordered and cut.
//!
//! The frame is abstract on purpose. Its content words stay [`Phrase`]s — `cliente`, `importo`,
//! `creati` — and a host binds them to its own names; the reader only decides the **structure**,
//! which is the part every target shares.

use serde::{Deserialize, Serialize};

use crate::lexicon::{lexicon, Pos};
use crate::number;
use crate::text::{fold, tokenize, Shape, Token};
use crate::time::{self, TimeSpan, TimeUnit};
use crate::vocab;

// Relative clauses (`che hanno ordinato…`), chains of states (`spediti ma non pagati`) and typing errors.
mod clause;

/// What the request asks to be done with the rows it describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    #[default]
    Find,
    Count,
    Sum,
    Avg,
    Min,
    Max,
    Exists,
}

/// Content words, as written and as compared.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Phrase {
    /// As typed, for showing back.
    pub text: String,
    /// Each word folded to lower case without accents — what a binder compares.
    pub words: Vec<String>,
}

impl Phrase {
    fn of(tokens: &[&Token]) -> Self {
        Self {
            text: tokens.iter().map(|t| t.raw.as_str()).collect::<Vec<_>>().join(" "),
            words: tokens.iter().map(|t| fold(&t.norm)).collect(),
        }
    }

    /// The last word — the head of an Italian or English noun phrase is usually there (`totale
    /// fattura`) or first (`importo totale`); binders try both.
    pub fn head(&self) -> &str {
        self.words.last().map(String::as_str).unwrap_or("")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Op {
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
    Contains,
    StartsWith,
    EndsWith,
    Between,
    IsNull,
    IsNotNull,
}

/// A value as written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Val {
    Text { text: String },
    Number { value: f64 },
    Range { from: f64, to: f64 },
    /// For `IsNull` / `IsNotNull`.
    Nothing,
}

/// A condition on the rows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Cond {
    All { of: Vec<Cond> },
    Any { of: Vec<Cond> },
    Not { cond: Box<Cond> },
    /// `importo > 100`, `stato aperto`, `di Milano` (no field: the binder finds where a value like
    /// that lives).
    Compare {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field: Option<Phrase>,
        op: Op,
        value: Val,
    },
    /// An adjective of the subject: `evasi`, `attivi`, `annullati`.
    Flag { word: Phrase },
    /// A span of time, on the field named before it (`creati negli ultimi 30 giorni`) or on the
    /// one the binder picks.
    Time {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field: Option<Phrase>,
        span: TimeSpan,
    },
    /// `con più di 5 ordini` — how many related rows there are.
    CountOf { what: Phrase, op: Op, value: f64 },
    /// `con email`, `con ordini` — the field is filled, the related rows exist.
    Has { what: Phrase },
    /// `che hanno ordinato più di 5 volte`, `who paid in the last month`, `che hanno speso più di 1000
    /// euro`: the rows did something. The verb names it — through the rows of another table
    /// (`ordinato` → `ordini`), or a column of their own (`registrati` → `data_registrazione`); the
    /// binder decides which. A negation (`che non hanno mai ordinato`) wraps it in [`Cond::Not`].
    Did {
        verb: Phrase,
        /// How many times: `più di 5 volte`, `at least once`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        times: Option<Bound>,
        /// How much, in total: `più di 1000 euro`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        amount: Option<Bound>,
        /// When: `nell'ultimo mese`, `in 2024`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        span: Option<TimeSpan>,
    },
}

/// A number compared with: `più di 5` → `Gt 5`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bound {
    pub op: Op,
    pub value: f64,
}

/// A word read as another: a typing error made right (`clineti` → `clienti`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Correction {
    pub from: String,
    pub to: String,
}

/// What a row is ordered by.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum OrderBy {
    Field { field: Phrase },
    /// The aggregate the request computes: `i clienti con più ordini`.
    Measure,
    /// The subject's date: `dal più recente`.
    Time,
    /// The subject's name: `in ordine alfabetico`.
    Name,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Order {
    pub by: OrderBy,
    pub descending: bool,
}

/// What rows are grouped by.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Group {
    Field { field: Phrase },
    /// `per mese`, `per anno` — the subject's date, truncated.
    Time { unit: TimeUnit },
}

/// The frame.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Query {
    pub action: Action,
    /// What `Sum`/`Avg`/`Min`/`Max` is computed over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measure: Option<Phrase>,
    /// The rows the request is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<Phrase>,
    /// What to return of them, when the request says: `nome e email dei clienti`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Phrase>,
    /// Other things the request mentions the subject through: `ordini dei clienti`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<Phrase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<Cond>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group_by: Vec<Group>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<Order>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    #[serde(default)]
    pub distinct: bool,
    /// Words the reader could not place. Non-empty means the frame may be missing something the
    /// person said, and a host should show it, not run it silently.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<String>,
    /// Typing errors read as the word they were most likely meant as — for a host to show.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corrected: Vec<Correction>,
}

impl Query {
    /// Whether the reader is unsure of this frame: words were left over, or there is no subject.
    pub fn unsure(&self) -> bool {
        !self.unread.is_empty() || self.subject.is_none()
    }
}

/// Read `text` into a [`Query`].
pub fn read(text: &str) -> Query {
    Reader::new(text).read()
}

// ── the reader ───────────────────────────────────────────────────────────────────────────────────

struct Reader {
    tokens: Vec<Token>,
    used: Vec<bool>,
    q: Query,
    conds: Vec<Cond>,
}

const COMPARE_INTRO: &[&str] = &["con", "with", "having", "dove", "where", "whose", "cui", "che", "that", "which", "who", "aventi"];

impl Reader {
    fn new(text: &str) -> Self {
        let mut tokens = tokenize(text, false);
        let corrected = clause::correct_typos(&mut tokens);
        let used = vec![false; tokens.len()];
        Self { tokens, used, q: Query { corrected, ..Query::default() }, conds: Vec::new() }
    }

    fn w(&self, i: usize) -> String {
        self.tokens.get(i).map(|t| fold(&t.norm)).unwrap_or_default()
    }

    fn shape(&self, i: usize) -> Option<Shape> {
        self.tokens.get(i).map(|t| t.shape)
    }

    fn is(&self, i: usize, list: &[&str]) -> bool {
        i < self.tokens.len() && vocab::is_one_of(&self.w(i), list)
    }

    fn is_word(&self, i: usize, words: &[&str]) -> bool {
        words.contains(&self.w(i).as_str())
    }

    fn take(&mut self, from: usize, to: usize) {
        for u in self.used.iter_mut().take(to.min(self.tokens.len())).skip(from) {
            *u = true;
        }
    }

    /// A word that carries no content of its own: an article, a preposition, a conjunction, a
    /// pronoun, an elided article.
    fn is_function(&self, i: usize) -> bool {
        let Some(t) = self.tokens.get(i) else { return true };
        if t.shape == Shape::Elided {
            return true;
        }
        t.shape == Shape::Word
            && lexicon().analyse(&t.norm).iter().any(|a| {
                matches!(a.pos, Pos::Det | Pos::Prep | Pos::Conj | Pos::Pron | Pos::Neg)
                    // the auxiliaries hold a sentence together and carry nothing of their own
                    || (a.pos == Pos::Verb && matches!(a.lemma.as_str(), "essere" | "avere" | "be" | "have"))
            })
    }

    /// A number at `i`, in digits or in words; and how many tokens it took.
    fn number_at(&self, i: usize) -> Option<(f64, usize)> {
        let t = self.tokens.get(i)?;
        if let Some(n) = t.number() {
            return Some((n, 1));
        }
        if t.shape != Shape::Word {
            return None;
        }
        if let Some(n) = number::italian(&t.norm) {
            // `un`/`una` are articles far more often than numbers.
            if !matches!(t.norm.as_str(), "un" | "una" | "uno") {
                return Some((n as f64, 1));
            }
        }
        let words: Vec<&str> = self.tokens[i..].iter().take(4).map(|t| t.norm.as_str()).collect();
        number::english(&words).filter(|(_, used)| !(*used == 1 && matches!(words[0], "a" | "an"))).map(|(n, u)| (n as f64, u))
    }

    fn read(mut self) -> Query {
        self.skip_politeness();
        self.action();
        let mut i = 0;
        while i < self.tokens.len() {
            if self.used[i] {
                i += 1;
                continue;
            }
            if let Some(next) = self.relative(i)
                .or_else(|| self.time_span(i))
                .or_else(|| self.limit(i))
                .or_else(|| self.ordering(i))
                .or_else(|| self.grouping(i))
                .or_else(|| self.conditions(i))
                .or_else(|| self.value_of_place(i))
                .or_else(|| self.flag(i))
            {
                i = next;
                continue;
            }
            i += 1;
        }
        self.subject_and_fields();
        self.leftovers();
        self.q.filter = match self.conds.len() {
            0 => None,
            1 => self.conds.pop(),
            _ => Some(Cond::All { of: std::mem::take(&mut self.conds) }),
        };
        self.q
    }

    /// `per favore`, `puoi`, `mi`, `vorrei`, `can you`, `show me`… at the start.
    fn skip_politeness(&mut self) {
        let mut i = 0;
        while i < self.tokens.len() && self.is_word(i, vocab::POLITE) && !self.is_word(i, &["per"]) {
            self.used[i] = true;
            i += 1;
        }
        // `per favore` / `per piacere` anywhere
        for j in 0..self.tokens.len().saturating_sub(1) {
            if self.is_word(j, &["per"]) && self.is_word(j + 1, &["favore", "piacere", "cortesia"]) {
                self.take(j, j + 2);
            }
        }
    }

    /// The verb or question word that says what to do.
    fn action(&mut self) {
        let n = self.tokens.len();
        for i in 0..n.min(6) {
            if self.used[i] {
                continue;
            }
            let w = self.w(i);
            // how many / numero di / number of
            if (w == "how" && self.w(i + 1) == "many") || ((w == "numero" || w == "number") && matches!(self.w(i + 1).as_str(), "di" | "dei" | "degli" | "delle" | "of")) {
                self.q.action = Action::Count;
                self.take(i, i + 2);
                return;
            }
            if self.is_word(i, &["quanti", "quante", "conta", "contami", "contare", "count", "conteggio"]) {
                self.q.action = Action::Count;
                self.take(i, i + 1);
                return;
            }
            // `al massimo 99`, `at most 3` — a comparison, not an aggregate
            let bound = i > 0 && self.is_word(i - 1, &["al", "at"]);
            for (list, action) in [(vocab::SUM, Action::Sum), (vocab::AVG, Action::Avg), (vocab::MAX, Action::Max), (vocab::MIN, Action::Min)] {
                if self.is(i, list) && !bound {
                    self.q.action = action;
                    self.take(i, i + 1);
                    self.measure(i + 1);
                    return;
                }
            }
            if self.is_word(i, &["esiste", "esistono", "exists", "exist"]) || (w == "c'" && self.w(i + 1) == "e") || (matches!(w.as_str(), "is" | "are") && self.w(i + 1) == "there") {
                self.q.action = Action::Exists;
                self.take(i, if w == "c'" || w == "is" || w == "are" { i + 2 } else { i + 1 });
                return;
            }
            if self.is(i, vocab::FIND) && !self.is_function(i) || self.is_word(i, &["quali", "quale", "which", "what"]) {
                self.q.action = Action::Find;
                self.take(i, i + 1);
                return;
            }
        }
    }

    /// `somma dell'importo` → measure `importo`; stops at the first preposition after it.
    fn measure(&mut self, from: usize) {
        let mut i = from;
        while i < self.tokens.len() && self.is_function(i) {
            i += 1;
        }
        let start = i;
        while i < self.tokens.len() && !self.is_function(i) && self.shape(i) == Some(Shape::Word) && !self.is_marker(i) {
            i += 1;
        }
        if i > start {
            let words: Vec<&Token> = self.tokens[start..i].iter().collect();
            self.q.measure = Some(Phrase::of(&words));
            self.take(from, i);
        }
    }

    /// Words that open a construction of their own, which a phrase must stop before.
    fn is_marker(&self, i: usize) -> bool {
        self.ordering_verb(i)
            || self.is_word(i, &["più", "piu", "meno", "most", "least", "primi", "prime", "top", "first", "ultimi", "ultime", "last"])
            || self.comparator(i).is_some()
            || self.shape(i) == Some(Shape::Symbol)
    }

    // ── time ─────────────────────────────────────────────────────────────────────────────────────

    fn time_span(&mut self, i: usize) -> Option<usize> {
        let (span, used) = time::read(&self.tokens, i)?;
        if self.used[i..i + used].iter().any(|u| *u) {
            return None;
        }
        // `creati negli ultimi 30 giorni`: the participle right before names the date.
        let field = (i > 0 && !self.used[i - 1] && self.is_participle(i - 1)).then(|| {
            self.used[i - 1] = true;
            Phrase::of(&[&self.tokens[i - 1]])
        });
        self.take(i, i + used);
        self.conds.push(Cond::Time { field, span });
        Some(i + used)
    }

    fn is_participle(&self, i: usize) -> bool {
        let w = self.w(i);
        self.shape(i) == Some(Shape::Word)
            && (["ati", "ate", "ato", "ata", "iti", "ite", "ito", "ita", "uti", "ute", "uto", "uta"].iter().any(|e| w.ends_with(e) && w.len() > 5)
                || (w.ends_with("ed") && w.len() > 4 && w.is_ascii())
                || self.irregular_participle(i, false))
    }

    // ── limit ────────────────────────────────────────────────────────────────────────────────────

    fn limit(&mut self, i: usize) -> Option<usize> {
        let w = self.w(i);
        // primi 10 / top 5 / first 3 / i 10 / ultimi 20
        let first = matches!(w.as_str(), "primi" | "prime" | "primo" | "prima" | "top" | "first");
        let last = matches!(w.as_str(), "ultimi" | "ultime" | "last" | "latest" | "most");
        if first || last {
            let (n, used) = self.number_at(i + 1).unwrap_or((1.0, 0));
            // `ultimi 30 giorni` is a time span, read before this.
            if used == 0 && !matches!(w.as_str(), "primo" | "prima") && !(w == "most" && self.is_word(i + 1, &["recent"])) {
                return None;
            }
            // `il primo cliente` is one row; a `prima` with no noun after it is `before` or `first`
            if used == 0 && !self.tokens.get(i + 1).is_some_and(|t| t.shape == Shape::Word && !self.is_function(i + 1)) {
                return None;
            }
            self.q.limit = Some(n.max(1.0) as u64);
            self.take(i, i + 1 + used);
            if last {
                self.q.order.push(Order { by: OrderBy::Time, descending: true });
            }
            return Some(i + 1 + used);
        }
        // `10 clienti`, `i 5 prodotti più venduti` — a number right before the subject, before anything was read
        if self.q.subject.is_none() && self.conds.is_empty() && self.q.limit.is_none() {
            if let Some((n, used)) = self.number_at(i) {
                let next = i + used;
                if n >= 1.0 && n.fract() == 0.0 && self.tokens.get(next).is_some_and(|t| t.shape == Shape::Word) && !self.is_function(next) && !self.is_marker(next) && time::read(&self.tokens, i).is_none() {
                    // only near the start: after an action word or a determiner
                    if self.tokens[..i].iter().enumerate().all(|(k, _)| self.used[k] || self.is_function(k)) {
                        self.q.limit = Some(n as u64);
                        self.take(i, next);
                        return Some(next);
                    }
                }
            }
        }
        None
    }

    // ── ordering ─────────────────────────────────────────────────────────────────────────────────

    fn ordering_verb(&self, i: usize) -> bool {
        let w = self.w(i);
        let lemmas = lexicon().lemmas(&w);
        lemmas.iter().any(|l| l == "ordinare") && !lemmas.iter().all(|l| l == "ordine")
            || matches!(w.as_str(), "sorted" | "sort" | "ordered")
            || (matches!(w.as_str(), "order" | "ordina") && self.is_word(i + 1, &["by", "per"]))
    }

    fn ordering(&mut self, i: usize) -> Option<usize> {
        let w = self.w(i);
        // ordinati per X [desc] / order by X / sorted by X
        if self.ordering_verb(i) {
            let mut j = i + 1;
            while j < self.tokens.len() && self.is_word(j, &["per", "by", "in", "base", "a", "al", "alla", "on"]) {
                j += 1;
            }
            // `ordinati per data decrescente` / `in ordine alfabetico`
            if self.is(j, vocab::ALPHABETICAL) {
                self.q.order.push(Order { by: OrderBy::Name, descending: false });
                self.take(i, j + 1);
                return Some(j + 1);
            }
            let (end, phrase) = self.phrase_from(j);
            let (end, descending) = self.direction(end);
            let by = match phrase {
                Some(p) if is_time_word(&p) => OrderBy::Time,
                Some(p) => OrderBy::Field { field: p },
                None => return None,
            };
            self.q.order.push(Order { by, descending: descending.unwrap_or(false) });
            self.take(i, end);
            return Some(end);
        }
        // in ordine alfabetico / in ordine di X / in ordine decrescente di X
        if w == "in" && self.w(i + 1) == "ordine" {
            if self.is(i + 2, vocab::ALPHABETICAL) {
                self.q.order.push(Order { by: OrderBy::Name, descending: false });
                self.take(i, i + 3);
                return Some(i + 3);
            }
            let (mut j, descending) = self.direction(i + 2);
            while self.is_word(j, &["di", "del", "della", "dei", "degli", "delle"]) {
                j += 1;
            }
            let (end, phrase) = self.phrase_from(j);
            let phrase = phrase?;
            let (end, after) = self.direction(end);
            let by = if is_time_word(&phrase) { OrderBy::Time } else { OrderBy::Field { field: phrase } };
            self.q.order.push(Order { by, descending: descending.or(after).unwrap_or(false) });
            self.take(i, end);
            return Some(end);
        }
        // dal più recente / dal più vecchio / dal più caro
        if matches!(w.as_str(), "dal" | "dalla" | "dai" | "dalle" | "from") && self.is_word(i + 1, &["più", "piu", "most", "the"]) {
            let k = if self.is_word(i + 2, &["most"]) { i + 3 } else { i + 2 };
            return self.superlative_order(i, k, true);
        }
        // newest first / oldest first / più recenti prima
        if (self.is(i, vocab::NEWEST) || self.is(i, vocab::OLDEST)) && self.is_word(i + 1, &["first", "prima", "prima"]) {
            let descending = self.is(i, vocab::NEWEST);
            self.q.order.push(Order { by: OrderBy::Time, descending });
            self.take(i, i + 2);
            return Some(i + 2);
        }
        // i più venduti / più recenti / the most expensive / più alto importo
        if self.is_word(i, &["più", "piu", "meno", "most", "least"]) && self.comparator(i).is_none() {
            return self.superlative_order(i, i + 1, false);
        }
        // `per importo decrescente`: a field followed by a direction
        if self.is_word(i, &["per", "by"]) {
            let (end, phrase) = self.phrase_from(i + 1);
            let (end2, dir) = self.direction(end);
            if let (Some(p), Some(descending)) = (phrase, dir) {
                let by = if is_time_word(&p) { OrderBy::Time } else { OrderBy::Field { field: p } };
                self.q.order.push(Order { by, descending });
                self.take(i, end2);
                return Some(end2);
            }
        }
        None
    }

    /// `più <adj> [noun]` at `adj`; `from` is where the construction began. `from_start`: the
    /// `dal più …` form, which only orders.
    fn superlative_order(&mut self, from: usize, adj: usize, from_start: bool) -> Option<usize> {
        let least = self.is_word(from, &["meno", "least"]);
        if adj >= self.tokens.len() {
            return None;
        }
        let (by, mut descending, end) = if self.is(adj, vocab::NEWEST) {
            (OrderBy::Time, true, adj + 1)
        } else if self.is(adj, vocab::OLDEST) {
            (OrderBy::Time, false, adj + 1)
        } else if self.is(adj, vocab::HIGH) || self.is(adj, vocab::LOW) {
            let high = self.is(adj, vocab::HIGH);
            // `più alto importo` → the noun after it; `più caro` → the adjective itself
            let (end, noun) = self.phrase_from(adj + 1);
            match noun {
                Some(p) if !self.q.subject.is_none() || self.tokens.get(adj + 1).is_some_and(|_| true) => (OrderBy::Field { field: p }, high, end),
                _ => (OrderBy::Field { field: Phrase::of(&[&self.tokens[adj]]) }, high, adj + 1),
            }
        } else if self.tokens[adj].shape == Shape::Word && !self.is_function(adj) {
            // `i più venduti`, `con più ordini` (the latter is a count, decided by the caller)
            (OrderBy::Field { field: Phrase::of(&[&self.tokens[adj]]) }, true, adj + 1)
        } else {
            return None;
        };
        if least {
            descending = !descending;
        }
        // `più recenti prima`, `newest first`: the word only repeats the direction
        let end = if self.is_word(end, &["prima", "first"]) { end + 1 } else { end };
        self.q.order.push(Order { by, descending });
        // `il prodotto più venduto` / `the most expensive order`: singular, no limit yet → one
        if !from_start && self.q.limit.is_none() && self.singular_before(from) {
            self.q.limit = Some(1);
        }
        self.take(from, end);
        Some(end)
    }

    /// Whether the noun phrase before `i` is singular with a definite article: `il prodotto più …`.
    fn singular_before(&self, i: usize) -> bool {
        // The article says it in Italian (`il`, `lo`, `la`, `l'` are singular); `the` leaves it to the noun.
        (0..i).rev().find(|&k| self.is_word(k, &["il", "lo", "la", "l'", "the", "i", "gli", "le"])).is_some_and(|k| match self.w(k).as_str() {
            "il" | "lo" | "la" | "l'" => true,
            "the" => !self.w(k + 1).ends_with('s'),
            _ => false,
        })
    }

    /// `crescente`/`decrescente`/`asc`/`desc`/`dal più alto` at `i`, if there; and where it ends.
    fn direction(&self, i: usize) -> (usize, Option<bool>) {
        if self.is(i, vocab::DESC) {
            return (i + 1, Some(true));
        }
        if self.is(i, vocab::ASC) {
            return (i + 1, Some(false));
        }
        if self.is_word(i, &["in"]) && self.is_word(i + 1, &["modo", "ordine"]) {
            if self.is(i + 2, vocab::DESC) {
                return (i + 3, Some(true));
            }
            if self.is(i + 2, vocab::ASC) {
                return (i + 3, Some(false));
            }
        }
        (i, None)
    }

    // ── grouping ─────────────────────────────────────────────────────────────────────────────────

    fn grouping(&mut self, i: usize) -> Option<usize> {
        let w = self.w(i);
        let lemmas = lexicon().lemmas(&w);
        // raggruppati per X / group by X / suddivisi per X
        let verb = lemmas.iter().any(|l| matches!(l.as_str(), "raggruppare" | "suddividere" | "dividere" | "group" | "groupe"))
            || matches!(w.as_str(), "group" | "grouped" | "raggruppa" | "raggruppati" | "raggruppate" | "suddivisi" | "divisi");
        let start = if verb && self.is_word(i + 1, &["per", "by"]) {
            i + 2
        } else if self.is_word(i, &["per", "for"]) && self.is_word(i + 1, &["ogni", "ciascun", "ciascuno", "ciascuna", "each", "every"]) {
            i + 2
        } else if self.is_word(i, &["per", "by"]) && self.q.action != Action::Find && self.q.action != Action::Exists {
            // `totale per cliente`, `count by status` — after an aggregate, `per X` groups
            i + 1
        } else {
            return None;
        };
        let mut j = start;
        while self.is_function(j) && j < self.tokens.len() {
            j += 1;
        }
        // per mese / per anno — the date, truncated
        if let Some(unit) = vocab::UNITS.iter().find(|(u, _)| *u == self.w(j)).map(|(_, u)| *u) {
            self.q.group_by.push(Group::Time { unit });
            self.take(i, j + 1);
            return Some(j + 1);
        }
        let (end, phrase) = self.phrase_from(j);
        let phrase = phrase?;
        // `per importo decrescente` is an order, not a group
        if self.direction(end).1.is_some() {
            return None;
        }
        self.q.group_by.push(Group::Field { field: phrase });
        self.take(i, end);
        Some(end)
    }

    // ── conditions ───────────────────────────────────────────────────────────────────────────────

    /// The comparison a word or two at `i` say, and how many tokens they take.
    fn comparator(&self, i: usize) -> Option<(Op, usize)> {
        let w = self.w(i);
        let next = self.w(i + 1);
        let after = self.w(i + 2);
        let of = |s: &str| matches!(s, "di" | "del" | "dei" | "degli" | "della" | "delle" | "than" | "a" | "al" | "alla" | "ai");
        let r = match (w.as_str(), next.as_str()) {
            (">", _) => (Op::Gt, 1),
            (">=", _) => (Op::Ge, 1),
            ("<", _) => (Op::Lt, 1),
            ("<=", _) => (Op::Le, 1),
            ("=", _) => (Op::Eq, 1),
            ("!=" | "<>", _) => (Op::Ne, 1),
            ("più" | "piu" | "more", n) if of(n) => (Op::Gt, 2),
            ("meno" | "less" | "fewer", n) if of(n) => (Op::Lt, 2),
            ("maggiore" | "superiore" | "greater" | "higher", n) if of(n) || n == "uguale" => {
                if n == "uguale" || after == "uguale" { (Op::Ge, 3) } else { (Op::Gt, 2) }
            }
            ("minore" | "inferiore" | "lower" | "smaller", n) if of(n) || n == "uguale" => {
                if n == "uguale" || after == "uguale" { (Op::Le, 3) } else { (Op::Lt, 2) }
            }
            ("oltre" | "sopra" | "over" | "above", _) => (Op::Gt, 1),
            ("sotto" | "under" | "below", _) => (Op::Lt, 1),
            ("almeno", _) => (Op::Ge, 1),
            ("at", "least") => (Op::Ge, 2),
            ("at", "most") => (Op::Le, 2),
            ("al", "massimo") | ("al", "più") | ("al", "piu") => (Op::Le, 2),
            ("uguale" | "pari" | "equal" | "equals", n) if of(n) || n == "to" => (Op::Eq, 2),
            ("diverso" | "different", n) if matches!(n, "da" | "dal" | "dalla" | "from") => (Op::Ne, 2),
            ("contiene" | "contengono" | "contenente" | "contenenti" | "contains" | "containing" | "like", _) => (Op::Contains, 1),
            ("inizia" | "iniziano" | "comincia" | "cominciano" | "starts" | "begins", n) if matches!(n, "con" | "per" | "with") => (Op::StartsWith, 2),
            ("finisce" | "finiscono" | "termina" | "terminano" | "ends", n) if matches!(n, "con" | "per" | "in" | "with") => (Op::EndsWith, 2),
            ("tra" | "fra" | "between", _) => (Op::Between, 1),
            ("non", "è" | "e" | "sono") | ("is", "not") | ("are", "not") => (Op::Ne, 2),
            ("è" | "e'" | "sono" | "is" | "are" | "vale" | "valgono", _) if !matches!(next.as_str(), "vuoto" | "vuota" | "nullo" | "null" | "empty") => (Op::Eq, 1),
            _ => return None,
        };
        Some(r)
    }

    /// Conditions introduced by `con`, `che hanno`, `dove`, `il cui`, `senza`, `whose`, `where`…
    fn conditions(&mut self, i: usize) -> Option<usize> {
        let w = self.w(i);
        let negated_intro = matches!(w.as_str(), "senza" | "without");
        if !negated_intro && !self.is_word(i, COMPARE_INTRO) && self.comparator(i).is_none() {
            return None;
        }
        // `che` only introduces when a verb of having or a comparison follows: `che hanno`, `che contiene`
        let mut j = i + 1;
        if self.is_word(i, &["che", "that", "which", "who"]) {
            if self.is_word(j, &["hanno", "ha", "abbiano", "abbia", "have", "has"]) {
                j += 1;
            } else if self.comparator(j).is_none() {
                return None;
            }
        } else if self.is_word(i, &["dove", "where", "cui", "whose", "having", "aventi"]) || negated_intro || self.is_word(i, &["con", "with"]) {
            // `il cui`, `la cui`: the article before was consumed as a function word
        } else {
            // the comparator itself starts a condition: `importo > 100` handled from the field
            return None;
        }
        let mut list: Vec<Cond> = Vec::new();
        let mut joiner_any = false;
        let mut end = j;
        loop {
            let (next, cond) = match self.condition(end, negated_intro) {
                Some(found) => found,
                None => break,
            };
            list.push(cond);
            end = next;
            if self.is_word(end, &["e", "ed", "and"]) && self.condition(end + 1, negated_intro).is_some() {
                end += 1;
            } else if self.is_word(end, &["o", "oppure", "or"]) && self.condition(end + 1, negated_intro).is_some() {
                joiner_any = true;
                end += 1;
            } else {
                break;
            }
        }
        if list.is_empty() {
            return None;
        }
        self.take(i, end);
        let cond = if list.len() == 1 {
            list.pop().expect("one")
        } else if joiner_any {
            Cond::Any { of: list }
        } else {
            Cond::All { of: list }
        };
        self.conds.push(cond);
        Some(end)
    }

    /// One condition at `i`. `absent`: under `senza`/`without`, so `X` reads as "X is missing".
    fn condition(&self, i: usize, absent: bool) -> Option<(usize, Cond)> {
        let mut i = i;
        while i < self.tokens.len() && self.is_word(i, &["il", "la", "lo", "l'", "i", "gli", "le", "the", "un", "una", "a", "an"]) {
            i += 1;
        }
        let negated = self.is_word(i, &["non", "not"]) && self.comparator(i).is_none();
        if negated {
            i += 1;
        }
        let wrap = |c: Cond| if negated { Cond::Not { cond: Box::new(c) } } else { c };
        if i >= self.tokens.len() || self.used[i] {
            return None;
        }

        // comparator first: `più di 5 ordini`, `almeno 3 righe`
        if let Some((op, used)) = self.comparator(i).filter(|(op, _)| !matches!(op, Op::Eq | Op::Ne | Op::Contains | Op::StartsWith | Op::EndsWith)) {
            let (value, vused) = self.number_at(i + used)?;
            let after = i + used + vused;
            let (end, what) = self.phrase_from(after);
            return Some(match what {
                Some(what) => (end, wrap(Cond::CountOf { what, op, value })),
                None => (after, wrap(Cond::Compare { field: None, op, value: Val::Number { value } })),
            });
        }

        // field, then a comparator or a value
        let (field_end, field) = self.phrase_from(i);
        let field = field?;
        if absent {
            return Some((field_end, Cond::Not { cond: Box::new(Cond::Has { what: field }) }));
        }
        // `X è vuoto` / `X is empty` / `X non è vuoto`
        let k = field_end;
        let empty = |s: &str| matches!(s, "vuoto" | "vuota" | "vuoti" | "vuote" | "nullo" | "nulla" | "null" | "empty" | "mancante" | "missing");
        if self.is_word(k, &["è", "e", "is", "sono", "are"]) && empty(&self.w(k + 1)) {
            return Some((k + 2, wrap(Cond::Compare { field: Some(field), op: Op::IsNull, value: Val::Nothing })));
        }
        if (self.is_word(k, &["non"]) && self.is_word(k + 1, &["è", "e", "sono"]) && empty(&self.w(k + 2)))
            || (self.is_word(k, &["is", "are"]) && self.is_word(k + 1, &["not"]) && empty(&self.w(k + 2)))
        {
            return Some((k + 3, wrap(Cond::Compare { field: Some(field), op: Op::IsNotNull, value: Val::Nothing })));
        }
        if let Some((op, used)) = self.comparator(k) {
            let v = k + used;
            if op == Op::Between {
                let (from, u1) = self.number_at(v)?;
                if !self.is_word(v + u1, &["e", "and"]) {
                    return None;
                }
                let (to, u2) = self.number_at(v + u1 + 1)?;
                return Some((v + u1 + 1 + u2, wrap(Cond::Compare { field: Some(field), op, value: Val::Range { from, to } })));
            }
            let (end, value) = self.value_at(v)?;
            // `stato aperto o chiuso`: alternatives of one field
            let (end, cond) = self.alternatives(end, field, op, value);
            return Some((end, wrap(cond)));
        }
        // no comparator: `stato aperto`, `codice 'X12'`, `città Milano` — the last word is the value
        // when the phrase has two or more words; a single word is "has it" (`con email`, `con ordini`).
        let words: Vec<&Token> = self.tokens[i..field_end].iter().collect();
        if words.len() >= 2 {
            let value = words.last().expect("two").raw.clone();
            let field = Phrase::of(&words[..words.len() - 1]);
            let (end, cond) = self.alternatives(field_end, field, Op::Eq, Val::Text { text: value });
            return Some((end, wrap(cond)));
        }
        // a value right after: `con codice 'X12'`, `con importo 100`
        if let Some((end, value)) = self.value_at(field_end).filter(|_| matches!(self.shape(field_end), Some(Shape::Quoted | Shape::Number | Shape::Date))) {
            let (end, cond) = self.alternatives(end, field, Op::Eq, value);
            return Some((end, wrap(cond)));
        }
        Some((field_end, wrap(Cond::Has { what: field })))
    }

    /// After `field op value`, `o value2 o value3` makes it a choice among values of that field.
    fn alternatives(&self, end: usize, field: Phrase, op: Op, value: Val) -> (usize, Cond) {
        let mut values = vec![value];
        let mut k = end;
        while self.is_word(k, &["o", "oppure", "or"]) && op == Op::Eq {
            // only a bare value: `o chiuso`, not `o importo > 5`
            match self.value_at(k + 1) {
                Some((e, v)) if self.comparator(e).is_none() && (e >= self.tokens.len() || self.is_function(e) || self.is_marker(e)) => {
                    values.push(v);
                    k = e;
                }
                _ => break,
            }
        }
        if values.len() == 1 {
            return (k, Cond::Compare { field: Some(field), op, value: values.pop().expect("one") });
        }
        let of = values.into_iter().map(|v| Cond::Compare { field: Some(field.clone()), op, value: v }).collect();
        (k, Cond::Any { of })
    }

    /// A value at `i`: a quoted string, a number, a date, or a word (as written).
    fn value_at(&self, i: usize) -> Option<(usize, Val)> {
        let t = self.tokens.get(i)?;
        match t.shape {
            Shape::Quoted | Shape::Date => Some((i + 1, Val::Text { text: t.raw.clone() })),
            Shape::Number => Some((i + 1, Val::Number { value: t.number()? })),
            Shape::Word if !self.is_function(i) || t.raw.chars().next().is_some_and(char::is_uppercase) => {
                if let Some((n, used)) = self.number_at(i) {
                    return Some((i + used, Val::Number { value: n }));
                }
                // A capitalised value runs over the capitalised words after it: `Reggio Emilia`.
                let mut j = i + 1;
                if t.raw.chars().next().is_some_and(char::is_uppercase) {
                    while self.tokens.get(j).is_some_and(|n| n.shape == Shape::Word && n.raw.chars().next().is_some_and(char::is_uppercase)) {
                        j += 1;
                    }
                }
                let text = self.tokens[i..j].iter().map(|t| t.raw.as_str()).collect::<Vec<_>>().join(" ");
                Some((j, Val::Text { text }))
            }
            _ => None,
        }
    }

    /// Content words from `i`: as many as there are before a function word, a marker, a number or
    /// the end. `None` when there is none at `i`.
    fn phrase_from(&self, i: usize) -> (usize, Option<Phrase>) {
        let mut j = i;
        while j < self.tokens.len()
            && !self.used[j]
            && self.tokens[j].shape == Shape::Word
            && !self.is_function(j)
            && !self.is_marker(j)
            && !self.is(j, vocab::DESC)
            && !self.is(j, vocab::ASC)
            && !(j > i && self.tokens[j].raw.chars().next().is_some_and(char::is_uppercase))
            && self.comparator(j).is_none()
        {
            j += 1;
        }
        if j == i {
            return (i, None);
        }
        let words: Vec<&Token> = self.tokens[i..j].iter().collect();
        (j, Some(Phrase::of(&words)))
    }

    /// `di Milano`, `in Lombardia`, `da 'ACME'` — a value with no field: where a value like that
    /// lives is the binder's to find.
    fn value_of_place(&mut self, i: usize) -> Option<usize> {
        if !self.is_word(i, &["di", "del", "della", "dei", "degli", "delle", "in", "a", "da", "of", "from", "at"]) {
            return None;
        }
        let t = self.tokens.get(i + 1)?;
        let capital = t.shape == Shape::Word && t.raw.chars().next().is_some_and(char::is_uppercase);
        if !(capital || t.shape == Shape::Quoted) {
            return None;
        }
        let (end, value) = self.value_at(i + 1)?;
        let (end, cond) = {
            let mut values = vec![value];
            let mut k = end;
            while self.is_word(k, &["o", "oppure", "or"]) {
                match self.value_at(k + 1) {
                    Some((e, v)) if self.tokens[k + 1].raw.chars().next().is_some_and(char::is_uppercase) || self.tokens[k + 1].shape == Shape::Quoted => {
                        values.push(v);
                        k = e;
                    }
                    _ => break,
                }
            }
            let cond = if values.len() == 1 {
                Cond::Compare { field: None, op: Op::Eq, value: values.pop().expect("one") }
            } else {
                Cond::Any { of: values.into_iter().map(|v| Cond::Compare { field: None, op: Op::Eq, value: v }).collect() }
            };
            (k, cond)
        };
        self.take(i, end);
        self.conds.push(cond);
        Some(end)
    }

    // ── subject ──────────────────────────────────────────────────────────────────────────────────

    /// The first noun phrase still unread is the subject — unless it is a list of fields followed
    /// by `di/dei/of` and another phrase: `nome e email dei clienti`.
    fn subject_and_fields(&mut self) {
        let mut phrases: Vec<(usize, usize)> = Vec::new();
        let mut i = 0;
        while i < self.tokens.len() {
            if self.used[i] || self.is_function(i) || self.tokens[i].shape != Shape::Word {
                i += 1;
                continue;
            }
            let start = i;
            while i < self.tokens.len() && !self.used[i] && self.tokens[i].shape == Shape::Word && !self.is_function(i) {
                i += 1;
            }
            phrases.push((start, i));
        }
        let Some(&(s0, e0)) = phrases.first() else { return };
        // fields: `nome e email dei clienti` / `name and email of customers`
        let mut fields = vec![(s0, e0)];
        let mut k = 1;
        let mut gap = e0;
        while k < phrases.len() && self.is_word(gap, &["e", "ed", "and"]) && phrases[k].0 == gap + 1 {
            fields.push(phrases[k]);
            gap = phrases[k].1;
            k += 1;
        }
        let of_next = (gap..phrases.get(k).map_or(gap, |p| p.0)).all(|g| self.is_word(g, &["di", "del", "della", "dei", "degli", "delle", "dell'", "of", "the"]));
        if k < phrases.len() && of_next && phrases[k].0 > gap {
            let (ss, se) = phrases[k];
            self.q.fields = fields.iter().map(|&(s, e)| Phrase::of(&self.tokens[s..e].iter().collect::<Vec<_>>())).collect();
            self.q.subject = Some(Phrase::of(&self.tokens[ss..se].iter().collect::<Vec<_>>()));
            for &(s, e) in fields.iter().chain([&(ss, se)]) {
                self.take(s, e);
            }
            k += 1;
        } else {
            self.q.subject = Some(Phrase::of(&self.tokens[s0..e0].iter().collect::<Vec<_>>()));
            self.take(s0, e0);
            k = 1;
        }
        // `ordini dei clienti`: a phrase after `di/dei` is a related thing
        for &(s, e) in &phrases[k..] {
            if s > 0 && self.is_word(s - 1, &["di", "del", "della", "dei", "degli", "delle", "dell'", "of"]) && !self.used[s] {
                self.q.related.push(Phrase::of(&self.tokens[s..e].iter().collect::<Vec<_>>()));
                self.take(s, e);
            }
        }
    }

    fn leftovers(&mut self) {
        for (k, t) in self.tokens.iter().enumerate() {
            if !self.used[k] && !(t.shape == Shape::Word && self.is_function(k)) && !matches!(t.shape, Shape::Elided) {
                self.q.unread.push(t.raw.clone());
            }
        }
    }
}

fn is_time_word(p: &Phrase) -> bool {
    p.words.iter().any(|w| {
        vocab::concept_of(w).iter().any(|c| matches!(*c, "data" | "date" | "creazione" | "created" | "modifica" | "updated"))
            || matches!(w.as_str(), "data" | "date" | "giorno" | "quando")
    })
}
