//! A shape filled with the command's words, with the measures it is ranked by — and how a filled shape is written.

use std::cmp::Ordering;

use crate::expr::{Binding, Ctx, Part};
use crate::habits::Habits;
use crate::templates::Shape;
use crate::tuning::{Features, Tuning};
use crate::words::lower_camel;

/// A filled shape and its rank.
pub(super) struct Found<'a> {
    pub(super) shape: &'a Shape,
    pub(super) b: Binding,
    /// The user's rules put it first for these words (`per messaggi usa MessageArchiveService`).
    pub(super) preferred: bool,
    pub(super) at_hand: bool,
    /// The fields the command names among the ones it fills: a shape whose fields are the ones said fits better.
    pub(super) named: usize,
    pub(super) method_said: usize,
    /// The method's words said in another form: `inviate` for `invia`, `spedite` for `spedizione`.
    pub(super) lemma_said: usize,
    /// The command's verb against what the method does: 1 the same, 0 when either says nothing.
    pub(super) verb_fit: f32,
    /// A plural said against a method that gives several (or a singular against one): 1 agree, -1 disagree, 0 unknown.
    pub(super) number_fit: f32,
    /// How the project writes it: how often, in how many files, how near (0 for a declared shape).
    pub(super) project: f32,
    /// What the user did with this kind of answer before (positive: kept).
    pub(super) kept: f32,
    pub(super) calls: u32,
    pub(super) name_fit: usize,
    /// The call's result against the type the caret's place wants: 1 it is one, -1 it cannot be, 0 unknown.
    pub(super) type_fit: f32,
    /// The weighted score, with weights in use.
    pub(super) score: f32,
}

/// What the ranking read: the candidates filled and ranked, the ones set aside, the most telling failure.
pub(super) struct Ranked<'a> {
    pub(super) found: Vec<Found<'a>>,
    pub(super) rejected: Vec<(String, String)>,
    pub(super) failure: Option<(bool, Part)>,
    /// A receiver the command names has a method for the verb.
    pub(super) named: bool,
    pub(super) paged: bool,
    /// Some shape got as far as being filled.
    pub(super) any: bool,
}

impl Found<'_> {
    /// The features the ranking reads, in the order of [`FEATURES`](crate::tuning::FEATURES).
    pub(super) fn features(&self) -> Features {
        let b = |x: bool| if x { 1.0 } else { 0.0 };
        [
            b(self.preferred),
            b(self.at_hand),
            self.b.used as f32,
            self.b.related as f32,
            self.named as f32,
            self.method_said as f32,
            self.project,
            b(self.shape.synthetic),
            self.kept,
            (self.calls as f32).ln_1p(),
            self.name_fit as f32,
            self.shape.arity as f32,
            self.lemma_said as f32,
            self.verb_fit,
            self.number_fit,
            self.type_fit,
            self.b.unsaid as f32,
        ]
    }

    /// The project's weight as one number, for Bennu's own order: how it writes it, a declared shape under every written
    /// one, what the user kept.
    fn weight(&self) -> f32 {
        self.project - if self.shape.synthetic { 1.0 } else { 0.0 } + self.kept
    }

    pub(super) fn order(&self, o: &Found, tuning: &Tuning) -> Ordering {
        // weights set: the scores decide, closer than the margin is a tie
        if tuning.weights.is_some() {
            let margin = tuning.tie_margin.max(0.001);
            return if (o.score - self.score).abs() < margin { Ordering::Equal } else { o.score.total_cmp(&self.score) };
        }
        // two ways of writing the same call: how the project writes it decides first
        let same_call = self.shape.receiver_type == o.shape.receiver_type && self.shape.method == o.shape.method;
        let by_weight = || if (o.weight() - self.weight()).abs() < 0.01 { Ordering::Equal } else { o.weight().total_cmp(&self.weight()) };
        o.preferred
            .cmp(&self.preferred)
            .then(o.at_hand.cmp(&self.at_hand))
            // what the caret's place wants: a call that gives it before one that cannot
            .then(o.type_fit.total_cmp(&self.type_fit))
            .then(if same_call { by_weight() } else { Ordering::Equal })
            .then(o.b.used.cmp(&self.b.used))
            // a call that needs values the command did not say asks questions it did not invite
            .then(self.b.unsaid.cmp(&o.b.unsaid))
            .then(o.b.related.cmp(&self.b.related))
            .then(o.named.cmp(&self.named))
            .then(o.method_said.cmp(&self.method_said))
            .then(by_weight())
            .then(o.calls.cmp(&self.calls))
            .then(o.name_fit.cmp(&self.name_fit))
            .then(self.shape.arity.cmp(&o.shape.arity))
    }
}

/// The variable a receiver is reached through: the field or variable holding it, else the name it would get injected.
pub(super) fn receiver(ctx: &Ctx, habits: &dyn Habits, ty: &str) -> (String, bool) {
    match ctx.fields.iter().chain(&ctx.vars).find(|(t, _)| t == ty) {
        Some((_, n)) => (n.clone(), true),
        None => (habits.name_for(ty).unwrap_or_else(|| lower_camel(ty)), false),
    }
}

/// The call written: the receiver and every slot's value.
pub(super) fn write(shape: &Shape, b: &Binding, recv: &str) -> String {
    let mut code = shape.text.replace("⦃r⦄", recv);
    for i in (0..shape.slots.len()).rev() {
        code = code.replace(&format!("⦃{i}⦄"), b.set.get(&i).map_or("", String::as_str));
    }
    code
}
