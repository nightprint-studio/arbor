//! From a line of text to its tokens.
//!
//! A token keeps where it came from (its byte span) and what it is shaped like, so the reader can
//! tell a quoted value from a word, a number from a code, a date from an arithmetic expression.

use serde::{Deserialize, Serialize};

/// What a token is shaped like — decided by its characters alone, before any dictionary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shape {
    /// Letters (and the digits inside a name, like `ord2`).
    Word,
    /// `12`, `3,5`, `1.000` (an Italian thousands separator is read as such only with three digits after it).
    Number,
    /// `2025-01-31`, `31/01/2025`, `31-01-2025`.
    Date,
    /// Between quotes — a value, never a word to translate.
    Quoted,
    /// `>`, `>=`, `<`, `<=`, `=`, `!=`, `<>`.
    Symbol,
    /// The elided first half of `dell'ordine`, `l'ultimo`, `c'è` — kept with its apostrophe.
    Elided,
}

/// One token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Token {
    /// As written (the quotes stripped from a quoted value).
    pub raw: String,
    /// Lower case; a quoted value keeps its case in `raw` and is lower-cased here like any other.
    pub norm: String,
    pub shape: Shape,
    /// Byte span in the input.
    pub start: usize,
    pub end: usize,
}

impl Token {
    /// The number this token stands for, when it is one written in digits.
    pub fn number(&self) -> Option<f64> {
        if self.shape != Shape::Number {
            return None;
        }
        parse_number(&self.raw)
    }
}

/// Read a number written the way an Italian or an English speaker writes it.
pub fn parse_number(raw: &str) -> Option<f64> {
    let t = raw.trim();
    // `1.000` / `12.500` — Italian thousands; `3,5` — Italian decimal; `3.5` — English decimal.
    let thousands_dot = t.contains('.') && t.split('.').skip(1).all(|g| g.len() == 3) && !t.contains(',');
    let normalized = if thousands_dot {
        t.replace('.', "")
    } else if t.contains(',') && !t.contains('.') {
        t.replace(',', ".")
    } else {
        t.replace(',', "")
    };
    normalized.parse::<f64>().ok()
}

/// Split `text` into tokens.
///
/// `camel`: also split a name typed as code (`isTenderExpired` → `is tender expired`), which is
/// right for commands written in an editor and wrong for a value somebody typed.
pub fn tokenize(text: &str, camel: bool) -> Vec<Token> {
    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let end_of = |i: usize| chars.get(i).map_or(text.len(), |(b, _)| *b);
    let mut i = 0;
    while i < chars.len() {
        let (start, c) = chars[i];
        if c.is_whitespace() || matches!(c, ',' | ';' | '?' | '!' | '(' | ')' | ':') && !is_symbol_start(&chars, i) {
            i += 1;
            continue;
        }
        // A quoted value: `'Milano'`, `"via Roma"`, `«…»`.
        if matches!(c, '\'' | '"' | '«' | '“') && opens_quote(&chars, i) {
            let close = match c {
                '«' => '»',
                '“' => '”',
                other => other,
            };
            let mut j = i + 1;
            while j < chars.len() && chars[j].1 != close {
                j += 1;
            }
            let inner = &text[end_of(i + 1)..end_of(j)];
            out.push(token(inner, Shape::Quoted, start, end_of((j + 1).min(chars.len()))));
            i = j + 1;
            continue;
        }
        if is_symbol_start(&chars, i) {
            let mut j = i + 1;
            if j < chars.len() && matches!(chars[j].1, '=' | '>') && matches!(c, '<' | '>' | '!' | '=') {
                j += 1;
            }
            out.push(token(&text[start..end_of(j)], Shape::Symbol, start, end_of(j)));
            i = j;
            continue;
        }
        if c.is_ascii_digit() {
            let mut j = i;
            while j < chars.len() && (chars[j].1.is_ascii_digit() || matches!(chars[j].1, '.' | ',' | '-' | '/')) {
                j += 1;
            }
            // A trailing separator belongs to the sentence: `10, 20` or `fino al 2025.`
            while j > i + 1 && matches!(chars[j - 1].1, '.' | ',' | '-' | '/') {
                j -= 1;
            }
            let raw = &text[start..end_of(j)];
            let shape = if looks_like_date(raw) {
                Shape::Date
            } else if parse_number(raw).is_some() {
                Shape::Number
            } else {
                Shape::Word
            };
            // A number glued to letters (`10gg`, `3mesi`) is a number and a word.
            out.push(token(raw, shape, start, end_of(j)));
            i = j;
            continue;
        }
        if c.is_alphanumeric() || c == '_' {
            let mut j = i;
            while j < chars.len() && (chars[j].1.is_alphanumeric() || chars[j].1 == '_') {
                j += 1;
            }
            // `dell'`, `l'`, `c'`, `un'`, `quest'` — an elided word, followed by the word it leans on.
            if j < chars.len() && matches!(chars[j].1, '\'' | '’') && j + 1 < chars.len() && chars[j + 1].1.is_alphabetic() {
                out.push(token(&format!("{}'", &text[start..end_of(j)]), Shape::Elided, start, end_of(j + 1)));
                i = j + 1;
                continue;
            }
            let word = &text[start..end_of(j)];
            if camel {
                for (part, offset) in camel_parts(word) {
                    out.push(token(part, Shape::Word, start + offset, start + offset + part.len()));
                }
            } else {
                out.push(token(word, Shape::Word, start, end_of(j)));
            }
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

fn token(raw: &str, shape: Shape, start: usize, end: usize) -> Token {
    Token { raw: raw.to_string(), norm: raw.to_lowercase(), shape, start, end }
}

fn is_symbol_start(chars: &[(usize, char)], i: usize) -> bool {
    match chars[i].1 {
        '>' | '<' | '=' => true,
        '!' => chars.get(i + 1).is_some_and(|(_, c)| *c == '='),
        _ => false,
    }
}

/// A quote opens a value only at the start of a word — the apostrophe inside `dell'ordine` does not.
fn opens_quote(chars: &[(usize, char)], i: usize) -> bool {
    let after_space = i == 0 || chars[i - 1].1.is_whitespace() || matches!(chars[i - 1].1, '=' | '(' | ',' | ':');
    let closes = chars[i + 1..].iter().any(|(_, c)| *c == chars[i].1 || matches!((chars[i].1, *c), ('«', '»') | ('“', '”')));
    after_space && closes
}

fn looks_like_date(raw: &str) -> bool {
    let parts: Vec<&str> = raw.split(['-', '/']).collect();
    parts.len() == 3
        && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        && (parts[0].len() == 4 || parts[2].len() == 4)
}

/// `isTenderExpired` → `is`, `Tender`, `Expired` with their byte offsets; a word that is not camel
/// case is itself.
fn camel_parts(word: &str) -> Vec<(&str, usize)> {
    let mut parts = Vec::new();
    let mut from = 0;
    let mut prev: Option<char> = None;
    for (b, c) in word.char_indices() {
        if c.is_uppercase() && prev.is_some_and(|p| p.is_lowercase() || p.is_ascii_digit()) {
            parts.push((&word[from..b], from));
            from = b;
        }
        prev = Some(c);
    }
    parts.push((&word[from..], from));
    parts
}

/// Fold accents away: `città` → `citta`, `perché` → `perche`. For matching, never for display.
pub fn fold(word: &str) -> String {
    word.chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ä' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            other => other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shapes(text: &str) -> Vec<(String, Shape)> {
        tokenize(text, false).into_iter().map(|t| (t.raw, t.shape)).collect()
    }

    #[test]
    fn an_elision_is_its_own_token_and_the_word_after_it_is_whole() {
        let t = shapes("dell'ordine e l'ultimo");
        assert_eq!(t[0], ("dell'".to_string(), Shape::Elided));
        assert_eq!(t[1], ("ordine".to_string(), Shape::Word));
        assert_eq!(t[3], ("l'".to_string(), Shape::Elided));
    }

    #[test]
    fn quoted_values_numbers_dates_and_symbols_keep_their_shape() {
        let t = shapes("città = 'Reggio Emilia' importo >= 1.500 dal 31/01/2025 o 3,5");
        assert!(t.contains(&("Reggio Emilia".to_string(), Shape::Quoted)));
        assert!(t.contains(&(">=".to_string(), Shape::Symbol)));
        assert!(t.contains(&("1.500".to_string(), Shape::Number)));
        assert!(t.contains(&("31/01/2025".to_string(), Shape::Date)));
        assert_eq!(parse_number("1.500"), Some(1500.0));
        assert_eq!(parse_number("3,5"), Some(3.5));
        assert_eq!(parse_number("3.5"), Some(3.5));
    }

    #[test]
    fn camel_case_splits_only_when_asked() {
        let words: Vec<String> = tokenize("findByCustomerName", true).into_iter().map(|t| t.norm).collect();
        assert_eq!(words, ["find", "by", "customer", "name"]);
        assert_eq!(tokenize("findByCustomerName", false).len(), 1);
    }

    #[test]
    fn a_sentence_full_stop_is_not_part_of_the_number() {
        let t = shapes("nel 2025.");
        assert_eq!(t[1], ("2025".to_string(), Shape::Number));
    }
}
