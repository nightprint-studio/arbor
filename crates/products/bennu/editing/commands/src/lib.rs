//! Short commands typed in the editor, turned into code, a repository query method or an IDE action.
//!
//! Deterministic: a small Italian/English dictionary ([`words`]), the project's declarations ([`decl`]), the scope at the caret
//! ([`scope`]) and what the project and the user usually do ([`habits`]). Every result carries how sure it is and why; what the
//! words leave open is asked (several questions at once if need be), what they cannot say is refused with what could be said
//! instead. Nothing is guessed: writing the wrong filter silently is the one failure that costs more than writing nothing.
//!
//! The entry point is [`engine::answer`].

pub mod action_args;
pub mod actions;
pub mod catalog;
pub mod compose;
pub(crate) mod constructs;
pub mod decl;
pub mod docs;
pub mod engine;
pub mod expr;
pub mod fuzzy;
pub mod grammar;
pub mod habits;
pub mod hints;
pub mod inspect;
pub mod intents;
pub mod jpa;
pub mod layout;
pub mod lookups;
pub mod measure;
pub mod members;
pub mod outcome;
pub mod prelude;
pub mod questions;
pub mod recognize;
pub mod reasons;
pub mod rules;
pub(crate) mod said;
pub mod place;
pub mod project_query;
pub mod tok;
pub mod vocab;
pub mod bulk;
pub mod refactor_words;
pub mod build_goals;
pub mod data_words;
pub mod question_hints;
pub mod capabilities;
pub mod corrections;
pub(crate) mod definition;
pub mod standard;
pub mod accessors;
pub mod intent;
pub mod scope;
pub mod sort;
pub mod steps;
pub mod templates;
pub mod watches;
pub(crate) mod watch_events;
pub mod tuning;
pub mod words;

#[cfg(test)]
mod knowledge_tests;
#[cfg(test)]
mod phrasebook_tests;
#[cfg(test)]
mod robustness_tests;
#[cfg(test)]
mod sort_tests;
