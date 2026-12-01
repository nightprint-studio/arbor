//! Canonical entry point for `arbor-phrase`'s public API.
//!
//! A host needs, in practice: [`read`] to turn a request into a [`Query`], the [`Cond`] / [`Op`] /
//! [`Val`] / [`TimeSpan`] it is made of, [`lexicon`] / [`same_word`] to compare a phrase with its own
//! names, [`concept_of`] for the bilingual data vocabulary, and [`install_morphit`] to load a full
//! dictionary.

pub use crate::inflect::{is_plural, plural, plural_name, singular, singular_name};
pub use crate::identifier::{identifier_parts, is_project_name, names_by_verb, names_identifier, verb_stems};
pub use crate::fuzzy::{distance, near, tolerance, unique_near};
pub use crate::lexicon::{install_morphit, lexicon, Analysis, Lexicon, Pos};
pub use crate::dictionary::{embedded as embedded_dictionary, warm_up, Dictionary, ENGLISH, ITALIAN};
pub use crate::number::{english as english_number, italian as italian_number, ordinal};
pub use crate::query::{read, Action, Bound, Cond, Correction, Group, Op, Order, OrderBy, Phrase, Query, Val};
pub use crate::text::{fold, parse_number, tokenize, Shape, Token};
pub use crate::time::{read as read_time_span, DateParts, TimeSpan, TimeUnit};
pub use crate::when::{read_when, When};
pub use crate::vocab::{concept_of, is_one_of, AMOUNT_FIELDS, DATE_FIELDS, PLACE_FIELDS};
pub use crate::grammar::{is_article, is_copula, is_having, joins_all, joins_any};

/// Whether two words are the same word — by lemma, by the bilingual data vocabulary, or by a typo
/// small enough to be one ([`near`]).
pub fn same_word(a: &str, b: &str) -> bool {
    let (fa, fb) = (fold(&a.to_lowercase()), fold(&b.to_lowercase()));
    if fa.is_empty() || fb.is_empty() {
        return false;
    }
    if lexicon().same(&fa, &fb) {
        return true;
    }
    let lemmas_a = lexicon().lemmas(&fa);
    let concept_a: Vec<&str> = std::iter::once(fa.as_str()).chain(lemmas_a.iter().map(String::as_str)).flat_map(concept_of).collect();
    if !concept_a.is_empty() {
        let lemmas_b = lexicon().lemmas(&fb);
        if std::iter::once(fb.as_str()).chain(lemmas_b.iter().map(String::as_str)).any(|w| concept_a.contains(&w)) {
            return true;
        }
    }
    near(&fa, &fb)
}

