//! What a polled watch makes of what it was told: whether it fires, and what it remembers for next time (its
//! [`Watch::mark`](crate::watch::Watch::mark)). Pure: the driver asks the providers, the file system, the network;
//! this decides.
//!
//! Every check is "something that happens after the watch was made": the first look only sets the mark, so a
//! pipeline that had already failed, comments already there, the branch's current commit are never news.

use crate::watch::Outcome;

/// A run of a pipeline, as a provider lists it.
#[derive(Debug, Clone, Copy)]
pub struct PipelineRun<'a> {
    pub id: &'a str,
    pub status: &'a str,
    pub branch: &'a str,
    /// Sortable (ISO 8601).
    pub created_at: &'a str,
}

/// What a check decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub fire: bool,
    pub mark: Option<String>,
    /// A line about what happened, for the notification.
    pub detail: String,
}

impl Checked {
    fn wait(mark: Option<String>) -> Self {
        Self { fire: false, mark, detail: String::new() }
    }
}

fn ended(status: &str) -> Option<bool> {
    match status.to_lowercase().as_str() {
        "success" | "passed" | "succeeded" | "completed" => Some(true),
        "failed" | "failure" | "error" | "errored" | "canceled" | "cancelled" | "timed_out" => Some(false),
        _ => None,
    }
}

/// The latest run of `branch`: fires when it ends after the mark, the way `outcome` wants.
pub fn pipeline(outcome: Outcome, branch: &str, runs: &[PipelineRun<'_>], mark: Option<&str>) -> Checked {
    let Some(latest) = runs.iter().filter(|r| r.branch == branch).max_by_key(|r| r.created_at) else { return Checked::wait(mark.map(str::to_string)) };
    let Some(ok) = ended(latest.status) else {
        // still running: the mark stays on the last run that ended, so this one counts when it does
        return Checked::wait(Some(mark.unwrap_or("").to_string()));
    };
    let first_look = mark.is_none();
    if first_look || mark == Some(latest.id) {
        return Checked::wait(Some(latest.id.to_string()));
    }
    let wanted = match outcome {
        Outcome::Any => true,
        Outcome::Success => ok,
        Outcome::Failure => !ok,
    };
    Checked { fire: wanted, mark: Some(latest.id.to_string()), detail: format!("{branch}: {}", latest.status) }
}

/// A count that grew past the mark (comments on a merge request).
pub fn grew(count: u64, mark: Option<&str>) -> Checked {
    match mark.and_then(|m| m.parse::<u64>().ok()) {
        None => Checked::wait(Some(count.to_string())),
        Some(before) if count > before => Checked { fire: true, mark: Some(count.to_string()), detail: format!("{} nuovi", count - before) },
        Some(_) => Checked::wait(Some(count.to_string())),
    }
}

/// A value that is not what it was (a branch's commit, a file's modification time).
pub fn changed(now: &str, mark: Option<&str>) -> Checked {
    match mark {
        None => Checked::wait(Some(now.to_string())),
        Some(before) if before != now => Checked { fire: true, mark: Some(now.to_string()), detail: String::new() },
        Some(_) => Checked::wait(mark.map(str::to_string)),
    }
}

/// Whether an address answered the way wanted: that status, or any 2xx.
pub fn answers(wanted: Option<u16>, got: u16) -> bool {
    wanted.map_or((200..300).contains(&got), |w| w == got)
}

/// The commit of `origin/<branch>` and its subject, out of a list of remote branches as a backend returns them
/// (`name`, `head_oid` / `headOid`, `head_summary` / `headSummary`).
pub fn remote_head(branches: &serde_json::Value, branch: &str) -> Option<(String, String)> {
    let wanted = format!("/{branch}");
    branches.as_array()?.iter().find_map(|b| {
        let name = b.get("name").and_then(serde_json::Value::as_str)?;
        (name.ends_with(&wanted) || name == branch).then(|| {
            let field = |k: &str, alt: &str| b.get(k).or_else(|| b.get(alt)).and_then(serde_json::Value::as_str).unwrap_or("").to_string();
            (field("head_oid", "headOid"), field("head_summary", "headSummary"))
        })
    })
}

/// What fired while the user was away, as one message: a short list whole, a long one with how many more.
pub fn away_summary(lines: &[String], keep: usize) -> Option<String> {
    match lines.len() {
        0 => None,
        n if n <= keep => Some(lines.join("\n")),
        n => Some(format!("{}\n… e altre {}", lines[..keep].join("\n"), n - keep)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run<'a>(id: &'a str, status: &'a str, at: &'a str) -> PipelineRun<'a> {
        PipelineRun { id, status, branch: "main", created_at: at }
    }

    #[test]
    fn a_pipeline_that_ended_before_the_watch_is_no_news() {
        let before = [run("1", "failed", "2026-12-01T08:00")];
        let first = pipeline(Outcome::Failure, "main", &before, None);
        assert!(!first.fire);
        assert_eq!(first.mark.as_deref(), Some("1"));
        assert!(!pipeline(Outcome::Failure, "main", &before, Some("1")).fire);
    }

    #[test]
    fn a_new_run_that_fails_fires_one_that_passes_waits() {
        let running = [run("1", "failed", "08:00"), run("2", "running", "09:00")];
        assert!(!pipeline(Outcome::Failure, "main", &running, Some("1")).fire);
        let failed = [run("1", "failed", "08:00"), run("2", "failed", "09:00")];
        let c = pipeline(Outcome::Failure, "main", &failed, Some("1"));
        assert!(c.fire);
        assert_eq!(c.mark.as_deref(), Some("2"));
        let passed = [run("1", "failed", "08:00"), run("2", "success", "09:00")];
        let c = pipeline(Outcome::Failure, "main", &passed, Some("1"));
        assert!(!c.fire, "it waits for a failure");
        assert_eq!(c.mark.as_deref(), Some("2"), "and this one is seen");
        assert!(pipeline(Outcome::Any, "main", &passed, Some("1")).fire);
    }

    #[test]
    fn counts_and_values_that_change() {
        assert!(!grew(3, None).fire);
        assert!(!grew(3, Some("3")).fire);
        assert!(grew(4, Some("3")).fire);
        assert!(!changed("abc", None).fire);
        assert!(changed("def", Some("abc")).fire);
        assert!(!changed("abc", Some("abc")).fire);
    }

    #[test]
    fn the_remote_branch_and_the_away_list() {
        let branches = serde_json::json!([{ "name": "origin/main", "head_oid": "a1", "head_summary": "fix" }, { "name": "origin/develop", "headOid": "b2", "headSummary": "feat" }]);
        assert_eq!(remote_head(&branches, "develop"), Some(("b2".into(), "feat".into())));
        assert_eq!(remote_head(&branches, "release"), None);
        assert_eq!(away_summary(&[], 20), None);
        assert_eq!(away_summary(&["a".into()], 20).as_deref(), Some("a"));
        let many: Vec<String> = (0..25).map(|i| i.to_string()).collect();
        assert!(away_summary(&many, 20).unwrap().ends_with("… e altre 5"));
    }

    #[test]
    fn an_address_answers() {
        assert!(answers(None, 204));
        assert!(!answers(None, 503));
        assert!(answers(Some(401), 401));
    }
}
