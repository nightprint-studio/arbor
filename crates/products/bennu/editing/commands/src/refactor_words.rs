//! The editor's refactorings said in words: `estrai le righe 40-60 in un metodo calcolaSconto`, `estrai variabile totale`,
//! `incorpora la variabile`, `sposta il metodo calcola in PrezzoService`, `porta su il metodo`, `sposta la classe nel suo
//! file`, `sposta OrderMapper nel package mapper`.
//!
//! The answer is the refactoring with what the command said of it (a name, a target class, a range of lines); the editor
//! selects the lines, plans it on its own buffer as Alt+Enter would, and renames what it introduced. Moving a class to
//! another package touches every file that names it, so it is a bulk change with its preview ([`crate::bulk`]).

use serde::{Deserialize, Serialize};

use crate::bulk::BulkEdit;
use crate::outcome::{reason, ActionHit, Outcome};
use crate::said::{identifier, Said};

/// A refactoring of the editor, with what the command said of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefactorWords {
    /// The refactoring's id, as the editor's list has it: `extract-method`, `inline-variable`, `move-member`, …
    pub refactor: String,
    /// The name of what it introduces (a method, a variable), given by a rename right after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The member it acts on, when the caret is not on it: `sposta il metodo calcola …`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    /// The class a member moves into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The lines to select first (1-based, both included).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<(u32, u32)>,
}

const EXTRACT: &[&str] = &["estrai", "estrarre", "estraimi", "extract"];
const INLINE: &[&str] = &["incorpora", "inline", "inlinea", "integra"];
const MOVE: &[&str] = &["sposta", "spostare", "muovi", "move", "porta", "trasferisci", "pull", "push"];
/// Words between a kind and its name: `in un metodo chiamato x`.
const BEFORE_NAME: &[&str] = &["un", "una", "uno", "in", "nel", "nella", "a", "an", "the", "into", "as", "come", "chiamato", "chiamata", "named", "called", "di", "nome", "il", "la", "lo"];

/// The refactoring, when the command asks for one.
pub fn read(text: &str) -> Option<Outcome> {
    let s = Said::new(text);
    if s.starts(EXTRACT) {
        return extract(&s);
    }
    if s.starts(INLINE) || s.low.windows(2).any(|w| w[0] == "in" && w[1] == "linea") && s.has(&["metti", "porta", "rendi"]) {
        return inline(&s);
    }
    if s.starts(MOVE) {
        return moving(&s);
    }
    None
}

fn kind_of(w: &str) -> Option<&'static str> {
    match w {
        "metodo" | "method" | "funzione" | "function" | "metodi" => Some("method"),
        "variabile" | "variable" | "var" | "locale" | "local" => Some("variable"),
        "costante" | "constant" | "costanti" => Some("constant"),
        "campo" | "field" | "attributo" | "attribute" => Some("field"),
        "interfaccia" | "interface" => Some("interface"),
        "classe" | "class" => Some("class"),
        _ => None,
    }
}

/// `estrai (le righe 40-60) in un metodo calcolaSconto` · `extract variable total` · `estrai costante MAX_RIGHE`.
fn extract(s: &Said) -> Option<Outcome> {
    let at = s.low.iter().position(|w| kind_of(w).is_some())?;
    let refactor = match kind_of(&s.low[at])? {
        "method" => "extract-method",
        "variable" => "extract-variable",
        "constant" => "extract-constant",
        "field" => "introduce-field",
        // an interface is its own dialog (`estrai interfaccia`), a class is not a refactoring here
        _ => return None,
    };
    let name = name_after(s, at);
    let lines = lines_in(s);
    let what = match refactor {
        "extract-method" => "il metodo",
        "extract-variable" => "la variabile",
        "extract-constant" => "la costante",
        _ => "il campo",
    };
    let mut title = format!("Estrai {what}");
    if let Some(n) = &name {
        title.push_str(&format!(" {n}"));
    }
    match lines {
        Some((a, b)) => title.push_str(&format!(" dalle righe {a}–{b}")),
        None => title.push_str(" dalla selezione"),
    }
    action(title, RefactorWords { refactor: refactor.into(), name, symbol: None, target: None, lines })
}

/// `incorpora la variabile` · `inline method` · `metti in linea il metodo`.
fn inline(s: &Said) -> Option<Outcome> {
    let kind = s.low.iter().find_map(|w| kind_of(w));
    let (refactor, title) = match kind {
        Some("method") => ("inline-method", "Incorpora il metodo al cursore"),
        Some("variable") | None => ("inline-variable", "Incorpora la variabile al cursore"),
        _ => return None,
    };
    action(title.into(), RefactorWords { refactor: refactor.into(), name: None, symbol: None, target: None, lines: None })
}

/// `sposta il metodo calcola in PrezzoService` · `porta su il metodo` · `push down` · `sposta la classe nel suo file` ·
/// `sposta OrderMapper nel package mapper`.
fn moving(s: &Said) -> Option<Outcome> {
    // to a package: a bulk change, its imports across the project
    if let Some(at) = s.low.iter().position(|w| matches!(w.as_str(), "package" | "pacchetto")) {
        let package = s.raw.get(at + 1)?.trim_matches('.').to_string();
        let class = s.raw[1..at].iter().find(|w| w.chars().next().is_some_and(char::is_uppercase)).and_then(|w| identifier(w));
        return Some(BulkEdit::MovePackage { class, package }.outcome("un refactoring con anteprima: il file, il suo package e gli import che lo nominano"));
    }
    // `su` is up only when no class follows it: `sposta il metodo su PrezzoService` is a move there
    let su_alone = s.low.iter().position(|w| w == "su").is_some_and(|i| !s.raw.get(i + 1).is_some_and(|w| w.chars().next().is_some_and(char::is_uppercase)));
    let up = su_alone || s.has(&["up", "superclasse", "superclass", "padre", "genitore"]) || s.low.windows(2).any(|w| w[0] == "in" && w[1] == "alto");
    let down = s.has(&["giù", "giu", "down", "sottoclassi", "sottoclasse", "subclasses", "subclass", "figlie"]);
    // `sposta la classe nel suo file`: a nested class gets its own
    let own_file = s.has(&["file"]) && s.has(&["suo", "proprio", "own", "parte", "separato", "dedicato"]);
    if own_file {
        return action("Sposta la classe nel suo file".into(), RefactorWords { refactor: "move-class".into(), name: None, symbol: None, target: None, lines: None });
    }
    let kind_at = s.low.iter().position(|w| matches!(kind_of(w), Some("method" | "field")));
    // the member named after its kind (`il metodo calcola`), unless that word is where it goes
    let symbol = kind_at.and_then(|i| {
        let w = s.raw.get(i + 1)?;
        let low = w.to_lowercase();
        (!BEFORE_NAME.contains(&low.as_str()) && !matches!(low.as_str(), "su" | "giù" | "giu" | "up" | "down") && w.chars().next().is_some_and(char::is_lowercase)).then(|| identifier(w)).flatten()
    });
    let target = s.after(&["in", "nella", "nel", "into", "to", "verso", "dentro", "a", "su"]).filter(|w| w.chars().next().is_some_and(char::is_uppercase)).and_then(identifier);
    let (refactor, title) = if up {
        ("pull-up-member", format!("Porta su {}", symbol.as_deref().unwrap_or("il membro al cursore")))
    } else if down {
        ("push-down-member", format!("Porta giù {}", symbol.as_deref().unwrap_or("il membro al cursore")))
    } else {
        let into = target.as_deref()?;
        ("move-member", format!("Sposta {} in {into}", symbol.as_deref().unwrap_or("il membro al cursore")))
    };
    if kind_at.is_none() && target.is_none() && !up && !down {
        return None;
    }
    let target = target.filter(|_| refactor == "move-member" || up);
    action(title, RefactorWords { refactor: refactor.into(), name: None, symbol, target, lines: None })
}

/// The name said after a kind (`metodo calcolaSconto`, `in un metodo chiamato calcolaSconto`), as written.
fn name_after(s: &Said, kind_at: usize) -> Option<String> {
    s.raw[kind_at + 1..]
        .iter()
        .zip(&s.low[kind_at + 1..])
        .find(|(_, l)| !BEFORE_NAME.contains(&l.as_str()))
        .filter(|(_, l)| !matches!(l.as_str(), "dalla" | "dalle" | "from" | "riga" | "righe" | "lines" | "line"))
        .and_then(|(r, _)| identifier(r))
        .filter(|n| !n.chars().all(|c| c.is_ascii_digit()))
}

/// `le righe 40-60` · `dalla riga 40 alla 60` · `lines 40 to 60` · `righe 40 a 60`.
fn lines_in(s: &Said) -> Option<(u32, u32)> {
    let at = s.low.iter().position(|w| matches!(w.as_str(), "riga" | "righe" | "linea" | "linee" | "line" | "lines"))?;
    let mut numbers = s.low[at + 1..].iter().take(5).flat_map(|w| w.split(['-', '–']).map(str::to_string).collect::<Vec<_>>()).filter_map(|w| w.parse::<u32>().ok());
    let a = numbers.next()?;
    let b = numbers.next().unwrap_or(a);
    (a > 0).then_some((a.min(b), a.max(b)))
}

fn action(title: String, words: RefactorWords) -> Option<Outcome> {
    let arg = serde_json::to_string(&words).ok()?;
    Some(Outcome::Actions {
        hits: vec![ActionHit { id: "refactor-words".into(), title, score: 1.0, arg: Some(arg) }],
        why: vec![reason("un refactoring dell’IDE, con quello che la frase ne dice", 0.95)],
        confidence: 0.95,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Option<RefactorWords> {
        match read(text)? {
            Outcome::Actions { hits, .. } if hits[0].id == "refactor-words" => serde_json::from_str(hits[0].arg.as_deref()?).ok(),
            _ => None,
        }
    }

    fn bulk(text: &str) -> Option<BulkEdit> {
        match read(text)? {
            Outcome::Actions { hits, .. } if hits[0].id == "bulk-edit" => serde_json::from_str(hits[0].arg.as_deref()?).ok(),
            _ => None,
        }
    }

    #[test]
    fn extract_with_a_name_and_lines() {
        let w = words("estrai le righe 40-60 in un metodo calcolaSconto").unwrap();
        assert_eq!((w.refactor.as_str(), w.name.as_deref(), w.lines), ("extract-method", Some("calcolaSconto"), Some((40, 60))));
        let w = words("estrai metodo calcolaTotale dalla riga 12 alla 30").unwrap();
        assert_eq!((w.name.as_deref(), w.lines), (Some("calcolaTotale"), Some((12, 30))));
        let w = words("extract variable total").unwrap();
        assert_eq!((w.refactor.as_str(), w.name.as_deref(), w.lines), ("extract-variable", Some("total"), None));
        assert_eq!(words("estrai costante MAX_RIGHE").unwrap().refactor, "extract-constant");
        assert_eq!(words("estrai un metodo").unwrap().name, None, "the editor's own name, renamed later");
        assert!(read("estrai interfaccia").is_none(), "its own dialog");
    }

    #[test]
    fn inline_what_is_at_the_caret() {
        assert_eq!(words("incorpora la variabile").unwrap().refactor, "inline-variable");
        assert_eq!(words("inline method").unwrap().refactor, "inline-method");
    }

    #[test]
    fn moves_by_where_they_go() {
        let w = words("sposta il metodo calcola in PrezzoService").unwrap();
        assert_eq!((w.refactor.as_str(), w.symbol.as_deref(), w.target.as_deref()), ("move-member", Some("calcola"), Some("PrezzoService")));
        let w = words("sposta questo metodo in OrderHelper").unwrap();
        assert_eq!((w.symbol, w.target.as_deref()), (None, Some("OrderHelper")));
        assert_eq!(words("porta su il metodo").unwrap().refactor, "pull-up-member");
        assert_eq!(words("sposta il campo nella superclasse").unwrap().refactor, "pull-up-member");
        assert_eq!(words("push down this method").unwrap().refactor, "push-down-member");
        assert_eq!(words("pull up").unwrap().refactor, "pull-up-member");
        assert_eq!(words("sposta il metodo su PrezzoService").unwrap().refactor, "move-member");
        assert_eq!(words("sposta la classe nel suo file").unwrap().refactor, "move-class");
        assert_eq!(bulk("sposta OrderMapper nel package mapper"), Some(BulkEdit::MovePackage { class: Some("OrderMapper".into()), package: "mapper".into() }));
        assert_eq!(bulk("sposta questa classe nel package it.app.mapper"), Some(BulkEdit::MovePackage { class: None, package: "it.app.mapper".into() }));
        assert!(read("sposta").is_none());
    }
}
