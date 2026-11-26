//! A query's text as lexemes **with their offsets** — what the checks that have to point at a place need.
//!
//! Comments (`-- …`, `/* … */`) vanish; a string literal is one lexeme; a word is a run of letters,
//! digits and underscores; every other character is its own lexeme. The same reading for JPQL and for
//! native SQL, because what the checks ask of it — where a comma, a parenthesis or a keyword is — does
//! not differ between them.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Comma,
    Open,
    Close,
    Word,
    /// A string literal, quotes included.
    Str,
    /// Anything else: an operator, a dot, a placeholder's `:`.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lexeme {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
    /// A word, lowercased; empty for the rest.
    pub word: String,
}

impl Lexeme {
    pub fn is(&self, word: &str) -> bool {
        self.kind == Kind::Word && self.word == word
    }
    pub fn text<'a>(&self, source: &'a str) -> &'a str {
        &source[self.start..self.end]
    }
}

/// What lexing found.
pub struct Lexed {
    pub lexemes: Vec<Lexeme>,
    /// Where a string literal was opened and never closed, if one was.
    pub unterminated: Option<usize>,
}

pub fn lex(text: &str) -> Lexed {
    let bytes = text.as_bytes();
    let mut lexemes = Vec::new();
    let mut unterminated = None;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'-' && bytes.get(i + 1) == Some(&b'-') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if c == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else if c == b'\'' {
            let start = i;
            i += 1;
            let mut closed = false;
            while i < bytes.len() {
                if bytes[i] == b'\'' {
                    if bytes.get(i + 1) == Some(&b'\'') {
                        i += 2;
                        continue;
                    }
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                unterminated.get_or_insert(start);
            }
            i = (i + 1).min(bytes.len());
            lexemes.push(Lexeme { kind: Kind::Str, start, end: i, word: String::new() });
        } else if c.is_ascii_alphanumeric() || c == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            lexemes.push(Lexeme { kind: Kind::Word, start, end: i, word: text[start..i].to_ascii_lowercase() });
        } else {
            let kind = match c {
                b',' => Kind::Comma,
                b'(' => Kind::Open,
                b')' => Kind::Close,
                _ => Kind::Other,
            };
            // A multi-byte character is stepped a byte at a time: none of its bytes is ASCII punctuation,
            // and each becomes an `Other` that no check looks at.
            lexemes.push(Lexeme { kind, start: i, end: i + 1, word: String::new() });
            i += 1;
        }
    }
    Lexed { lexemes, unterminated }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<Kind> {
        lex(text).lexemes.iter().map(|l| l.kind).collect()
    }

    #[test]
    fn comments_vanish_and_strings_are_one_lexeme() {
        assert_eq!(kinds("a, 'x, (y' -- c, (\n b /* ) */"), [Kind::Word, Kind::Comma, Kind::Str, Kind::Word]);
    }

    #[test]
    fn offsets_point_into_the_text() {
        let t = "select a.b from T";
        let l = lex(t).lexemes;
        assert_eq!(l[0].text(t), "select");
        assert!(l.iter().any(|x| x.is("from") && x.text(t) == "from"));
    }

    #[test]
    fn an_unclosed_string_is_reported_where_it_opens() {
        assert_eq!(lex("where a = 'oops").unterminated, Some(10));
        assert_eq!(lex("where a = 'it''s'").unterminated, None);
    }
}
