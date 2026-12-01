//! Watches: *when this happens, do that*.
//!
//! "Avvisami quando finisce la clean install", "dimmi quando il microservizio è partito", "quando la MR 12 è
//! chiusa fai il merge della 13", "alle 18 ricordami di fare il push". Each is a [`Watch`]: a [`Trigger`] — what
//! to wait for — and an [`Action`] — what to do then.
//!
//! This crate is the data and the rules, nothing that waits: whether an event a backend reported is what a watch
//! waits for ([`Seen`], [`Trigger::matches`]), whether a merge request reached the state wanted
//! ([`MrGoal::reached`]), when a timed watch is due, and the list itself ([`Watches`]) with the persistent ones
//! mirrored to a file. The shell drives it: it listens to the backends, polls the providers, keeps the clock, and
//! carries out the actions.

pub mod polled;
pub mod prelude;
pub mod store;
pub mod watch;

#[cfg(test)]
mod tests;
