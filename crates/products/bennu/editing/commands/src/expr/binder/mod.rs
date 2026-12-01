//! The binder: a statement's words bound to the slots of one call — the setters of a filter's builder, or a method's
//! parameters. Fields are named by their words (or roughly), values go where their type and their name say, a text runs
//! to the next word the engine knows, a negation excludes, a date said in words goes to a date; what is still open is
//! asked, never guessed.

// How a word names a slot: exactly, by a name of several words, or roughly.
mod naming;
// The values the words leave open: taken from what is at hand, remembered, or written as an exclusion.
mod fill;
// The walk over the words, one step per way a value is said.
mod walk;

use std::collections::{BTreeMap, HashSet};

use super::{Ctx, Mode, Part};
use crate::decl::Decls;
use crate::habits::Habits;
use crate::outcome::{Ask, Reason};

pub(super) use naming::preferred;

/// A slot a command word fills: a setter of a builder, or a parameter.
#[derive(Debug, Clone)]
pub(super) struct SlotDef {
    pub(super) name: String,
    pub(super) ty: String,
    /// The slot this one sits inside: a setter of the builder of that slot's type (`customer(CustomerRef.builder().city(…))`).
    pub(super) parent: Option<usize>,
    /// The words the project says this field with beside its name (its javadoc, its column).
    pub(super) aliases: Vec<String>,
    /// The factory a value goes through to fit (`PredicateFilters.exact_value` for a `PredicateFilter<OrderState>` setter,
    /// whose slot then takes an `OrderState`).
    pub(super) wrap: Option<String>,
    /// The factory that makes the wrapper exclude a value (`NotFilter.not_value`), for `non in bozza`.
    pub(super) wrap_not: Option<String>,
    /// The factory that makes it match a part of a text (`LikeFilter.like_value`), for `codice like A1`.
    pub(super) wrap_like: Option<String>,
}

impl SlotDef {
    /// `city`, or `customer.city` inside another slot: how the reasons name it.
    pub(super) fn label(&self, slots: &[SlotDef]) -> String {
        match self.parent {
            Some(p) => format!("{}.{}", slots[p].name, self.name),
            None => self.name.clone(),
        }
    }
}

/// The words bound to one candidate's slots.
#[derive(Debug, Default)]
pub(super) struct Bound {
    /// slot index → argument (may hold `⟦n⟧`)
    pub(super) set: BTreeMap<usize, String>,
    pub(super) asks: Vec<Ask>,
    pub(super) why: Vec<Reason>,
    pub(super) values: Vec<String>,
    pub(super) params: Vec<(String, String)>,
    pub(super) told: Vec<String>,
    /// value words used
    pub(super) used: usize,
    /// values put in a field their constant's name or class names (`STATO_BOZZA` in `stato`): how surely this is the call
    pub(super) related: usize,
}

pub(super) struct Binder<'a> {
    pub(super) decls: &'a Decls,
    pub(super) ctx: &'a Ctx,
    pub(super) habits: &'a dyn Habits,
    pub(super) mode: Mode,
    /// The builder's type, for the keys of remembered answers; empty for plain parameters.
    pub(super) owner: &'a str,
    pub(super) builder: bool,
    /// Per slot, the owner the project writes its constants with (`Frame` for `Frame.ITEM_OBJECT`): of several constants of
    /// that name, the one of this owner. Empty when nothing is known; [`TEXT_ONLY`] for a text slot the project never passes
    /// a constant.
    pub(super) hints: &'a [String],
    /// A negated value is kept as the value marked [`NOT`] (a condition), instead of needing a setter that excludes.
    pub(super) negatable: bool,
}

/// What the binding has read so far, word after word.
#[derive(Default)]
pub(super) struct Walk {
    pub(super) b: Bound,
    /// The field named whose value the next words are.
    pub(super) pending: Option<usize>,
    /// …and it was named after a `non`.
    pub(super) pending_not: bool,
    /// The object a word named (`cliente` for a `customer` slot that has its own builder): the next words look inside it
    /// first.
    pub(super) inside: Option<usize>,
    /// The words a negation applies to.
    pub(super) negated: HashSet<usize>,
    /// How many of them excluded a value: fewer than the negations is a negation that excluded nothing.
    pub(super) excluded: usize,
}

/// A value negated in a condition (`non bozza`): `NOT` + the value.
pub(crate) const NOT: char = '\u{1}';
/// A date a condition starts from (`ultimi 7 giorni`): `AFTER` + the date.
pub(crate) const AFTER: char = '\u{2}';
/// A value already written through its factory (the «not» one, the «like» one): not wrapped again. A mark of its own: a
/// condition's date and a wrapped value never share one.
pub(super) const WRAPPED: char = '\u{3}';

/// The words on an entity's fields, for a condition or an object: what is set, negations kept as values marked [`NOT`], a
/// date said in words as one marked [`AFTER`]. Fields not said stay out.
#[allow(clippy::too_many_arguments)]
pub(crate) fn bind_fields(decls: &Decls, ctx: &Ctx, habits: &dyn Habits, owner: &str, fields: &[(String, String)], words: &[String], subject: &HashSet<String>) -> Result<Binding, Part> {
    let defs: Vec<SlotDef> = fields.iter().map(|(ty, name)| SlotDef { name: name.clone(), ty: ty.clone(), parent: None, aliases: decls.aliases_of(owner, name).to_vec(), wrap: None, wrap_not: None, wrap_like: None }).collect();
    let binder = Binder { decls, ctx, habits, mode: Mode::Expr, owner: "", builder: false, hints: &[], negatable: true };
    binder.bind(&defs, words, subject).map(Binding::from)
}

/// The hint of a text slot the project only ever fills with a literal.
pub(crate) const TEXT_ONLY: &str = "\"";

/// What the command's words come to on a set of slots.
#[derive(Debug, Default)]
pub(crate) struct Binding {
    /// slot index → argument (`⟦n⟧` for a question)
    pub set: BTreeMap<usize, String>,
    pub asks: Vec<Ask>,
    pub why: Vec<Reason>,
    pub told: Vec<String>,
    /// The values fixed, for names: `Draft`, `NotDraft`.
    pub values: Vec<String>,
    /// Fields named without a value, in a method: its parameters.
    pub params: Vec<(String, String)>,
    /// Value words used.
    pub used: usize,
    pub related: usize,
    /// Values the call needs that the command did not say, each asked: questions the command did not invite.
    pub unsaid: usize,
}

impl From<Bound> for Binding {
    fn from(b: Bound) -> Self {
        Binding { set: b.set, asks: b.asks, why: b.why, told: b.told, values: b.values, params: b.params, used: b.used, related: b.related, unsaid: 0 }
    }
}

/// The binding on plain slots (`(name, type)`): values by type, fields by name, constants by the field they name, strings
/// after their field, flags, negations. `hints` is, per slot, the owner the project writes its constants with. `Err` is why
/// the words do not fit, with the word that stopped them when one did.
#[allow(clippy::too_many_arguments)]
pub(crate) fn bind_slots(decls: &Decls, ctx: &Ctx, habits: &dyn Habits, mode: Mode, slots: &[(String, String)], hints: &[String], words: &[String], subject: &HashSet<String>) -> Result<Binding, Part> {
    let defs: Vec<SlotDef> = slots.iter().map(|(name, ty)| SlotDef { name: name.clone(), ty: ty.clone(), parent: None, aliases: Vec::new(), wrap: None, wrap_not: None, wrap_like: None }).collect();
    let binder = Binder { decls, ctx, habits, mode, owner: "", builder: false, hints, negatable: false };
    binder.bind(&defs, words, subject).map(Binding::from)
}
