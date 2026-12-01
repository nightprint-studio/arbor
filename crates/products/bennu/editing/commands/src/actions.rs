//! A command that names an IDE action: `apri vulnerabilità`, `mostra problemi`, `documentazione ghost text`, `genera builder`.
//!
//! The editor sends the actions it has (its command palette, the documentation pages, the generators) with their ids and titles;
//! nothing here knows a list of its own, so a new palette entry is reachable the day it exists. The command's words are put in
//! English through a small IDE dictionary and matched against each title's words: every content word must find itself in the
//! title (or the id, or the action's keywords), and the tighter the title, the better the match.

use serde::Deserialize;

use crate::fuzzy::distance;
use crate::outcome::{reason, ActionHit, Outcome, Silent};
use crate::words::{self, same, subwords};

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ActionItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub keywords: Vec<String>,
}

/// Verbs that ask for an action rather than for code.
pub const ACTION_VERBS: &[&str] = &[
    "apri", "aprire", "mostra", "mostrami", "visualizza", "vai", "vedi", "open", "show", "go", "view", "esegui", "lancia", "avvia", "run", "start", "attiva",
    "disattiva", "abilita", "disabilita", "toggle", "enable", "disable", "chiudi", "close", "genera", "generate", "nascondi", "hide", "cambia", "switch",
    "compila", "build", "formatta", "format", "rinomina", "rename", "ottimizza", "optimize", "ricarica", "reload", "pulisci", "clean",
];

/// Verbs that say which action in the same sentence: `genera` prefers a generator, `esegui` a run.
const VERB_HINTS: &[(&str, &str)] = &[("genera", "generate"), ("generate", "generate"), ("crea", "generate"), ("esegui", "run"), ("lancia", "run"), ("run", "run"), ("compila", "build"), ("build", "build")];

/// Words that only say "a place that shows something": allowed to go unmatched.
const WEAK: &[&str] = &["lista", "elenco", "list", "pannello", "panel", "finestra", "window", "vista", "view", "report", "pagina", "page", "schermata", "il", "tab", "scheda", "dialogo", "dialog", "modale"];

/// The IDE's vocabulary in Italian → the words its titles use.
const IDE_WORDS: &[(&str, &[&str])] = &[
    ("documentazione", &["docs", "documentation", "help"]), ("doc", &["docs", "documentation"]), ("guida", &["docs", "help", "guide"]), ("aiuto", &["help", "docs"]),
    ("manuale", &["docs", "documentation"]), ("vulnerabilità", &["vulnerabilities", "vulnerability", "security"]), ("vulnerabilita", &["vulnerabilities", "vulnerability", "security"]),
    ("cve", &["vulnerabilities", "vulnerability", "cve"]), ("sicurezza", &["security", "vulnerabilities"]), ("problemi", &["problems", "issues"]), ("errori", &["problems", "errors"]),
    ("avvisi", &["problems", "warnings"]), ("impostazioni", &["settings", "preferences"]), ("preferenze", &["settings", "preferences"]), ("opzioni", &["settings", "options"]),
    ("configurazione", &["config", "configuration", "settings"]), ("terminale", &["terminal"]), ("modifiche", &["changes"]), ("cambiamenti", &["changes"]),
    ("dipendenze", &["dependencies", "dependency"]), ("grafo", &["graph"]), ("moduli", &["modules", "module"]), ("modulo", &["module"]), ("ricerca", &["search", "find"]),
    ("cerca", &["search", "find"]), ("strutturale", &["structural"]), ("file", &["file", "files"]), ("cronologia", &["history"]), ("storia", &["history"]),
    ("locale", &["local"]), ("progetto", &["project"]), ("progetti", &["projects", "project"]), ("struttura", &["structure", "outline"]), ("compila", &["build"]),
    ("esegui", &["run"]), ("formatta", &["format", "reformat"]), ("rinomina", &["rename"]), ("scorciatoie", &["shortcuts", "keybindings", "keymap"]),
    ("tema", &["theme"]), ("aspetto", &["appearance"]), ("registro", &["log"]), ("costruttore", &["builder", "constructor"]), ("mappatore", &["mapper"]),
    ("convertitore", &["converter"]), ("generatore", &["generator"]), ("generatori", &["generators"]), ("sintassi", &["syntax"]), ("completamento", &["completion"]),
    ("suggerimenti", &["suggestions", "completion"]), ("fantasma", &["ghost"]), ("modello", &["model", "template"]), ("modelli", &["templates", "models"]),
    ("importazioni", &["imports"]), ("import", &["imports"]), ("segnalibri", &["bookmarks"]), ("punti", &["breakpoints"]), ("interruzione", &["breakpoints"]),
    ("profilatore", &["profiler"]), ("profilo", &["profile", "profiler"]), ("traduzioni", &["i18n", "translations", "messages"]), ("note", &["notes"]),
    ("assistente", &["assistant", "imber"]), ("chat", &["chat", "assistant"]), ("voce", &["voice"]), ("dettatura", &["dictation", "voice"]), ("controlli", &["checks", "inspections"]),
    ("ispezioni", &["inspections"]), ("percorsi", &["paths", "path"]), ("ultimi", &["recent"]), ("recenti", &["recent"]), ("sorgenti", &["sources"]),
    ("sicuri", &["security"]), ("aggiornamenti", &["updates", "outdated"]), ("obsolete", &["outdated"]), ("vecchie", &["outdated"]), ("schema", &["schema"]),
    ("entità", &["entities", "entity"]), ("entita", &["entities", "entity"]), ("interrogazioni", &["queries"]), ("query", &["query", "queries"]),
];

fn ide_meanings(w: &str) -> Vec<String> {
    let mut out = words::meanings(w);
    if let Some((_, en)) = IDE_WORDS.iter().find(|(it, _)| *it == w) {
        out.extend(en.iter().map(|s| s.to_string()));
    }
    out
}

fn word_matches(meaning: &str, item_word: &str) -> bool {
    same(meaning, item_word)
        || (meaning.len() >= 4 && item_word.starts_with(meaning))
        || (meaning.len() >= 6 && item_word.len() >= 6 && distance(meaning, item_word) == 1)
}

/// The action a verb alone names (`formatta`, `compila`): the tightest title whose own verb it is (`Format file`, not
/// `Format selection as SQL`). `None` when no title starts with it.
pub fn by_verb(verb: &str, items: &[ActionItem]) -> Option<ActionHit> {
    let meanings = ide_meanings(verb);
    items
        .iter()
        .filter(|item| subwords(&item.title).first().is_some_and(|first| meanings.iter().any(|m| word_matches(m, first))))
        .min_by_key(|item| subwords(&item.title).len())
        .map(|item| ActionHit { id: item.id.clone(), title: item.title.clone(), score: 0.9, arg: None })
}

/// Whether the command starts like a request for an action.
pub fn asks_for_action(tokens: &[String]) -> bool {
    // `lancia eccezione …`, `lancia una BusinessException`: a throw, not a run
    let throws = tokens.iter().skip(1).any(|w| matches!(w.as_str(), "eccezione" | "eccezioni" | "exception" | "errore" | "error") || w.ends_with("exception"));
    tokens.first().is_some_and(|w| ACTION_VERBS.contains(&w.as_str()) && !matches!(w.as_str(), "genera" | "generate" | "crea") && !throws)
}

/// The actions the command names, best first. `None` when no content word is left to match.
pub fn match_actions(tokens: &[String], items: &[ActionItem]) -> Option<Outcome> {
    let verb_hint = tokens.iter().find_map(|w| VERB_HINTS.iter().find(|(v, _)| *v == w).map(|(_, h)| *h));
    let content: Vec<&String> = tokens.iter().filter(|w| !ACTION_VERBS.contains(&w.as_str()) && !words::is_filler(w) && !WEAK.contains(&w.as_str()) && w.as_str() != "crea").collect();
    if content.is_empty() {
        return None;
    }
    let mut hits: Vec<ActionHit> = Vec::new();
    for item in items {
        let mut item_words: Vec<String> = subwords(&item.title);
        item_words.extend(subwords(&item.id));
        item_words.extend(item.keywords.iter().flat_map(|k| subwords(k)));
        item_words.retain(|w| w.len() > 1);
        // a title's own verb (`Show problems`, `Generate builder`) is not something the command has to say
        let title_words: Vec<String> = subwords(&item.title).into_iter().filter(|w| !words::is_filler(w) && w.len() > 1 && !ACTION_VERBS.contains(&w.as_str())).collect();
        let mut used_title: Vec<bool> = vec![false; title_words.len()];
        let mut all = true;
        for w in &content {
            let meanings = ide_meanings(w);
            let found = item_words.iter().any(|iw| meanings.iter().any(|m| word_matches(m, iw)));
            if !found {
                all = false;
                break;
            }
            for (i, tw) in title_words.iter().enumerate() {
                if meanings.iter().any(|m| word_matches(m, tw)) {
                    used_title[i] = true;
                }
            }
        }
        if !all {
            continue;
        }
        let coverage = if title_words.is_empty() { 1.0 } else { used_title.iter().filter(|u| **u).count() as f32 / title_words.len() as f32 };
        let mut score = 0.6 + 0.4 * coverage;
        if let Some(h) = verb_hint {
            if item.id.starts_with(h) || subwords(&item.title).first().is_some_and(|f| f == h) {
                score += 0.1;
            }
        }
        hits.push(ActionHit { id: item.id.clone(), title: item.title.clone(), score: score.min(1.0), arg: None });
    }
    if hits.is_empty() {
        let said = content.iter().map(|w| w.as_str()).collect::<Vec<_>>().join(" ");
        return Some(Outcome::Silent(Silent::plain(format!("nessuna azione dell’IDE si chiama «{said}»"))));
    }
    hits.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.title.len().cmp(&b.title.len())));
    let best = hits[0].score;
    hits.retain(|h| h.score >= best - 0.12);
    hits.truncate(6);
    let mut why = Vec::new();
    if hits.len() > 1 {
        why.push(reason(format!("{} azioni rispondono a queste parole", hits.len()), 0.8));
    }
    if best < 0.85 {
        why.push(reason("il titolo dell’azione dice anche altro", best.max(0.6)));
    }
    let confidence = crate::outcome::confidence(&why);
    Some(Outcome::Actions { hits, why, confidence })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<ActionItem> {
        let mk = |id: &str, title: &str| ActionItem { id: id.into(), title: title.into(), keywords: Vec::new() };
        vec![
            mk("vulnerabilities", "Vulnerabilities…"),
            mk("problems", "Show problems"),
            mk("docs", "Documentation"),
            mk("docs:completion-ghost", "Docs: Ghost text"),
            mk("docs:imber", "Docs: Imber"),
            mk("generate-builder", "Generate builder"),
            mk("generate-security", "Generate Spring Security configuration"),
            mk("generate-dto-mapper", "Generate DTO mapper"),
            mk("settings", "Settings…"),
            mk("ssr", "Structural search…"),
            mk("find", "Find in files…"),
            mk("changes", "Git changes"),
            mk("terminal", "Terminal"),
            ActionItem { id: "dependencies".into(), title: "Dependencies".into(), keywords: vec!["libraries".into()] },
        ]
    }

    fn t(s: &str) -> Vec<String> {
        crate::words::tokens(s)
    }

    fn ids(o: Option<Outcome>) -> Vec<String> {
        match o {
            Some(Outcome::Actions { hits, .. }) => hits.into_iter().map(|h| h.id).collect(),
            other => panic!("not actions: {other:?}"),
        }
    }

    #[test]
    fn cve_and_vulnerabilities_open_the_same_list() {
        assert_eq!(ids(match_actions(&t("apri lista cve"), &items())), ["vulnerabilities"]);
        assert_eq!(ids(match_actions(&t("apri vulnerability report"), &items())), ["vulnerabilities"]);
        assert_eq!(ids(match_actions(&t("mostra vulnerabilità"), &items())), ["vulnerabilities"]);
    }

    #[test]
    fn italian_words_reach_english_titles() {
        assert_eq!(ids(match_actions(&t("mostra problemi"), &items())), ["problems"]);
        assert_eq!(ids(match_actions(&t("apri impostazioni"), &items())), ["settings"]);
        assert_eq!(ids(match_actions(&t("apri ricerca strutturale"), &items())), ["ssr"]);
        assert_eq!(ids(match_actions(&t("apri il terminale"), &items())), ["terminal"]);
    }

    #[test]
    fn a_documentation_page_by_its_topic() {
        assert_eq!(ids(match_actions(&t("apri documentazione ghost text"), &items())), ["docs:completion-ghost"]);
        assert_eq!(ids(match_actions(&t("apri documentazione"), &items()))[0], "docs", "the tightest title first");
    }

    #[test]
    fn generators_by_what_they_generate() {
        assert_eq!(ids(match_actions(&t("genera builder"), &items())), ["generate-builder"]);
        assert_eq!(ids(match_actions(&t("genera spring security"), &items())), ["generate-security"]);
        assert_eq!(ids(match_actions(&t("genera mapper dto"), &items())), ["generate-dto-mapper"]);
    }

    #[test]
    fn keywords_count_as_title_words() {
        assert_eq!(ids(match_actions(&t("apri libraries"), &items())), ["dependencies"]);
    }

    #[test]
    fn nothing_matching_is_said_not_guessed() {
        assert!(matches!(match_actions(&t("apri astronave"), &items()), Some(Outcome::Silent(_))));
        assert!(match_actions(&t("apri"), &items()).is_none());
    }

    #[test]
    fn an_action_verb_first_means_an_action() {
        assert!(asks_for_action(&t("apri vulnerabilità")));
        assert!(!asks_for_action(&t("lista messaggi")));
        assert!(!asks_for_action(&t("genera builder")), "genera can be code too: decided after");
    }
}
