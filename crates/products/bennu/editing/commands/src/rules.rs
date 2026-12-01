//! Rules written as sentences (`.arbor/bennu/rules.txt` in a project, the profile's): the user tunes the commands in words.
//!
//! - `pratica è Fascicolo`, `sosp significa SOSPESA_TEMP`, `prot sta per protocollo` — a word means a name (or a word);
//! - `MessageArchiveService solo con archivio`, `deleteAll solo se tutti` — a call is offered only when the command says
//!   that word too;
//! - `per messaggi usa MessageArchiveService`, `for orders use OrderQueryService` — when the command says the word, that
//!   call comes first;
//! - `per messaggi non usare MessageArchiveService.search`, `for orders never use OrderQueryService` — when the command says
//!   the word, that call is never offered;
//! - `comunicazione è singolare`, `dati è plurale`, `news is singular` — the number of a word the guess gets wrong;
//! - `ignora qui`, `subito non conta`, `please is a filler` — a word that says nothing.
//!
//! A line that is none of these is reported, not guessed at. `#` starts a comment.

use std::sync::{OnceLock, RwLock};

use serde::Serialize;

use crate::words::names;

/// What one line of the rules says, for the page that shows them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuleLine {
    pub line: String,
    /// means · requires · prefers · comment · unknown
    pub kind: String,
    /// What it was read as, in words.
    pub read: String,
}

#[derive(Debug, Default, Clone)]
pub struct Rules {
    /// `(name, words)`: the call (receiver type, method, or `Type.method`) needs every word in the command.
    pub requires: Vec<(String, Vec<String>)>,
    /// `(word, name)`: the word said puts the call first.
    pub prefers: Vec<(String, String)>,
    /// `(word, name)`: the word said keeps the call out.
    pub avoids: Vec<(String, String)>,
    /// `(word, plural)`: the number of a word, when the guess is wrong.
    pub numbers: Vec<(String, bool)>,
    /// Words that say nothing.
    pub fillers: Vec<String>,
    /// `word = meaning` lines for the glossary.
    pub glossary: Vec<String>,
    /// `(name, commands)`: a command of the user's own that stands for several (`rilascia fa: formatta, ottimizza gli
    /// import e poi esegui i test`).
    pub macros: Vec<(String, String)>,
    pub lines: Vec<RuleLine>,
}

fn store() -> &'static RwLock<Rules> {
    static R: OnceLock<RwLock<Rules>> = OnceLock::new();
    R.get_or_init(Default::default)
}

/// Reads the rules: what they say about calls is used from now on; their glossary lines are returned in `glossary` for
/// the caller to hand to [`crate::words::use_glossary`] beside the others.
pub fn use_rules(sources: &[String]) -> Rules {
    let rules = parse(sources);
    *store().write().unwrap_or_else(|p| p.into_inner()) = rules.clone();
    rules
}

pub fn parse(sources: &[String]) -> Rules {
    let mut r = Rules::default();
    for line in sources.iter().flat_map(|s| s.lines()).map(str::trim).filter(|l| !l.is_empty()) {
        let (kind, read) = read_line(line, &mut r);
        r.lines.push(RuleLine { line: line.to_string(), kind: kind.into(), read });
    }
    r
}

fn read_line(line: &str, r: &mut Rules) -> (&'static str, String) {
    if line.starts_with('#') {
        return ("comment", String::new());
    }
    if let Some((name, commands)) = macro_line(line) {
        let read = format!("«{name}» esegue: {commands}");
        r.macros.push((name, commands));
        return ("macro", read);
    }
    let w: Vec<&str> = line.split_whitespace().collect();
    let low: Vec<String> = w.iter().map(|x| x.to_lowercase()).collect();
    let pos = |words: &[&str]| low.iter().position(|x| words.contains(&x.as_str()));
    // per X non usare Y · for X never use Y · for X don't use Y
    if matches!(low.first().map(String::as_str), Some("per" | "for")) {
        let not = low.windows(2).position(|p| matches!((p[0].as_str(), p[1].as_str()), ("non", "usare") | ("never", "use") | ("don't", "use") | ("not", "use") | ("mai", "usare")));
        if let Some(at) = not.filter(|&a| a > 1) {
            let word = low[1..at].join(" ");
            let name = w[at + 2..].join("");
            if !name.is_empty() {
                r.avoids.push((word.clone(), name.clone()));
                return ("avoids", format!("quando il comando dice «{word}», mai {name}"));
            }
        }
    }
    // X è singolare · X è plurale · X is singular
    if let (2..=3, Some(last)) = (low.len(), low.last().map(String::as_str)) {
        let plural = match last {
            "singolare" | "singular" => Some(false),
            "plurale" | "plural" => Some(true),
            _ => None,
        };
        if let Some(plural) = plural.filter(|_| matches!(low.get(1).map(String::as_str), Some("è" | "e'" | "is" | "=")) || low.len() == 2) {
            let word = low[0].clone();
            r.numbers.push((word.clone(), plural));
            return ("number", format!("«{word}» è {}", if plural { "plurale" } else { "singolare" }));
        }
    }
    // ignora X · X non conta · X is a filler
    let filler = match low.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["ignora" | "ignore", word] => Some(word.to_string()),
        [word, "non", "conta"] | [word, "is", "a", "filler"] | [word, "è", "un", "riempitivo"] => Some(word.to_string()),
        _ => None,
    };
    if let Some(word) = filler {
        r.fillers.push(word.clone());
        return ("filler", format!("«{word}» non dice niente"));
    }
    // per X usa Y · for X use Y
    if matches!(low.first().map(String::as_str), Some("per" | "for")) {
        if let Some(at) = pos(&["usa", "use", "scegli", "prefer", "preferisci"]) {
            let word = low[1..at].join(" ");
            let name = w[at + 1..].join("");
            if !word.is_empty() && !name.is_empty() {
                r.prefers.push((word.clone(), name.clone()));
                return ("prefers", format!("quando il comando dice «{word}», prima {name}"));
            }
        }
    }
    // Y solo con X · Y solo se X · Y only with X
    if let Some(at) = pos(&["solo", "only"]) {
        let skip = if low.get(at + 1).is_some_and(|x| matches!(x.as_str(), "con" | "se" | "with" | "if" | "quando" | "when")) { 2 } else { 1 };
        let name = w[..at].join("");
        let words: Vec<String> = low[at + skip..].iter().filter(|x| !matches!(x.as_str(), "c'è" | "ce" | "è" | "dice" | "says" | "the" | "il" | "la")).cloned().collect();
        if !name.is_empty() && !words.is_empty() {
            r.requires.push((name.clone(), words.clone()));
            return ("requires", format!("{name} solo se il comando dice «{}»", words.join(" ")));
        }
    }
    // X è Y · X significa Y · X vuol dire Y · X sta per Y · X means Y
    let means = pos(&["è", "e'", "significa", "means", "="]).map(|i| (i, 1)).or_else(|| {
        low.windows(2).position(|p| matches!((p[0].as_str(), p[1].as_str()), ("vuol" | "vuole", "dire") | ("sta", "per") | ("stands", "for"))).map(|i| (i, 2))
    });
    if let Some((at, n)) = means {
        let word = low[..at].join(" ");
        let meaning = w[at + n..].join("").to_lowercase().replace('_', "");
        if !word.is_empty() && !meaning.is_empty() {
            r.glossary.push(format!("{word} = {meaning}"));
            return ("means", format!("«{word}» vuol dire {}", w[at + n..].join(" ")));
        }
    }
    ("unknown", "non capita: «X è Y», «Y solo con X», «per X usa Y», «per X non usare Y», «X è singolare», «ignora X», «X fa: comandi»".to_string())
}

/// `rilascia fa: formatta e poi esegui i test` · `release does: format, then run the tests` — a name and the commands it
/// stands for.
fn macro_line(line: &str) -> Option<(String, String)> {
    let (head, commands) = line.split_once(':')?;
    let words: Vec<String> = head.split_whitespace().map(str::to_lowercase).collect();
    let (verb, name) = words.split_last()?;
    let commands = commands.trim();
    let fits = matches!(verb.as_str(), "fa" | "does" | "esegue" | "runs") && (1..=3).contains(&name.len()) && !commands.is_empty();
    fits.then(|| (name.join(" "), commands.to_string()))
}

/// The commands a macro of the rules stands for, when `text` is its name.
pub fn macro_named(text: &str) -> Option<String> {
    with_rules(|r| r.macros.iter().find_map(|(name, commands)| fill_macro(name, commands, text)))
}

/// `commands` with its slots filled, when `text` says the macro `name`: `deploy {servizio}` is said by `deploy ordini`,
/// and `{servizio}` in the commands becomes `ordini`. The last slot takes every word left (`deploy servizio ordini`).
fn fill_macro(name: &str, commands: &str, text: &str) -> Option<String> {
    let said: Vec<&str> = text.trim().trim_end_matches(['.', '!']).split_whitespace().collect();
    let pattern: Vec<&str> = name.split_whitespace().collect();
    if said.len() < pattern.len() {
        return None;
    }
    let mut out = commands.to_string();
    for (i, part) in pattern.iter().enumerate() {
        let last = i + 1 == pattern.len();
        match part.strip_prefix('{').and_then(|p| p.strip_suffix('}')) {
            Some(slot) => {
                let value = if last { said[i..].join(" ") } else { said[i].to_string() };
                out = out.replace(&format!("{{{slot}}}"), &value);
            }
            None if said[i].eq_ignore_ascii_case(part) => {}
            None => return None,
        }
    }
    // words past a name with no slot to take them are another command
    let takes_rest = pattern.last().is_some_and(|p| p.starts_with('{'));
    (said.len() == pattern.len() || takes_rest).then_some(out)
}

/// The rule line that saves `commands` as the macro `name`.
pub fn macro_rule(name: &str, commands: &str) -> String {
    format!("{} fa: {}", name.trim().to_lowercase(), commands.trim())
}

/// Whether `name` (a rule's target) is this call: its receiver type, its method, or `Type.method`.
fn is_call(name: &str, receiver: &str, method: &str) -> bool {
    name.eq_ignore_ascii_case(receiver) || name.eq_ignore_ascii_case(method) || name.eq_ignore_ascii_case(&format!("{receiver}.{method}"))
}

#[cfg(test)]
thread_local! {
    /// A test's own rules: the ones in use are shared by every test running at once.
    static TEST_RULES: std::cell::RefCell<Option<Rules>> = const { std::cell::RefCell::new(None) };
}

/// Sets the rules for the test running on this thread only.
#[cfg(test)]
pub(crate) fn use_rules_here(sources: &[String]) {
    TEST_RULES.with(|r| *r.borrow_mut() = Some(parse(sources)));
}

/// The rules in use (a test's own, in a test).
fn with_rules<T>(f: impl FnOnce(&Rules) -> T) -> T {
    #[cfg(test)]
    if let Some(t) = TEST_RULES.with(|r| r.borrow().clone()) {
        return f(&t);
    }
    f(&store().read().unwrap_or_else(|p| p.into_inner()))
}

/// Whether the rules let this call answer a command of these words.
pub fn allows(receiver: &str, method: &str, tokens: &[String]) -> bool {
    with_rules(|r| allows_in(r, receiver, method, tokens))
}

fn allows_in(r: &Rules, receiver: &str, method: &str, tokens: &[String]) -> bool {
    r.requires.iter().filter(|(n, _)| is_call(n, receiver, method)).all(|(_, ws)| ws.iter().all(|w| tokens.iter().any(|t| t == w || names(t, w))))
}

/// Whether a rule keeps this call out for these words (`per X non usare Y`).
pub fn avoids(receiver: &str, method: &str, tokens: &[String]) -> bool {
    with_rules(|r| {
        let said = |phrase: &str| phrase.split_whitespace().all(|w| tokens.iter().any(|t| t == w || names(t, w)));
        r.avoids.iter().any(|(w, n)| is_call(n, receiver, method) && said(w))
    })
}

/// The number the rules give a word: `Some(true)` plural.
pub fn number_of(word: &str) -> Option<bool> {
    with_rules(|r| r.numbers.iter().rev().find(|(w, _)| w == word).map(|(_, p)| *p))
}

/// Whether the rules say a word says nothing.
pub fn is_filler(word: &str) -> bool {
    with_rules(|r| r.fillers.iter().any(|w| w == word))
}

/// Whether the project names something with `word`: a constant (as a value is said, translations included), a type, a
/// field or a method (the dictionary's own words are not the project's).
pub fn names_something(decls: &crate::decl::Decls, word: &str) -> bool {
    let said = [word.to_string()];
    crate::expr::constants_for(decls, &said, 0).0 > 0 || (crate::fuzzy::vocabulary(decls).contains(word) && !crate::words::dictionary().any(|d| d == word))
}

/// The command without the words a rule says to ignore — only where they name nothing: `ignora subito` drops «subito»
/// from `cerca ordini subito`, not from `cerca ordini in stato subito` when SUBITO is a state.
pub fn without_ignored(decls: &crate::decl::Decls, text: &str) -> String {
    if with_rules(|r| r.fillers.is_empty()) {
        return text.to_string();
    }
    text.split_whitespace()
        .filter(|w| {
            let t = crate::words::tokens(w);
            !(t.len() == 1 && is_filler(&t[0]) && !names_something(decls, &t[0]))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// How much the rules put this call first for these words.
pub fn preference(receiver: &str, method: &str, tokens: &[String]) -> f32 {
    with_rules(|r| preference_in(r, receiver, method, tokens))
}

fn preference_in(r: &Rules, receiver: &str, method: &str, tokens: &[String]) -> f32 {
    let said = |phrase: &str| phrase.split_whitespace().all(|w| tokens.iter().any(|t| t == w || names(t, w)));
    if r.prefers.iter().any(|(w, n)| is_call(n, receiver, method) && said(w)) { 3.0 } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_sentences_and_a_line_not_understood() {
        let r = parse(&["# regole\npratica è Fascicolo\nprot sta per protocollo\nMessageArchiveService solo con archivio\nper messaggi usa MessageArchiveService\nboh qualcosa".to_string()]);
        assert_eq!(r.glossary, ["pratica = fascicolo", "prot = protocollo"]);
        assert_eq!(r.requires, [("MessageArchiveService".to_string(), vec!["archivio".to_string()])]);
        assert_eq!(r.prefers, [("messaggi".to_string(), "MessageArchiveService".to_string())]);
        assert_eq!(r.lines.iter().map(|l| l.kind.as_str()).collect::<Vec<_>>(), ["comment", "means", "means", "requires", "prefers", "unknown"]);
    }

    #[test]
    fn number_filler_and_never() {
        let r = parse(&["comunicazione è singolare\ndati plurale\nignora qui\nsubito non conta\nper messaggi non usare MessageArchiveService.search".to_string()]);
        assert_eq!(r.numbers, [("comunicazione".to_string(), false), ("dati".to_string(), true)]);
        assert_eq!(r.fillers, ["qui", "subito"]);
        assert_eq!(r.avoids, [("messaggi".to_string(), "MessageArchiveService.search".to_string())]);
        assert!(r.glossary.is_empty(), "«è singolare» is no meaning");
    }

    #[test]
    fn a_macro_and_its_slots() {
        let r = parse(&["rilascia fa: formatta, esegui i test\ndeploy {servizio} fa: clean install, poi avvia {servizio}".to_string()]);
        assert_eq!(r.lines.iter().map(|l| l.kind.as_str()).collect::<Vec<_>>(), ["macro", "macro"]);
        let (name, commands) = &r.macros[1];
        assert_eq!(fill_macro(name, commands, "deploy ordini").as_deref(), Some("clean install, poi avvia ordini"));
        assert_eq!(fill_macro(name, commands, "deploy servizio ordini").as_deref(), Some("clean install, poi avvia servizio ordini"), "the last slot takes the rest");
        let (name, commands) = &r.macros[0];
        assert_eq!(fill_macro(name, commands, "Rilascia!").as_deref(), Some("formatta, esegui i test"));
        assert_eq!(fill_macro(name, commands, "rilascia la versione"), None, "more words than the name is another command");
        assert_eq!(fill_macro(name, commands, "deploy"), None);
    }
}
