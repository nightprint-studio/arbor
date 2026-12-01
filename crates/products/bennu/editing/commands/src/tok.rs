//! The words of a sentence as the readers of questions take them: each with what was typed (its case, an `@`, a path, a
//! dotted name kept whole), the word compared (lower case, accents folded, a shorthand read back), and its shape — what
//! a word *looks like* says as much as what it is: `@Transactional` is an annotation, `.jsp` an extension, `/ordini` a
//! route, `it.app.service` a package, `OrderService` a name of the code.
//!
//! The code reader splits differently (camelCase into words, see [`crate::words::tokens`]): a question keeps a name whole,
//! because the name is what it asks about.

use crate::vocab::{self, Scope};

/// What a word looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// A plain word.
    Word,
    /// Digits: `80`, `5`.
    Number,
    /// `@Service`.
    Annotation,
    /// A path or a route: `/ordini`, `src/main/webapp`.
    Path,
    /// Dotted: `it.app.service`, `OrderRepository.delete`, `pom.xml`.
    Dotted,
    /// A file extension: `.jsp`, `*.jsp`.
    Extension,
    /// A name with a wildcard: `Abstract*`, `*Impl`, `*Order*`.
    Pattern,
    /// A name of the code: `OrderService`, `BASE_URL`, `findAll` — capitals inside, an underscore, digits after letters.
    Name,
    /// Written between quotes: taken as it is.
    Quoted,
}

/// One word of a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tok {
    /// As typed, the punctuation around it trimmed.
    pub raw: String,
    /// Lower case, accents folded, a shorthand read back: what is compared.
    pub key: String,
    pub shape: Shape,
}

impl Tok {
    /// A value as typed, without the marks that only say what it is (`@`, the dot of an extension, the quotes).
    pub fn value(&self) -> String {
        match self.shape {
            Shape::Annotation => self.raw.trim_start_matches('@').to_string(),
            Shape::Extension => self.raw.trim_start_matches('*').trim_start_matches('.').to_lowercase(),
            _ => self.raw.clone(),
        }
    }

    /// Whether the word was typed with a capital first — in the middle of a sentence, a name.
    pub fn capital(&self) -> bool {
        self.raw.chars().next().is_some_and(char::is_uppercase)
    }
}

/// Punctuation that only closes or opens a word.
fn trim(w: &str) -> &str {
    w.trim_matches(|c: char| matches!(c, ',' | ';' | ':' | '?' | '!' | '(' | ')' | '[' | ']' | '«' | '»' | '“' | '”' | '"'))
        .trim_end_matches('.')
}

fn shape_of(raw: &str) -> Shape {
    let body = raw.trim_start_matches('*');
    if raw.starts_with('@') && raw.len() > 1 {
        return Shape::Annotation;
    }
    if body.starts_with('.') && body.len() > 1 && body[1..].chars().all(|c| c.is_ascii_alphanumeric()) {
        return Shape::Extension;
    }
    if raw.contains('*') {
        return Shape::Pattern;
    }
    if raw.contains('/') || raw.contains('\\') {
        return Shape::Path;
    }
    if raw.chars().all(|c| c.is_ascii_digit()) {
        return Shape::Number;
    }
    if raw.contains('.') && raw.split('.').all(|p| !p.is_empty()) {
        return Shape::Dotted;
    }
    // a word in capitals is a word shouted (`QUANTE INTERFACCE`) or an acronym (`DTO`): a word; a constant has its `_`
    let letters: Vec<char> = raw.chars().collect();
    let inner_capital = letters.iter().skip(1).any(|c| c.is_uppercase()) && letters.iter().any(|c| c.is_lowercase());
    let digits_after_letters = letters.first().is_some_and(|c| c.is_alphabetic()) && letters.iter().any(char::is_ascii_digit);
    if inner_capital || raw.contains('_') || digits_after_letters {
        return Shape::Name;
    }
    Shape::Word
}

/// The word compared: lower case, accents folded, the shorthand read back.
fn key_of(raw: &str) -> String {
    let low = raw.to_lowercase();
    let expanded = vocab::expand(&low, Scope::Prose).to_string();
    arbor_phrase::prelude::fold(&expanded)
}

/// The words of `text`. An apostrophe ends an elided word (`dell'interfaccia` → `dell'`, `interfaccia`); quotes keep
/// what they hold as one word.
pub fn tokens(text: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let text = text.replace('’', "'");
    let mut rest = text.as_str();
    while !rest.is_empty() {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        // a quoted value: as it is
        if let Some(close) = rest.strip_prefix(['"', '«', '“']).and_then(|r| r.find(['"', '»', '”']).map(|i| (r, i))) {
            let (inner, i) = close;
            let raw = inner[..i].trim().to_string();
            if !raw.is_empty() {
                out.push(Tok { key: raw.to_lowercase(), raw, shape: Shape::Quoted });
            }
            rest = &inner[i + inner[i..].chars().next().map_or(1, char::len_utf8)..];
            continue;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let word = &rest[..end];
        rest = &rest[end..];
        push_word(&mut out, word);
    }
    out
}

fn push_word(out: &mut Vec<Tok>, word: &str) {
    let word = trim(word);
    if word.is_empty() || word.chars().all(|c| !c.is_alphanumeric() && !matches!(c, '/' | '@' | '*' | '+')) {
        return;
    }
    // an elided article or preposition: `l'`, `dell'`, `un'`, `cos'` — a short word of letters before the apostrophe
    if let Some((head, tail)) = word.split_once('\'') {
        if !head.is_empty() && head.chars().count() <= 5 && head.chars().all(char::is_alphabetic) {
            let raw = format!("{head}'");
            out.push(Tok { key: raw.to_lowercase(), raw, shape: Shape::Word });
            push_word(out, tail);
            return;
        }
    }
    out.push(Tok { raw: word.to_string(), key: key_of(word), shape: shape_of(word) });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shapes(text: &str) -> Vec<(String, Shape)> {
        tokens(text).into_iter().map(|t| (t.raw, t.shape)).collect()
    }

    #[test]
    fn names_annotations_paths_and_extensions_stay_whole() {
        assert_eq!(
            shapes("conta i file .jsp in src/main/webapp"),
            vec![
                ("conta".into(), Shape::Word),
                ("i".into(), Shape::Word),
                ("file".into(), Shape::Word),
                (".jsp".into(), Shape::Extension),
                ("in".into(), Shape::Word),
                ("src/main/webapp".into(), Shape::Path)
            ]
        );
        assert_eq!(shapes("metodi con @Transactional")[2], ("@Transactional".into(), Shape::Annotation));
        assert_eq!(shapes("classi nel package it.app.service")[3], ("it.app.service".into(), Shape::Dotted));
        assert_eq!(shapes("classi che estendono BaseService")[3], ("BaseService".into(), Shape::Name));
        assert_eq!(shapes("endpoint su /ordini")[2], ("/ordini".into(), Shape::Path));
        assert_eq!(shapes("classi *Impl")[1], ("*Impl".into(), Shape::Pattern));
        assert_eq!(shapes("file *.xml")[1], ("*.xml".into(), Shape::Extension));
    }

    #[test]
    fn an_elided_article_is_its_own_word_and_punctuation_goes() {
        let t = tokens("quante sono le classi dell'interfaccia?");
        let keys: Vec<&str> = t.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, ["quante", "sono", "le", "classi", "dell'", "interfaccia"]);
        let t = tokens("cos'è l’annotazione X, e poi?");
        assert_eq!(t.iter().map(|t| t.raw.as_str()).collect::<Vec<_>>(), ["cos'", "è", "l'", "annotazione", "X", "e", "poi"]);
    }

    #[test]
    fn keys_fold_accents_and_read_shorthands() {
        let t = tokens("Quante ENTITÀ x pkg");
        assert_eq!(t.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), ["quante", "entita", "per", "package"]);
        assert_eq!(t[1].shape, Shape::Word, "a word in capitals is a word");
        assert!(t[0].capital());
    }

    #[test]
    fn quotes_keep_a_value_whole() {
        let t = tokens("classi che contengono \"Order Line\"");
        assert_eq!(t.last().map(|t| (t.raw.as_str(), t.shape)), Some(("Order Line", Shape::Quoted)));
        assert_eq!(tokens("file «pom.xml»")[1].value(), "pom.xml");
    }

    #[test]
    fn a_sentence_in_capitals_is_words_not_names() {
        assert!(tokens("CONTA LE INTERFACCE NEL PACKAGE SERVICE").iter().all(|t| t.shape == Shape::Word));
        assert_eq!(tokens("conta BASE_URL e OrderService")[1].shape, Shape::Name, "in a sentence with lower case, a capital word is a name");
        assert_eq!(tokens("ELENCA I FILE .JSP")[3].shape, Shape::Extension);
    }

    #[test]
    fn values_lose_their_marks() {
        assert_eq!(tokens("@PreAuthorize")[0].value(), "PreAuthorize");
        assert_eq!(tokens("*.JSP")[0].value(), "jsp");
    }
}
