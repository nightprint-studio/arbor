//! Where watches hear what they wait for: the runs' events from the backends, their console lines (only while a
//! watch wants them), and a clock — for the timed watches, the overdue ones, and the polls of the world
//! ([`super::poll`]).

use std::time::Duration;

use arbor_watch::prelude::Seen;
use serde_json::Value;
use tauri::AppHandle;

use super::act::Outcome;
use super::{announce, digest, fired, poll, watches};
use crate::ipc::event_tap::{tap, BackendEvent};

const RUN_EXIT: &str = "arbor://bennu/run-exit";
const RUN_READY: &str = "arbor://bennu/run-ready";
const RUN_OUTPUT: &str = "arbor://bennu/run-output";
/// The clock's resolution: a watch "alle 18" fires within this of 18:00.
const TICK: Duration = Duration::from_secs(15);
/// The world is asked every this many ticks — a minute: a provider's API is not ours to hammer.
const POLL_EVERY_TICKS: u32 = 4;

pub(super) fn start(app: AppHandle) {
    for topic in [RUN_EXIT, RUN_READY] {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let mut events = tap().subscribe("bennu", topic);
            while let Some(event) = events.recv().await {
                heard(&app, &event);
            }
        });
    }
    let lines_app = app.clone();
    tauri::async_runtime::spawn(async move { follow_lines(lines_app).await });
    tauri::async_runtime::spawn(async move {
        let mut ticks = 0u32;
        loop {
            tokio::time::sleep(TICK).await;
            let due = watches().take_due(arbor_scheduler::prelude::now_ms());
            fired(&app, due, None);
            digest::flush_if_back(&app);
            ticks = ticks.wrapping_add(1);
            if ticks % POLL_EVERY_TICKS == 0 && !watches().polled().is_empty() {
                let app = app.clone();
                let round = ticks / POLL_EVERY_TICKS;
                let _ = tauri::async_runtime::spawn_blocking(move || poll::round(&app, round)).await;
            }
        }
    });
}

fn heard(app: &AppHandle, event: &BackendEvent) {
    let field = |k: &str| event.payload.get(k).and_then(Value::as_str).unwrap_or("");
    let (root, label, command) = (field("root"), field("label"), field("command"));
    if event.topic == RUN_EXIT {
        let code = event.payload.get("code").and_then(Value::as_i64).map(|c| c as i32);
        let seen = Seen::RunEnded { program: event.program, root, label, command, code };
        // a run that ended in time takes its overdue watch off
        if watches().drop_ended(&seen) > 0 {
            announce(app);
        }
        let taken = watches().take_matching(&seen);
        fired(app, taken, Some(Outcome { code }));
    } else {
        let seen = Seen::ServiceReady { program: event.program, root, label, command };
        let taken = watches().take_matching(&seen);
        fired(app, taken, None);
    }
}

/// The runs' console lines, listened to only while a watch wants one: a Maven build prints thousands, and a
/// subscription costs a copy of each.
async fn follow_lines(app: AppHandle) {
    loop {
        if !watches().wants_lines() {
            tokio::time::sleep(TICK).await;
            continue;
        }
        let mut lines = tap().subscribe("bennu", RUN_OUTPUT);
        loop {
            tokio::select! {
                event = lines.recv() => {
                    let Some(event) = event else { break };
                    let field = |k: &str| event.payload.get(k).and_then(Value::as_str).unwrap_or("");
                    let seen = Seen::Line { program: event.program, label: field("label"), text: field("text") };
                    let taken = watches().take_matching(&seen);
                    fired(&app, taken, None);
                }
                _ = tokio::time::sleep(TICK) => {}
            }
            if !watches().wants_lines() {
                break;
            }
        }
    }
}
