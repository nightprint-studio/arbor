//! The watches, with the persistent ones mirrored to a file.
//!
//! One list, owned by whoever drives it (the shell holds it behind a lock). Every change to a persistent watch
//! rewrites the file through a temp file; a watch on a run never reaches it. A file that cannot be read starts an
//! empty list, and is left as it is until the next change.

use std::path::PathBuf;

use arbor_scheduler::prelude::{next_after, write_json_atomic, Recurrence};

use crate::watch::{Seen, Trigger, Watch};

#[derive(Debug, Default)]
pub struct Watches {
    path: Option<PathBuf>,
    list: Vec<Watch>,
}

impl Watches {
    /// The list kept in `path`, with what the file holds.
    pub fn open(path: PathBuf) -> Self {
        let list = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<Watch>>(&text).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(Watch::persistent)
            .collect();
        Self { path: Some(path), list }
    }

    /// A list kept nowhere — for tests.
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// Every watch, oldest first.
    pub fn list(&self) -> &[Watch] {
        &self.list
    }

    pub fn add(&mut self, watch: Watch) -> Result<(), String> {
        let persistent = watch.persistent();
        self.list.push(watch);
        if persistent { self.save() } else { Ok(()) }
    }

    pub fn remove(&mut self, id: &str) -> Option<Watch> {
        let at = self.list.iter().position(|w| w.id == id)?;
        let watch = self.list.remove(at);
        if watch.persistent() {
            let _ = self.save();
        }
        Some(watch)
    }

    /// The watches `seen` fires, taken off the list: what waits on an event waits for it once.
    pub fn take_matching(&mut self, seen: &Seen<'_>) -> Vec<Watch> {
        let (fired, kept): (Vec<Watch>, Vec<Watch>) = std::mem::take(&mut self.list).into_iter().partition(|w| w.matches(seen));
        self.list = kept;
        if fired.iter().any(Watch::persistent) {
            let _ = self.save();
        }
        fired
    }

    /// The timed watches due at `now_ms`. One that happens once leaves the list; one that repeats moves to its
    /// next time after now — the times it missed while nothing was running are not owed.
    pub fn take_due(&mut self, now_ms: i64) -> Vec<Watch> {
        let mut due = Vec::new();
        let mut changed = false;
        self.list.retain_mut(|w| {
            let recurrence = match &w.trigger {
                Trigger::At { recurrence } => Some(recurrence.clone()),
                // still running at its time: it fires, once
                Trigger::Overdue { .. } => None,
                _ => return true,
            };
            if w.next_ms.map_or(true, |at| at > now_ms) {
                return true;
            }
            changed = true;
            due.push(w.clone());
            let Some(recurrence) = recurrence.filter(|r| !matches!(r, Recurrence::Once { .. })) else { return false };
            w.next_ms = next_after(&recurrence, now_ms).ok().flatten();
            w.next_ms.is_some()
        });
        if changed {
            let _ = self.save();
        }
        due
    }

    /// When the next timed watch is due, if any is.
    pub fn next_due_ms(&self) -> Option<i64> {
        self.list.iter().filter_map(|w| w.next_ms).min()
    }

    /// The watches on merge requests: what has to be asked of the providers.
    pub fn on_merge_requests(&self) -> Vec<Watch> {
        self.list.iter().filter(|w| matches!(w.trigger, Trigger::Mr { .. })).cloned().collect()
    }

    /// The watches the driver has to ask the world about (merge requests, pipelines, branches, addresses, files).
    pub fn polled(&self) -> Vec<Watch> {
        self.list.iter().filter(|w| w.polled()).cloned().collect()
    }

    /// Whether any watch waits on a run's console lines — the driver listens to them only then.
    pub fn wants_lines(&self) -> bool {
        self.list.iter().any(|w| matches!(w.trigger, Trigger::LogLine { .. }))
    }

    /// Takes off, unfired, the overdue watches `seen` (a run ending) answers.
    pub fn drop_ended(&mut self, seen: &Seen<'_>) -> usize {
        let before = self.list.len();
        self.list.retain(|w| !w.ended_by(seen));
        before - self.list.len()
    }

    /// What a polled watch saw last; kept on disk with it.
    pub fn set_mark(&mut self, id: &str, mark: Option<String>) {
        let Some(w) = self.list.iter_mut().find(|w| w.id == id) else { return };
        if w.mark != mark {
            w.mark = mark;
            if w.persistent() {
                let _ = self.save();
            }
        }
    }

    fn save(&self) -> Result<(), String> {
        let Some(path) = &self.path else { return Ok(()) };
        let kept: Vec<&Watch> = self.list.iter().filter(|w| w.persistent()).collect();
        write_json_atomic(path, &kept)
    }
}
