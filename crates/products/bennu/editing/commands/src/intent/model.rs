//! The classifier itself: a multinomial logistic regression over hashed features, trained by stochastic gradient descent.
//!
//! Small on purpose. The features carry the robustness — whole words for what is said exactly, the first letters of a word
//! for its inflections (`rinomina`, `rinominare`, `rinomino`), letter trigrams for its typos (`rinomna`), word pairs for
//! phrases (`avvisami quando`), the first word for the verb that usually decides (`apri`, `avvisami`, `come`) — and a
//! linear model over them trains in milliseconds, answers in microseconds, and gives probabilities that mean something.

use super::Intent;

/// The size of the hashed feature space: collisions are rare at a few thousand distinct features.
pub(super) const DIM: usize = 1 << 15;

/// The features of a normalized sentence, each with its weight: `(index, value)`.
pub(super) fn features(words: &[String], has_question: bool) -> Vec<(usize, f32)> {
    let mut out: Vec<(usize, f32)> = Vec::new();
    let mut add = |key: &str, v: f32| out.push((hash(key) % DIM, v));
    add("bias", 1.0);
    if has_question {
        add("?", 1.0);
    }
    if let Some(first) = words.first() {
        add(&format!("f|{first}"), 1.0);
        add(&format!("fp|{}", prefix(first, 4)), 0.6);
    }
    for (i, w) in words.iter().enumerate() {
        add(&format!("w|{w}"), 1.0);
        if w.chars().count() > 4 {
            add(&format!("p|{}", prefix(w, 5)), 0.6);
        }
        if w.chars().any(|c| c.is_ascii_digit()) {
            add("num", 0.5);
        }
        let padded: Vec<char> = format!("<{w}>").chars().collect();
        for tri in padded.windows(3) {
            add(&format!("c|{}", tri.iter().collect::<String>()), 0.25);
        }
        if let Some(next) = words.get(i + 1) {
            add(&format!("b|{w} {next}"), 0.8);
        }
    }
    out
}

fn prefix(w: &str, n: usize) -> String {
    w.chars().take(n).collect()
}

/// FNV-1a: stable across runs and platforms, which the persisted nothing still relies on for a reproducible model.
fn hash(s: &str) -> usize {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h as usize
}

/// One weight per feature and intent.
pub(super) struct Model {
    weights: Vec<f32>,
}

impl Model {
    /// Trained on `samples` (features, intent): a few epochs of SGD over a fixed order, learning rate decaying, a little
    /// L2 so a rare word does not decide alone.
    pub fn train(samples: &[(Vec<(usize, f32)>, Intent)], epochs: usize) -> Model {
        let n = Intent::ALL.len();
        let mut m = Model { weights: vec![0.0; DIM * n] };
        let mut order: Vec<usize> = (0..samples.len()).collect();
        let mut rng = super::augment::Rng::new(0x5eed);
        for epoch in 0..epochs {
            // a fixed shuffle per epoch: the same corpus, the same model
            for i in (1..order.len()).rev() {
                let j = rng.below(i + 1);
                order.swap(i, j);
            }
            let rate = 0.5 / (1.0 + epoch as f32);
            for &k in &order {
                let (x, y) = &samples[k];
                let p = m.probabilities(x);
                for (c, intent) in Intent::ALL.iter().enumerate() {
                    let target = if intent == y { 1.0 } else { 0.0 };
                    let grad = p[c] - target;
                    if grad.abs() < 1e-4 {
                        continue;
                    }
                    for &(f, v) in x {
                        let w = &mut m.weights[f * n + c];
                        *w -= rate * (grad * v + 1e-5 * *w);
                    }
                }
            }
        }
        m
    }

    /// The probability of each intent, in [`Intent::ALL`]'s order.
    pub fn probabilities(&self, x: &[(usize, f32)]) -> Vec<f32> {
        let n = Intent::ALL.len();
        let mut z = vec![0f32; n];
        for &(f, v) in x {
            for (c, zc) in z.iter_mut().enumerate() {
                *zc += self.weights[f * n + c] * v;
            }
        }
        let max = z.iter().cloned().fold(f32::MIN, f32::max);
        let exp: Vec<f32> = z.iter().map(|v| (v - max).exp()).collect();
        let sum: f32 = exp.iter().sum();
        exp.into_iter().map(|e| e / sum).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn features_are_stable_and_cover_words_prefixes_letters_pairs() {
        let w: Vec<String> = ["avvisami", "quando", "finisce"].iter().map(|s| s.to_string()).collect();
        let a = features(&w, false);
        assert_eq!(a, features(&w, false), "the same sentence, the same features");
        assert!(a.len() > 20, "words, prefixes, trigrams, pairs: {}", a.len());
        assert!(a.iter().all(|(i, _)| *i < DIM));
        assert!(features(&w, true).len() == a.len() + 1, "the question mark is one more");
    }

    #[test]
    fn a_tiny_model_learns_two_classes_and_sums_to_one() {
        let s = |t: &str, i: Intent| (features(&t.split(' ').map(str::to_string).collect::<Vec<_>>(), false), i);
        let samples = vec![s("apri impostazioni", Intent::Action), s("apri terminale", Intent::Action), s("avvisami quando finisce", Intent::Watch), s("avvisami se fallisce", Intent::Watch)];
        let m = Model::train(&samples, 30);
        let p = m.probabilities(&features(&["apri".to_string(), "problemi".to_string()], false));
        assert!((p.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        let best = p.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert_eq!(Intent::ALL[best], Intent::Action, "{p:?}");
    }
}
