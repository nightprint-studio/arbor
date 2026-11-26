//! `crate::dev` when the fulcrum `dev` channel is **not** compiled in (feature `fulcrum` off).
//!
//! The same public surface as the real link, so the backend routes, connects and reports without a `cfg` of
//! its own: the discovery finds nothing, and connecting answers why. [`DevChannelLink`] is uninhabited — no
//! value of it can exist, so the session slot stays empty and `pick` never routes to it; its trait methods
//! are proofs of that, not behaviour.

use std::convert::Infallible;
use std::path::Path;

use async_trait::async_trait;

use crate::game::GameLink;
use crate::target::{Capability, LiveTarget, TargetKind};

pub use crate::dev_target::{DevTarget, FoundDevGame};

/// The sentence a `dev` connection answers in this build.
const NOT_BUILT: &str = "This build of Arbor has no fulcrum `dev` channel (bennu-link was compiled without the `fulcrum` feature). \
Connect over the Bevy Remote Protocol instead (bevy_game_connect protocol `brp`).";

/// No game is ever found: there is no channel to find it on.
pub fn list_games(_dir: Option<&Path>) -> Vec<FoundDevGame> {
    Vec::new()
}

/// The link that cannot be opened in this build.
pub struct DevChannelLink {
    never: Infallible,
}

impl DevChannelLink {
    pub fn connect_blocking(_target: &DevTarget) -> Result<DevChannelLink, String> {
        Err(NOT_BUILT.to_string())
    }

    pub async fn connect(_target: DevTarget) -> Result<DevChannelLink, String> {
        Err(NOT_BUILT.to_string())
    }

    pub fn is_connected(&self) -> Option<bool> {
        match self.never {}
    }
}

impl LiveTarget for DevChannelLink {
    fn kind(&self) -> TargetKind {
        match self.never {}
    }

    fn protocol(&self) -> &str {
        match self.never {}
    }

    fn label(&self) -> String {
        match self.never {}
    }

    fn capabilities(&self) -> Vec<Capability> {
        match self.never {}
    }
}

#[async_trait]
impl GameLink for DevChannelLink {}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn connecting_says_the_channel_is_not_in_this_build_and_points_at_brp() {
        let e = DevChannelLink::connect(DevTarget::default()).await.err().expect("no link can be opened");
        assert!(e.contains("`fulcrum` feature") && e.contains("protocol `brp`"), "{e}");
    }

    #[test]
    fn the_discovery_finds_nothing() {
        assert!(list_games(None).is_empty());
    }
}
