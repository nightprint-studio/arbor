//! An IDE action with what it acts on, said in the command: `rinomina in customerName`, `vai alla riga 120`, `trova usi di
//! findByStatus`, `chi chiama list`, `apri MessageService`, `esegui i test di MessageService`, `aggiungi parametro String
//! note`, `sostituisci findAll con list`. The name is taken as written (its case kept); the editor runs the action with it.
//! A replacement never runs here: it opens the structural replace with its preview.

use crate::outcome::{reason, ActionHit, Outcome};

/// The words as written, and lower case to compare.
struct Said<'a> {
    raw: Vec<&'a str>,
    low: Vec<String>,
}

impl<'a> Said<'a> {
    fn new(text: &'a str) -> Self {
        let raw: Vec<&str> = text.split_whitespace().map(|w| w.trim_matches(|c: char| matches!(c, ',' | ';' | '?' | '!' | '«' | '»' | '"'))).filter(|w| !w.is_empty()).collect();
        let low = raw.iter().map(|w| w.to_lowercase()).collect();
        Said { raw, low }
    }

    fn starts(&self, words: &[&str]) -> bool {
        self.low.first().is_some_and(|w| words.contains(&w.as_str()))
    }

    fn has(&self, words: &[&str]) -> bool {
        self.low.iter().any(|w| words.contains(&w.as_str()))
    }

    /// The word (as written) after the first of `words`, fillers skipped.
    fn after(&self, words: &[&str]) -> Option<&'a str> {
        let i = self.low.iter().position(|w| words.contains(&w.as_str()))?;
        self.raw[i + 1..].iter().zip(&self.low[i + 1..]).find(|(_, l)| !FILLERS.contains(&l.as_str())).map(|(r, _)| *r)
    }

    /// The last word as written.
    fn last(&self) -> Option<&'a str> {
        self.raw.last().copied()
    }
}

const FILLERS: &[&str] = &["il", "lo", "la", "i", "gli", "le", "di", "del", "della", "dei", "a", "al", "alla", "the", "of", "to", "un", "una", "metodo", "method", "classe", "class", "campo", "field"];

/// A name as code writes it: letters, digits, `_`, `$`, `.`.
fn identifier(w: &str) -> Option<String> {
    let w = w.trim_end_matches("()");
    (!w.is_empty() && w.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') && w.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.')))
        .then(|| w.to_string())
}

fn hit(id: &str, title: String, arg: String) -> Option<Outcome> {
    Some(Outcome::Actions { hits: vec![ActionHit { id: id.into(), title, score: 1.0, arg: Some(arg) }], why: vec![reason("un’azione dell’IDE, con quello su cui agisce", 0.95)], confidence: 0.95 })
}

/// The action and its argument, when the command is one of these.
pub fn read(text: &str) -> Option<Outcome> {
    let s = Said::new(text);
    if s.low.is_empty() {
        return None;
    }
    // cerca nel file x · cerca nei file x / nel progetto · ricerca strutturale x · find in file(s) x · structural search x
    if let Some(found) = search(&s) {
        return Some(found);
    }
    // rinomina [x] in y · rename [x] to y
    if s.starts(&["rinomina", "rename"]) {
        let to = s.after(&["in", "to", "come", "as"]).and_then(identifier)?;
        return hit("rename", format!("Rinomina in {to}"), to);
    }
    // vai alla riga 120 · go to line 120
    if s.has(&["riga", "linea", "line"]) && s.starts(&["vai", "salta", "go", "goto", "jump"]) {
        let n = s.low.iter().find(|w| w.parse::<u32>().is_ok())?.clone();
        return hit("goto", format!("Vai alla riga {n}"), n);
    }
    // chi chiama x · who calls x · callers of x
    if (s.low.first().map(String::as_str) == Some("chi") && s.has(&["chiama", "chiamano", "usa", "usano"])) || s.starts(&["callers"]) || (s.starts(&["who"]) && s.has(&["calls", "uses"])) {
        let name = s.last().and_then(identifier)?;
        let id = if s.has(&["chiama", "chiamano", "calls", "callers"]) { "callhierarchy" } else { "usages" };
        return hit(id, format!("{} {name}", if id == "usages" { "Usi di" } else { "Chi chiama" }), name);
    }
    // trova usi di x · dove si usa x · find usages of x · usages of x
    if s.has(&["usi", "utilizzi", "usages", "references", "riferimenti"]) || (s.starts(&["dove", "where"]) && s.has(&["usa", "usato", "usata", "used"])) {
        let name = s.last().and_then(identifier).filter(|n| !["usi", "usages", "usato", "usata", "used", "riferimenti", "references"].contains(&n.to_lowercase().as_str()))?;
        return hit("usages", format!("Usi di {name}"), name);
    }
    // esegui i test di x · run tests of x
    if s.starts(&["esegui", "lancia", "run", "avvia"]) && s.has(&["test", "tests"]) && s.has(&["di", "of", "per", "for", "della", "del"]) {
        let name = s.last().and_then(identifier).filter(|n| !["test", "tests"].contains(&n.to_lowercase().as_str()))?;
        return hit("test-class", format!("Esegui i test di {name}"), name);
    }
    // aggiungi parametro [Tipo] nome · add parameter [Type] name
    if s.starts(&["aggiungi", "add"]) && s.has(&["parametro", "parameter", "param"]) {
        let at = s.low.iter().position(|w| ["parametro", "parameter", "param"].contains(&w.as_str()))?;
        let rest: Vec<&str> = s.raw[at + 1..].to_vec();
        let arg = rest.join(" ");
        return (!arg.is_empty()).then(|| hit("add-parameter", format!("Aggiungi il parametro {arg}"), arg)).flatten();
    }
    // sostituisci x con y · replace x with y — opens the structural replace, with its preview
    if s.starts(&["sostituisci", "rimpiazza", "replace"]) {
        let at = s.low.iter().position(|w| ["con", "with", "by"].contains(&w.as_str()))?;
        let from = s.raw[1..at].iter().zip(&s.low[1..at]).filter(|(_, l)| !FILLERS.contains(&l.as_str())).map(|(r, _)| *r).collect::<Vec<_>>();
        let to: Vec<&str> = s.raw[at + 1..].iter().copied().take_while(|w| !matches!(w.to_lowercase().as_str(), "in" | "nei" | "nelle" | "everywhere" | "ovunque")).collect();
        let (from, to) = (from.join(" "), to.join(" "));
        if from.is_empty() || to.is_empty() {
            return None;
        }
        // two method names: the call, its receiver and arguments kept
        let (query, replacement) = match (identifier(&from), identifier(&to)) {
            (Some(a), Some(b)) if !a.contains('.') && !b.contains('.') => (format!("$r$.{a}($args...$)"), format!("$r$.{b}($args...$)")),
            _ => (from.clone(), to.clone()),
        };
        return hit("ssr-replace", format!("Sostituisci {from} con {to} (anteprima prima di applicare)"), format!("{query}\u{1}{replacement}"));
    }
    // apri MessageService · vai a OrderFilter · open OrderService: a name as code writes it (a capital inside, or a dot)
    if s.starts(&["apri", "vai", "open", "go", "goto"]) {
        let name = s.last().and_then(identifier).filter(|n| n.chars().skip(1).any(|c| c.is_uppercase()) || n.contains('.') || n.chars().next().is_some_and(char::is_uppercase))?;
        let kind = if name.chars().next().is_some_and(char::is_uppercase) { "gotoclass" } else { "gotosymbol" };
        return hit(kind, format!("Vai a {name}"), name);
    }
    None
}

/// The editor's searches, opened with what to look for: in this file, in the project's files, structural.
fn search(s: &Said) -> Option<Outcome> {
    let pos = |w: &[&str]| s.low.iter().position(|x| w.contains(&x.as_str()));
    let structural = pos(&["strutturale", "structural", "ssr", "struttura"]);
    let in_files = s.low.windows(2).position(|p| matches!((p[0].as_str(), p[1].as_str()), ("nei", "file") | ("nel", "progetto") | ("in", "files") | ("in", "project") | ("tutti", "file") | ("ovunque", _) | ("everywhere", _)));
    let in_file = s.low.windows(2).position(|p| matches!((p[0].as_str(), p[1].as_str()), ("nel", "file") | ("in", "file") | ("questo", "file") | ("this", "file")));
    let starts = s.starts(&["cerca", "trova", "ricerca", "find", "search", "apri", "open"]);
    let (id, title, after) = if let Some(at) = structural.filter(|_| starts || s.starts(&["ssr"])) {
        ("ssr", "Ricerca strutturale", at + 1)
    } else if let Some(at) = in_files.filter(|_| starts) {
        let skip = if matches!(s.low[at].as_str(), "ovunque" | "everywhere") { 1 } else { 2 };
        ("findproj", "Cerca nei file", at + skip)
    } else {
        ("find", "Cerca nel file", in_file.filter(|_| starts)? + 2)
    };
    // what to look for: the words after the place, else the ones between the verb and it (`cerca TODO nei file`)
    let tail: Vec<&str> = s.raw.get(after..).unwrap_or_default().iter().copied().filter(|w| !FILLERS.contains(&w.to_lowercase().as_str())).collect();
    let query = if tail.is_empty() { s.raw[1..after.saturating_sub(2).max(1)].join(" ") } else { tail.join(" ") };
    let query = query.trim().to_string();
    let title = if query.is_empty() { title.to_string() } else { format!("{title}: {query}") };
    Some(Outcome::Actions { hits: vec![ActionHit { id: id.into(), title, score: 1.0, arg: Some(query).filter(|q| !q.is_empty()) }], why: vec![reason("una ricerca dell’IDE, con quello da cercare", 0.95)], confidence: 0.95 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_hit(text: &str) -> Option<(String, String)> {
        match read(text)? {
            Outcome::Actions { hits, .. } => Some((hits[0].id.clone(), hits[0].arg.clone().unwrap_or_default())),
            _ => None,
        }
    }

    #[test]
    fn a_rename_keeps_the_new_names_case() {
        assert_eq!(read_hit("rinomina in customerName"), Some(("rename".into(), "customerName".into())));
        assert_eq!(read_hit("rename status to state"), Some(("rename".into(), "state".into())));
        assert_eq!(read_hit("rinomina"), None, "without a new name it is the palette's rename");
    }

    #[test]
    fn a_line_a_class_a_symbol() {
        assert_eq!(read_hit("vai alla riga 120"), Some(("goto".into(), "120".into())));
        assert_eq!(read_hit("apri MessageService"), Some(("gotoclass".into(), "MessageService".into())));
        assert_eq!(read_hit("vai a findByStatus"), Some(("gotosymbol".into(), "findByStatus".into())));
        assert_eq!(read_hit("apri vulnerabilità"), None, "a palette entry, not a name");
    }

    #[test]
    fn usages_and_callers() {
        assert_eq!(read_hit("trova usi di findByStatus"), Some(("usages".into(), "findByStatus".into())));
        assert_eq!(read_hit("dove si usa STATO_BOZZA"), Some(("usages".into(), "STATO_BOZZA".into())));
        assert_eq!(read_hit("chi chiama list"), Some(("callhierarchy".into(), "list".into())));
        assert_eq!(read_hit("who calls deleteAll"), Some(("callhierarchy".into(), "deleteAll".into())));
    }

    #[test]
    fn tests_of_a_class_and_a_new_parameter() {
        assert_eq!(read_hit("esegui i test di MessageService"), Some(("test-class".into(), "MessageService".into())));
        assert_eq!(read_hit("aggiungi parametro String note"), Some(("add-parameter".into(), "String note".into())));
    }

    #[test]
    fn searches_open_with_what_to_look_for() {
        assert_eq!(read_hit("cerca nel file orderService"), Some(("find".into(), "orderService".into())));
        assert_eq!(read_hit("cerca nei file TODO"), Some(("findproj".into(), "TODO".into())));
        assert_eq!(read_hit("cerca TODO nel progetto"), Some(("findproj".into(), "TODO".into())));
        assert_eq!(read_hit("ricerca strutturale $x$.findAll()"), Some(("ssr".into(), "$x$.findAll()".into())));
        assert_eq!(read_hit("find in files deprecated"), Some(("findproj".into(), "deprecated".into())));
    }

    #[test]
    fn a_replacement_goes_to_the_structural_replace() {
        assert_eq!(read_hit("sostituisci findAll con list in tutti i service"), Some(("ssr-replace".into(), "$r$.findAll($args...$)\u{1}$r$.list($args...$)".into())));
        assert_eq!(read_hit("replace System.out.println with log.info"), Some(("ssr-replace".into(), "System.out.println\u{1}log.info".into())));
    }

    #[test]
    fn code_is_not_an_action() {
        assert_eq!(read_hit("lista messaggi bozza"), None);
    }
}
