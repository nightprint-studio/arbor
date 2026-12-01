//! Requests about the project's data, read by Picus on the project's connection:
//!
//! - rows: `? clienti di Milano` · `mostra dal db i clienti di Milano`;
//! - a count, answered in the field: `? quanti ordini oggi` · `quanti ordini oggi nel db`;
//! - the last request as a repository method: `genera il metodo repository per questa domanda`;
//! - the database against the code: `valori di STATO nel db che non esistono nell'enum StatoOrdine`;
//! - a real record for a test: `dammi un ordine di esempio`.
//!
//! A count of data said without the database (`quanti messaggi falliti`) stays code: in a method it is a count of a list.

use serde::{Deserialize, Serialize};

use crate::outcome::{reason, ActionHit, Outcome};
use crate::said::{identifier, Said};

/// The words that send a request to the database rather than to the code.
const FROM_DB: &[&[&str]] = &[&["dal", "db"], &["dal", "database"], &["nel", "db"], &["nel", "database"], &["sul", "db"], &["from", "the", "db"], &["from", "the", "database"], &["in", "the", "db"], &["in", "the", "database"]];

/// The words that ask how many.
const COUNT: &[&str] = &["quanti", "quante", "quanto", "conta", "contami", "count", "numero"];

/// A column of the database read against an enum of the code: the window finds the columns that hold it (from the
/// entities) unless the command named one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataVsEnum {
    #[serde(rename = "enum")]
    pub enum_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
}

fn hit(id: &str, title: String, arg: String, why: &str) -> Option<Outcome> {
    Some(Outcome::Actions { hits: vec![ActionHit { id: id.into(), title, score: 1.0, arg: Some(arg) }], why: vec![reason(why, 0.95)], confidence: 0.95 })
}

/// The request, when the command is about data.
pub fn read(text: &str) -> Option<Outcome> {
    let s = Said::new(text);
    if s.low.is_empty() {
        return None;
    }
    if let Some(o) = repository_from_question(&s) {
        return Some(o);
    }
    if let Some(o) = data_vs_enum(&s) {
        return Some(o);
    }
    if let Some(o) = sample(&s) {
        return Some(o);
    }
    let question = data_question(text)?;
    let q = Said::new(&question);
    let counts = q.starts(COUNT) || q.low.windows(2).next().is_some_and(|w| w[0] == "how" && w[1] == "many");
    if counts {
        // what is counted is the rows of the request without its count words: `quanti ordini oggi` → `ordini oggi`
        let skip = if q.low.first().is_some_and(|w| w == "how" || w == "numero") { 2 } else { 1 };
        let rest: Vec<&str> = q.raw.iter().skip(skip).copied().filter(|w| !matches!(w.to_lowercase().as_str(), "ci" | "sono" | "c'è" | "are" | "there" | "i" | "gli" | "le")).collect();
        let rows = rest.join(" ");
        return hit("picus-count", format!("Dal database, quanti: {rows}"), format!("? {rows}"), "un conteggio sul database: il numero risponde nel campo");
    }
    hit("picus-ask", format!("Dal database: {question}"), format!("? {question}"), "una richiesta di dati: le righe, lette da Picus sulla connessione del progetto")
}

/// A request for data: `? …` (Picus's own form), or a request that says it is about the database (`dal db`).
fn data_question(text: &str) -> Option<String> {
    let t = text.trim();
    if let Some(rest) = t.strip_prefix('?') {
        return Some(rest.trim().to_string()).filter(|q| !q.is_empty());
    }
    let words: Vec<&str> = t.split_whitespace().collect();
    let low: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let (at, len) = FROM_DB.iter().find_map(|phrase| low.windows(phrase.len()).position(|w| w.iter().zip(phrase.iter()).all(|(a, b)| a == b)).map(|i| (i, phrase.len())))?;
    // a generator that names the database (`genera entity da tabella ORDINI sul db`) is not a request for rows
    if low.iter().any(|w| matches!(w.as_str(), "genera" | "generate" | "entity" | "entità" | "crea" | "create")) {
        return None;
    }
    let rest: Vec<&str> = words[..at].iter().chain(&words[at + len..]).copied().collect();
    Some(rest.join(" ")).filter(|q| !q.is_empty())
}

/// `genera il metodo repository per questa domanda` · `metodo repository dall'ultima query` · `repository method for this
/// question`: the last `?` request, read again in the repository at the caret, where it becomes a query method.
fn repository_from_question(s: &Said) -> Option<Outcome> {
    let repository = s.has(&["repository", "repo", "dao"]);
    let method = s.has(&["metodo", "method", "query"]);
    let last = s.has(&["domanda", "question", "richiesta", "request", "ultima", "last", "questa", "this", "query"]);
    let asks = s.has(&["genera", "crea", "fai", "trasforma", "converti", "generate", "create", "make", "turn"]);
    (repository && method && last && asks).then(|| hit("repository-from-question", "Il metodo repository dell’ultima domanda ai dati".into(), String::new(), "l’ultima richiesta di dati, scritta come metodo del repository")).flatten()
}

/// `valori di STATO nel db che non esistono nell'enum StatoOrdine` · `confronta ORDINI.STATO con l'enum StatoOrdine` ·
/// `values of status not in enum OrderStatus`.
fn data_vs_enum(s: &Said) -> Option<Outcome> {
    let at = s.low.iter().position(|w| matches!(w.as_str(), "enum" | "enumerato" | "enumerazione" | "nell'enum" | "dell'enum" | "l'enum" | "all'enum"))?;
    let enum_name = s.raw[at + 1..].iter().find(|w| w.chars().next().is_some_and(char::is_uppercase)).and_then(|w| identifier(w))?;
    let about_values = s.has(&["valori", "valore", "values", "value", "confronta", "compare", "controlla", "check", "diversi", "mancano", "missing"]);
    if !about_values {
        return None;
    }
    // `di STATO`, `ORDINI.STATO`, `colonna stato di ordini`
    let named = s.raw[..at].iter().map(|w| w.trim_matches(|c: char| c == '\'' || c == '`')).find(|w| w.len() > 1 && (w.contains('.') || w.chars().all(|c| c.is_uppercase() || c == '_' || c.is_ascii_digit())) && !w.eq_ignore_ascii_case("db"));
    let (table, column) = match named.and_then(|w| w.split_once('.')) {
        Some((t, c)) => (Some(t.to_string()), Some(c.to_string())),
        None => (s.after(&["tabella", "table"]).map(str::to_string), named.map(str::to_string).or_else(|| s.after(&["colonna", "column"]).map(str::to_string))),
    };
    let request = DataVsEnum { enum_name: enum_name.clone(), column, table };
    let title = match (&request.table, &request.column) {
        (Some(t), Some(c)) => format!("Valori di {t}.{c} che {enum_name} non ha"),
        (None, Some(c)) => format!("Valori di {c} che {enum_name} non ha"),
        _ => format!("Valori nel database che {enum_name} non ha"),
    };
    hit("data-vs-enum", title, serde_json::to_string(&request).ok()?, "i valori del database letti contro le costanti dell’enum")
}

/// `dammi un ordine di esempio` · `un record di esempio di ORDINI` · `sample order` · `esempio di cliente`: a real row,
/// written where the caret is as a builder (in Java) or as JSON.
fn sample(s: &Said) -> Option<Outcome> {
    let example = s.has(&["esempio", "sample", "example", "campione"]);
    if !example || s.has(&["codice", "code", "metodo", "method", "test"]) && !s.has(&["record", "riga", "row", "dati", "data"]) {
        return None;
    }
    const NOT_THE_THING: &[&str] = &["dammi", "dai", "mostra", "mostrami", "fammi", "genera", "crea", "un", "una", "uno", "un'", "di", "del", "della", "da", "esempio", "sample", "example", "campione", "record", "riga", "row", "give", "me", "a", "an", "of", "per", "for", "the", "il", "la", "lo", "dal", "db", "database", "con", "dati", "veri", "real", "data", "tabella", "table"];
    let thing = s.raw.iter().zip(&s.low).find(|(_, l)| !NOT_THE_THING.contains(&l.as_str())).map(|(r, _)| r.trim_matches(|c: char| !c.is_alphanumeric() && c != '_').to_string())?;
    if thing.is_empty() {
        return None;
    }
    hit("data-sample", format!("Un {thing} di esempio, dai dati veri"), thing, "un record vero del database, scritto per un test")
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
    fn rows_from_the_database() {
        assert_eq!(read_hit("? clienti di Milano"), Some(("picus-ask".into(), "? clienti di Milano".into())));
        assert_eq!(read_hit("mostra dal db i clienti di Milano"), Some(("picus-ask".into(), "? mostra i clienti di Milano".into())));
        assert_eq!(read_hit("genera entity da tabella ORDINI sul db"), None);
    }

    #[test]
    fn a_count_answers_with_a_number() {
        assert_eq!(read_hit("? quanti ordini oggi"), Some(("picus-count".into(), "? ordini oggi".into())));
        assert_eq!(read_hit("quanti ordini ci sono nel db"), Some(("picus-count".into(), "? ordini".into())));
        assert_eq!(read_hit("? how many orders today"), Some(("picus-count".into(), "? orders today".into())));
        assert_eq!(read_hit("quanti messaggi falliti"), None, "without the database it is code");
    }

    #[test]
    fn the_last_question_as_a_repository_method() {
        assert_eq!(read_hit("genera il metodo repository per questa domanda").map(|(id, _)| id), Some("repository-from-question".into()));
        assert_eq!(read_hit("generate the repository method for the last query").map(|(id, _)| id), Some("repository-from-question".into()));
        assert_eq!(read_hit("genera il repository"), None);
    }

    #[test]
    fn the_database_against_an_enum() {
        let req = |t: &str| read_hit(t).map(|(_, a)| serde_json::from_str::<DataVsEnum>(&a).unwrap());
        assert_eq!(req("valori di STATO nel db che non esistono nell'enum StatoOrdine"), Some(DataVsEnum { enum_name: "StatoOrdine".into(), column: Some("STATO".into()), table: None }));
        assert_eq!(req("confronta i valori di ORDINI.STATO con l'enum StatoOrdine"), Some(DataVsEnum { enum_name: "StatoOrdine".into(), column: Some("STATO".into()), table: Some("ORDINI".into()) }));
        assert_eq!(req("controlla i valori dell'enum OrderStatus"), Some(DataVsEnum { enum_name: "OrderStatus".into(), column: None, table: None }));
    }

    #[test]
    fn a_sample_record() {
        assert_eq!(read_hit("dammi un ordine di esempio"), Some(("data-sample".into(), "ordine".into())));
        assert_eq!(read_hit("un record di esempio di ORDINI"), Some(("data-sample".into(), "ORDINI".into())));
        assert_eq!(read_hit("sample order"), Some(("data-sample".into(), "order".into())));
        assert_eq!(read_hit("scrivi un test di esempio"), None);
    }
}
