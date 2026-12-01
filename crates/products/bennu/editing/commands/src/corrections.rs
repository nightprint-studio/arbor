//! What the field learns from how the user corrects it — kept with the remembered answers, per project:
//!
//! - **a row picked below the first** of several actions: the same words offer it first next time;
//! - **a command said again in other words** after one that was not understood: the first wording means the second.
//!
//! The window records both (with *Learn from corrections* on) through the remembered answers; here they are read back.

use crate::habits::Habits;
use crate::outcome::{reason, Outcome};

/// A command as it is compared: lower case, one space between words, no closing punctuation.
pub fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches(['?', '!', '.']).trim().to_lowercase()
}

/// The remembered answer's key for the action picked for these words.
pub fn action_key(text: &str) -> String {
    format!("action:{}", normalize(text))
}

/// The remembered answer's key for what these words were said again as.
pub fn rephrase_key(text: &str) -> String {
    format!("rephrase:{}", normalize(text))
}

/// The command said again in other words the last time these were not understood, if it was.
pub fn rephrased(habits: &dyn Habits, text: &str) -> Option<String> {
    habits.choice(&rephrase_key(text)).map(|(again, _)| again).filter(|again| normalize(again) != normalize(text))
}

/// Several actions for these words: the one picked for them last time goes first.
pub fn prefer_picked(outcome: Outcome, habits: &dyn Habits, text: &str) -> Outcome {
    let Outcome::Actions { mut hits, mut why, confidence } = outcome else { return outcome };
    if hits.len() > 1 {
        if let Some((id, _)) = habits.choice(&action_key(text)) {
            if let Some(at) = hits.iter().position(|h| h.id == id).filter(|at| *at > 0) {
                let picked = hits.remove(at);
                hits.insert(0, picked);
                why.insert(0, reason("prima quella scelta l’ultima volta con queste parole", 1.0));
            }
        }
    }
    Outcome::Actions { hits, why, confidence }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outcome::ActionHit;

    struct Remembered(&'static str, &'static str);
    impl Habits for Remembered {
        fn choice(&self, key: &str) -> Option<(String, bool)> {
            (key == self.0).then(|| (self.1.to_string(), false))
        }
    }

    fn actions(ids: &[&str]) -> Outcome {
        Outcome::Actions { hits: ids.iter().map(|id| ActionHit { id: id.to_string(), title: id.to_string(), score: 0.9, arg: None }).collect(), why: Vec::new(), confidence: 0.9 }
    }

    fn ids(o: &Outcome) -> Vec<String> {
        match o {
            Outcome::Actions { hits, .. } => hits.iter().map(|h| h.id.clone()).collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn the_row_picked_last_time_goes_first() {
        let habits = Remembered("action:apri problemi", "build-problems");
        assert_eq!(ids(&prefer_picked(actions(&["problems", "build-problems"]), &habits, "Apri  problemi?")), ["build-problems", "problems"]);
        assert_eq!(ids(&prefer_picked(actions(&["problems", "build-problems"]), &habits, "apri vulnerabilità")), ["problems", "build-problems"]);
    }

    #[test]
    fn words_said_again_mean_the_second_wording() {
        let habits = Remembered("rephrase:mostrami i rotti", "mostra problemi");
        assert_eq!(rephrased(&habits, "Mostrami i rotti").as_deref(), Some("mostra problemi"));
        assert_eq!(rephrased(&habits, "mostra problemi"), None);
    }
}
