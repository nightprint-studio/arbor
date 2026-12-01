//! The words of a command as written (their case kept) beside their lower case: the readers of commands that carry a
//! name (`rinomina in customerName`, `sposta il metodo calcola in PrezzoService`) take it from here.

/// The words as written, and lower case to compare.
pub(crate) struct Said<'a> {
    pub raw: Vec<&'a str>,
    pub low: Vec<String>,
}

impl<'a> Said<'a> {
    pub fn new(text: &'a str) -> Self {
        let raw: Vec<&str> = text.split_whitespace().map(|w| w.trim_matches(|c: char| matches!(c, ',' | ';' | '?' | '!' | '«' | '»' | '"'))).filter(|w| !w.is_empty()).collect();
        let low = raw.iter().map(|w| w.to_lowercase()).collect();
        Said { raw, low }
    }

    pub fn starts(&self, words: &[&str]) -> bool {
        self.low.first().is_some_and(|w| words.contains(&w.as_str()))
    }

    pub fn has(&self, words: &[&str]) -> bool {
        self.low.iter().any(|w| words.contains(&w.as_str()))
    }

    /// The word (as written) after the first of `words`, fillers skipped.
    pub fn after(&self, words: &[&str]) -> Option<&'a str> {
        let i = self.low.iter().position(|w| words.contains(&w.as_str()))?;
        self.raw[i + 1..].iter().zip(&self.low[i + 1..]).find(|(_, l)| !FILLERS.contains(&l.as_str())).map(|(r, _)| *r)
    }

    /// The last word as written.
    pub fn last(&self) -> Option<&'a str> {
        self.raw.last().copied()
    }
}

pub(crate) const FILLERS: &[&str] = &["il", "lo", "la", "i", "gli", "le", "di", "del", "della", "dei", "a", "al", "alla", "the", "of", "to", "un", "una", "metodo", "method", "classe", "class", "campo", "field"];

/// A name as code writes it: letters, digits, `_`, `$`, `.`.
pub(crate) fn identifier(w: &str) -> Option<String> {
    let w = w.trim_end_matches("()");
    (!w.is_empty() && w.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') && w.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.')))
        .then(|| w.to_string())
}
