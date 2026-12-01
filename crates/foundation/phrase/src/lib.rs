//! `arbor-phrase` — reading what a person asks for, in Italian or English, without a language model.
//!
//! ```text
//! "i 10 clienti di Milano con più di 5 ordini nell'ultimo anno, dal più recente"
//!   → Query { action: Find, subject: "cliente", filters: citta = Milano AND count(ordine) > 5 AND
//!             date in last 1 year, order: date desc, limit: 10 }
//! ```
//!
//! ## How it reads
//!
//! The way translation and search engines read before neural models did: **morphology** first
//! (every word reduced to its lemma and part of speech — `ordinati` → `ordinare`, verb, participle;
//! `degli` → `di` + article), then a **shallow parse** that recognises the constructions a request is
//! made of — a quantity (`i primi 10`), a comparison (`più di 5`, `tra 10 e 20`), a time span (`della
//! settimana scorsa`), an ordering (`dal più recente`), a grouping (`per ogni cliente`) — and leaves
//! the content words in between as **phrases** for the host to bind.
//!
//! Binding is the host's: only it knows that `cliente` is the table `CLIENTI`, the entity `Customer`
//! or a git author. This crate never decides that, which is what lets one reader serve Picus (SQL),
//! Bennu (Java) and Corvus (git) alike.
//!
//! ## Refuse rather than guess
//!
//! A construction that does not parse is left as words, not forced into the nearest shape. A frame
//! the reader is unsure of says so ([`query::Query::unsure`]) and a host asks instead of acting.
//!
//! ## Lexicon
//!
//! A small built-in lexicon covers the function words and the vocabulary of data requests; the
//! rest is lemmatised by rule. A full morphological dictionary (Morph-it! for Italian, one
//! `form<TAB>lemma<TAB>features` line per inflected form) can be loaded with
//! [`lexicon::Lexicon::load_morphit`] and is then consulted first.
//!
//! ## Public API: use the [`prelude`]

pub mod dictionary;
pub mod fuzzy;
pub mod grammar;
pub mod identifier;
pub mod inflect;
pub mod lexicon;
pub mod number;
pub mod prelude;
pub mod query;
pub mod text;
pub mod time;
pub mod vocab;
pub mod when;

#[cfg(test)]
mod tests;
