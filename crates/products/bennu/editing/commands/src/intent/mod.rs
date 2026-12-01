//! What kind of request a command is — code to write, a question for the manual, a question about the project, an IDE
//! action, something to wait for, several actions in a row, data from the database — learned from sentences rather than
//! listed as words.
//!
//! The readers still do the reading: they take the names, the values, the slots, and they decide what is written. This
//! decides only *which kind* of reading a sentence asks for, where the readers' own word lists say nothing or the wrong
//! thing: a question for the manual without `come` or `?` (`non capisco le macro`), a request typed in shorthand
//! (`cm faccio a vedere gli errori`), a sentence no reader understood (the field then says what it looks like, instead
//! of only that it did not understand).
//!
//! A linear model over hashed features ([`model`]), trained when first asked — a few milliseconds — on the corpus
//! ([`corpus`]) and every sentence's typed-in-a-hurry variants ([`augment`]). No library, no file: the same corpus always
//! gives the same model.

mod augment;
mod corpus;
mod model;
#[cfg(test)]
mod tests;

use std::sync::OnceLock;

use serde::Serialize;

/// The kinds of request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Intent {
    /// Code to write at the caret: an expression, a method, a stream, an idiom.
    Code,
    /// A question about the IDE: the manual answers.
    Docs,
    /// A question about the project: its endpoints, beans, history, recordings.
    Project,
    /// An IDE action: open, rename, extract, replace, git.
    Action,
    /// Something to wait for, and what to do then.
    Watch,
    /// Several actions in a row, or the last again.
    Steps,
    /// Data from the project's database.
    Data,
}

impl Intent {
    pub const ALL: [Intent; 7] = [Intent::Code, Intent::Docs, Intent::Project, Intent::Action, Intent::Watch, Intent::Steps, Intent::Data];

    /// How the field says it: `una domanda sulla documentazione`.
    pub fn said(self) -> &'static str {
        match self {
            Intent::Code => "codice da scrivere",
            Intent::Docs => "una domanda sulla documentazione",
            Intent::Project => "una domanda sul progetto",
            Intent::Action => "un’azione dell’IDE",
            Intent::Watch => "un’osservazione",
            Intent::Steps => "più azioni in fila",
            Intent::Data => "una richiesta di dati",
        }
    }
}

/// What a sentence is, and how sure: the best intent, its probability, and the runner-up.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Prediction {
    pub intent: Intent,
    pub confidence: f32,
    pub second: Intent,
    pub second_confidence: f32,
}

/// The sentence as the model reads it: lower case, apostrophes as spaces, chat shorthand read back (`x` → `per`, `nn` →
/// `non`, `xké` → `perché` — [`crate::vocab`]'s, the one table every reader shares), punctuation gone (a question mark
/// remembered).
pub(crate) fn normalize(text: &str) -> (Vec<String>, bool) {
    let has_question = text.contains('?');
    let lower = text.to_lowercase().replace(['\'', '’', '`'], " ");
    let words: Vec<String> = lower
        .split(|c: char| !(c.is_alphanumeric() || c == '+' || c == '_'))
        .filter(|w| !w.is_empty())
        .map(|w| crate::vocab::expand(w, crate::vocab::Scope::Prose).to_string())
        .collect();
    (words, has_question)
}

/// How many variants of each corpus sentence are learned.
const VARIANTS: usize = 10;
const EPOCHS: usize = 8;

fn model() -> &'static model::Model {
    static MODEL: OnceLock<model::Model> = OnceLock::new();
    MODEL.get_or_init(|| {
        let mut rng = augment::Rng::new(0xA5B0);
        let mut samples = Vec::new();
        for (intent, sentences) in corpus::CORPUS.iter().chain(corpus::MORE) {
            for s in *sentences {
                let mut all = vec![s.to_string()];
                all.extend(augment::variants(s, VARIANTS, &mut rng));
                for v in all {
                    let (words, q) = normalize(&v);
                    samples.push((model::features(&words, q), *intent));
                }
            }
        }
        model::Model::train(&samples, EPOCHS)
    })
}

/// Trains the model now, on this thread: what a host calls at start-up from a thread of its own, so the first command
/// does not wait.
pub fn warm_up() {
    let _ = model();
}

/// What kind of request `text` is.
pub fn classify(text: &str) -> Prediction {
    let (words, q) = normalize(text);
    let p = model().probabilities(&model::features(&words, q));
    let mut ranked: Vec<(usize, f32)> = p.into_iter().enumerate().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    Prediction { intent: Intent::ALL[ranked[0].0], confidence: ranked[0].1, second: Intent::ALL[ranked[1].0], second_confidence: ranked[1].1 }
}
