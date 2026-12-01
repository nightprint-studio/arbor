//! `watches` domain — "when this happens, do that" ([`crate::watch`]): add one a command read out of a sentence,
//! list them, drop one. Every change is announced on `arbor://watches-changed`.

use arbor_watch::prelude::{Action, Trigger, Watch};
use serde_json::Value;

use crate::error::AppError;
use crate::ipc::platform;
use crate::AppState;

fn app(state: &AppState) -> Result<tauri::AppHandle, AppError> {
    state.app_handle().ok_or_else(|| AppError::Other("the app is not ready yet".into()))
}

/// A watch from its parts. `when` (the friendly time a sentence gave, `{"kind":"next","time":"18:00"}`) stands for
/// a timed trigger, and is turned into one here, where the clock is. A sentence says "la MR 12", never which
/// repository: `root`, the project it was typed in, fills what it left empty.
#[platform::handler(program = "platform")]
fn watch_add(
    state: &AppState,
    said: String,
    trigger: Option<Trigger>,
    when: Option<Value>,
    action: Action,
    origin: Option<String>,
    root: Option<String>,
) -> Result<Watch, AppError> {
    let now = arbor_scheduler::prelude::now_ms();
    let root = root.unwrap_or_default();
    let mut action = action;
    if let Action::Call { repo: Some(repo), .. } = &mut action {
        if repo.is_empty() {
            *repo = root.clone();
        }
    }
    let trigger = match (trigger, when) {
        (Some(trigger), _) => in_project(trigger, &root),
        (None, Some(when)) => Trigger::At { recurrence: arbor_scheduler::prelude::when_to_recurrence(&when, now).map_err(AppError::Other)? },
        (None, None) => return Err(AppError::Other("say what to wait for".into())),
    };
    let watch = Watch::new(said, trigger, action, now).map_err(AppError::Other)?.from_window(origin.unwrap_or_default());
    crate::watch::add(&app(state)?, watch).map_err(AppError::Other)
}

/// Do an action now — a step of a sequence that is not one of the window's own: a notification, a merge.
#[platform::handler(program = "platform")]
fn watch_do(state: &AppState, action: Action, origin: Option<String>, root: Option<String>) -> Result<(), AppError> {
    crate::watch::perform_now(&app(state)?, action, &origin.unwrap_or_default(), &root.unwrap_or_default());
    Ok(())
}

/// What a sentence left to the project it was typed in: the repository of a merge request, a pipeline, a branch; the
/// folder a file is named from.
fn in_project(trigger: Trigger, root: &str) -> Trigger {
    let or_root = |repo: String| if repo.is_empty() { root.to_string() } else { repo };
    match trigger {
        Trigger::Mr { repo, number, goal } => Trigger::Mr { repo: or_root(repo), number, goal },
        Trigger::MrComment { repo, number } => Trigger::MrComment { repo: or_root(repo), number },
        Trigger::Pipeline { repo, branch, outcome } => Trigger::Pipeline { repo: or_root(repo), branch, outcome },
        Trigger::BranchMoved { repo, branch } => Trigger::BranchMoved { repo: or_root(repo), branch },
        Trigger::FileChanged { path } if !std::path::Path::new(&path).is_absolute() && !root.is_empty() => {
            Trigger::FileChanged { path: resolve_file(root, &path) }
        }
        other => other,
    }
}

/// A file named by its name or a relative path: under the project root, or — `application.yml` said alone — the
/// first file of that name in it.
fn resolve_file(root: &str, path: &str) -> String {
    let direct = std::path::Path::new(root).join(path);
    if direct.exists() || path.contains('/') || path.contains('\\') {
        return direct.to_string_lossy().replace('\\', "/");
    }
    let mut stack = vec![std::path::PathBuf::from(root)];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if !matches!(name.as_str(), "target" | "build" | "node_modules" | ".git" | "out" | "bin") {
                    stack.push(p);
                }
            } else if name.eq_ignore_ascii_case(path) {
                return p.to_string_lossy().replace('\\', "/");
            }
        }
    }
    direct.to_string_lossy().replace('\\', "/")
}

#[platform::handler(program = "platform")]
fn watch_list(_state: &AppState) -> Result<Vec<Watch>, AppError> {
    Ok(crate::watch::list())
}

#[platform::handler(program = "platform")]
fn watch_remove(state: &AppState, id: String) -> Result<bool, AppError> {
    Ok(crate::watch::remove(&app(state)?, &id))
}
