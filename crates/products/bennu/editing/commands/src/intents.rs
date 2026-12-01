//! Commands that ask for a refactoring or a generator the IDE already has, said in words: `converti i field dell'interfaccia in
//! getter`, `genera entity da tabella ORDINI sul db`, `estrai interfaccia`, `crea il repository`, `genera costruttore`.
//!
//! Each is read by its concepts, not by a fixed sentence: a concept is a set of words (Italian, English, the usual
//! shorthands), a word meets it as written, through the dictionary's stem or one letter off — so `trasforma i campi in
//! getters`, `fields to getters dell'interfaccia` and `converti i fiedl in getter` are one request. The answer is the IDE
//! action with what it acts on; the editor runs it, with its own preview or dialog where it has one.

use crate::fuzzy::distance;
use crate::outcome::{reason, ActionHit, Outcome};
use crate::words;

/// One concept: the words that say it.
type Concept = &'static [&'static str];

const CONVERT: Concept = &["converti", "convertire", "converte", "trasforma", "trasformare", "cambia", "rendi", "fai", "fammi", "porta", "convert", "turn", "transform", "make", "change"];
const FIELDS: Concept = &["field", "fields", "campo", "campi", "attributo", "attributi", "proprietà", "proprieta", "variabili", "costanti", "properties", "attributes"];
// not `get` / `set`: they are verbs of a search (`get messages`) and of an assignment (`set status`)
const GETTERS: Concept = &["getter", "getters", "accessor", "accessors", "accessori"];
const INTERFACE: Concept = &["interfaccia", "interfacce", "interface", "interfaces", "iface"];
const DEFAULT: Concept = &["default", "predefinito", "predefiniti"];
const NOT: Concept = &["senza", "no", "non", "without", "nessun", "niente"];
const GENERATE: Concept = &["genera", "generare", "generami", "crea", "creare", "creami", "fai", "fammi", "scrivi", "aggiungi", "generate", "create", "make", "add", "write", "new", "nuovo", "nuova"];
const ENTITY: Concept = &["entity", "entities", "entità", "entita", "entitá", "jpa"];
const TABLE: Concept = &["tabella", "tabelle", "table", "tables", "tab"];
const EXTRACT: Concept = &["estrai", "estrarre", "estraimi", "extract", "ricava"];
const REPOSITORY: Concept = &["repository", "repositories", "repo", "repositori", "dao"];
const PROJECTION: Concept = &["proiezione", "proiezioni", "projection", "projections"];
const CONSTRUCTOR: Concept = &["costruttore", "costruttori", "constructor", "constructors", "ctor"];
const SETTERS: Concept = &["setter", "setters"];

/// Whether a word says the concept: as written, the same stem, or one letter off (five letters and more).
fn says(word: &str, concept: Concept) -> bool {
    concept.iter().any(|c| *c == word || words::same(c, word) || (word.chars().count() >= 5 && c.chars().count() >= 5 && distance(c, word) <= 1))
}

/// The position of the first word saying the concept.
fn find(tokens: &[String], concept: Concept) -> Option<usize> {
    tokens.iter().position(|w| says(w, concept))
}

fn has(tokens: &[String], concept: Concept) -> bool {
    find(tokens, concept).is_some()
}

fn hit(id: &str, title: impl Into<String>, arg: Option<String>, why: &str) -> Outcome {
    Outcome::Actions { hits: vec![ActionHit { id: id.into(), title: title.into(), score: 1.0, arg }], why: vec![reason(why, 0.95)], confidence: 0.95 }
}

/// The words as written (their case kept), split like the tokens are, for the names a command carries (`ORDINI_STORICO`).
fn raw_words(text: &str) -> Vec<&str> {
    text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '?' | '!' | '«' | '»' | '"' | '\'' | '’')).filter(|w| !w.is_empty()).collect()
}

/// Words that end a name said after its kind (`tabella ordini sul db`): where it is, not what it is called.
const AFTER_NAME: &[&str] = &["sul", "sulla", "dal", "dalla", "nel", "nella", "in", "del", "della", "da", "on", "from", "of", "db", "database", "schema", "chiamata", "chiamato", "named"];

/// The name after the first word saying `kind` (`tabella ORDINI`, `table orders`): as written, fillers skipped.
fn name_after(text: &str, kind: Concept) -> Option<String> {
    let raw = raw_words(text);
    let at = raw.iter().position(|w| says(&w.to_lowercase(), kind))?;
    raw[at + 1..]
        .iter()
        .find(|w| {
            let low = w.to_lowercase();
            !words::is_filler(&low) && !matches!(low.as_str(), "x" | "per" | "for")
        })
        .filter(|w| !AFTER_NAME.contains(&w.to_lowercase().as_str()))
        .filter(|w| w.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '$')))
        .map(|w| w.to_string())
}

/// A word of the concept said, and not negated just before (`senza default`, `no default`).
fn said_not_negated(tokens: &[String], concept: Concept) -> bool {
    tokens.iter().enumerate().any(|(i, w)| says(w, concept) && !tokens[i.saturating_sub(2)..i].iter().any(|p| says(p, NOT)))
}

/// The request, when the command is one of these.
pub fn read(tokens: &[String], text: &str) -> Option<Outcome> {
    interface_getters(tokens).or_else(|| entity_from_table(tokens, text)).or_else(|| extract_interface(tokens, text)).or_else(|| jpa(tokens)).or_else(|| members(tokens))
}

/// `converti i field dell'interfaccia in getter (con default)`: the interface's fields become its getters — abstract unless
/// `default` is asked for.
fn interface_getters(tokens: &[String]) -> Option<Outcome> {
    let (fields, getters, iface, convert) = (has(tokens, FIELDS), has(tokens, GETTERS), has(tokens, INTERFACE), has(tokens, CONVERT));
    if !(getters && fields && (iface || convert)) {
        return None;
    }
    // `getter e setter dei campi` is the generator of a class, not this. Asked strictly, without the
    // one-letter tolerance: `getter` is one letter off `setter`, and read loosely every request for
    // getters was refused as one for setters.
    if tokens.iter().any(|w| SETTERS.iter().any(|c| *c == w || words::same(c, w))) {
        return None;
    }
    let with_default = said_not_negated(tokens, DEFAULT);
    let (arg, title) = if with_default { ("default", "Converti i campi dell’interfaccia in getter default (con il loro valore)") } else { ("abstract", "Converti i campi dell’interfaccia in getter") };
    Some(hit("interface-getters", title, Some(arg.into()), "un refactoring dell’IDE: i campi dell’interfaccia al cursore diventano i suoi getter"))
}

/// `genera entity da tabella ORDINI sul db`: the database's generator, on that table.
fn entity_from_table(tokens: &[String], text: &str) -> Option<Outcome> {
    if !(has(tokens, ENTITY) && has(tokens, TABLE)) {
        return None;
    }
    let table = name_after(text, TABLE);
    let title = match &table {
        Some(t) => format!("Genera l’entity dalla tabella {t}"),
        None => "Genera un’entity da una tabella del database".to_string(),
    };
    Some(hit("entity-from-table", title, Some(table.unwrap_or_default()), "un generatore dell’IDE: l’entity scritta dalla tabella, dalla connessione al database"))
}

/// `estrai interfaccia (chiamata OrderApi)`: the extract-interface refactoring on the class at the caret.
fn extract_interface(tokens: &[String], text: &str) -> Option<Outcome> {
    if !(has(tokens, INTERFACE) && (has(tokens, EXTRACT) || has(tokens, GENERATE)) && !has(tokens, FIELDS) && !has(tokens, GETTERS)) {
        return None;
    }
    let name = name_after(text, &["chiamata", "chiamato", "named", "nome"]);
    let title = match &name {
        Some(n) => format!("Estrai l’interfaccia {n}"),
        None => "Estrai interfaccia".to_string(),
    };
    Some(hit("extract-interface", title, name, "un refactoring dell’IDE sulla classe al cursore"))
}

/// `genera il repository`, `crea una proiezione`: the JPA generators on the entity or repository in front.
fn jpa(tokens: &[String]) -> Option<Outcome> {
    if !has(tokens, GENERATE) {
        return None;
    }
    if has(tokens, REPOSITORY) {
        return Some(hit("jpa:jpa.repository", "JPA: genera il repository dell’entity", None, "un generatore JPA dell’IDE"));
    }
    if has(tokens, PROJECTION) {
        return Some(hit("jpa:jpa.projection", "JPA: crea una proiezione", None, "un generatore JPA dell’IDE"));
    }
    None
}

/// `genera costruttore`, `crea getter e setter`: the class's Generate dialog, on that kind of member.
fn members(tokens: &[String]) -> Option<Outcome> {
    // `crea un metodo che …` is code to write, whatever it speaks of
    if !has(tokens, GENERATE) || tokens.iter().any(|w| words::METHOD_WORDS.contains(&w.as_str())) {
        return None;
    }
    if has(tokens, CONSTRUCTOR) {
        return Some(hit("generate-members", "Genera un costruttore", Some("constructor".into()), "il dialogo Genera dell’IDE"));
    }
    let (getters, setters) = (has(tokens, GETTERS), has(tokens, SETTERS));
    if (getters && setters) || ((getters || setters) && !has(tokens, INTERFACE) && !has(tokens, FIELDS)) {
        return Some(hit("generate-members", "Genera getter e setter", Some("getters-setters".into()), "il dialogo Genera dell’IDE"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn got(text: &str) -> Option<(String, Option<String>)> {
        match read(&words::tokens(text), text)? {
            Outcome::Actions { hits, .. } => Some((hits[0].id.clone(), hits[0].arg.clone())),
            _ => None,
        }
    }

    fn id(text: &str) -> Option<String> {
        got(text).map(|g| g.0)
    }

    #[test]
    fn interface_fields_to_getters_in_many_words() {
        let abstract_ = Some(("interface-getters".to_string(), Some("abstract".to_string())));
        assert_eq!(got("converti tutti i field dell'interfaccia in metodi getter"), abstract_);
        assert_eq!(got("trasforma i campi in getters"), abstract_);
        assert_eq!(got("converti i fiedl dell interfaccia in getter"), abstract_, "a typo is still the word");
        assert_eq!(got("convert interface fields to getters"), abstract_);
        assert_eq!(got("converti i field dell'interfaccia in getter senza default"), abstract_);
        assert_eq!(got("converti i campi dell'interfaccia in getter default"), Some(("interface-getters".to_string(), Some("default".to_string()))));
    }

    #[test]
    fn an_entity_from_a_table_keeps_the_tables_name() {
        assert_eq!(got("genera entity da tabella ORDINI_STORICO sul db"), Some(("entity-from-table".into(), Some("ORDINI_STORICO".into()))));
        assert_eq!(got("crea l'entità dalla tabella clienti"), Some(("entity-from-table".into(), Some("clienti".into()))));
        assert_eq!(got("generate entity from table orders"), Some(("entity-from-table".into(), Some("orders".into()))));
        assert_eq!(got("genera entity da una tabella del db"), Some(("entity-from-table".into(), Some(String::new()))), "no name: the generator asks");
    }

    #[test]
    fn extract_interface_with_or_without_a_name() {
        assert_eq!(got("estrai interfaccia"), Some(("extract-interface".into(), None)));
        assert_eq!(got("estrai un'interfaccia chiamata OrderApi"), Some(("extract-interface".into(), Some("OrderApi".into()))));
    }

    #[test]
    fn generators_of_jpa_and_of_members() {
        assert_eq!(id("genera il repository"), Some("jpa:jpa.repository".into()));
        assert_eq!(id("crea una proiezione"), Some("jpa:jpa.projection".into()));
        assert_eq!(got("genera costruttore"), Some(("generate-members".into(), Some("constructor".into()))));
        assert_eq!(got("crea getter e setter"), Some(("generate-members".into(), Some("getters-setters".into()))));
    }

    #[test]
    fn code_and_plain_actions_are_left_to_their_readers() {
        assert_eq!(id("lista messaggi bozza"), None);
        assert_eq!(id("apri vulnerabilità"), None);
        assert_eq!(id("genera builder"), None, "a generator by its title: the palette's");
        assert_eq!(id("metodo che conta i messaggi"), None);
    }
}
