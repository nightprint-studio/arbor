//! Stopping a search nobody is waiting for any more.
//!
//! The find panel searches as you type, so a new search per pause is the normal case — and with the
//! dependency jars in scope one scan can run for seconds. Each scan used to run to its end whatever
//! happened after it; the frontend ignored the results of a superseded one by id, but its thread kept
//! decompressing jars underneath the scan that mattered.
//!
//! Now each scan holds a [`Ticket`] for its root, and starting another scan of the same root makes
//! the older ticket stale; the walk checks it between files and stops. Per root rather than global,
//! so a search in one project window never cancels another project's.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

static NEXT: AtomicU64 = AtomicU64::new(1);
static LATEST: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

/// One scan's claim on its root.
pub(super) struct Ticket {
    root: String,
    generation: u64,
}

impl Ticket {
    /// Start a scan of `root`, superseding any scan of it still running.
    pub(super) fn begin(root: &str) -> Self {
        let generation = NEXT.fetch_add(1, Ordering::Relaxed);
        let mut latest = LATEST.lock().unwrap_or_else(|p| p.into_inner());
        latest.get_or_insert_with(HashMap::new).insert(root.to_string(), generation);
        Self { root: root.to_string(), generation }
    }

    /// Whether a newer scan of the same root has started since this one.
    pub(super) fn is_stale(&self) -> bool {
        let latest = LATEST.lock().unwrap_or_else(|p| p.into_inner());
        latest.as_ref().and_then(|m| m.get(&self.root)) != Some(&self.generation)
    }
}

#[cfg(test)]
mod tests {
    use super::Ticket;

    #[test]
    fn a_newer_scan_of_the_same_root_supersedes_the_older() {
        let first = Ticket::begin("/supersede/a");
        assert!(!first.is_stale());
        let second = Ticket::begin("/supersede/a");
        assert!(first.is_stale());
        assert!(!second.is_stale());
    }

    #[test]
    fn a_scan_of_another_root_does_not() {
        let mine = Ticket::begin("/supersede/b");
        let _other = Ticket::begin("/supersede/c");
        assert!(!mine.is_stale());
    }
}
