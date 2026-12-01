//! What fired while the user was away, said once when they come back: "Mentre eri via: la clean install è finita,
//! la pipeline di main è fallita". The notifications themselves were shown (by the system, too); this is the list,
//! for whoever was not looking at the screen.

use std::sync::atomic::Ordering;
use std::sync::Mutex;

use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};

use crate::AppState;

/// At most this many lines kept: past it, the count says the rest.
const KEEP: usize = 20;

static AWAY: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn focused(app: &AppHandle) -> bool {
    app.state::<AppState>().app_focused.load(Ordering::Relaxed)
}

/// Remember a notification shown while no window of the app had the focus.
pub(super) fn note(app: &AppHandle, title: &str, message: &str) {
    if focused(app) {
        return;
    }
    let mut away = AWAY.lock().unwrap_or_else(|p| p.into_inner());
    away.push(if message.is_empty() || message == "done" { title.to_string() } else { format!("{title} — {message}") });
}

/// Back in front: the list of what happened, once.
pub(super) fn flush_if_back(app: &AppHandle) {
    if !focused(app) {
        return;
    }
    let lines: Vec<String> = std::mem::take(&mut *AWAY.lock().unwrap_or_else(|p| p.into_inner()));
    if let Some(message) = arbor_watch::prelude::away_summary(&lines, KEEP) {
        let _ = app.emit("plugin:notification", json!({ "plugin": "Arbor", "title": "Mentre eri via", "message": message, "level": "info" }));
    }
}


