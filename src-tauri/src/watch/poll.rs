//! The watches no backend tells about, asked of the world once a round (a minute): merge requests and their
//! comments, pipelines, branches of the remote (every [`FETCH_EVERY_ROUNDS`]: a fetch is a network round trip),
//! addresses, files. What each answer means is [`arbor_watch::polled`]'s; this only asks.

use std::time::Duration;

use arbor_watch::prelude::{answers, changed, grew, pipeline, remote_head, Action, Checked, PipelineRun, Trigger, Watch};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use super::act;
use super::{announce, watches};
use crate::AppState;

/// A remote branch is fetched every this many rounds.
const FETCH_EVERY_ROUNDS: u32 = 5;

pub(super) fn round(app: &AppHandle, round: u32) {
    let state = app.state::<AppState>();
    // taken out of the lock first: a `for` keeps its iterator's temporaries — the guard — for the whole loop
    let waiting = watches().polled();
    for watch in waiting {
        let checked = match &watch.trigger {
            Trigger::Mr { repo, number, goal } => {
                let Ok(detail) = act::call(&state, "corvus", "get_mr_detail", json!({ "number": number }), Some(repo)) else { continue };
                let mr_state = detail.pointer("/mr/state").and_then(Value::as_str).unwrap_or("");
                let checks: Vec<&str> = detail.get("checks").and_then(Value::as_array).map(|all| all.iter().filter_map(|c| c.get("status").and_then(Value::as_str)).collect()).unwrap_or_default();
                Checked { fire: goal.reached(mr_state, &checks), mark: watch.mark.clone(), detail: String::new() }
            }
            Trigger::MrComment { repo, number } => {
                let Ok(detail) = act::call(&state, "corvus", "get_mr_detail", json!({ "number": number }), Some(repo)) else { continue };
                let count = detail.get("comments").and_then(Value::as_array).map_or(0, |c| c.len() as u64);
                grew(count, watch.mark.as_deref())
            }
            Trigger::Pipeline { repo, branch, outcome } => {
                let Ok(runs) = act::call(&state, "corvus", "fetch_ci_runs", json!({}), Some(repo)) else { continue };
                let runs: Vec<&Value> = runs.as_array().map(|a| a.iter().collect()).unwrap_or_default();
                let field = |r: &&Value, k: &str, alt: &str| r.get(k).or_else(|| r.get(alt)).and_then(Value::as_str).unwrap_or("").to_string();
                let owned: Vec<(String, String, String, String)> = runs.iter().map(|r| (field(r, "id", "id"), field(r, "status", "status"), field(r, "branch", "branch"), field(r, "created_at", "createdAt"))).collect();
                let runs: Vec<PipelineRun> = owned.iter().map(|(id, status, branch, at)| PipelineRun { id, status, branch, created_at: at }).collect();
                pipeline(*outcome, branch, &runs, watch.mark.as_deref())
            }
            Trigger::BranchMoved { repo, branch } => {
                if round % FETCH_EVERY_ROUNDS != 0 && watch.mark.is_some() {
                    continue;
                }
                if act::call(&state, "corvus", "fetch_remote", json!({ "remote": "origin" }), Some(repo)).is_err() {
                    continue;
                }
                let Ok(branches) = act::call(&state, "corvus", "list_remote_branches", json!({}), Some(repo)) else { continue };
                let Some(head) = remote_head(&branches, branch) else { continue };
                let mut c = changed(&head.0, watch.mark.as_deref());
                c.detail = head.1;
                c
            }
            Trigger::Url { url, status } => {
                let got = http_status(url);
                Checked { fire: got.is_some_and(|s| answers(*status, s)), mark: watch.mark.clone(), detail: got.map(|s| format!("HTTP {s}")).unwrap_or_default() }
            }
            Trigger::FileChanged { path } => {
                let Ok(modified) = std::fs::metadata(path).and_then(|m| m.modified()) else { continue };
                let secs = modified.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis().to_string()).unwrap_or_default();
                changed(&secs, watch.mark.as_deref())
            }
            _ => continue,
        };
        watches().set_mark(&watch.id, checked.mark.clone());
        if checked.fire {
            if let Some(mut watch) = watches().remove(&watch.id) {
                announce(app);
                with_detail(&mut watch, &checked.detail);
                act::fire(app, watch, None);
            }
        }
    }
}


/// What the check saw, said in the notification when the watch only tells.
fn with_detail(watch: &mut Watch, detail: &str) {
    if let Action::Notify { message, .. } = &mut watch.action {
        if message.is_empty() && !detail.is_empty() {
            *message = detail.to_string();
        }
    }
}

/// The status an address answers with, within a few seconds; `None` when nothing answers.
fn http_status(url: &str) -> Option<u16> {
    let url = if url.contains("://") { url.to_string() } else { format!("http://{url}") };
    tauri::async_runtime::block_on(async {
        let client = reqwest::Client::builder().timeout(Duration::from_secs(5)).build().ok()?;
        client.get(&url).send().await.ok().map(|r| r.status().as_u16())
    })
}

