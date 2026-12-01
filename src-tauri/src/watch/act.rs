//! What a fired watch does: tell the user, or call a backend's handler — and say how it went.

use arbor_watch::prelude::{same_root, within, Action, Watch};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use crate::AppState;

/// How the thing waited for ended, when it is a run: what the notification adds to the watch's own words.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Outcome {
    pub code: Option<i32>,
}

pub(super) fn fire(app: &AppHandle, watch: Watch, outcome: Option<Outcome>) {
    perform(app, &watch.action, &watch.origin, outcome);
}

/// Do what an action says, for the window `origin` — what a fired watch does, and a step of a sequence too.
pub(crate) fn perform(app: &AppHandle, action: &Action, origin: &str, outcome: Option<Outcome>) {
    match action {
        Action::Notify { title, message } => {
            let (level, message) = match outcome.map(|o| o.code) {
                Some(Some(0)) | None => ("success", message.clone()),
                Some(Some(code)) => ("error", join(message, &format!("exit code {code}"))),
                Some(None) => ("warning", join(message, "stopped")),
            };
            notify(app, origin, title, &message, level);
        }
        Action::Call { program, method, params, repo, what } => {
            let (app, origin) = (app.clone(), origin.to_string());
            let (program, method, params, repo, what) = (program.clone(), method.clone(), params.clone(), repo.clone(), what.clone());
            // a backend call waits on a framed reply: never on a runtime worker
            tauri::async_runtime::spawn_blocking(move || {
                let state = app.state::<AppState>();
                match call(&state, &program, &method, params, repo.as_deref()) {
                    Ok(_) => notify(&app, &origin, &what, "done", "success"),
                    Err(e) => notify(&app, &origin, &what, &e, "error"),
                }
            });
        }
        Action::Ide { window, id, arg, what } => {
            // one window runs it, as if picked from its palette — its own first, else the workspace hosting it; with
            // none open there is nobody to run it
            let Some(target) = crate::attention::windows_of(app, window).into_iter().next() else {
                notify(app, origin, what, &format!("no {window} window is open to run it"), "error");
                return;
            };
            let _ = app.emit_to(target.label(), IDE_ACTION, json!({ "target": window, "id": id, "arg": arg, "what": what }));
        }
    }
}

/// A window is asked to run one of its actions — carries `target` (the product), `id`, `arg`, `what`.
pub const IDE_ACTION: &str = "arbor://watch/ide-action";

/// `program`'s `method`, with the tab of `repo` as `tab_id` when the watch is on a repository.
pub(super) fn call(state: &AppState, program: &str, method: &str, mut params: Value, repo: Option<&str>) -> Result<Value, String> {
    if let Some(repo) = repo {
        let tab = tab_of(state, repo).ok_or_else(|| format!("{repo} is not open — open it in Corvus and the watch will go on"))?;
        if !params.is_object() {
            params = json!({});
        }
        params["tab_id"] = json!(tab);
    }
    crate::ipc::dispatch_rpc(state, program, method, params).map_err(|e| e.to_string())
}

/// The open tab that shows the repository at `repo` — or the repository a project at `repo` lives in.
pub(super) fn tab_of(state: &AppState, repo: &str) -> Option<String> {
    let tabs = crate::ipc::open_repo_tabs(state);
    let exact = tabs.iter().find(|(_, path, _)| same_root(path, repo));
    exact.or_else(|| tabs.iter().find(|(_, path, _)| within(path, repo))).map(|(tab, ..)| tab.clone())
}

/// In the window the watch was asked from, and from the system when no window of it is in front.
fn notify(app: &AppHandle, origin: &str, title: &str, message: &str, level: &str) {
    let window = if origin.is_empty() { "main" } else { origin };
    let target = (window != "main").then_some(window);
    let _ = app.emit("plugin:notification", json!({ "plugin": "Arbor", "title": title, "message": message, "level": level, "target": target }));
    crate::attention::notify(app, window, &json!({ "title": title, "body": message }));
    super::digest::note(app, title, message);
}

fn join(message: &str, more: &str) -> String {
    if message.trim().is_empty() { more.to_string() } else { format!("{message} — {more}") }
}
