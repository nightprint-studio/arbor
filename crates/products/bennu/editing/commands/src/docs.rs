//! Questions about the IDE answered from its documentation: `come rinomino un metodo?`, `dove vedo i problemi`, `help
//! formatter`. The pages are English, the questions mostly Italian: each word of the question is looked for as itself, as
//! what the dictionaries translate it to (the commands' own and the IDE's words below), as its English singular and as the
//! start of a longer word — and a section is ranked by how many of the question's words it covers, its title counting
//! more than its body.
//!
//! The sections come from the backend (the same index the assistant searches, built from the Svelte pages by
//! `scripts/build-help-index.mjs`); the tests give their own.

use std::sync::RwLock;

use serde::Serialize;

use crate::words;

/// One section of a documentation page.
#[derive(Debug, Clone, Default)]
pub struct DocSection {
    /// The page's id in the docs panel (`refactoring`), when known.
    pub id: Option<String>,
    /// The page's title (`Refactoring & intentions`).
    pub page: String,
    /// The section's heading.
    pub title: String,
    pub text: String,
}

/// A section that answers, as the command field shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocHit {
    /// What opens it: the page's id when known, else its title (the editor finds the page by it).
    pub page_id: String,
    pub page: String,
    pub title: String,
    /// The lines of the section that say most about the question.
    pub snippet: String,
    pub score: f32,
}

/// A section prepared for search: lower case, once.
struct Indexed {
    section: DocSection,
    title: String,
    page: String,
    body: String,
}

static DOCS: RwLock<Vec<Indexed>> = RwLock::new(Vec::new());

/// The sections answers are looked for in. Replaces the ones before.
pub fn use_docs(sections: Vec<DocSection>) {
    let indexed = sections
        .into_iter()
        .map(|s| Indexed { title: s.title.to_lowercase(), page: s.page.to_lowercase(), body: s.text.to_lowercase(), section: s })
        .collect();
    *DOCS.write().unwrap_or_else(|p| p.into_inner()) = indexed;
}

/// Whether sections have been given.
pub fn has_docs() -> bool {
    !DOCS.read().unwrap_or_else(|p| p.into_inner()).is_empty()
}

/// Words that open a question (`come`, `dove`, `how`), or ask for the manual outright (`help`, `aiuto`, `docs`).
const QUESTION_WORDS: &[&str] = &[
    "come", "dove", "cosa", "cos", "quando", "perche", "perché", "quale", "quali", "posso", "si", "puoi", "esiste", "c",
    "how", "where", "what", "when", "why", "which", "can", "does", "is",
];
const MANUAL_WORDS: &[&str] = &["help", "aiuto", "docs", "doc", "documentazione", "manuale", "guida", "spiegami", "spiega"];

/// Whether a command is a question for the manual: it ends with `?`, starts with a word that asks (`come`, `dove`, `how`), or
/// with one that names the manual (`help formatter`, `aiuto rinomina`).
pub fn is_question(tokens: &[String], text: &str) -> bool {
    let Some(first) = tokens.first() else { return false };
    if MANUAL_WORDS.contains(&first.as_str()) && tokens.len() > 1 {
        return true;
    }
    // `cosa`, `si`, `è` alone start too many commands: a question word first and a question mark, or a word that only asks
    let only_asks = matches!(first.as_str(), "come" | "dove" | "perche" | "perché" | "how" | "where" | "why");
    let asked = text.trim_end().ends_with('?');
    only_asks || (asked && (QUESTION_WORDS.contains(&first.as_str()) || tokens.len() > 2))
}

/// The IDE's words, Italian to the English the manual is written in (the commands' dictionary has the business ones).
const IDE_WORDS: &[(&str, &[&str])] = &[
    ("rinomina", &["rename"]), ("rinominare", &["rename"]), ("rinomino", &["rename"]),
    ("estrai", &["extract"]), ("estrarre", &["extract"]), ("estraggo", &["extract"]),
    ("sposta", &["move"]), ("spostare", &["move"]), ("sposto", &["move"]),
    ("formatta", &["format", "formatter"]), ("formattare", &["format", "formatter"]), ("formattazione", &["format", "formatter"]),
    ("esegui", &["run"]), ("eseguire", &["run"]), ("eseguo", &["run"]), ("avvia", &["run", "start"]), ("lancia", &["run", "launch"]),
    ("compila", &["build", "compile"]), ("compilare", &["build", "compile"]), ("compilazione", &["build", "compile"]),
    ("cerca", &["search", "find"]), ("cercare", &["search", "find"]), ("ricerca", &["search"]), ("trova", &["find"]), ("trovare", &["find"]),
    ("sostituisci", &["replace"]), ("sostituire", &["replace"]), ("apri", &["open"]), ("aprire", &["open"]), ("chiudi", &["close"]),
    ("genera", &["generate", "generator"]), ("generare", &["generate", "generator"]), ("crea", &["create", "new"]), ("creare", &["create", "new"]),
    ("completamento", &["completion"]), ("suggerimenti", &["suggestion", "completion"]), ("suggerimento", &["suggestion", "completion"]),
    ("scorciatoia", &["shortcut", "key"]), ("scorciatoie", &["shortcut", "key"]), ("tasto", &["key", "shortcut"]), ("tasti", &["key", "shortcut"]),
    ("interfaccia", &["interface"]), ("metodo", &["method"]), ("metodi", &["method"]), ("classe", &["class"]), ("classi", &["class"]),
    ("campo", &["field"]), ("campi", &["field"]), ("variabile", &["variable"]), ("variabili", &["variable"]), ("costruttore", &["constructor"]),
    ("annotazione", &["annotation"]), ("annotazioni", &["annotation"]), ("eccezione", &["exception"]), ("pacchetto", &["package"]),
    ("dipendenza", &["dependency"]), ("dipendenze", &["dependency"]), ("progetto", &["project"]), ("progetti", &["project"]),
    ("cartella", &["folder", "directory"]), ("albero", &["tree"]), ("struttura", &["structure", "outline"]), ("simbolo", &["symbol"]),
    ("errore", &["error", "problem"]), ("errori", &["error", "problem"]), ("problemi", &["problem"]), ("avvisi", &["warning"]),
    ("impostazioni", &["settings"]), ("impostazione", &["settings", "setting"]), ("tema", &["theme"]), ("colori", &["color", "colour", "theme"]),
    ("cronologia", &["history"]), ("storia", &["history"]), ("terminale", &["terminal"]), ("interruzione", &["breakpoint"]),
    ("comando", &["command"]), ("comandi", &["command"]), ("breve", &["short"]), ("brevi", &["short"]),
    ("navigare", &["navigation", "navigate"]), ("vai", &["go"]), ("andare", &["go"]), ("riga", &["line"]), ("righe", &["line"]),
    ("tabella", &["table"]), ("tabelle", &["table"]), ("entità", &["entity"]), ("entita", &["entity"]), ("database", &["database", "db"]),
    ("modello", &["template", "model"]), ("modelli", &["template"]), ("schermata", &["window", "panel"]), ("finestra", &["window"]),
    ("pannello", &["panel"]), ("anteprima", &["preview"]), ("vista", &["view"]), ("divisa", &["split"]), ("dividi", &["split"]),
    ("modifica", &["edit", "change"]), ("modificare", &["edit", "change"]), ("salva", &["save"]), ("salvare", &["save"]),
    ("annulla", &["undo"]), ("copia", &["copy"]), ("incolla", &["paste"]), ("cancella", &["delete"]), ("elimina", &["delete", "remove"]),
    ("importa", &["import"]), ("importare", &["import"]), ("esporta", &["export"]), ("esportare", &["export"]),
    ("verifica", &["check", "validation"]), ("controlla", &["check"]), ("validazione", &["validation"]), ("prova", &["test"]),
    ("ordina", &["sort", "order"]), ("ordinare", &["sort", "order"]), ("evidenzia", &["highlight"]), ("evidenziazione", &["highlight"]),
    ("piega", &["fold"]), ("piegatura", &["folding"]), ("raggruppa", &["group"]), ("codifica", &["encoding"]), ("aggiorna", &["update", "refresh"]),
];

/// Words of a question that say nothing about what is asked.
const STOP: &[&str] = &[
    "come", "dove", "cosa", "cos", "quando", "perche", "perché", "quale", "quali", "posso", "puoi", "si", "fa", "fare", "faccio", "c", "e", "è",
    "how", "where", "what", "when", "why", "which", "can", "does", "do", "is", "i", "the", "a", "an", "to", "of", "in", "on", "it", "my",
    "help", "aiuto", "docs", "doc", "documentazione", "manuale", "guida", "spiegami", "spiega", "bennu", "arbor", "funziona", "work", "works",
];

/// What a question word may be written as in the manual: itself, its translations, its English singular.
fn forms(w: &str) -> Vec<String> {
    let mut out = words::meanings(w);
    if let Some((_, en)) = IDE_WORDS.iter().find(|(it, _)| *it == w) {
        out.extend(en.iter().map(|s| s.to_string()));
    }
    out.push(words::singular(w));
    out.sort();
    out.dedup();
    out.retain(|f| f.chars().count() >= 2);
    out
}

/// Whether `text` holds the word `form` (as a word, or as the start of one of five letters and more: `rename` in `renaming`).
fn holds(text: &str, form: &str) -> usize {
    text.match_indices(form)
        .filter(|(at, _)| {
            let before = text[..*at].chars().next_back();
            before.map_or(true, |c| !c.is_alphanumeric())
                && (form.chars().count() >= 5 || text[at + form.len()..].chars().next().map_or(true, |c| !c.is_alphanumeric()))
        })
        .count()
}

/// The sections that answer `tokens`, best first, at most `limit`. A section must cover at least half the question's words.
pub fn search(tokens: &[String], limit: usize) -> Vec<DocHit> {
    let terms: Vec<Vec<String>> = tokens.iter().filter(|t| !STOP.contains(&t.as_str()) && !words::is_filler(t)).map(|t| forms(t)).collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let docs = DOCS.read().unwrap_or_else(|p| p.into_inner());
    let need = terms.len().div_ceil(2);
    let mut scored: Vec<(f32, &Indexed)> = docs
        .iter()
        .filter_map(|d| {
            let mut score = 0f32;
            let mut covered = 0usize;
            for alts in &terms {
                let best = alts.iter().map(|f| (usize::from(holds(&d.title, f) > 0) * 3 + usize::from(holds(&d.page, f) > 0) * 2 + holds(&d.body, f).min(3)) as f32).fold(0f32, f32::max);
                if best > 0.0 {
                    covered += 1;
                }
                score += best;
            }
            (covered >= need).then(|| (score + covered as f32 * 2.0, d))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.truncate(limit);
    scored
        .into_iter()
        .map(|(score, d)| DocHit {
            page_id: d.section.id.clone().unwrap_or_else(|| d.section.page.clone()),
            page: d.section.page.clone(),
            title: d.section.title.clone(),
            snippet: snippet(&d.section.text, &terms),
            score,
        })
        .collect()
}

/// The two lines of a section that hold most of the question's words, cut to a readable length.
fn snippet(text: &str, terms: &[Vec<String>]) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| l.chars().count() > 3).collect();
    let hits = |l: &str| {
        let low = l.to_lowercase();
        terms.iter().filter(|alts| alts.iter().any(|f| holds(&low, f) > 0)).count()
    };
    let best = (0..lines.len()).max_by_key(|i| (hits(lines[*i]), std::cmp::Reverse(*i))).unwrap_or(0);
    let mut out = lines.get(best).copied().unwrap_or("").to_string();
    if let Some(next) = lines.get(best + 1).filter(|_| out.chars().count() < 120) {
        out.push(' ');
        out.push_str(next);
    }
    if out.chars().count() > 220 {
        out = format!("{}…", out.chars().take(219).collect::<String>());
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sample() -> Vec<DocSection> {
        let s = |id: &str, page: &str, title: &str, text: &str| DocSection { id: Some(id.into()), page: page.into(), title: title.into(), text: text.into() };
        vec![
            s("refactoring", "Refactoring & intentions", "Rename", "Shift+F6 renames a symbol and every reference to it.\nIn a comment too, if you ask."),
            s("refactoring", "Refactoring & intentions", "Extract interface", "Extract an interface from a class: pick the methods, the interface is written beside it."),
            s("formatter", "Formatter", "Formatting a file", "Ctrl+Alt+L formats the file with the project's style."),
            s("completion-commands", "Short commands", "The command field", "Alt+Shift+K opens the field: a command in words becomes code."),
        ]
    }

    #[test]
    fn questions_are_told_from_commands() {
        let t = |s: &str| words::tokens(s);
        assert!(is_question(&t("come rinomino un metodo?"), "come rinomino un metodo?"));
        assert!(is_question(&t("come rinomino un metodo"), "come rinomino un metodo"));
        assert!(is_question(&t("help formatter"), "help formatter"));
        assert!(is_question(&t("dove sono i comandi brevi"), "dove sono i comandi brevi"));
        assert!(!is_question(&t("lista messaggi bozza"), "lista messaggi bozza"));
        assert!(!is_question(&t("cosa"), "cosa"));
        assert!(!is_question(&t("help"), "help"), "the manual named with nothing to look for");
    }

    #[test]
    fn an_italian_question_finds_the_english_section() {
        use_docs(sample());
        let hits = search(&words::tokens("come rinomino un simbolo?"), 3);
        assert_eq!(hits.first().map(|h| h.title.as_str()), Some("Rename"), "{hits:?}");
        assert_eq!(hits[0].page_id, "refactoring");
        assert!(hits[0].snippet.contains("Shift+F6"));
        let hits = search(&words::tokens("come estraggo un'interfaccia"), 3);
        assert_eq!(hits.first().map(|h| h.title.as_str()), Some("Extract interface"), "{hits:?}");
        let hits = search(&words::tokens("help formattazione"), 3);
        assert_eq!(hits.first().map(|h| h.page.as_str()), Some("Formatter"), "{hits:?}");
    }

    #[test]
    fn the_engine_answers_a_question_from_the_manual_and_a_command_as_a_command() {
        use crate::habits::NoHabits;
        use crate::outcome::Outcome;
        use_docs(sample());
        let r = crate::engine::answer(&crate::decl::tests::sandbox(), "", 0, "come rinomino un simbolo?", &[], &NoHabits).unwrap();
        assert!(matches!(&r.outcome, Outcome::Docs { hits, .. } if hits[0].page_id == "refactoring"), "{:?}", r.outcome);
        let r = crate::engine::answer(&crate::decl::tests::sandbox(), "", 0, "lista messaggi bozza", &[], &NoHabits).unwrap();
        assert!(!matches!(r.outcome, Outcome::Docs { .. }));
        // `dove si usa X` asks for the usages, not for the manual
        let r = crate::engine::answer(&crate::decl::tests::sandbox(), "", 0, "dove si usa findByStatus", &[], &NoHabits).unwrap();
        assert!(matches!(&r.outcome, Outcome::Actions { hits, .. } if hits[0].id == "usages"), "{:?}", r.outcome);
    }

    #[test]
    fn nothing_matching_is_nothing() {
        use_docs(sample());
        assert!(search(&words::tokens("come cucino la pasta"), 3).is_empty());
        assert!(search(&words::tokens("come"), 3).is_empty());
    }

    #[test]
    fn a_word_is_matched_whole_or_as_the_start_of_a_longer_one() {
        assert_eq!(holds("renames a symbol", "rename"), 1);
        assert_eq!(holds("the key", "ke"), 0, "a short form only as a whole word");
        assert_eq!(holds("unrename", "rename"), 0);
    }
}
