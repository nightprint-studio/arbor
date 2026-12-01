//! A word that is not quite right: the known word it most likely is. Prudent on purpose — short words are not corrected (too
//! many neighbours), and codes (anything with a digit) never are: `a12` may be a code nobody declared yet, and turning it into
//! `a11` would write the wrong filter without a word of warning.

use std::collections::HashSet;

use crate::decl::Decls;
use crate::words::{self, subwords};

/// Edit distance with adjacent swaps (`lsita` → `lista` is one): `arbor-phrase`'s, the one every reader uses.
pub fn distance(a: &str, b: &str) -> usize {
    arbor_phrase::prelude::distance(a, b)
}

#[derive(Debug, PartialEq)]
pub enum Fix {
    /// The one word it surely is, and how far it was.
    One(String, usize),
    /// Words with different meanings, equally near.
    Many(Vec<String>),
    /// A code (it has digits): never corrected, only suggested.
    Code(Vec<String>),
    None,
}

/// Every word a command can use here: the dictionary and the project's names.
pub fn vocabulary(decls: &Decls) -> &HashSet<String> {
    decls.caches.vocabulary.get_or_init(|| build_vocabulary(decls))
}

fn build_vocabulary(decls: &Decls) -> HashSet<String> {
    let mut v: HashSet<String> = words::dictionary().map(str::to_string).collect();
    for c in decls.all() {
        v.extend(subwords(&c.name));
        v.extend(c.constants.iter().map(|k| k.to_lowercase().replace('_', "")));
        v.extend(c.constants.iter().flat_map(|k| subwords(k)));
        // the values the constants carry (`"AMM"`), and their words (`"In bozza"`)
        v.extend(c.values.values().flatten().flat_map(|x| std::iter::once(crate::decl::value_key(x)).chain(x.split(|ch: char| !ch.is_alphanumeric()).map(str::to_lowercase))).filter(|w| !w.is_empty()));
        v.extend(c.fields.iter().map(|f| f.1.to_lowercase()));
        v.extend(c.fields.iter().flat_map(|f| subwords(&f.1)));
        v.extend(c.methods.iter().map(|m| m.name.to_lowercase()));
    }
    v
}

pub fn fuzzy(vocab: &HashSet<String>, w: &str) -> Fix {
    if w.chars().any(|c| c.is_ascii_digit()) {
        let mut near: Vec<String> = vocab.iter().filter(|v| v.chars().any(|c| c.is_ascii_digit()) && distance(w, v) == 1).cloned().collect();
        near.sort();
        return if near.is_empty() { Fix::None } else { Fix::Code(near) };
    }
    let reach = match w.chars().count() {
        0..=3 => return Fix::None,
        4..=6 => 1,
        _ => 2,
    };
    let mut best: Vec<(usize, &String)> = vocab.iter().filter(|v| v.chars().count() > 3).map(|v| (distance(w, v), v)).filter(|(d, _)| *d <= reach).collect();
    let Some(min) = best.iter().map(|b| b.0).min() else { return Fix::None };
    best.retain(|b| b.0 == min);
    best.sort_by(|a, b| a.1.cmp(b.1));
    // equally near words that mean the same (`inviati`, `inviato` → sent) are one answer
    let meanings: HashSet<String> = best.iter().map(|(_, v)| words::translations(v).first().map_or_else(|| v.trim_end_matches('s').to_string(), |t| t.to_string())).collect();
    if meanings.len() == 1 {
        Fix::One(best[0].1.clone(), min)
    } else {
        Fix::Many(best.into_iter().map(|(_, v)| v.clone()).collect())
    }
}

/// A word the project has in another form of the same word: `uomini` where a field is `uomo`, `children` where it is
/// `child`, `fecero` where a method is `fare` — the lemmas of the dictionaries, irregular forms included, and through the
/// real word a typo of the command's language was meant as. Asked once [`fuzzy`] has found nothing: it knows the
/// project's words, this knows the languages'.
pub fn by_lemma(decls: &Decls, w: &str) -> Option<String> {
    let lx = arbor_phrase::prelude::lexicon();
    // a word the project already has is not wrong in its form: no other form of it is the answer
    if !lx.has_dictionary() || w.chars().count() < 3 || w.chars().any(|c| c.is_ascii_digit()) || vocabulary(decls).contains(w) {
        return None;
    }
    let index = decls.caches.lemmas.get_or_init(|| lemma_index(vocabulary(decls)));
    let said = std::iter::once(w.to_string()).chain(lx.correct(w));
    let mut found: Vec<String> = Vec::new();
    for word in said {
        for lemma in lx.lemmas(&word) {
            for v in index.get(&lemma).into_iter().flatten() {
                if v != w && !found.contains(v) {
                    found.push(v.clone());
                }
            }
        }
        if !found.is_empty() {
            break;
        }
    }
    // several forms of one word in the project (`uomo`, `uomini`) are one answer: the shortest, the lemma's own
    found.sort_by_key(|v| (v.chars().count(), v.clone()));
    found.into_iter().next()
}

fn lemma_index(vocab: &HashSet<String>) -> std::collections::HashMap<String, Vec<String>> {
    let lx = arbor_phrase::prelude::lexicon();
    let mut index: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for v in vocab.iter().filter(|v| v.chars().count() >= 3 && v.chars().all(char::is_alphabetic)) {
        for lemma in lx.lemmas(v) {
            index.entry(lemma).or_default().push(v.clone());
        }
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vocab(ws: &[&str]) -> HashSet<String> {
        ws.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn another_form_of_a_project_word_is_that_word() {
        let mut d = crate::decl::tests::sandbox();
        d.add_source("Squadra.java", "package demo;
public class Squadra { private String uomo; private String child; }");
        // irregular forms, too far for an edit distance
        assert_eq!(by_lemma(&d, "uomini").as_deref(), Some("uomo"));
        assert_eq!(by_lemma(&d, "children").as_deref(), Some("child"));
        // a typo of the irregular form, through the real word it was meant as
        assert_eq!(by_lemma(&d, "uomnii").as_deref(), Some("uomo"));
        // a word the project has, and one no form of which it has
        assert_eq!(by_lemma(&d, "uomo"), None);
        assert_eq!(by_lemma(&d, "cavalli"), None);
    }

    #[test]
    fn distance_counts_a_swap_as_one() {
        assert_eq!(distance("lsita", "lista"), 1);
        assert_eq!(distance("mesaggi", "messaggi"), 1);
        assert_eq!(distance("abc", "abc"), 0);
        assert_eq!(distance("", "abc"), 3);
    }

    #[test]
    fn one_near_word_is_corrected() {
        assert_eq!(fuzzy(&vocab(&["lista", "conta"]), "lsita"), Fix::One("lista".into(), 1));
    }

    #[test]
    fn short_words_are_left_alone() {
        assert_eq!(fuzzy(&vocab(&["dto"]), "dta"), Fix::None);
    }

    #[test]
    fn codes_are_suggested_never_corrected() {
        assert_eq!(fuzzy(&vocab(&["a11", "b20", "lista"]), "a12"), Fix::Code(vec!["a11".into()]));
    }

    #[test]
    fn two_words_with_different_meanings_are_a_question() {
        assert_eq!(fuzzy(&vocab(&["retail", "retailer"]), "retaile"), Fix::Many(vec!["retail".into(), "retailer".into()]));
    }

    #[test]
    fn inflections_of_one_word_are_one_answer() {
        assert!(matches!(fuzzy(&vocab(&["inviati", "inviato"]), "inviatu"), Fix::One(..)));
    }
}
