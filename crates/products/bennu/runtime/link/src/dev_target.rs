//! The plain data of the `dev` channel link: which game to attach to, and a game the discovery found.
//!
//! Kept apart from [`crate::dev`] because it carries no fulcrum type: the backend builds a [`DevTarget`] and
//! lists [`FoundDevGame`]s whether or not the channel is compiled in (feature `fulcrum`), so the two builds of
//! `crate::dev` — the real link and the stub — share these instead of each declaring its own.

use std::path::PathBuf;

use serde::Serialize;

/// Which game to attach to.
#[derive(Debug, Clone, Default)]
pub struct DevTarget {
    /// The game's id in its discovery file. Needed only when more than one game is listening.
    pub game: Option<String>,
    /// Skip the discovery folder and connect to this loopback port.
    pub port: Option<u16>,
    /// A discovery folder other than the default one (tests; a game started with another one).
    pub dir: Option<PathBuf>,
}

/// A game found in the discovery folder and verified alive with a hello.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FoundDevGame {
    pub game: String,
    pub name: String,
    pub port: u16,
    pub pid: u32,
    /// `false`: it answers, but speaks another version of the `dev` topic.
    pub compatible: bool,
    /// What it hosts, as `ai=13,dev=1`.
    pub topics: String,
}
