//! Conditions: the text after `@if` / `@unless` (and the `when` of a row).
//!
//! ```text
//! env == "staging"                a variable compared with a text or a number
//! token                           a variable that has a value (not empty, not `false`, not `0`)
//! !debug and (page > 1 or force)  `!`/`not`, `&&`/`and`, `||`/`or`, parentheses
//! name contains "ab"              also `startswith`, `endswith`
//! ```

use crate::template::lookup_value;
use crate::vars::ResolvedVars;

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Text(String),
    Word(String),
    Op(&'static str),
    Open,
    Close,
}

const WORD_OPS: [(&str, &str); 8] = [("and", "&&"), ("or", "||"), ("not", "!"), ("contains", "contains"), ("startswith", "startswith"), ("endswith", "endswith"), ("is", "=="), ("isnt", "!=")];

fn tokenize(src: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match c {
            c if c.is_whitespace() => i += 1,
            '(' => {
                out.push(Token::Open);
                i += 1;
            }
            ')' => {
                out.push(Token::Close);
                i += 1;
            }
            '"' | '\'' => {
                let mut text = String::new();
                i += 1;
                while i < chars.len() && chars[i] != c {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                    }
                    text.push(chars[i]);
                    i += 1;
                }
                if i >= chars.len() {
                    return Err("a text is not closed".to_string());
                }
                i += 1;
                out.push(Token::Text(text));
            }
            '=' | '!' | '<' | '>' | '&' | '|' => {
                let two = next.map(|n| format!("{c}{n}"));
                let (op, len): (&'static str, usize) = match two.as_deref() {
                    Some("==") => ("==", 2),
                    Some("!=") => ("!=", 2),
                    Some("<=") => ("<=", 2),
                    Some(">=") => (">=", 2),
                    Some("&&") => ("&&", 2),
                    Some("||") => ("||", 2),
                    _ => match c {
                        '!' => ("!", 1),
                        '<' => ("<", 1),
                        '>' => (">", 1),
                        other => return Err(format!("unexpected `{other}`")),
                    },
                };
                out.push(Token::Op(op));
                i += len;
            }
            _ => {
                let start = i;
                while i < chars.len() && !chars[i].is_whitespace() && !"()\"'=!<>&|".contains(chars[i]) {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                match WORD_OPS.iter().find(|(w, _)| *w == word) {
                    Some((_, op)) => out.push(Token::Op(*op)),
                    None => out.push(Token::Word(word)),
                }
            }
        }
    }
    Ok(out)
}

struct Parser<'a> {
    tokens: Vec<Token>,
    at: usize,
    vars: &'a ResolvedVars,
}

fn truthy(v: &Option<String>) -> bool {
    v.as_deref().is_some_and(|s| !(s.is_empty() || s == "false" || s == "0"))
}

fn compare(op: &str, left: &Option<String>, right: &Option<String>) -> bool {
    let (l, r) = (left.clone().unwrap_or_default(), right.clone().unwrap_or_default());
    let numbers = l.trim().parse::<f64>().ok().zip(r.trim().parse::<f64>().ok());
    match op {
        "==" => numbers.map_or(l == r, |(a, b)| a == b),
        "!=" => numbers.map_or(l != r, |(a, b)| a != b),
        "<" => numbers.map_or(l < r, |(a, b)| a < b),
        "<=" => numbers.map_or(l <= r, |(a, b)| a <= b),
        ">" => numbers.map_or(l > r, |(a, b)| a > b),
        ">=" => numbers.map_or(l >= r, |(a, b)| a >= b),
        "contains" => l.contains(&r),
        "startswith" => l.starts_with(&r),
        "endswith" => l.ends_with(&r),
        _ => false,
    }
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn eat_op(&mut self, op: &str) -> bool {
        if matches!(self.peek(), Some(Token::Op(o)) if *o == op) {
            self.at += 1;
            return true;
        }
        false
    }

    fn or(&mut self) -> Result<bool, String> {
        let mut value = self.and()?;
        while self.eat_op("||") {
            let rhs = self.and()?;
            value = value || rhs;
        }
        Ok(value)
    }

    fn and(&mut self) -> Result<bool, String> {
        let mut value = self.not()?;
        while self.eat_op("&&") {
            let rhs = self.not()?;
            value = value && rhs;
        }
        Ok(value)
    }

    fn not(&mut self) -> Result<bool, String> {
        if self.eat_op("!") {
            return Ok(!self.not()?);
        }
        if matches!(self.peek(), Some(Token::Open)) {
            self.at += 1;
            let inner = self.or()?;
            if !matches!(self.peek(), Some(Token::Close)) {
                return Err("a `(` is not closed".to_string());
            }
            self.at += 1;
            return Ok(inner);
        }
        let left = self.operand()?;
        for op in ["==", "!=", "<=", ">=", "<", ">", "contains", "startswith", "endswith"] {
            if self.eat_op(op) {
                let right = self.operand()?;
                return Ok(compare(op, &left, &right));
            }
        }
        Ok(truthy(&left))
    }

    fn operand(&mut self) -> Result<Option<String>, String> {
        let token = self.peek().cloned().ok_or("the condition ends where a value was expected")?;
        self.at += 1;
        match token {
            Token::Text(s) => Ok(Some(s)),
            Token::Word(w) if w == "true" || w == "false" => Ok(Some(w)),
            Token::Word(w) if w.parse::<f64>().is_ok() => Ok(Some(w)),
            Token::Word(w) => Ok(lookup_value(&w, self.vars)),
            other => Err(format!("a value was expected, found {other:?}")),
        }
    }
}

/// Whether the condition holds with these variables. A variable that has no value counts as empty.
pub fn evaluate(src: &str, vars: &ResolvedVars) -> Result<bool, String> {
    let mut p = Parser { tokens: tokenize(src)?, at: 0, vars };
    let value = p.or()?;
    match p.peek() {
        None => Ok(value),
        Some(extra) => Err(format!("unexpected {extra:?} after the condition")),
    }
}

/// Whether the condition is well-formed, whatever the variables.
pub fn check(src: &str) -> Result<(), String> {
    evaluate(src, &ResolvedVars::default()).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kv::KeyValue;
    use crate::vars::{resolve, VarLayer, VarScope, VarSource};

    fn vars(pairs: &[(&str, &str)]) -> ResolvedVars {
        let layer = VarLayer { source: VarSource::new(VarScope::Environment, "e"), vars: pairs.iter().map(|(k, v)| KeyValue::new(k, v)).collect() };
        resolve(&[layer], &|_, _| None)
    }

    fn holds(src: &str, pairs: &[(&str, &str)]) -> bool {
        evaluate(src, &vars(pairs)).unwrap_or_else(|e| panic!("{src}: {e}"))
    }

    #[test]
    fn a_bare_name_is_true_when_it_has_a_value() {
        assert!(holds("token", &[("token", "abc")]));
        assert!(!holds("token", &[]));
        assert!(!holds("token", &[("token", "")]));
        assert!(!holds("debug", &[("debug", "false")]));
        assert!(!holds("n", &[("n", "0")]));
    }

    #[test]
    fn values_are_compared_as_numbers_when_both_are() {
        assert!(holds("env == \"staging\"", &[("env", "staging")]));
        assert!(holds("env != 'prod'", &[("env", "staging")]));
        assert!(holds("page >= 2", &[("page", "10")]), "10 is more than 2, not less as text");
        assert!(holds("name contains \"ar\" && name startswith \"M\"", &[("name", "Mario")]));
        assert!(!holds("missing == \"x\"", &[]));
    }

    #[test]
    fn the_words_work_like_the_symbols() {
        assert!(holds("not debug and (a or b)", &[("b", "1")]));
        assert!(!holds("!(a || b)", &[("a", "1")]));
    }

    #[test]
    fn a_malformed_condition_says_what_is_wrong() {
        assert!(check("env ==").is_err());
        assert!(check("(a and b").is_err());
        assert!(check("a b").is_err());
        assert!(check("\"open").is_err());
        assert!(check("a == 1 or b").is_ok());
    }
}
