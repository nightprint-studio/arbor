//! A command read into a template: the shapes whose receiver it names and whose verb it says, each filled with its words;
//! the ones every word fits are ranked, and what is still a tie becomes a question instead of a guess.
//!
//! The rank, in order: the receiver already at hand; the values the words put somewhere; the values whose constant names
//! their field; the fields named; the method's own words said; how the project writes it (how often, in how many files, how near — a declared
//! shape under every written one); how often the method is called; the fields bound that the method's name says; the fewest
//! arguments.

#![allow(clippy::result_large_err)] // a refusal is the `Err` of filling: built once per shape, its size costs nothing

// Where a command is written, and the shapes that hides or brings near.
mod site;
// How a shape fits the command, measure by measure.
mod fit;
// A shape filled with the command's words.
mod fill;
// A filled shape with its measures, and how it is written.
mod found;
// Every shape the command could mean, filled and ranked.
mod rank;
// The answer: the best shape, or a question between the tied ones.
mod answer;
// «Perché?», and why a command misses its call.
mod explain;

pub use explain::{Candidate, Explanation, Feature, Rejected};
#[cfg(test)]
pub(crate) use fit::type_fit;
pub use fit::returns_many;
pub use site::Site;
