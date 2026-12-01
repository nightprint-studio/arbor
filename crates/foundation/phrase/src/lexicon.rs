//! Morphology: every word reduced to the lemmas it may be, each with its part of speech.
//!
//! Four sources, consulted in order:
//!
//! 1. the **built-in function words** — articles, prepositions (with their articulated forms:
//!    `degli` is `di` + `gli`), conjunctions, negations, pronouns — which a request is held
//!    together by. First, because they are closed classes whose readings the reader is tuned on;
//! 2. forms **installed** at run time ([`Lexicon::load_morphit`]);
//! 3. the **embedded dictionaries** — Morph-it! for Italian, AGID for English
//!    ([`crate::dictionary`]) — exact, and the only source that knows irregular forms;
//! 4. **rules** for what is regular: plurals, participles, the clitics glued to an Italian
//!    imperative (`mostrami`, `elencameli`), English `-s`/`-ed`/`-ing` — for the words no
//!    dictionary has (`commit`, `repository`, a field's name).
//!
//! A rule that cannot decide returns every reading (`ordini` is `ordine` or `ordino`), and the
//! caller compares sets: two words are the same word when their readings meet. That is how the
//! reader stays right without a dictionary and gets sharper with one.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::dictionary::{embedded, tag_pos, Dictionary};
use crate::text::fold;

/// Part of speech, as coarse as a request needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Pos {
    Noun,
    Verb,
    Adj,
    Adv,
    /// Articles and determiners: `il`, `the`, `ogni`, `each`.
    Det,
    Prep,
    Conj,
    Pron,
    Num,
    /// `non`, `not`, `senza`, `without`.
    Neg,
    Unknown,
}

/// One reading of a word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Analysis {
    pub lemma: String,
    pub pos: Pos,
}

impl Analysis {
    fn new(lemma: impl Into<String>, pos: Pos) -> Self {
        Self { lemma: lemma.into(), pos }
    }
}

/// The dictionary of inflected forms, plus the rules for what it lacks.
#[derive(Default)]
pub struct Lexicon {
    /// Folded form → its readings, installed at run time.
    forms: HashMap<Box<str>, Vec<(Box<str>, Pos)>>,
    /// The embedded dictionaries; `None` in a lexicon built bare (the rules' own tests).
    dictionary: Option<&'static Dictionary>,
}

impl std::fmt::Debug for Lexicon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lexicon")
            .field("installed_forms", &self.forms.len())
            .field("dictionary_forms", &self.dictionary.map_or(0, Dictionary::len))
            .finish()
    }
}

impl Lexicon {
    /// A lexicon over the embedded Italian and English dictionaries.
    pub fn with_dictionaries() -> Self {
        Self { forms: HashMap::new(), dictionary: Some(embedded()) }
    }

    /// How many forms a loaded dictionary contributed.
    pub fn loaded_forms(&self) -> usize {
        self.forms.len()
    }

    /// Load a Morph-it! dictionary: one `form<TAB>lemma<TAB>FEATURES` per line (`ordini	ordine
    /// NOUN-M:p`). Lines it cannot read are skipped. Returns how many lines were taken.
    pub fn load_morphit(&mut self, text: &str) -> usize {
        let mut taken = 0;
        for line in text.lines() {
            let mut parts = line.split('\t');
            let (Some(form), Some(lemma), Some(features)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let pos = tag_pos(features.split([':', '-', '+']).next().unwrap_or(""));
            let readings = self.forms.entry(fold(&form.to_lowercase()).into_boxed_str()).or_default();
            let lemma = lemma.to_lowercase().into_boxed_str();
            if !readings.iter().any(|(l, p)| *l == lemma && *p == pos) {
                readings.push((lemma, pos));
            }
            taken += 1;
        }
        taken
    }

    /// Every reading of `word`: the function words' when it is one, else the installed forms', else
    /// the dictionaries', else the rules'. Never empty — an unknown word reads as itself.
    pub fn analyse(&self, word: &str) -> Vec<Analysis> {
        let w = fold(&word.to_lowercase());
        if let Some(function) = function_word(&w) {
            return function;
        }
        if let Some(found) = self.forms.get(w.as_str()) {
            return found.iter().map(|(l, p)| Analysis::new(l.to_string(), *p)).collect();
        }
        let ruled = by_rule(&w);
        if let Some(dict) = self.dictionary {
            let mut found: Vec<Analysis> = Vec::new();
            for (lemma, pos) in dict.readings(&w) {
                if !found.iter().any(|a| a.lemma == lemma && a.pos == pos) {
                    found.push(Analysis::new(lemma, pos));
                }
            }
            // The dictionary *confirms* what the rules guessed: of `ordini`'s readings (`ordine`, and the
            // verb `ordinare` in its second person, which no request is written in) the ones the rules also
            // reach are kept — and so is a rule's reading whose lemma the dictionary knows as a word, even
            // filed elsewhere (`creati` is listed under `creare`; the participle `creato` is a word too).
            // Only where the rules reach none of them — an irregular form, `fu`, `ran` — does the
            // dictionary decide alone.
            let mut confirmed: Vec<Analysis> = found.iter().filter(|a| ruled.iter().any(|r| r.lemma == a.lemma)).cloned().collect();
            if !confirmed.is_empty() {
                for r in &ruled {
                    let known = dict.readings(&r.lemma).iter().any(|(l, _)| *l == r.lemma);
                    if known && !confirmed.iter().any(|a| a.lemma == r.lemma && a.pos == r.pos) {
                        confirmed.push(r.clone());
                    }
                }
            }
            if !confirmed.is_empty() {
                return confirmed;
            }
            if !found.is_empty() {
                return found;
            }
        }
        ruled
    }

    /// The lemmas `word` may be.
    pub fn lemmas(&self, word: &str) -> Vec<String> {
        let mut out: Vec<String> = self.analyse(word).into_iter().map(|a| a.lemma).collect();
        out.dedup();
        out
    }

    /// Whether some reading of `word` is a `pos`.
    pub fn is(&self, word: &str, pos: Pos) -> bool {
        self.analyse(word).iter().any(|a| a.pos == pos)
    }

    /// Whether two words are the same word: their folded forms are equal, or their readings share a
    /// lemma.
    pub fn same(&self, a: &str, b: &str) -> bool {
        let (fa, fb) = (fold(&a.to_lowercase()), fold(&b.to_lowercase()));
        if fa == fb {
            return true;
        }
        let la = self.lemmas(&fa);
        self.lemmas(&fb).iter().any(|l| la.contains(l))
    }

    /// Every reading the dictionaries give `word`, before the rules confirm any ([`Self::analyse`] keeps
    /// only the confirmed ones). For a reader whose context already says what the word must be: after
    /// `che hanno`, `fatto` is the verb `fare`, not the noun.
    pub fn dictionary_readings(&self, word: &str) -> Vec<Analysis> {
        let w = fold(&word.to_lowercase());
        self.dictionary.map_or_else(Vec::new, |d| d.readings(&w).into_iter().map(|(l, p)| Analysis::new(l, p)).collect())
    }

    /// The plural of the noun `word` (given in the singular): `messaggio` → `messaggi`, `uomo` →
    /// `uomini`, `child` → `children`, `attività` → `attivita` (the same: it does not change). `None`
    /// when no dictionary has `word` as a noun's singular — the caller's own rule is then the answer.
    pub fn plural(&self, word: &str) -> Option<String> {
        let dict = self.dictionary?;
        let w = fold(&word.to_lowercase());
        // one language at a time, the first where the word changes: `company` is Italian too, but does not
        // change there; and only forms that are words (`citta'` is `città` written with an apostrophe)
        let mut known = false;
        for language in [crate::dictionary::ITALIAN, crate::dictionary::ENGLISH] {
            let forms = dict.forms_in(&w, Pos::Noun, language);
            known |= !forms.is_empty();
            if let Some(plural) = forms.into_iter().find(|f| *f != w && f.chars().all(char::is_alphabetic)) {
                return Some(plural.to_string());
            }
        }
        known.then_some(w)
    }

    /// The singular of the noun `word`: `messaggi` → `messaggio`, `uomini` → `uomo`, `children` →
    /// `child`; `word` itself when it is a singular already. `None` when no dictionary has it as a noun.
    pub fn singular(&self, word: &str) -> Option<String> {
        let dict = self.dictionary?;
        let w = fold(&word.to_lowercase());
        let nouns: Vec<&str> = dict.readings(&w).into_iter().filter(|(_, p)| *p == Pos::Noun).map(|(l, _)| l).collect();
        if nouns.contains(&w.as_str()) {
            return Some(w);
        }
        nouns.first().map(|l| l.to_string())
    }

    /// Whether the noun `word` is a plural (`Some(true)`) or a singular (`Some(false)`); `None` for a word
    /// no dictionary has as a noun, and for one that does not change (`attività`, `città`).
    pub fn noun_number(&self, word: &str) -> Option<bool> {
        let w = fold(&word.to_lowercase());
        let singular = self.singular(&w)?;
        if singular != w {
            return Some(true);
        }
        (self.plural(&w)? != w).then_some(false)
    }

    /// Whether the embedded dictionaries are loaded — without them no word can be told unknown.
    pub fn has_dictionary(&self) -> bool {
        self.dictionary.is_some()
    }

    /// Whether `word` is a word this lexicon knows for sure: a function word, an installed form, a
    /// dictionary form. The rules do not count: they read anything.
    pub fn knows(&self, word: &str) -> bool {
        let w = fold(&word.to_lowercase());
        function_word(&w).is_some() || self.forms.contains_key(w.as_str()) || self.dictionary.is_some_and(|d| !d.readings(&w).is_empty())
    }

    /// The languages `word` belongs to, as [`crate::dictionary::ITALIAN`] / [`crate::dictionary::ENGLISH`]
    /// bits: the dictionaries', plus the English function words, which no dictionary of inflections lists.
    /// `0` for a word of neither, or without the dictionaries.
    pub fn languages(&self, word: &str) -> u8 {
        let w = fold(&word.to_lowercase());
        let english_function = ENGLISH_FUNCTION_WORDS.contains(&w.as_str());
        self.dictionary.map_or(0, |d| d.languages(&w)) | if english_function { crate::dictionary::ENGLISH } else { 0 }
    }

    /// The real word `word` was most likely meant as, in any language: see [`Self::correct_in`].
    pub fn correct(&self, word: &str) -> Option<String> {
        self.correct_in(word, u8::MAX)
    }

    /// The real word `word` was most likely meant as, when it is no word itself: one edit away
    /// (two letters swapped, one too many, one missing, one wrong — preferred in that order, as
    /// typing errors go), and only when every candidate of the best kind is a form of the same
    /// lemma. Words shorter than five letters are left alone: too many real words are one letter
    /// from them. Only words of `languages` (bits, as [`Self::languages`]) are candidates: in an Italian
    /// request `codfisc` is a name, not a misspelt `codfish`. `None` without the dictionaries, for a
    /// known word, or when the choice is not clear.
    pub fn correct_in(&self, word: &str, languages: u8) -> Option<String> {
        let dict = self.dictionary?;
        let w = fold(&word.to_lowercase());
        if w.chars().count() < 5 || !w.chars().all(|c| c.is_ascii_lowercase()) || self.knows(&w) {
            return None;
        }
        for candidates in edits_by_kind(&w) {
            let real: Vec<String> = candidates.into_iter().filter(|c| dict.languages(c) & languages != 0).collect();
            let Some(first) = real.first() else { continue };
            let lemmas_of = |c: &str| -> Vec<String> { dict.readings(c).into_iter().map(|(l, _)| l.to_string()).collect() };
            let shared = lemmas_of(first);
            let one_word = real.iter().all(|c| lemmas_of(c).iter().any(|l| shared.contains(l)));
            return one_word.then(|| first.clone());
        }
        None
    }
}

/// English words a request is held together by, which AGID (inflected words only) does not list.
const ENGLISH_FUNCTION_WORDS: &[&str] = &[
    "the", "of", "with", "who", "which", "that", "and", "or", "by", "from", "than", "at", "whose", "where", "never", "not",
    "all", "each", "every", "without", "in", "on", "for", "to", "since", "until", "between", "how", "many", "what",
];

/// The words one edit from `w`, in groups by kind: swaps, deletions, insertions, substitutions.
fn edits_by_kind(w: &str) -> [Vec<String>; 4] {
    const LETTERS: &str = "abcdefghijklmnopqrstuvwxyz";
    let chars: Vec<char> = w.chars().collect();
    let at = |v: &[char]| v.iter().collect::<String>();
    let mut swaps = Vec::new();
    let mut deletions = Vec::new();
    let mut insertions = Vec::new();
    let mut substitutions = Vec::new();
    for i in 0..chars.len() {
        if i + 1 < chars.len() && chars[i] != chars[i + 1] {
            let mut v = chars.clone();
            v.swap(i, i + 1);
            swaps.push(at(&v));
        }
        let mut v = chars.clone();
        v.remove(i);
        deletions.push(at(&v));
        for c in LETTERS.chars().filter(|c| *c != chars[i]) {
            let mut v = chars.clone();
            v[i] = c;
            substitutions.push(at(&v));
        }
    }
    for i in 0..=chars.len() {
        for c in LETTERS.chars() {
            let mut v = chars.clone();
            v.insert(i, c);
            insertions.push(at(&v));
        }
    }
    for list in [&mut swaps, &mut deletions, &mut insertions, &mut substitutions] {
        list.sort();
        list.dedup();
    }
    [swaps, deletions, insertions, substitutions]
}

/// The process-wide lexicon: the embedded dictionaries, plus whatever [`install_morphit`] added.
/// The first call builds the dictionaries — see [`crate::dictionary::warm_up`].
pub fn lexicon() -> std::sync::RwLockReadGuard<'static, Lexicon> {
    store().read().unwrap_or_else(|p| p.into_inner())
}

/// Load a Morph-it!-format dictionary into the process-wide lexicon, over the embedded ones.
/// Returns the lines taken.
pub fn install_morphit(text: &str) -> usize {
    store().write().unwrap_or_else(|p| p.into_inner()).load_morphit(text)
}

fn store() -> &'static RwLock<Lexicon> {
    static LEXICON: OnceLock<RwLock<Lexicon>> = OnceLock::new();
    LEXICON.get_or_init(|| RwLock::new(Lexicon::with_dictionaries()))
}

// ── function words ───────────────────────────────────────────────────────────────────────────────

/// Italian prepositions and the forms they take fused with an article.
const ARTICULATED: &[(&str, &[&str])] = &[
    ("di", &["del", "dello", "della", "dei", "degli", "delle", "dell'"]),
    ("a", &["al", "allo", "alla", "ai", "agli", "alle", "all'"]),
    ("da", &["dal", "dallo", "dalla", "dai", "dagli", "dalle", "dall'"]),
    ("in", &["nel", "nello", "nella", "nei", "negli", "nelle", "nell'"]),
    ("su", &["sul", "sullo", "sulla", "sui", "sugli", "sulle", "sull'"]),
    ("con", &["col", "coi"]),
];

const WORDS: &[(&str, Pos, &str)] = &[
    // articles and determiners
    ("il", Pos::Det, "il"), ("lo", Pos::Det, "il"), ("la", Pos::Det, "il"), ("i", Pos::Det, "il"),
    ("gli", Pos::Det, "il"), ("le", Pos::Det, "il"), ("l'", Pos::Det, "il"), ("l", Pos::Det, "il"), ("un", Pos::Det, "un"),
    ("uno", Pos::Det, "un"), ("una", Pos::Det, "un"), ("un'", Pos::Det, "un"), ("ogni", Pos::Det, "ogni"),
    ("ciascun", Pos::Det, "ogni"), ("ciascuno", Pos::Det, "ogni"), ("ciascuna", Pos::Det, "ogni"),
    ("tutti", Pos::Det, "tutto"), ("tutte", Pos::Det, "tutto"), ("tutto", Pos::Det, "tutto"), ("tutta", Pos::Det, "tutto"),
    ("questo", Pos::Det, "questo"), ("questa", Pos::Det, "questo"), ("questi", Pos::Det, "questo"),
    ("queste", Pos::Det, "questo"), ("quest'", Pos::Det, "questo"), ("quel", Pos::Det, "quello"),
    ("quella", Pos::Det, "quello"), ("quei", Pos::Det, "quello"), ("quelle", Pos::Det, "quello"),
    ("the", Pos::Det, "the"), ("a", Pos::Det, "a"), ("an", Pos::Det, "a"), ("each", Pos::Det, "each"),
    ("every", Pos::Det, "each"), ("all", Pos::Det, "all"), ("this", Pos::Det, "this"), ("these", Pos::Det, "this"),
    ("that", Pos::Det, "that"), ("those", Pos::Det, "that"), ("some", Pos::Det, "some"), ("any", Pos::Det, "any"),
    // prepositions
    ("di", Pos::Prep, "di"), ("a", Pos::Prep, "a"), ("da", Pos::Prep, "da"), ("in", Pos::Prep, "in"),
    ("con", Pos::Prep, "con"), ("su", Pos::Prep, "su"), ("per", Pos::Prep, "per"), ("tra", Pos::Prep, "tra"),
    ("fra", Pos::Prep, "tra"), ("verso", Pos::Prep, "verso"), ("entro", Pos::Prep, "entro"),
    ("dopo", Pos::Prep, "dopo"), ("prima", Pos::Prep, "prima"), ("oltre", Pos::Prep, "oltre"),
    ("sotto", Pos::Prep, "sotto"), ("sopra", Pos::Prep, "sopra"), ("fino", Pos::Prep, "fino"),
    ("of", Pos::Prep, "of"), ("to", Pos::Prep, "to"), ("from", Pos::Prep, "from"), ("on", Pos::Prep, "on"),
    ("with", Pos::Prep, "with"), ("by", Pos::Prep, "by"), ("for", Pos::Prep, "for"), ("between", Pos::Prep, "between"),
    ("after", Pos::Prep, "after"), ("before", Pos::Prep, "before"), ("since", Pos::Prep, "since"),
    ("until", Pos::Prep, "until"), ("over", Pos::Prep, "over"), ("under", Pos::Prep, "under"),
    ("above", Pos::Prep, "above"), ("below", Pos::Prep, "below"), ("at", Pos::Prep, "at"), ("than", Pos::Prep, "than"),
    // conjunctions
    ("e", Pos::Conj, "e"), ("ed", Pos::Conj, "e"), ("o", Pos::Conj, "o"), ("od", Pos::Conj, "o"),
    ("oppure", Pos::Conj, "o"), ("ma", Pos::Conj, "ma"), ("né", Pos::Conj, "né"), ("ne", Pos::Conj, "né"),
    ("and", Pos::Conj, "and"), ("or", Pos::Conj, "or"), ("but", Pos::Conj, "but"), ("nor", Pos::Conj, "nor"),
    // negations
    ("non", Pos::Neg, "non"), ("no", Pos::Neg, "non"), ("senza", Pos::Neg, "senza"), ("nessun", Pos::Neg, "nessuno"),
    ("nessuno", Pos::Neg, "nessuno"), ("nessuna", Pos::Neg, "nessuno"), ("mai", Pos::Neg, "mai"),
    ("not", Pos::Neg, "not"), ("without", Pos::Neg, "without"), ("never", Pos::Neg, "never"),
    // pronouns and question words
    ("che", Pos::Pron, "che"), ("chi", Pos::Pron, "chi"), ("cui", Pos::Pron, "cui"), ("quale", Pos::Pron, "quale"),
    ("quali", Pos::Pron, "quale"), ("quanti", Pos::Pron, "quanto"), ("quante", Pos::Pron, "quanto"),
    ("quanto", Pos::Pron, "quanto"), ("quanta", Pos::Pron, "quanto"), ("mi", Pos::Pron, "mi"),
    ("ci", Pos::Pron, "ci"), ("vi", Pos::Pron, "vi"), ("there", Pos::Pron, "there"),
    ("which", Pos::Pron, "which"), ("who", Pos::Pron, "who"), ("whose", Pos::Pron, "whose"),
    ("what", Pos::Pron, "what"), ("how", Pos::Pron, "how"), ("me", Pos::Pron, "me"), ("where", Pos::Pron, "where"),
    // the verbs that hold a comparison together
    ("è", Pos::Verb, "essere"), ("e'", Pos::Verb, "essere"), ("sono", Pos::Verb, "essere"), ("sia", Pos::Verb, "essere"),
    ("siano", Pos::Verb, "essere"),
    ("ha", Pos::Verb, "avere"), ("hanno", Pos::Verb, "avere"), ("abbia", Pos::Verb, "avere"), ("abbiano", Pos::Verb, "avere"),
    ("is", Pos::Verb, "be"), ("are", Pos::Verb, "be"), ("was", Pos::Verb, "be"), ("were", Pos::Verb, "be"),
    ("has", Pos::Verb, "have"), ("have", Pos::Verb, "have"), ("had", Pos::Verb, "have"),
    ("dammi", Pos::Verb, "dare"), ("dimmi", Pos::Verb, "dire"), ("fammi", Pos::Verb, "fare"),
    ("vorrei", Pos::Verb, "volere"), ("voglio", Pos::Verb, "volere"), ("puoi", Pos::Verb, "potere"),
    ("potresti", Pos::Verb, "potere"),
];

/// A preposition fused with an article: `del`, `della`, `dell'` (and `dell`, where a tokenizer dropped the apostrophe).
pub(crate) fn is_articulated(w: &str) -> bool {
    let bare = |s: &str| fold(s).trim_end_matches('\'').to_string();
    let w = bare(w);
    ARTICULATED.iter().any(|(_, forms)| forms.iter().any(|f| bare(f) == w))
}

fn function_word(w: &str) -> Option<Vec<Analysis>> {
    let mut out: Vec<Analysis> = WORDS
        .iter()
        .filter(|(form, _, _)| fold(form) == w)
        .map(|(_, pos, lemma)| Analysis::new(*lemma, *pos))
        .collect();
    for (prep, forms) in ARTICULATED {
        if forms.iter().any(|f| fold(f) == w) {
            out.push(Analysis::new(*prep, Pos::Prep));
        }
    }
    (!out.is_empty()).then_some(out)
}

// ── rules ────────────────────────────────────────────────────────────────────────────────────────

/// Clitic pronouns an Italian imperative can carry, longest first: `elencameli`, `mostrami`.
const CLITICS: &[&str] = &["glieli", "gliele", "glielo", "gliela", "melo", "meli", "mela", "mele", "celo", "celi", "mi", "ci", "ti", "vi", "li", "le", "lo", "la", "ne", "gli"];

fn by_rule(w: &str) -> Vec<Analysis> {
    let mut out = vec![Analysis::new(w, Pos::Unknown)];
    if w.chars().count() <= 2 {
        return out;
    }
    let ascii_only = w.is_ascii();
    // English first when the word reads as English inflection.
    if ascii_only {
        english(w, &mut out);
    }
    italian(w, &mut out);
    out.dedup_by(|a, b| a.lemma == b.lemma && a.pos == b.pos);
    out
}

fn push(out: &mut Vec<Analysis>, lemma: String, pos: Pos) {
    if lemma.chars().count() >= 2 && !out.iter().any(|a| a.lemma == lemma && a.pos == pos) {
        out.push(Analysis { lemma, pos });
    }
}

fn italian(w: &str, out: &mut Vec<Analysis>) {
    let n = w.chars().count();
    // participles: ordinati/ordinate/ordinata/ordinato → ordinare; creati → creare; spediti → spedire;
    // venduti → vendere
    for (ending, infinitive) in [("ati", "are"), ("ate", "are"), ("ata", "are"), ("ato", "are"),
                                  ("iti", "ire"), ("ite", "ire"), ("ita", "ire"), ("ito", "ire"),
                                  ("uti", "ere"), ("ute", "ere"), ("uta", "ere"), ("uto", "ere")] {
        if let Some(stem) = w.strip_suffix(ending).filter(|s| s.chars().count() >= 3) {
            push(out, format!("{stem}{infinitive}"), Pos::Verb);
            // a participle is an adjective too: `evasi`, `attivati`
            push(out, format!("{stem}{}", &ending[..ending.len() - 1]).to_string() + "o", Pos::Adj);
        }
    }
    // gerund and infinitive
    for (ending, infinitive) in [("ando", "are"), ("endo", "ere")] {
        if let Some(stem) = w.strip_suffix(ending).filter(|s| s.chars().count() >= 3) {
            push(out, format!("{stem}{infinitive}"), Pos::Verb);
        }
    }
    if w.ends_with("are") || w.ends_with("ere") || w.ends_with("ire") {
        push(out, w.to_string(), Pos::Verb);
    }
    // imperatives with a clitic: mostrami → mostra → mostrare; elencameli → elenca
    for clitic in CLITICS {
        if let Some(head) = w.strip_suffix(clitic).filter(|h| h.chars().count() >= 3) {
            if head.ends_with('a') {
                push(out, format!("{}are", &head[..head.len() - 1]), Pos::Verb);
            } else if head.ends_with('i') {
                push(out, format!("{}ere", &head[..head.len() - 1]), Pos::Verb);
                push(out, format!("{}ire", &head[..head.len() - 1]), Pos::Verb);
            }
            break;
        }
    }
    // bare imperative / 3rd person: trova, conta, elenca, ordina, filtra → -are
    if n >= 4 && w.ends_with('a') {
        push(out, format!("{}are", &w[..w.len() - 1]), Pos::Verb);
    }
    // nouns and adjectives: plural → singular
    if n >= 4 {
        if let Some(s) = w.strip_suffix("che") {
            push(out, format!("{s}ca"), Pos::Noun);
        } else if let Some(s) = w.strip_suffix("ghe") {
            push(out, format!("{s}ga"), Pos::Noun);
        } else if let Some(s) = w.strip_suffix("chi") {
            push(out, format!("{s}co"), Pos::Noun);
        } else if let Some(s) = w.strip_suffix("ghi") {
            push(out, format!("{s}go"), Pos::Noun);
        } else if let Some(s) = w.strip_suffix('i') {
            push(out, format!("{s}o"), Pos::Noun);
            push(out, format!("{s}e"), Pos::Noun);
            if s.ends_with('i') {
                push(out, format!("{s}o"), Pos::Noun); // negozi → negozio (`s` ends in i: negoz-i)
            } else {
                push(out, format!("{s}io"), Pos::Noun); // negozi → negozio
            }
        } else if let Some(s) = w.strip_suffix('e') {
            push(out, format!("{s}a"), Pos::Noun);
            push(out, w.to_string(), Pos::Noun);
        } else if w.ends_with('a') || w.ends_with('o') {
            push(out, w.to_string(), Pos::Noun);
        }
    }
    // `città`, `quantità` — invariable
    if w.ends_with("ta") && n >= 5 {
        push(out, w.to_string(), Pos::Noun);
    }
}

fn english(w: &str, out: &mut Vec<Analysis>) {
    if let Some(s) = w.strip_suffix("ies").filter(|s| s.len() >= 2) {
        push(out, format!("{s}y"), Pos::Noun);
    }
    for ending in ["sses", "xes", "ches", "shes", "zes"] {
        if let Some(s) = w.strip_suffix(ending) {
            push(out, format!("{s}{}", &ending[..ending.len() - 2]), Pos::Noun);
        }
    }
    if w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") && !w.ends_with("us") && !w.ends_with("is") {
        push(out, w[..w.len() - 1].to_string(), Pos::Noun);
    }
    if let Some(s) = w.strip_suffix("ing").filter(|s| s.len() >= 3) {
        push(out, s.to_string(), Pos::Verb);
        push(out, format!("{s}e"), Pos::Verb);
        if s.len() >= 4 && s.as_bytes()[s.len() - 1] == s.as_bytes()[s.len() - 2] {
            push(out, s[..s.len() - 1].to_string(), Pos::Verb); // sorting? running → run
        }
    }
    if let Some(s) = w.strip_suffix("ed").filter(|s| s.len() >= 3) {
        push(out, s.to_string(), Pos::Verb);
        push(out, format!("{s}e"), Pos::Verb);
        if let Some(y) = s.strip_suffix('i') {
            push(out, format!("{y}y"), Pos::Verb); // modified → modify
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lemmas(w: &str) -> Vec<String> {
        Lexicon::default().lemmas(w)
    }

    #[test]
    fn an_ambiguous_plural_reads_both_ways_and_still_meets_its_singular() {
        let lx = Lexicon::default();
        assert!(lemmas("ordini").contains(&"ordine".to_string()));
        assert!(lemmas("clienti").contains(&"cliente".to_string()));
        assert!(lemmas("prodotti").contains(&"prodotto".to_string()));
        assert!(lemmas("fatture").contains(&"fattura".to_string()));
        assert!(lx.same("ordini", "ordine"));
        assert!(lx.same("fatture", "fattura"));
        assert!(lx.same("banche", "banca"));
        assert!(!lx.same("ordini", "clienti"));
    }

    #[test]
    fn participles_imperatives_and_clitics_reach_the_infinitive() {
        assert!(lemmas("ordinati").contains(&"ordinare".to_string()));
        assert!(lemmas("mostrami").contains(&"mostrare".to_string()));
        assert!(lemmas("elencameli").contains(&"elencare".to_string()));
        assert!(lemmas("trova").contains(&"trovare".to_string()));
        assert!(lemmas("spediti").contains(&"spedire".to_string()));
    }

    #[test]
    fn articulated_prepositions_are_their_preposition() {
        let lx = Lexicon::default();
        assert!(lx.analyse("degli").iter().any(|a| a.lemma == "di" && a.pos == Pos::Prep));
        assert!(lx.analyse("nell'").iter().any(|a| a.lemma == "in" && a.pos == Pos::Prep));
        assert!(lx.is("senza", Pos::Neg));
    }

    #[test]
    fn english_inflection_is_undone() {
        let lx = Lexicon::default();
        assert!(lx.same("orders", "order"));
        assert!(lx.same("companies", "company"));
        assert!(lx.same("sorted", "sort"));
        assert!(lx.same("modified", "modify"));
        assert!(!lx.same("status", "statu"));
    }

    #[test]
    fn a_loaded_dictionary_wins_over_the_rules() {
        let mut lx = Lexicon::default();
        assert_eq!(lx.load_morphit("uomini\tuomo\tNOUN-M:p\nandarono\tandare\tVER:ind+past+3+p\n"), 2);
        assert_eq!(lx.lemmas("uomini"), ["uomo"]);
        assert!(lx.is("andarono", Pos::Verb));
    }
}
