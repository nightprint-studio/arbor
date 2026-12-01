//! Canonical entry point for `arbor-watch`'s public API.

pub use crate::store::Watches;
pub use crate::watch::{names_run, same_root, within, Action, MrGoal, Outcome, Seen, Trigger, Watch};
pub use crate::polled::{answers, away_summary, changed, grew, pipeline, remote_head, Checked, PipelineRun};
