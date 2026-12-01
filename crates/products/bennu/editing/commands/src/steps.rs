//! Several actions in one command, run in order — each waiting for the one before when that one starts a process:
//! `formatta, ottimizza gli import e poi esegui i test`, `compila e poi esegui la clean install`, `format, then run
//! the tests`. A step can depend on how the one before went: `esegui i test, se passano fai il merge della MR 12,
//! altrimenti avvisami`.
//!
//! With `chiamalo rilascia` (`salvalo come …`, `call it …`) the sequence is also saved as a macro — a rule `rilascia
//! fa: …` in the project's rules, or the profile's with `… per tutti i progetti` — and `rilascia` alone runs it again.
//!
//! The first part must be an action of the window; a sentence whose first part is not is left to the rest of the
//! reader (code is written in steps too), and one whose later part is not says which.

use arbor_watch::prelude::Action;
use serde::Serialize;

use crate::actions::{asks_for_action, match_actions, ActionItem};
use crate::outcome::{reason, ActionHit, Outcome, Silent};
use crate::words;

/// When a step runs, after the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepWhen {
    Always,
    /// Only if the one before ended well (`se passano`).
    IfOk,
    /// Only if it did not (`altrimenti`, `se fallisce`).
    IfFailed,
}

/// One step: what it does, when, and what it is called in the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    pub action: Action,
    pub when: StepWhen,
    pub title: String,
}

/// What saves the sequence under a name, at the end of the command.
const NAME_IT: &[&[&str]] = &[&["chiamalo"], &["chiamala"], &["salvalo", "come"], &["salvala", "come"], &["call", "it"], &["save", "as"], &["save", "it", "as"]];
/// Words that keep a macro for every project, in the profile's rules.
const EVERYWHERE: &[&str] = &["globale", "ovunque", "everywhere", "global", "globally"];
const IF_OK: &[&[&str]] = &[
    &["se", "passano"], &["se", "passa"], &["se", "va", "bene"], &["se", "vanno", "bene"], &["se", "riesce"], &["se", "riescono"], &["se", "ok"],
    &["se", "tutto", "ok"], &["se", "è", "ok"], &["if", "it", "passes"], &["if", "they", "pass"], &["if", "ok"], &["if", "it", "succeeds"], &["on", "success"],
];
const IF_FAILED: &[&[&str]] = &[
    &["altrimenti"], &["se", "fallisce"], &["se", "falliscono"], &["se", "non", "passano"], &["se", "non", "passa"], &["otherwise"], &["else"],
    &["if", "it", "fails"], &["if", "they", "fail"], &["on", "failure"],
];

/// The condition a part opens with, and how many words it took.
fn condition(low: &[String]) -> Option<(StepWhen, usize)> {
    let starts = |phrase: &[&str]| low.len() >= phrase.len() && low.iter().zip(phrase).all(|(a, b)| a == b);
    IF_OK.iter().find(|p| starts(p)).map(|p| (StepWhen::IfOk, p.len())).or_else(|| IF_FAILED.iter().find(|p| starts(p)).map(|p| (StepWhen::IfFailed, p.len())))
}

/// The parts of `text`: split at commas, `;`, `poi` / `then` / `e poi` / `and then`, `e` / `and` before a verb, and
/// before a condition (`… se passano …`, `… altrimenti …`).
fn parts(text: &str) -> Vec<String> {
    let mut out: Vec<Vec<&str>> = vec![Vec::new()];
    let words: Vec<&str> = text.split_whitespace().collect();
    let lows: Vec<String> = words.iter().map(|w| w.trim_end_matches([',', ';']).to_lowercase()).collect();
    for (i, raw) in words.iter().enumerate() {
        let (word, comma) = match raw.strip_suffix([',', ';']) {
            Some(w) => (w, true),
            None => (*raw, false),
        };
        let low = &lows[i];
        let next = lows.get(i + 1).cloned().unwrap_or_default();
        let joins = matches!(low.as_str(), "e" | "and" | "ed");
        if condition(&lows[i..]).is_some() && !out.last().unwrap().is_empty() {
            out.push(vec![word]);
        } else if joins && words::THEN_WORDS.contains(&next.as_str()) {
            // `e poi`: the `poi` splits
        } else if words::THEN_WORDS.contains(&low.as_str()) || (joins && is_action_verb(&next)) {
            out.push(Vec::new());
        } else if !word.is_empty() {
            out.last_mut().unwrap().push(word);
        }
        if comma {
            out.push(Vec::new());
        }
    }
    out.into_iter().filter(|p| !p.is_empty()).map(|p| p.join(" ")).collect()
}

fn is_action_verb(w: &str) -> bool {
    crate::actions::ACTION_VERBS.contains(&w) || matches!(w, "ottimizza" | "esegui" | "lancia" | "compila" | "formatta" | "fai" | "avvisami" | "dimmi")
}

/// The name a sequence is saved under, when the last part says one (`chiamalo rilascia`, `chiamalo deploy {servizio}
/// per tutti i progetti`), and whether for every project.
fn name_in(part: &str) -> Option<(String, bool)> {
    let low: Vec<String> = part.split_whitespace().map(str::to_lowercase).collect();
    let raw: Vec<&str> = part.split_whitespace().collect();
    NAME_IT.iter().find_map(|lead| {
        if low.len() <= lead.len() || !low.iter().zip(lead.iter()).all(|(a, b)| a == b) {
            return None;
        }
        let global = low.iter().any(|w| EVERYWHERE.contains(&w.as_str())) || low.windows(3).any(|w| w == ["per", "tutti", "i"] || w == ["for", "all", "projects"]);
        let cut = low.iter().position(|w| matches!(w.as_str(), "per" | "for") || EVERYWHERE.contains(&w.as_str())).unwrap_or(low.len());
        let tail: Vec<&str> = raw[lead.len()..cut.max(lead.len())].to_vec();
        (!tail.is_empty() && tail.len() <= 4).then(|| (tail.join(" "), global))
    })
}

/// The one action of the window a part names, as the command would read it alone.
fn window_action(part: &str, actions: &[ActionItem]) -> Option<ActionHit> {
    let single = |o: Outcome| match o {
        Outcome::Actions { mut hits, .. } if hits.len() == 1 || hits.len() > 1 && hits[0].score > hits[1].score => Some(hits.swap_remove(0)),
        _ => None,
    };
    if let Some(hit) = crate::action_args::read(part).and_then(single) {
        return Some(hit);
    }
    let tokens = words::all_means_list(words::tokens(part));
    if let Some(hit) = crate::intents::read(&tokens, part).and_then(single) {
        return Some(hit);
    }
    // `fai la clean install` is `esegui …` to the palette
    let tokens: Vec<String> = tokens.into_iter().map(|w| if matches!(w.as_str(), "fai" | "do") { "esegui".into() } else { w }).collect();
    if !asks_for_action(&tokens) {
        return None;
    }
    // a verb alone (`formatta`) names the action it is the verb of
    match tokens.iter().filter(|w| !words::is_filler(w)).collect::<Vec<_>>().as_slice() {
        [verb] => crate::actions::by_verb(verb, actions),
        _ => match_actions(&tokens, actions).and_then(single),
    }
}

/// What a part does: one of the window's actions, else a notification or a merge (`avvisami`, `fai il merge della 13`).
fn step_of(part: &str, previous: Option<&Step>, actions: &[ActionItem]) -> Option<Step> {
    let low: Vec<String> = part.split_whitespace().map(|w| w.trim_matches(',').to_lowercase()).collect();
    let (when, skip) = condition(&low).unwrap_or((StepWhen::Always, 0));
    let rest = part.split_whitespace().skip(skip).collect::<Vec<_>>().join(" ");
    let rest = rest.trim_start_matches(',').trim();
    if rest.is_empty() {
        return None;
    }
    if let Some(hit) = window_action(rest, actions) {
        return Some(Step { title: hit.title.clone(), action: Action::Ide { window: "bennu".into(), id: hit.id, arg: hit.arg, what: hit.title }, when });
    }
    let deed = crate::watches::split(rest);
    let tells = deed.iter().any(|w| matches!(w.as_str(), "avvisami" | "dimmi" | "notificami" | "segnalami" | "ricordami" | "notify" | "tell" | "alert"));
    let merges = deed.iter().any(|w| matches!(w.as_str(), "merge" | "mergia" | "unisci"));
    if !tells && !merges {
        return None;
    }
    let mut action = crate::watches::action_of(&deed, None, false, actions).ok()?;
    // `avvisami` alone, after a step: about that step, and how it went
    if let (Action::Notify { title, .. }, Some(before)) = (&mut action, previous) {
        if title == "Promemoria" || title == "Reminder" {
            let how = match when {
                StepWhen::IfFailed => "fallita",
                StepWhen::IfOk => "riuscita",
                StepWhen::Always => "finita",
            };
            *title = format!("{}: {how}", before.title);
        }
    }
    let title = match &action {
        Action::Notify { title, .. } => format!("Avviso «{title}»"),
        Action::Call { what, .. } | Action::Ide { what, .. } => what.clone(),
    };
    Some(Step { action, when, title })
}

/// The steps the command says, or why one of them cannot be run. `None` when it is not a sequence.
pub fn read(text: &str, actions: &[ActionItem]) -> Option<Outcome> {
    let mut parts = parts(text);
    let saving = parts.last().and_then(|p| name_in(p));
    if saving.is_some() {
        parts.pop();
    }
    if parts.len() < 2 && saving.is_none() {
        return None;
    }
    // the first is one of the window's actions, or the sentence is something else
    let first = step_of(parts.first()?, None, actions).filter(|s| matches!(s.action, Action::Ide { .. }) && s.when == StepWhen::Always)?;
    let mut steps = vec![first];
    for part in &parts[1..] {
        // a condition is about the last step that runs anyway: `esegui i test, se passano …, altrimenti …`
        let gate = steps.iter().rev().find(|s| s.when == StepWhen::Always);
        match step_of(part, gate, actions) {
            Some(step) => steps.push(step),
            None => return Some(Outcome::Silent(Silent::plain(format!("«{part}»: non trovo un’azione da eseguire in sequenza")))),
        }
    }
    let commands = parts.join(", ");
    let shown: Vec<String> = steps
        .iter()
        .map(|s| match s.when {
            StepWhen::Always => s.title.clone(),
            StepWhen::IfOk => format!("se riesce: {}", s.title),
            StepWhen::IfFailed => format!("se fallisce: {}", s.title),
        })
        .collect();
    let why = vec![reason(&format!("{} passi in fila: {}", steps.len(), shown.join(" → ")), 0.95)];
    let (save_as, save_global) = match saving {
        Some((name, global)) => (Some(crate::rules::macro_rule(&name, &commands)), global),
        None => (None, false),
    };
    Some(Outcome::Steps { steps, save_as, save_global, why })
}

/// A macro of the rules stands for its commands (`rilascia`, `deploy ordini` for `deploy {servizio}`).
pub fn expand(text: &str) -> Option<String> {
    crate::rules::macro_named(text)
}

/// Whether the command asks to do the last one again: `ancora`, `di nuovo`, `rifallo`, `again`, `repeat`.
pub fn is_repeat(text: &str) -> bool {
    matches!(
        text.trim().trim_end_matches(['.', '!']).to_lowercase().as_str(),
        "ancora" | "di nuovo" | "rifallo" | "rifai" | "ripeti" | "ancora una volta" | "again" | "repeat" | "do it again" | "once more"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> Vec<ActionItem> {
        let item = |id: &str, title: &str| ActionItem { id: id.into(), title: title.into(), keywords: vec![] };
        vec![
            item("format", "Format file"),
            item("optimizeimports", "Optimize imports"),
            item("runtests", "Run tests"),
            item("mvncleaninstall", "Maven: clean install"),
        ]
    }

    fn steps_of(text: &str) -> (Vec<Step>, Option<String>, bool) {
        match read(text, &palette()) {
            Some(Outcome::Steps { steps, save_as, save_global, .. }) => (steps, save_as, save_global),
            other => panic!("`{text}` → {other:?}"),
        }
    }

    fn ids(steps: &[Step]) -> Vec<String> {
        steps
            .iter()
            .map(|s| match &s.action {
                Action::Ide { id, .. } => id.clone(),
                Action::Call { method, .. } => method.clone(),
                Action::Notify { .. } => "notify".into(),
            })
            .collect()
    }

    #[test]
    fn actions_in_a_row() {
        assert_eq!(ids(&steps_of("formatta, ottimizza gli import e poi esegui i test").0), ["format", "optimizeimports", "runtests"]);
        assert_eq!(ids(&steps_of("format the file, then run tests").0), ["format", "runtests"]);
    }

    #[test]
    fn a_sequence_saved_under_a_name() {
        let (steps, rule, global) = steps_of("formatta e poi fai la clean install, chiamalo rilascia");
        assert_eq!(ids(&steps), ["format", "mvncleaninstall"]);
        assert_eq!(rule.as_deref(), Some("rilascia fa: formatta, fai la clean install"));
        assert!(!global);
        let (_, rule, global) = steps_of("formatta e poi esegui i test, chiamalo verifica per tutti i progetti");
        assert_eq!(rule.as_deref(), Some("verifica fa: formatta, esegui i test"));
        assert!(global);
    }

    #[test]
    fn steps_that_depend_on_the_one_before() {
        let (steps, ..) = steps_of("esegui i test, se passano fai il merge della MR 12, altrimenti avvisami");
        assert_eq!(ids(&steps), ["runtests", "merge_mr", "notify"]);
        assert_eq!(steps.iter().map(|s| s.when).collect::<Vec<_>>(), [StepWhen::Always, StepWhen::IfOk, StepWhen::IfFailed]);
        assert!(matches!(&steps[2].action, Action::Notify { title, .. } if title == "Run tests: fallita"), "{:?}", steps[2].action);
        let (steps, ..) = steps_of("esegui i test se passano fai la clean install");
        assert_eq!(steps.iter().map(|s| s.when).collect::<Vec<_>>(), [StepWhen::Always, StepWhen::IfOk]);
    }

    #[test]
    fn code_and_single_actions_are_left_alone() {
        assert!(read("filtra ordini per stato poi ordinali per data", &palette()).is_none());
        assert!(read("formatta", &palette()).is_none());
        assert!(read("se ordine è null lancia eccezione", &palette()).is_none());
    }

    #[test]
    fn a_later_part_that_is_no_action_says_so() {
        assert!(matches!(read("formatta e poi vola sulla luna", &palette()), Some(Outcome::Silent(_))));
    }

    #[test]
    fn again_is_the_last_one() {
        assert!(is_repeat("ancora"));
        assert!(is_repeat("Di nuovo!"));
        assert!(!is_repeat("ancora gli ordini"));
    }
}
