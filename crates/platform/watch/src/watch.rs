//! A watch as data, and the rules that say when it fires.

use std::sync::atomic::{AtomicU64, Ordering};

use arbor_scheduler::prelude::{next_after, validate_recurrence, Recurrence};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What a watch waits for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Trigger {
    /// A run a backend started — a build, a test suite, a program — ended. `words` name it (`clean install`,
    /// `OrderApplication`) and are looked for in its label and command line; empty, any run of `program` will do.
    RunEnded {
        program: String,
        #[serde(default)]
        root: Option<String>,
        #[serde(default)]
        words: String,
        #[serde(default)]
        outcome: Outcome,
    },
    /// A service a backend launched said it is up (`Started OrderApplication in 4.2 seconds`).
    ServiceReady {
        program: String,
        #[serde(default)]
        root: Option<String>,
        #[serde(default)]
        words: String,
    },
    /// A merge request of the repository at `repo` reached `goal`.
    Mr { repo: String, number: u64, goal: MrGoal },
    /// A time: once, or every day, week, interval.
    At { recurrence: Recurrence },
    /// A pipeline of a branch of the repository at `repo` ended the way wanted (`quando la pipeline di main fallisce`).
    /// Only a run that ends after the watch was made counts — see [`Watch::mark`].
    Pipeline {
        repo: String,
        branch: String,
        #[serde(default)]
        outcome: Outcome,
    },
    /// A merge request got a comment it did not have when the watch was made.
    MrComment { repo: String, number: u64 },
    /// A branch of the remote moved: someone pushed (`quando qualcuno pusha su develop`).
    BranchMoved { repo: String, branch: String },
    /// A line of a run's console holds `pattern` (`se nel log compare OutOfMemory`).
    LogLine {
        program: String,
        #[serde(default)]
        words: String,
        pattern: String,
    },
    /// An address answers (`quando localhost:8080/health risponde`): with `status`, or any 2xx.
    Url {
        url: String,
        #[serde(default)]
        status: Option<u16>,
    },
    /// A file of the project changed on disk (`quando cambia application.yml`).
    FileChanged { path: String },
    /// A run is still going at `at_ms` (`avvisami se la build dura più di 10 minuti`); its end first takes the watch
    /// off unfired.
    Overdue {
        program: String,
        #[serde(default)]
        words: String,
        minutes: u64,
    },
}

/// Which ends of a run a watch is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    #[default]
    Any,
    Success,
    Failure,
}

/// The state of a merge request a watch waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MrGoal {
    /// No longer open — merged or closed: "quando è chiusa".
    Closed,
    /// Merged, not merely closed.
    Merged,
    /// Its checks (the pipeline) finished, however they went.
    ChecksDone,
}

impl MrGoal {
    /// Whether a merge request in `state` (`open` / `closed` / `merged`) whose checks are in `checks`
    /// (`pending` / `running` / `success` / `failed` / …) is where this goal waits for it.
    pub fn reached(self, state: &str, checks: &[&str]) -> bool {
        match self {
            MrGoal::Closed => state == "closed" || state == "merged",
            MrGoal::Merged => state == "merged",
            // no checks at all is not "finished": a pipeline that has not been created yet looks like that
            MrGoal::ChecksDone => !checks.is_empty() && checks.iter().all(|c| !matches!(*c, "pending" | "running" | "queued" | "created")),
        }
    }
}

/// What a watch does when it fires.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    /// Tell the user: in the app, and from the system when the app is not in front.
    Notify { title: String, message: String },
    /// Call a backend's handler — `corvus` `merge_mr` `{ number: 13 }`. With `repo`, the tab that has that
    /// repository open is passed as `tab_id`. `what` says it in words, for the list and the outcome.
    Call {
        program: String,
        method: String,
        #[serde(default)]
        params: Value,
        #[serde(default)]
        repo: Option<String>,
        what: String,
    },
    /// Run one of a window's own actions — the palette entry `id` of `window` (`mvncleaninstall` in `bennu`), with
    /// `arg` — as if picked there: its console, its progress, its errors are the window's.
    Ide {
        window: String,
        id: String,
        #[serde(default)]
        arg: Option<String>,
        what: String,
    },
}

/// One watch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Watch {
    pub id: String,
    /// The sentence it was made from, as typed: what the list shows.
    pub said: String,
    pub trigger: Trigger,
    pub action: Action,
    pub created_ms: i64,
    /// For a timed watch, when it fires next.
    #[serde(default)]
    pub next_ms: Option<i64>,
    /// The window it was asked from (`bennu`, `main`, …): where it reports back. Empty, the main one.
    #[serde(default)]
    pub origin: String,
    /// What a polled watch saw last, so only what changes after it counts: the pipeline run already over, the
    /// number of comments, the branch's commit, the file's modification time. `None` until first polled.
    #[serde(default)]
    pub mark: Option<String>,
}

impl Watch {
    /// A new watch, checked; a timed one gets its first time.
    pub fn new(said: impl Into<String>, trigger: Trigger, action: Action, now_ms: i64) -> Result<Self, String> {
        let next_ms = match &trigger {
            Trigger::At { recurrence } => {
                validate_recurrence(recurrence)?;
                Some(next_after(recurrence, now_ms)?.ok_or("that time has already passed")?)
            }
            Trigger::Mr { repo, .. } | Trigger::MrComment { repo, .. } if repo.trim().is_empty() => return Err("which repository is the merge request in?".into()),
            Trigger::Pipeline { repo, .. } | Trigger::BranchMoved { repo, .. } if repo.trim().is_empty() => return Err("which repository?".into()),
            Trigger::Overdue { minutes, .. } => Some(now_ms + (*minutes as i64).max(1) * 60_000),
            _ => None,
        };
        if let Action::Call { program, method, .. } = &action {
            if program.is_empty() || method.is_empty() {
                return Err("the action names no handler to call".into());
            }
        }
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = format!("watch-{now_ms:x}-{:x}", SEQ.fetch_add(1, Ordering::Relaxed));
        Ok(Self { id, said: said.into(), trigger, action, created_ms: now_ms, next_ms, origin: String::new(), mark: None })
    }

    /// Asked from `origin`'s window, which is where it reports back.
    pub fn from_window(mut self, origin: impl Into<String>) -> Self {
        self.origin = origin.into();
        self
    }

    /// Kept across restarts: what waits on the world (a merge request, the clock) does; what waits on a run this
    /// session started does not — the run is gone with the session.
    pub fn persistent(&self) -> bool {
        matches!(
            self.trigger,
            Trigger::Mr { .. } | Trigger::At { .. } | Trigger::Pipeline { .. } | Trigger::MrComment { .. } | Trigger::BranchMoved { .. } | Trigger::Url { .. } | Trigger::FileChanged { .. }
        )
    }

    /// Asked of the world on the clock rather than told by a backend: the driver polls these.
    pub fn polled(&self) -> bool {
        matches!(self.trigger, Trigger::Mr { .. } | Trigger::Pipeline { .. } | Trigger::MrComment { .. } | Trigger::BranchMoved { .. } | Trigger::Url { .. } | Trigger::FileChanged { .. })
    }

    /// Whether the end of a run takes this watch off unfired: an overdue watch on that run.
    pub fn ended_by(&self, seen: &Seen<'_>) -> bool {
        match (&self.trigger, seen) {
            (Trigger::Overdue { program, words, .. }, Seen::RunEnded { program: p, label, command, .. }) => program == p && names_run(words, &format!("{label} {command}")),
            _ => false,
        }
    }

    /// Whether `seen` is what this watch waits for.
    pub fn matches(&self, seen: &Seen<'_>) -> bool {
        self.trigger.matches(seen)
    }
}

/// Something a backend reported, as the matcher reads it.
#[derive(Debug, Clone, Copy)]
pub enum Seen<'a> {
    RunEnded { program: &'a str, root: &'a str, label: &'a str, command: &'a str, code: Option<i32> },
    ServiceReady { program: &'a str, root: &'a str, label: &'a str, command: &'a str },
    /// A line a run printed; `label` is the run's, when the backend says it.
    Line { program: &'a str, label: &'a str, text: &'a str },
}

impl Trigger {
    pub fn matches(&self, seen: &Seen<'_>) -> bool {
        match (self, seen) {
            (Trigger::RunEnded { program, root, words, outcome }, Seen::RunEnded { program: p, root: r, label, command, code }) => {
                program == p
                    && root.as_deref().map_or(true, |want| same_root(want, r))
                    && names_run(words, &format!("{label} {command}"))
                    && match outcome {
                        Outcome::Any => true,
                        Outcome::Success => *code == Some(0),
                        Outcome::Failure => *code != Some(0),
                    }
            }
            (Trigger::ServiceReady { program, root, words }, Seen::ServiceReady { program: p, root: r, label, command }) => {
                program == p && root.as_deref().map_or(true, |want| same_root(want, r)) && names_run(words, &format!("{label} {command}"))
            }
            (Trigger::LogLine { program, words, pattern }, Seen::Line { program: p, label, text }) => {
                program == p && names_run(words, label) && text.to_lowercase().contains(&pattern.to_lowercase())
            }
            _ => false,
        }
    }
}

/// Whether every word of `words` is in `run` (its label and command line), ignoring case: `clean install` names
/// `mvn clean install -DskipTests`, `ordini` names `OrdiniApplication`. No words name every run.
pub fn names_run(words: &str, run: &str) -> bool {
    let run = run.to_lowercase();
    words
        .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '.' && c != ':')
        .filter(|w| w.chars().count() >= 2)
        .all(|w| run.contains(&w.to_lowercase()))
}

/// The same project directory however it was written: separators, a trailing one, case on Windows.
pub fn same_root(a: &str, b: &str) -> bool {
    norm_root(a) == norm_root(b)
}

/// Whether `inner` is `outer` or a directory in it: a project inside the repository a merge request is on.
pub fn within(outer: &str, inner: &str) -> bool {
    let (outer, inner) = (norm_root(outer), norm_root(inner));
    !outer.is_empty() && (inner == outer || inner.starts_with(&format!("{outer}/")))
}

fn norm_root(s: &str) -> String {
    let s = s.replace('\\', "/");
    let s = s.trim_end_matches('/').to_string();
    if cfg!(windows) { s.to_lowercase() } else { s }
}
