//! The events of the world a watch can wait for, beyond the runs of this window: a pipeline of a branch, comments on
//! a merge request, a push on a branch, a line in a run's console, an address that answers, a file that changes, a
//! run that lasts too long.
//!
//! - `quando la pipeline di main fallisce`, `when the pipeline of develop passes`
//! - `quando qualcuno commenta la MR 12`, `when someone comments on PR 7`
//! - `quando qualcuno pusha su develop`, `quando arriva un commit su main`
//! - `se nel log compare OutOfMemory`, `quando il log di OrdiniApplication dice Started`
//! - `quando localhost:8080/health risponde`, `when http://host/ping answers 200`
//! - `quando cambia application.yml`
//! - `se la build dura più di 10 minuti`
//!
//! The words come folded and lower-cased ([`crate::watches::split`]); a repository is left empty, for the project.

use arbor_watch::prelude::{Outcome, Trigger};

fn is(w: &str, list: &[&str]) -> bool {
    list.contains(&w)
}

fn has(words: &[String], list: &[&str]) -> bool {
    words.iter().any(|w| is(w, list))
}

/// The word after the first of `lead`, articles and prepositions skipped.
fn after<'a>(words: &'a [String], lead: &[&str]) -> Option<&'a str> {
    let at = words.iter().position(|w| is(w, lead))?;
    words[at + 1..].iter().map(String::as_str).find(|w| !is(w, &["il", "lo", "la", "l'", "i", "gli", "le", "di", "del", "della", "su", "sul", "sulla", "on", "of", "the", "a", "to", "in", "nel", "nella", "branch", "ramo"]))
}

const FAILS: &[&str] = &["fallisce", "fallita", "fails", "failed", "rossa", "red", "rompe", "breaks"];
const PASSES: &[&str] = &["passa", "passata", "riesce", "verde", "passes", "passed", "succeeds", "green"];
const ENDS: &[&str] = &["finisce", "finita", "termina", "ends", "finishes", "done", "completa", "completata"];

pub(crate) fn read(words: &[String]) -> Option<Trigger> {
    comments(words)
        .or_else(|| pipeline(words))
        .or_else(|| pushed(words))
        .or_else(|| log_line(words))
        .or_else(|| url(words))
        .or_else(|| file(words))
        .or_else(|| overdue(words))
}

/// `qualcuno commenta la MR 12`, `ci sono commenti sulla MR 12`, `someone comments on PR 7`.
fn comments(words: &[String]) -> Option<Trigger> {
    if !has(words, &["commenta", "commentano", "commento", "commenti", "comments", "comment", "commented", "risponde", "replies"]) || !has(words, &["mr", "pr", "merge", "pull"]) {
        return None;
    }
    let number = words.iter().find_map(|w| w.trim_start_matches(['#', '!']).parse().ok())?;
    Some(Trigger::MrComment { repo: String::new(), number })
}

/// `la pipeline di main fallisce` — of a branch, not of a merge request (that one is the merge request's checks).
fn pipeline(words: &[String]) -> Option<Trigger> {
    if !has(words, &["pipeline", "ci", "build"]) || has(words, &["mr", "pr", "merge", "pull"]) || !has(words, &["di", "del", "of", "su", "on", "sul"]) {
        return None;
    }
    let branch = after(words, &["pipeline", "ci", "build"]).filter(|b| !is(b, FAILS) && !is(b, PASSES) && !is(b, ENDS))?;
    let outcome = if has(words, FAILS) {
        Outcome::Failure
    } else if has(words, PASSES) {
        Outcome::Success
    } else if has(words, ENDS) {
        Outcome::Any
    } else {
        return None;
    };
    Some(Trigger::Pipeline { repo: String::new(), branch: branch.to_string(), outcome })
}

/// `qualcuno pusha su develop`, `arriva un commit su main`, `someone pushes to main`, `cambia il branch develop`.
fn pushed(words: &[String]) -> Option<Trigger> {
    let push = has(words, &["pusha", "pushano", "pushato", "push", "pushes", "pushed"]) || (has(words, &["commit", "commits"]) && has(words, &["arriva", "arrivano", "nuovo", "nuovi", "new", "lands"]));
    let moved = has(words, &["branch", "ramo"]) && has(words, &["cambia", "changes", "moves", "aggiornato", "updated"]);
    if !push && !moved {
        return None;
    }
    let branch = after(words, &["su", "on", "to", "in", "branch", "ramo", "sul"])?;
    Some(Trigger::BranchMoved { repo: String::new(), branch: branch.to_string() })
}

/// `nel log compare OutOfMemory`, `il log di OrdiniApplication dice Started`, `the log shows ERROR`.
fn log_line(words: &[String]) -> Option<Trigger> {
    if !has(words, &["log", "console", "output", "uscita"]) {
        return None;
    }
    let pattern = after(words, &["compare", "appare", "contiene", "dice", "scrive", "stampa", "shows", "says", "contains", "prints", "appears"])?;
    // `il log di OrdiniApplication`: the run named
    let run = words.iter().position(|w| is(w, &["log", "console", "output"])).and_then(|at| {
        words.get(at + 1).filter(|w| is(w, &["di", "del", "of", "della"])).and_then(|_| words.get(at + 2)).map(String::as_str)
    });
    Some(Trigger::LogLine { program: "bennu".into(), words: run.unwrap_or("").to_string(), pattern: pattern.to_string() })
}

/// `localhost:8080/health risponde`, `http://host/ping answers 200`, `l'url … è su`.
fn url(words: &[String]) -> Option<Trigger> {
    let address = words.iter().find(|w| w.contains("://") || w.starts_with("localhost") || (w.contains(':') && w.split(':').nth(1).is_some_and(|p| p.starts_with(|c: char| c.is_ascii_digit()))))?;
    if !has(words, &["risponde", "answers", "responds", "up", "su", "raggiungibile", "reachable", "online"]) {
        return None;
    }
    let status = words.iter().filter(|w| *w != address).find_map(|w| w.parse::<u16>().ok().filter(|s| (100..600).contains(s)));
    Some(Trigger::Url { url: address.clone(), status })
}

/// `cambia application.yml`, `viene modificato pom.xml`, `application.properties changes`.
fn file(words: &[String]) -> Option<Trigger> {
    if !has(words, &["cambia", "cambiato", "modificato", "modificata", "modifica", "changes", "changed", "modified", "salvato", "saved"]) {
        return None;
    }
    let path = words.iter().find(|w| {
        let ext = w.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
        !w.starts_with('.') && w.contains('.') && (1..=10).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) && !w.chars().all(|c| c.is_ascii_digit() || c == '.')
    })?;
    Some(Trigger::FileChanged { path: path.clone() })
}

/// `la build dura più di 10 minuti`, `the tests take more than 5 minutes`, `ci mette più di un'ora`.
fn overdue(words: &[String]) -> Option<Trigger> {
    if !has(words, &["dura", "durano", "takes", "take", "mette", "lasts", "impiega"]) {
        return None;
    }
    let at = words.iter().position(|w| is(w, &["minuti", "minuto", "minutes", "minute", "min", "ore", "ora", "hours", "hour"]))?;
    let per = if is(&words[at], &["ore", "ora", "hours", "hour"]) { 60 } else { 1 };
    let n: u64 = words[..at].iter().rev().find_map(|w| w.parse().ok()).or_else(|| words[..at].iter().rev().take(1).any(|w| is(w, &["un", "un'", "una", "an", "a"])).then_some(1))?;
    let run: Vec<&str> = words[..words.iter().position(|w| is(w, &["dura", "durano", "takes", "take", "mette", "lasts", "impiega"])).unwrap_or(0)]
        .iter()
        .map(String::as_str)
        .filter(|w| !is(w, &["se", "if", "la", "il", "i", "le", "the", "quando", "when", "avvisami", "dimmi", "tell", "me", "notify"]) && !is(w, &["build", "esecuzione", "run", "comando", "maven", "mvn"]))
        .collect();
    Some(Trigger::Overdue { program: "bennu".into(), words: run.join(" "), minutes: n * per })
}

/// What one of these events is waited for as, in the summary: `quando la pipeline di main fallisce`.
pub(crate) fn waits(trigger: &Trigger) -> Option<String> {
    Some(match trigger {
        Trigger::Pipeline { branch, outcome, .. } => format!("quando la pipeline di {branch} {}", how(*outcome)),
        Trigger::MrComment { number, .. } => format!("quando arriva un commento sulla MR !{number}"),
        Trigger::BranchMoved { branch, .. } => format!("quando qualcuno pusha su {branch}"),
        Trigger::LogLine { words, pattern, .. } if words.is_empty() => format!("quando nel log compare «{pattern}»"),
        Trigger::LogLine { words, pattern, .. } => format!("quando nel log di «{words}» compare «{pattern}»"),
        Trigger::Url { url, status: Some(s) } => format!("quando {url} risponde {s}"),
        Trigger::Url { url, .. } => format!("quando {url} risponde"),
        Trigger::FileChanged { path } => format!("quando cambia {path}"),
        Trigger::Overdue { words, minutes, .. } if words.is_empty() => format!("se un’esecuzione dura più di {minutes} minuti"),
        Trigger::Overdue { words, minutes, .. } => format!("se «{words}» dura più di {minutes} minuti"),
        _ => return None,
    })
}

/// The notification's title, when the sentence says only "tell me".
pub(crate) fn headline(trigger: &Trigger) -> Option<String> {
    Some(match trigger {
        Trigger::Pipeline { branch, outcome, .. } => format!("La pipeline di {branch} {}", match outcome {
            Outcome::Failure => "è fallita",
            Outcome::Success => "è passata",
            Outcome::Any => "è finita",
        }),
        Trigger::MrComment { number, .. } => format!("Nuovo commento sulla MR !{number}"),
        Trigger::BranchMoved { branch, .. } => format!("Nuovi commit su {branch}"),
        Trigger::LogLine { pattern, .. } => format!("Nel log: «{pattern}»"),
        Trigger::Url { url, .. } => format!("{url} risponde"),
        Trigger::FileChanged { path } => format!("{} è cambiato", path.rsplit(['/', '\\']).next().unwrap_or(path)),
        Trigger::Overdue { words, minutes, .. } => format!("{} dura da più di {minutes} minuti", if words.is_empty() { "L’esecuzione" } else { words }),
        _ => return None,
    })
}

fn how(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Failure => "fallisce",
        Outcome::Success => "passa",
        Outcome::Any => "finisce",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        crate::watches::split(text)
    }

    #[test]
    fn pipelines_comments_and_pushes() {
        assert_eq!(read(&words("la pipeline di main fallisce")), Some(Trigger::Pipeline { repo: String::new(), branch: "main".into(), outcome: Outcome::Failure }));
        assert_eq!(read(&words("qualcuno commenta la MR 12")), Some(Trigger::MrComment { repo: String::new(), number: 12 }));
        assert_eq!(read(&words("qualcuno pusha su develop")), Some(Trigger::BranchMoved { repo: String::new(), branch: "develop".into() }));
        assert_eq!(read(&words("arriva un commit su main")), Some(Trigger::BranchMoved { repo: String::new(), branch: "main".into() }));
        assert_eq!(read(&words("la pipeline della MR 7 finisce")), None, "a merge request's checks are the merge request's");
    }

    #[test]
    fn logs_addresses_files_and_long_runs() {
        assert_eq!(read(&words("nel log compare OutOfMemory")), Some(Trigger::LogLine { program: "bennu".into(), words: String::new(), pattern: "outofmemory".into() }));
        assert!(matches!(read(&words("il log di OrdiniApplication dice Started")), Some(Trigger::LogLine { ref words, .. }) if words == "ordiniapplication"));
        assert_eq!(read(&words("localhost:8080/health risponde")), Some(Trigger::Url { url: "localhost:8080/health".into(), status: None }));
        assert_eq!(read(&words("http://srv/ping risponde 204")), Some(Trigger::Url { url: "http://srv/ping".into(), status: Some(204) }));
        assert_eq!(read(&words("cambia application.yml")), Some(Trigger::FileChanged { path: "application.yml".into() }));
        assert_eq!(read(&words("se la build dura più di 10 minuti")), Some(Trigger::Overdue { program: "bennu".into(), words: String::new(), minutes: 10 }));
        assert!(matches!(read(&words("se la clean install dura più di un'ora")), Some(Trigger::Overdue { minutes: 60, ref words, .. }) if words == "clean install"));
    }
}
