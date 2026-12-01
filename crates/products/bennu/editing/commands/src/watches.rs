//! Commands that wait for something and then act — a watch, said in words:
//!
//! - `avvisami quando finisce la clean install`, `dimmi quando fallisce il test`, `notify me when the build ends`
//! - `dimmi quando il microservizio ordini è partito`, `let me know when OrderApplication is up`
//! - `quando la MR 12 è chiusa fai il merge della 13`, `quando la pipeline della MR 7 finisce avvisami`
//! - `quando la MR 12 è mergiata esegui la clean install`, `fai la clean install quando la MR 12 è chiusa`
//! - `ricordami alle 18 di fare il push`, `tra mezz'ora avvisami`, `ogni lunedì alle 9 fai la clean install`
//!
//! The sentence is split into what to wait for and what to do; each half is read on its own. What to do is a
//! notification, a merge, or one of the window's actions (the same match the command uses for `esegui …`). Nothing
//! is guessed: a half that cannot be read is a refusal that says which.

use arbor_phrase::prelude::{fold, is_article, is_copula, read_when, When};
use arbor_watch::prelude::{Action, MrGoal, Outcome as RunOutcome, Trigger};
use serde::Serialize;

use crate::actions::{match_actions, ActionItem};
use crate::outcome::{reason, Outcome, Silent};
use crate::words;

/// A watch read out of a sentence, as the window hands it to the shell (`watch_add`): a trigger or a time, and an
/// action. The repository of a merge request is the project's, filled in by the window.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WatchPlan {
    pub said: String,
    /// What was understood, in a line: `quando finisce «clean install» → avviso`.
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<Trigger>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
    pub action: Action,
}

const WHEN: &[&str] = &["quando", "appena", "when", "once", "after", "dopo", "finche"];
// `fammi` alone makes code (`fammi un metodo che …`); `fammi sapere` tells, and `sapere` is what says it
const TELL: &[&str] = &["avvisami", "notificami", "dimmi", "segnalami", "ricordami", "ricordamelo", "avvertimi", "sapere", "notify", "tell", "remind", "alert", "ping", "let"];
/// The ones that ask for a reminder: with a time and no `quando`, only these make a watch (`dimmi gli ordini di domani` is a question).
const REMIND: &[&str] = &["avvisami", "notificami", "segnalami", "ricordami", "ricordamelo", "avvertimi", "remind", "notify", "alert", "ping"];
const DO: &[&str] = &["fai", "esegui", "lancia", "avvia", "compila", "mergia", "mergea", "unisci", "run", "start", "do", "build", "merge"];
const ENDS: &[&str] = &["finisce", "finita", "finito", "termina", "terminata", "terminato", "completa", "completata", "completato", "conclude", "conclusa", "concluso", "ends", "ended", "finishes", "finished", "done", "completes", "completed"];
const FAILS: &[&str] = &["fallisce", "fallita", "fallito", "fails", "failed", "rompe", "breaks", "broken"];
const SUCCEEDS: &[&str] = &["riesce", "riuscita", "riuscito", "passa", "passano", "succeeds", "succeeded", "passes", "passed", "verde", "green"];
const STARTS: &[&str] = &["parte", "partito", "partita", "avviato", "avviata", "pronto", "pronta", "su", "started", "starts", "up", "ready", "running", "attivo", "attiva", "acceso", "accesa"];
const MR: &[&str] = &["mr", "pr", "merge", "pull"];
const MR_SECOND: &[&str] = &["request", "richiesta"];
const MERGED: &[&str] = &["mergiata", "mergeata", "mergiato", "unita", "merged", "integrata"];
const CHECKS: &[&str] = &["pipeline", "ci", "checks", "check", "controlli", "build"];
/// The nouns that only say "the run": nothing to look for in its label.
const ANY_RUN: &[&str] = &["build", "compilazione", "esecuzione", "run", "processo", "comando", "task", "job", "maven", "mvn", "gradle", "programma", "program"];
/// The nouns that only say "the service".
const SERVICE: &[&str] = &["microservizio", "servizio", "server", "applicazione", "app", "service", "microservice", "backend", "application"];
/// Words that carry nothing in either half.
const FILLER: &[&str] = &["me", "mi", "sapere", "know", "of", "di", "del", "della", "dello", "che", "that", "is", "it", "per", "favore", "please", "the", "a", "an", "e", "and", "poi", "then", "ok", "va", "a", "buon", "fine", "si", "viene", "stata", "stato", "sono", "has", "been", "gets", "get"];

fn is(word: &str, list: &[&str]) -> bool {
    list.contains(&word)
}

/// Whether the command is a watch at all: `quando` with something to wait for, or a time with someone to tell.
pub fn asks_for_watch(text: &str) -> bool {
    let words = split(text);
    let telling = words.iter().any(|w| is(w, TELL));
    let waiting = when_at(&words).is_some();
    if waiting {
        return telling || words.iter().any(|w| is(w, DO));
    }
    // a time alone: a reminder asked for (`ricordami alle 18 …`), or a deed after the time it is due (`alle 18 fai la clean
    // install`) — never a deed that merely mentions a day (`fai un metodo che trova gli ordini di domani`)
    let Some((_, rest)) = read_when(text) else { return false };
    words.iter().any(|w| is(w, REMIND)) || !words.first().is_some_and(|w| is(w, DO)) && split(&rest).first().is_some_and(|w| is(w, DO))
}

/// The watch the command says, or why it cannot be read. `None` when it is not a watch.
pub fn read(text: &str, actions: &[ActionItem]) -> Option<Outcome> {
    if !asks_for_watch(text) {
        return None;
    }
    Some(match plan(text, actions) {
        Ok(plan) => {
            let why = vec![reason(&format!("un’osservazione: {}", plan.summary), 0.9)];
            Outcome::Watch { plan, why }
        }
        Err(why) => Outcome::Silent(Silent::plain(why)),
    })
}

fn plan(text: &str, actions: &[ActionItem]) -> Result<WatchPlan, String> {
    let english = split(text).iter().any(|w| matches!(w.as_str(), "when" | "notify" | "tell" | "remind" | "let" | "once"));
    // a time to come first: `alle 18`, `tra mezz'ora`, `ogni lunedì alle 9`
    let (when, rest) = match read_when(text) {
        Some((when, rest)) if !split(&rest).iter().any(|w| is(w, WHEN)) => (Some(when), rest),
        _ => (None, text.to_string()),
    };
    let (event, deed) = halves(&rest);
    let trigger = match &when {
        Some(_) => None,
        None => Some(event_of(&event).ok_or_else(|| format!("cosa devo aspettare? Non leggo «{}»", event.join(" ")))?),
    };
    let action = action_of(&deed, trigger.as_ref(), english, actions)?;
    let summary = format!("{} → {}", waits_for(trigger.as_ref(), when.as_ref()), does(&action));
    Ok(WatchPlan { said: text.trim().to_string(), summary, trigger, when, action })
}

/// The words, lower case, accents folded, punctuation dropped — commas kept as their own word, since they end a half.
pub(crate) fn split(text: &str) -> Vec<String> {
    let spaced = text.replace(',', " , ").replace(['\'', '’'], "' ");
    spaced
        .split_whitespace()
        .map(|w| fold(&w.to_lowercase()))
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != ',').to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Where the event opens: `quando`, `appena`, `when` — or `se` / `if` when someone is to be told (`avvisami se la
/// build dura più di 10 minuti`): alone, `se` opens the conditions code is written with.
fn when_at(words: &[String]) -> Option<usize> {
    words.iter().position(|w| is(w, WHEN)).or_else(|| {
        let telling = words.iter().any(|w| is(w, TELL));
        telling.then(|| words.iter().position(|w| matches!(w.as_str(), "se" | "if"))).flatten()
    })
}

/// What to wait for and what to do: `quando E, A` / `quando E A` / `A quando E` / `avvisami quando E`.
fn halves(text: &str) -> (Vec<String>, Vec<String>) {
    let words = split(text);
    let Some(at) = when_at(&words) else { return (Vec::new(), words) };
    let before: Vec<String> = words[..at].iter().filter(|w| *w != ",").cloned().collect();
    let after = &words[at + 1..];
    if !before.is_empty() {
        return (after.iter().filter(|w| *w != ",").cloned().collect(), before);
    }
    // the event ends at a comma, or at the first word that tells or does
    let end = after
        .iter()
        .position(|w| w == ",")
        .or_else(|| after.iter().enumerate().skip(1).position(|(_, w)| is(w, TELL) || is(w, DO) && !is(w, MR) && w != "build").map(|p| p + 1))
        .unwrap_or(after.len());
    let event = after[..end].to_vec();
    let deed = after[end..].iter().filter(|w| *w != ",").cloned().collect();
    (event, deed)
}

fn number_in(words: &[String]) -> Option<u64> {
    words.iter().find_map(|w| w.trim_start_matches(['#', '!']).parse().ok())
}

/// A merge request (`la MR 12`, `la pull request #12`, `PR 7`) and the state waited for.
fn mr_event(words: &[String]) -> Option<Trigger> {
    let named = words.iter().enumerate().any(|(i, w)| is(w, MR) && (w != "merge" && w != "pull" || words.get(i + 1).is_some_and(|n| is(n, MR_SECOND))));
    if !named {
        return None;
    }
    let number = number_in(words)?;
    let goal = if words.iter().any(|w| is(w, MERGED)) {
        MrGoal::Merged
    } else if words.iter().any(|w| is(w, CHECKS)) {
        MrGoal::ChecksDone
    } else {
        MrGoal::Closed
    };
    Some(Trigger::Mr { repo: String::new(), number, goal })
}

fn event_of(words: &[String]) -> Option<Trigger> {
    if words.is_empty() {
        return None;
    }
    // comments, a branch's pipeline, pushes, log lines, addresses, files, long runs — before the run and merge
    // request readers, whose words they share (`commenta la MR`, `la build dura`)
    if let Some(world) = crate::watch_events::read(words) {
        return Some(world);
    }
    if let Some(mr) = mr_event(words) {
        return Some(mr);
    }
    let outcome = if words.iter().any(|w| is(w, FAILS)) {
        Some(RunOutcome::Failure)
    } else if words.iter().any(|w| is(w, SUCCEEDS)) {
        Some(RunOutcome::Success)
    } else if words.iter().any(|w| is(w, ENDS)) {
        Some(RunOutcome::Any)
    } else {
        None
    };
    let starts = words.iter().any(|w| is(w, STARTS));
    if outcome.is_none() && !starts {
        return None;
    }
    let name: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| !is(w, ENDS) && !is(w, FAILS) && !is(w, SUCCEEDS) && !is(w, STARTS) && !is(w, FILLER) && !is_article(w) && !is_copula(w))
        .filter(|w| !is(w, ANY_RUN) && !is(w, SERVICE))
        .collect();
    let words = name.join(" ");
    Some(match outcome {
        Some(outcome) => Trigger::RunEnded { program: "bennu".into(), root: None, words, outcome },
        None => Trigger::ServiceReady { program: "bennu".into(), root: None, words },
    })
}

/// What to do: tell (`avvisami`, `ricordami di fare il push`), merge (`fai il merge della 13`), or one of the
/// window's actions (`esegui la clean install`).
pub(crate) fn action_of(deed: &[String], trigger: Option<&Trigger>, english: bool, actions: &[ActionItem]) -> Result<Action, String> {
    let telling = deed.iter().position(|w| is(w, TELL));
    if deed.is_empty() || telling.is_some() && !deed.iter().any(|w| is(w, DO)) {
        // `ricordami di fare il push`: what is said after `di` is the reminder
        let about: Vec<&str> = telling
            .map(|t| deed[t + 1..].iter().map(String::as_str).skip_while(|w| matches!(*w, "di" | "to" | "me" | "mi" | "sapere" | "know" | "that" | "che")).collect())
            .unwrap_or_default();
        let title = if about.is_empty() { headline(trigger, english) } else { capitalised(&about.join(" ")) };
        return Ok(Action::Notify { title, message: String::new() });
    }
    if let Some(number) = merge_of(deed) {
        let what = if english { format!("Merge of MR !{number}") } else { format!("Merge della MR !{number}") };
        return Ok(Action::Call { program: "corvus".into(), method: "merge_mr".into(), params: serde_json::json!({ "number": number }), repo: Some(String::new()), what });
    }
    // `fai la clean install`: `fai` is not one of the palette's verbs, `esegui` is
    let tokens: Vec<String> = deed.iter().map(|w| if matches!(w.as_str(), "fai" | "do") { "esegui".to_string() } else { w.clone() }).collect();
    let tokens = words::all_means_list(tokens);
    match match_actions(&tokens, actions) {
        Some(Outcome::Actions { hits, .. }) if hits.len() == 1 || hits.first().zip(hits.get(1)).is_some_and(|(a, b)| a.score > b.score) => {
            let hit = &hits[0];
            Ok(Action::Ide { window: "bennu".into(), id: hit.id.clone(), arg: hit.arg.clone(), what: hit.title.clone() })
        }
        Some(Outcome::Actions { hits, .. }) => Err(format!(
            "cosa devo fare? «{}» può essere {}",
            deed.join(" "),
            hits.iter().take(3).map(|h| format!("«{}»", h.title)).collect::<Vec<_>>().join(", ")
        )),
        _ => Err(format!("cosa devo fare? Non trovo un’azione per «{}»", deed.join(" "))),
    }
}

/// `fai il merge della 13`, `mergia la MR 13`, `merge PR 13`.
fn merge_of(deed: &[String]) -> Option<u64> {
    deed.iter().any(|w| matches!(w.as_str(), "merge" | "mergia" | "mergea" | "unisci" | "mergiare")).then(|| number_in(deed)).flatten()
}

/// The notification's title when the sentence says only "tell me".
fn headline(trigger: Option<&Trigger>, english: bool) -> String {
    let named = |words: &str, fallback: &str| if words.is_empty() { fallback.to_string() } else { words.to_string() };
    match (trigger, english) {
        (Some(Trigger::RunEnded { words, outcome, .. }), false) => {
            let what = named(words, "L’esecuzione");
            match outcome {
                RunOutcome::Failure => format!("{} è fallita", capitalised(&what)),
                RunOutcome::Success => format!("{} è riuscita", capitalised(&what)),
                RunOutcome::Any => format!("{} è finita", capitalised(&what)),
            }
        }
        (Some(Trigger::RunEnded { words, outcome, .. }), true) => {
            let what = named(words, "The run");
            let how = match outcome {
                RunOutcome::Failure => "failed",
                RunOutcome::Success => "succeeded",
                RunOutcome::Any => "finished",
            };
            format!("{} {how}", capitalised(&what))
        }
        (Some(Trigger::ServiceReady { words, .. }), false) => format!("{} è partito", capitalised(&named(words, "Il servizio"))),
        (Some(Trigger::ServiceReady { words, .. }), true) => format!("{} is up", capitalised(&named(words, "The service"))),
        (Some(Trigger::Mr { number, goal, .. }), false) => match goal {
            MrGoal::Closed => format!("La MR !{number} è chiusa"),
            MrGoal::Merged => format!("La MR !{number} è stata mergiata"),
            MrGoal::ChecksDone => format!("La pipeline della MR !{number} è finita"),
        },
        (Some(Trigger::Mr { number, goal, .. }), true) => match goal {
            MrGoal::Closed => format!("MR !{number} is closed"),
            MrGoal::Merged => format!("MR !{number} was merged"),
            MrGoal::ChecksDone => format!("The pipeline of MR !{number} finished"),
        },
        (Some(t), false) if crate::watch_events::headline(t).is_some() => crate::watch_events::headline(t).unwrap_or_default(),
        (_, false) => "Promemoria".into(),
        (_, true) => "Reminder".into(),
    }
}

fn waits_for(trigger: Option<&Trigger>, when: Option<&When>) -> String {
    match (trigger, when) {
        (Some(Trigger::RunEnded { words, outcome, .. }), _) => {
            let how = match outcome {
                RunOutcome::Failure => "fallisce",
                RunOutcome::Success => "riesce",
                RunOutcome::Any => "finisce",
            };
            if words.is_empty() { format!("quando {how} un’esecuzione") } else { format!("quando {how} «{words}»") }
        }
        (Some(Trigger::ServiceReady { words, .. }), _) => {
            if words.is_empty() { "quando un servizio è partito".into() } else { format!("quando «{words}» è partito") }
        }
        (Some(Trigger::Mr { number, goal, .. }), _) => match goal {
            MrGoal::Closed => format!("quando la MR !{number} è chiusa"),
            MrGoal::Merged => format!("quando la MR !{number} è mergiata"),
            MrGoal::ChecksDone => format!("quando finisce la pipeline della MR !{number}"),
        },
        (Some(t), _) if crate::watch_events::waits(t).is_some() => crate::watch_events::waits(t).unwrap_or_default(),
        (Some(_), _) | (None, None) => "a un orario".into(),
        (None, Some(when)) => match when {
            When::In { minutes } if minutes % 60 == 0 => format!("tra {} or{}", minutes / 60, if *minutes == 60 { "a" } else { "e" }),
            When::In { minutes } => format!("tra {minutes} minuti"),
            When::Next { time, day: None } => format!("alle {time}"),
            When::Next { time, day: Some(day) } => format!("{} alle {time}", day_name(day)),
            When::Daily { time } => format!("ogni giorno alle {time}"),
            When::Weekly { days, time } => format!("ogni {} alle {time}", days.iter().map(|d| day_name(d)).collect::<Vec<_>>().join(", ")),
            When::Every { minutes } => format!("ogni {minutes} minuti"),
        },
    }
}

fn day_name(day: &str) -> &str {
    match day {
        "tomorrow" => "domani",
        "after_tomorrow" => "dopodomani",
        "mon" => "lunedì",
        "tue" => "martedì",
        "wed" => "mercoledì",
        "thu" => "giovedì",
        "fri" => "venerdì",
        "sat" => "sabato",
        "sun" => "domenica",
        other => other,
    }
}

fn does(action: &Action) -> String {
    match action {
        Action::Notify { title, .. } => format!("avviso «{title}»"),
        Action::Call { what, .. } | Action::Ide { what, .. } => what.clone(),
    }
}

fn capitalised(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> Vec<ActionItem> {
        vec![
            ActionItem { id: "mvncleaninstall".into(), title: "Maven: clean install".into(), keywords: vec![] },
            ActionItem { id: "problems".into(), title: "Show problems".into(), keywords: vec![] },
        ]
    }

    fn plan_of(text: &str) -> WatchPlan {
        match read(text, &palette()) {
            Some(Outcome::Watch { plan, .. }) => plan,
            other => panic!("`{text}` → {other:?}"),
        }
    }

    #[test]
    fn tell_me_when_a_run_ends() {
        let p = plan_of("avvisami quando finisce la clean install");
        assert_eq!(p.trigger, Some(Trigger::RunEnded { program: "bennu".into(), root: None, words: "clean install".into(), outcome: RunOutcome::Any }));
        assert_eq!(p.action, Action::Notify { title: "Clean install è finita".into(), message: String::new() });
        let failing = plan_of("dimmi quando fallisce il test");
        assert!(matches!(failing.trigger, Some(Trigger::RunEnded { outcome: RunOutcome::Failure, ref words, .. }) if words == "test"));
        let english = plan_of("notify me when the build ends");
        assert!(matches!(english.trigger, Some(Trigger::RunEnded { ref words, .. }) if words.is_empty()), "`build` is any run");
        assert_eq!(english.action, Action::Notify { title: "The run finished".into(), message: String::new() });
    }

    #[test]
    fn tell_me_when_a_service_is_up() {
        let p = plan_of("dimmi quando il microservizio ordini è partito");
        assert_eq!(p.trigger, Some(Trigger::ServiceReady { program: "bennu".into(), root: None, words: "ordini".into() }));
    }

    #[test]
    fn when_a_merge_request_closes_merge_the_next() {
        let p = plan_of("quando la MR 12 è chiusa fai il merge della 13");
        assert_eq!(p.trigger, Some(Trigger::Mr { repo: String::new(), number: 12, goal: MrGoal::Closed }));
        assert!(matches!(p.action, Action::Call { ref method, ref params, .. } if method == "merge_mr" && params["number"] == 13));
        let checks = plan_of("quando la pipeline della MR 7 finisce avvisami");
        assert_eq!(checks.trigger, Some(Trigger::Mr { repo: String::new(), number: 7, goal: MrGoal::ChecksDone }));
    }

    #[test]
    fn the_action_is_one_of_the_windows_either_side_of_quando() {
        let after = plan_of("quando la MR 12 è mergiata esegui la clean install");
        assert!(matches!(after.trigger, Some(Trigger::Mr { goal: MrGoal::Merged, .. })));
        assert!(matches!(after.action, Action::Ide { ref id, .. } if id == "mvncleaninstall"));
        let before = plan_of("fai la clean install quando la MR 12 è chiusa");
        assert!(matches!(before.action, Action::Ide { ref id, .. } if id == "mvncleaninstall"));
        assert!(matches!(before.trigger, Some(Trigger::Mr { number: 12, .. })));
    }

    #[test]
    fn a_time_with_someone_to_tell() {
        let p = plan_of("ricordami alle 18 di fare il push");
        assert_eq!(p.when, Some(When::Next { time: "18:00".into(), day: None }));
        assert_eq!(p.action, Action::Notify { title: "Fare il push".into(), message: String::new() });
        let weekly = plan_of("ogni lunedì alle 9 avvisami di aggiornare le dipendenze");
        assert!(matches!(weekly.when, Some(When::Weekly { .. })));
    }

    #[test]
    fn what_is_not_a_watch_is_left_to_the_rest() {
        assert!(read("trova ordini di domani", &palette()).is_none());
        assert!(read("esegui la clean install", &palette()).is_none());
        assert!(read("if quando", &palette()).is_none());
        assert!(read("fammi un metodo che trova gli ordini di domani", &palette()).is_none());
        assert!(read("fai un metodo che trova gli ordini di domani", &palette()).is_none());
        assert!(read("dimmi gli ordini di domani", &palette()).is_none());
    }

    #[test]
    fn a_deed_after_its_time_and_a_let_me_know() {
        let p = plan_of("alle 18 fai la clean install");
        assert_eq!(p.when, Some(When::Next { time: "18:00".into(), day: None }));
        assert!(matches!(p.action, Action::Ide { ref id, .. } if id == "mvncleaninstall"));
        let told = plan_of("fammi sapere quando finisce il test");
        assert!(matches!(told.trigger, Some(Trigger::RunEnded { ref words, .. }) if words == "test"));
        assert!(matches!(told.action, Action::Notify { .. }));
    }

    #[test]
    fn whole_sentences_about_the_world() {
        let p = plan_of("avvisami quando la pipeline di main fallisce");
        assert!(matches!(p.trigger, Some(Trigger::Pipeline { ref branch, .. }) if branch == "main"));
        assert_eq!(p.action, Action::Notify { title: "La pipeline di main è fallita".into(), message: String::new() });
        let p = plan_of("avvisami se la build dura più di 10 minuti");
        assert!(matches!(p.trigger, Some(Trigger::Overdue { minutes: 10, .. })));
        let p = plan_of("quando qualcuno pusha su develop fai la clean install");
        assert!(matches!(p.trigger, Some(Trigger::BranchMoved { .. })));
        assert!(matches!(p.action, Action::Ide { ref id, .. } if id == "mvncleaninstall"));
        assert!(read("se ordine è null lancia eccezione", &palette()).is_none(), "`se` alone is code");
    }

    #[test]
    fn a_half_that_cannot_be_read_says_which() {
        match read("quando arriva il caffè avvisami", &palette()) {
            Some(Outcome::Silent(s)) => assert!(s.why.contains("aspettare"), "{}", s.why),
            other => panic!("{other:?}"),
        }
    }
}
