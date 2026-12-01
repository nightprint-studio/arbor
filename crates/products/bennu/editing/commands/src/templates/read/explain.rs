//! «Perché?»: every candidate of a command with its score and features, the ones set aside with why — and, for measuring,
//! why a command does not come back as the call it describes.

use std::collections::HashSet;

use super::fill::fill_shape;
use super::fit::method_words_said;
use super::found::{receiver, write};
use super::site::{is_test_path_of, Site};
use crate::decl::{subject_of, Decls};
use crate::expr::{Ctx, Mode, Part};
use crate::grammar::{action_of, Action};
use crate::habits::Habits;
use crate::outcome::fill;
use crate::scope::Scope;
use crate::templates::{Shape, Templates};
use crate::tuning::FEATURES;
use crate::words::{self, names};

/// «Perché?»: the candidates of a command, best first, and the ones set aside.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Explanation {
    pub candidates: Vec<Candidate>,
    pub rejected: Vec<Rejected>,
    /// The weights in use, in the order of [`FEATURES`].
    pub weights: Vec<f32>,
    /// Whether they are the user's (or learned) rather than Bennu's order.
    pub custom: bool,
    /// How each word of the command was read (set by the caller, which has the whole sentence).
    pub reading: Vec<crate::outcome::Word>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Candidate {
    /// `Type.method`
    pub label: String,
    pub code: String,
    pub score: f32,
    /// Its share among the candidates, from how far ahead it is.
    pub confidence: f32,
    pub features: Vec<Feature>,
    /// The project writes it (not only declared).
    pub written: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Feature {
    pub name: String,
    pub value: f32,
    /// What it adds to the score, with the weights in use.
    pub contribution: f32,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Rejected {
    pub label: String,
    pub why: String,
}

impl Templates {
    /// «Perché?»: every candidate with its score, its features and its confidence, best first, and the ones set aside
    /// with why.
    #[allow(clippy::too_many_arguments)]
    pub fn explain(&self, decls: &Decls, ctx: &Ctx, tokens: &[String], habits: &dyn Habits, mode: Mode, action: Action, site: Site) -> Explanation {
        let tuning = crate::tuning::current();
        let r = self.rank(decls, ctx, tokens, habits, mode, action, site, &tuning);
        let weights = tuning.weights();
        let scores: Vec<f32> = r.found.iter().map(|f| f.score).collect();
        // a confidence from the scores: how far ahead of the others each one is
        let top = scores.iter().copied().fold(f32::MIN, f32::max);
        let exp: Vec<f32> = scores.iter().map(|s| ((s - top) / 2.0).exp()).collect();
        let sum: f32 = exp.iter().sum();
        let candidates = r
            .found
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let feats = f.features();
                Candidate {
                    label: format!("{}.{}", f.shape.receiver_type, f.shape.method),
                    code: fill(&write(f.shape, &f.b, &receiver(ctx, habits, &f.shape.receiver_type).0), &f.b.asks, &[]),
                    score: f.score,
                    confidence: if sum > 0.0 { exp[i] / sum } else { 0.0 },
                    features: FEATURES.iter().zip(feats.iter().zip(&weights)).map(|(n, (x, w))| Feature { name: n.to_string(), value: *x, contribution: x * w }).collect(),
                    written: !f.shape.synthetic,
                }
            })
            .collect();
        Explanation { candidates, rejected: {
            // one row per call and reason: overloads and shapes of one method set aside for the same reason are one
            let mut seen = HashSet::new();
            r.rejected.into_iter().filter(|r| seen.insert(r.clone())).map(|(label, why)| Rejected { label, why }).collect()
        }, weights: weights.to_vec(), custom: tuning.weights.is_some(), reading: Vec::new() }
    }

    /// The features of the candidate `label` (`Type.method`) and of the one ranked first, for a correction.
    #[allow(clippy::too_many_arguments)]
    pub fn correction(&self, decls: &Decls, ctx: &Ctx, tokens: &[String], habits: &dyn Habits, mode: Mode, action: Action, site: Site, label: &str) -> Option<(Vec<f32>, Vec<f32>)> {
        let tuning = crate::tuning::current();
        let r = self.rank(decls, ctx, tokens, habits, mode, action, site, &tuning);
        let first = r.found.first()?;
        let chosen = r.found.iter().find(|f| format!("{}.{}", f.shape.receiver_type, f.shape.method) == label)?;
        Some((chosen.features().to_vec(), first.features().to_vec()))
    }

    /// Why the command does not come back as the call it describes — a cause in a few words, for measuring. `receiver_type` and
    /// `method` are the call's; its own shape is the one of that receiver and method written in `file` with `values` slots.
    #[allow(clippy::too_many_arguments)]
    pub fn diagnose(&self, decls: &Decls, scope: &Scope, tokens: &[String], habits: &dyn Habits, receiver_type: &str, method: &str, values: usize, file: &str) -> &'static str {
        let own: Vec<&Shape> = self.shapes.iter().filter(|s| s.receiver_type == receiver_type && s.method == method && s.files.contains_key(file) && s.slots.len() == values).collect();
        let Some(shape) = own.iter().find(|s| s.files.len() > 1).or(own.first()) else {
            let same_call = self.shapes.iter().filter(|s| s.receiver_type == receiver_type && s.method == method).collect::<Vec<_>>();
            return if same_call.is_empty() {
                "its call is no template (no shape of that receiver and method)"
            } else if same_call.iter().any(|s| s.files.contains_key(file)) {
                "its call is no template (a shape with other slots)"
            } else {
                "its call is no template (shapes of it only elsewhere)"
            };
        };
        if shape.files.len() == 1 {
            return "written only in this file";
        }
        let subject = subject_of(&shape.receiver_type);
        if !subject.iter().any(|s| tokens.iter().any(|t| names(t, s))) {
            return "the receiver is not said";
        }
        let verb = tokens.iter().find_map(|w| words::verb(w));
        match (verb, action_of(&shape.method)) {
            (Some(v), Some(a)) if v != a => return "the verb says another action",
            (None, Some(a)) if a != Action::Find => return "no verb, and the method is not a search",
            (_, None) if method_words_said(shape, decls, tokens) == 0 => return "the method has no verb and its words are not said",
            _ => {}
        }
        let ctx = Ctx::of(&scope);
        let why = match fill_shape(shape, decls, &ctx, habits, Mode::Expr, tokens, is_test_path_of(file)) {
            Ok(_) => return "another shape answered first",
            Err(Part::Silent(s, _)) => s.why,
            Err(Part::Code(_)) => String::new(),
        };
        match why.as_str() {
            w if w.contains("che il progetto passa qui") => "a library constant not said as the project writes it",
            w if w.starts_with("non capito") => "a word fits no slot of its shape",
            w if w.contains("non è un valore") => "a value is not of its slot's type",
            w if w.contains("non ha un valore") => "a slot named without a value",
            w if w.contains("due valori") => "two values for one slot",
            w if w.contains("esclud") || w.contains("negazione") => "a negation",
            w if w.contains("pagin") => "a paging word",
            w if w.contains("nomina il campo") || w.contains("più parametri") => "a value for several slots",
            w if w.contains("argomenti") => "the arguments do not add up",
            "" => "the binder wrote a call, not values",
            _ => "the words do not fit (other)",
        }
    }
}
