//! How the calls a command fits are ranked, and when a tie is a question: Bennu's order of criteria by default, or weights
//! the user sets (the *Reasoning* tab) or that corrections taught (see [`learn`]).
//!
//! Every candidate is described by the same features — the rule that prefers it, the receiver at hand, the values it uses,
//! the constants that name their field, the fields named, the method's words said, how the project writes it, a declared
//! shape, what the user kept before, how often the method is called, the fields its name says, its arguments. With weights,
//! its score is their weighted sum and two scores closer than the margin are a tie; without, the criteria decide one after
//! the other, as Bennu always did.

use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};

/// The features, in the order Bennu's own ranking reads them.
pub const FEATURES: [&str; 12] = ["preferred", "at_hand", "used", "related", "named", "method_said", "project", "declared", "kept", "calls", "name_fit", "arity"];

/// A candidate, as the ranking sees it.
pub type Features = [f32; 12];

/// The weights that give Bennu's order of criteria as a sum: each one outweighs what any later one can add up to.
pub const BENNU_WEIGHTS: Features = [100.0, 30.0, 6.0, 4.0, 2.5, 1.5, 1.0, -1.0, 1.0, 0.3, 0.2, -0.05];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tuning {
    /// `None`: Bennu's order of criteria. Some: a weighted sum, in the order of [`FEATURES`].
    pub weights: Option<Vec<f32>>,
    /// Two candidates whose scores differ by less than this are a question, not a choice. With Bennu's order: equal is a tie.
    pub tie_margin: f32,
    /// A code answer less sure than this is not shown: the command says it is unsure instead. 0 shows everything.
    pub min_confidence: f32,
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning { weights: None, tie_margin: 0.0, min_confidence: 0.0 }
    }
}

impl Tuning {
    /// The weights in use for scores (Bennu's own when none were set), always of the right length.
    pub fn weights(&self) -> Features {
        match &self.weights {
            Some(w) if w.len() == FEATURES.len() => {
                let mut out = [0.0; 12];
                out.copy_from_slice(w);
                out
            }
            _ => BENNU_WEIGHTS,
        }
    }

    /// A candidate's score.
    pub fn score(&self, f: &Features) -> f32 {
        self.weights().iter().zip(f).map(|(w, x)| w * x).sum()
    }

    /// The three profiles the *Reasoning* tab offers: cautious asks more, bold guesses more.
    pub fn profile(name: &str) -> Tuning {
        match name {
            "cautious" => Tuning { weights: Some(BENNU_WEIGHTS.to_vec()), tie_margin: 1.0, min_confidence: 0.6 },
            "bold" => Tuning { weights: Some(BENNU_WEIGHTS.to_vec()), tie_margin: 0.0, min_confidence: 0.0 },
            _ => Tuning::default(),
        }
    }
}

fn store() -> &'static RwLock<Tuning> {
    static T: OnceLock<RwLock<Tuning>> = OnceLock::new();
    T.get_or_init(Default::default)
}

/// The tuning used from now on.
pub fn use_tuning(t: Tuning) {
    *store().write().unwrap_or_else(|p| p.into_inner()) = t;
}

thread_local! {
    /// A tuning for what runs on this thread only: a test's own, or a measurement comparing two.
    static HERE: std::cell::RefCell<Option<Tuning>> = const { std::cell::RefCell::new(None) };
}

/// The tuning for the test running on this thread only.
#[cfg(test)]
pub(crate) fn use_tuning_here(t: Option<Tuning>) {
    HERE.with(|x| *x.borrow_mut() = t);
}

/// Runs `f` with `t` as the tuning, on this thread only (a measurement of a tuning not saved yet).
pub fn with_tuning<T>(t: Tuning, f: impl FnOnce() -> T) -> T {
    let before = HERE.with(|x| x.replace(Some(t)));
    let out = f();
    HERE.with(|x| *x.borrow_mut() = before);
    out
}

/// The tuning in use (this thread's own, when one is set).
pub fn current() -> Tuning {
    if let Some(t) = HERE.with(|x| x.borrow().clone()) {
        return t;
    }
    store().read().unwrap_or_else(|p| p.into_inner()).clone()
}

/// What corrections teach: "this candidate, not the one ranked first". The weights are moved towards the chosen one,
/// a little each time, until it comes first (a perceptron over the features, from Bennu's weights). Pure: the caller keeps
/// the examples and the weights.
pub mod learn {
    use super::{Features, BENNU_WEIGHTS, FEATURES};
    use serde::{Deserialize, Serialize};

    /// One correction: the features of the candidate chosen and of the one that had been ranked first.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Example {
        pub command: String,
        pub chosen: Vec<f32>,
        pub ranked_first: Vec<f32>,
    }

    fn arr(v: &[f32]) -> Option<Features> {
        (v.len() == FEATURES.len()).then(|| {
            let mut a = [0.0; 12];
            a.copy_from_slice(v);
            a
        })
    }

    /// Weights that put every chosen candidate above the one it beat, as far as a few passes can, starting from Bennu's.
    pub fn weights_for(examples: &[Example]) -> Features {
        let mut w = BENNU_WEIGHTS;
        const RATE: f32 = 0.5;
        for _ in 0..20 {
            let mut wrong = 0;
            for e in examples {
                let (Some(c), Some(f)) = (arr(&e.chosen), arr(&e.ranked_first)) else { continue };
                let margin: f32 = w.iter().zip(c.iter().zip(&f)).map(|(w, (c, f))| w * (c - f)).sum();
                if margin <= 0.5 {
                    wrong += 1;
                    for i in 0..w.len() {
                        w[i] += RATE * (c[i] - f[i]);
                    }
                }
            }
            if wrong == 0 {
                break;
            }
        }
        w
    }

    /// How many examples the weights rank right.
    pub fn agreement(w: &Features, examples: &[Example]) -> usize {
        examples
            .iter()
            .filter(|e| match (arr(&e.chosen), arr(&e.ranked_first)) {
                (Some(c), Some(f)) => w.iter().zip(c.iter().zip(&f)).map(|(w, (c, f))| w * (c - f)).sum::<f32>() > 0.0,
                _ => false,
            })
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::learn::{agreement, weights_for, Example};
    use super::*;

    #[test]
    fn bennus_weights_keep_the_order_of_the_criteria() {
        // at hand outweighs everything after it at its usual size
        let mut a = [0.0; 12];
        a[1] = 1.0;
        let mut b = [0.0; 12];
        b[2] = 2.0;
        b[3] = 1.0;
        b[4] = 1.0;
        b[6] = 2.0;
        let t = Tuning { weights: Some(BENNU_WEIGHTS.to_vec()), ..Default::default() };
        assert!(t.score(&a) > t.score(&b));
    }

    #[test]
    fn corrections_move_the_weights_until_the_chosen_one_wins() {
        // the user keeps choosing what the project writes more over what is at hand
        let mut chosen = vec![0.0; 12];
        chosen[6] = 3.0;
        let mut first = vec![0.0; 12];
        first[1] = 1.0;
        let examples = vec![Example { command: "x".into(), chosen, ranked_first: first }; 3];
        assert_eq!(agreement(&BENNU_WEIGHTS, &examples), 0);
        let w = weights_for(&examples);
        assert_eq!(agreement(&w, &examples), 3);
    }

    #[test]
    fn profiles() {
        assert!(Tuning::profile("cautious").tie_margin > Tuning::profile("bold").tie_margin);
        assert_eq!(Tuning::profile("balanced"), Tuning::default());
    }
}
