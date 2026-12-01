//! What a word does in a sentence, as the lexicon reads it — the one answer every reader in Arbor asks, instead of each
//! keeping its own list of articles, conjunctions and auxiliaries that drift apart the first time one of them grows.

use crate::lexicon::{lexicon, Pos};

fn reads(word: &str, pos: Pos, lemmas: &[&str]) -> bool {
    lexicon().analyse(word).iter().any(|a| a.pos == pos && (lemmas.is_empty() || lemmas.contains(&a.lemma.as_str())))
}

/// An article or a determiner — `il`, `l'`, `un`, `the`, `a` — or one fused with a preposition: `del`, `dell'`, `nella`.
pub fn is_article(word: &str) -> bool {
    reads(word, Pos::Det, &[]) || crate::lexicon::is_articulated(word)
}

/// A word that joins two things that must both hold: `e`, `ed`, `and`. Never `è`: the lexicon compares words without
/// accents, and no conjunction has one.
pub fn joins_all(word: &str) -> bool {
    unaccented(word) && reads(word, Pos::Conj, &["e", "and"])
}

/// A word that joins two things either of which will do: `o`, `oppure`, `or`.
pub fn joins_any(word: &str) -> bool {
    unaccented(word) && reads(word, Pos::Conj, &["o", "or"])
}

fn unaccented(word: &str) -> bool {
    crate::text::fold(word) == word
}

/// A form of *to be*: `è`, `sia`, `sono`, `is`, `are`. Never `e`: the lexicon compares words without their accents, so
/// to it `e` is `è` too — but a sentence that kept the accent wrote the conjunction.
pub fn is_copula(word: &str) -> bool {
    word != "e" && reads(word, Pos::Verb, &["essere", "be"])
}

/// A form of *to have*: `ha`, `abbia`, `has`, `have`.
pub fn is_having(word: &str) -> bool {
    reads(word, Pos::Verb, &["avere", "have"])
}
