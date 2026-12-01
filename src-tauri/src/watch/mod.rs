//! The shell's side of watches ([`arbor_watch`]): it keeps the list, hears what the backends report, polls what no
//! backend reports by itself (merge requests), keeps the clock, and carries out what a watch says to do.
//!
//! The list is one per process, behind one lock, with the persistent watches in the profile's `watches.json`.
//! Every change is announced on [`CHANGED`] with the whole list, which is all a panel needs to stay in step.

mod act;
mod digest;
mod listen;
mod poll;

use std::sync::{Mutex, MutexGuard, OnceLock};

use arbor_watch::prelude::{Watch, Watches};
use tauri::{AppHandle, Emitter};

/// The list changed — carries every watch.
pub const CHANGED: &str = "arbor://watches-changed";

fn watches() -> MutexGuard<'static, Watches> {
    static LIST: OnceLock<Mutex<Watches>> = OnceLock::new();
    LIST.get_or_init(|| Mutex::new(Watches::open(arbor_core::prelude::arbor_profile_path("watches.json"))))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

/// Start hearing and ticking. Once, from setup.
pub fn start(app: &AppHandle) {
    listen::start(app.clone());
}

pub fn list() -> Vec<Watch> {
    watches().list().to_vec()
}

pub fn add(app: &AppHandle, watch: Watch) -> Result<Watch, String> {
    watches().add(watch.clone())?;
    announce(app);
    Ok(watch)
}

pub fn remove(app: &AppHandle, id: &str) -> bool {
    let removed = watches().remove(id).is_some();
    if removed {
        announce(app);
    }
    removed
}

/// Do an action now, not when something happens — a step of a sequence a window runs (`…, se passano fai il merge
/// della MR 12`). A repository the action left empty is `root`, the project it was asked in.
pub fn perform_now(app: &AppHandle, mut action: arbor_watch::prelude::Action, origin: &str, root: &str) {
    if let arbor_watch::prelude::Action::Call { repo: Some(repo), .. } = &mut action {
        if repo.is_empty() {
            *repo = root.to_string();
        }
    }
    act::perform(app, &action, origin, None);
}

/// Carry out what fired and say the list changed. Nothing fired, nothing said.
fn fired(app: &AppHandle, fired: Vec<Watch>, outcome: Option<act::Outcome>) {
    if fired.is_empty() {
        return;
    }
    announce(app);
    for watch in fired {
        act::fire(app, watch, outcome);
    }
}

fn announce(app: &AppHandle) {
    let _ = app.emit(CHANGED, list());
}
