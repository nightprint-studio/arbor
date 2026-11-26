//! # bennu-link
//!
//! The seam between Bennu's tools and the **live things** Arbor attaches to — a debugged program, a running
//! game — kept out of the backend (`bennu-be`) so it can be tested on its own, against a fake game, without
//! Tauri, Bennu's state or a window.
//!
//! | Module | What |
//! |---|---|
//! | [`target`] | [`target::LiveTarget`] and [`target::Capability`]: who a target is and what it can do. Shared by the debugger and the game. |
//! | [`game`] | [`game::GameLink`]: the operations of a *game* (screenshot, input, command, HUD…), each defaulting to "this link has no …". |
//! | [`pick`] | which link a call is routed to: `auto` (`dev` first, then BRP), `dev`, `brp`. |
//! | [`dev`] | [`dev::DevChannelLink`]: the link over the fulcrum `dev` channel (`fulcrum-dev-channel`, topic `dev`), and the discovery of games. |
//! | [`dev_target`] | [`dev_target::DevTarget`] and [`dev_target::FoundDevGame`]: the plain data of the `dev` link, the same in both builds. |
//! | [`session`] | the one `dev` session of the process and the protocol the user chose. |
//! | [`args`] | the argument structs of the game tools (with the schema descriptions an MCP client reads). |
//! | [`pose`] | the numeric pose of a node or an entity (now, or sampled over N frames with a summary), shaped for an assistant (pure). |
//! | [`numbers`] | the world as numbers: a region of the live world and the placed props (shaped for an assistant), and the summary / route of a map **file** (pure; no game needed). |
//! | [`vision`] | the picture-free ways to look at a game: the UI tree and image analysis, shaped for an assistant (pure; PNG analysis of a file on disk). |
//!
//! The Bevy Remote Protocol link is **not** here: it is the inspector's existing connection, owned by
//! `bennu-be::brp`, and it implements [`game::GameLink`] from there.
//!
//! ## Feature `fulcrum` (on by default)
//!
//! `dev`, `pose`, `numbers` and `vision` are built on fulcrum's crates (the channel protocol, image analysis,
//! traces, map scan), which are path dependencies on a checkout **outside** this repository. With the feature
//! off those four are gone, and `dev` is replaced by `dev_off.rs`: the same surface, a link that can never be
//! opened. Everything else — the trait, the routing, the BRP side — builds the same either way.

pub mod args;
pub mod dev_target;
pub mod game;
pub mod pick;
pub mod session;
pub mod target;

#[cfg(feature = "fulcrum")]
pub mod dev;
#[cfg(not(feature = "fulcrum"))]
#[path = "dev_off.rs"]
pub mod dev;

#[cfg(feature = "fulcrum")]
pub mod numbers;
#[cfg(feature = "fulcrum")]
pub mod pose;
#[cfg(feature = "fulcrum")]
pub mod vision;

pub mod prelude {
    pub use crate::args::*;
    pub use crate::dev::{list_games, DevChannelLink, DevTarget, FoundDevGame};
    pub use crate::game::{GameLink, Shot};
    pub use crate::pick::{pick, Pick, Protocol, NOT_CONNECTED};
    pub use crate::target::{summarize, unsupported, Capability, LiveTarget, TargetKind, TargetSummary};

    #[cfg(feature = "fulcrum")]
    pub use crate::numbers::{map_percorso, map_scheda, props_json, summary_json_value};
    #[cfg(feature = "fulcrum")]
    pub use crate::vision::{analyze_file, parse_ops, results_json, scratch_path, ui_json, Detail, MAX_OPS};
}
