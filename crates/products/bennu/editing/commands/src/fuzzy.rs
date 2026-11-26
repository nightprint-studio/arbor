//! A word that is not quite right: the known word it most likely is. Prudent on purpose — short words are not corrected (too
//! many neighbours), and codes (anything with a digit) never are: `a12` may be a code nobody declared yet, and turning it into
//! `a11` would write the wrong filter without a word of warning.

use std::collections::HashSet;

use crate::decl::Decls;
use crate::words::{self, subwords};

/// Edit distance with adjacent swaps (`lsita` → `lista` is one).
pub fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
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

#[cfg(test)]
mod tests {
    use super::*;

    fn vocab(ws: &[&str]) -> HashSet<String> {
        ws.iter().map(|w| w.to_string()).collect()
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
