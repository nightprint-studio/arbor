//! `remote` domain — list/fetch/push/pull, Tauri-free.
//!
//! Network operations run the system `git` ([`GitCli`]), not libgit2: a large
//! push over libgit2's SecureTransport stream died with a bare "I/O error", and
//! `git` also brings proxies, HTTP/2 and readable server messages. libgit2 is
//! still what reads and updates the local repository.
//!
//! The keyring stays injected: the crate only asks "give me the stored
//! (user, pass) for this URL, if any" through a [`CredentialResolver`].

use std::process::Output;

use git2::Repository;
use serde::{Deserialize, Serialize};

use crate::cli::GitCli;
use crate::error::{GitError, Result};
use crate::merge::http_auth_args_for_credentials;

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteInfo {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FetchResult {
    pub remote: String,
    pub received_objects: usize,
    pub indexed_objects: usize,
    pub received_bytes: usize,
}

// ---------------------------------------------------------------------------
// Injected credential resolver
// ---------------------------------------------------------------------------
//
// The keyring lives shell-side (OS keychain access cannot move into a
// Tauri-free crate). The caller injects a resolver that maps a remote URL to an
// optional stored `(username, password)`; `Err(String)` carries a lookup
// failure message which is logged and treated as "no credentials" (same
// behaviour as before the extraction).
//
// Boxed `dyn Fn` (not generic) keeps the public fn signatures monomorphic and
// matches the `init.rs` injected-seam style; these calls are not hot.

/// Injected keyring lookup: maps a remote URL to an optional stored
/// `(username, password)`, or `Err(String)` for a lookup failure (logged and
/// treated as "no credentials"). The shell binds this to
/// `crate::auth::credential_store::resolve_credentials`.
pub type CredentialResolver<'a> =
    &'a (dyn Fn(&str) -> std::result::Result<Option<(String, String)>, String> + Send + Sync);

/// Resolve stored credentials for `url`, logging (and swallowing) lookup
/// failures so a transient keyring error never aborts the network op — the
/// credentials callback will still fall through to git's own helper / SSH agent.
fn resolve_stored(
    url: &str,
    credential_resolver: CredentialResolver,
) -> Option<(String, String)> {
    match credential_resolver(url) {
        Ok(creds) => creds,
        Err(e) => {
            tracing::warn!("keyring lookup failed for '{url}': {e}");
            None
        }
    }
}

// ---------------------------------------------------------------------------
// Queries
// ---------------------------------------------------------------------------

pub fn list_remotes(repo: &Repository) -> Result<Vec<RemoteInfo>> {
    let names = repo.remotes()?;
    let mut out = Vec::new();
    for name in names.iter().flatten() {
        let remote = repo.find_remote(name)?;
        out.push(RemoteInfo {
            name: name.to_string(),
            url: remote.url().unwrap_or("").to_string(),
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Invocation
// ---------------------------------------------------------------------------

/// Run a network subcommand against `url`, authenticated with the stored
/// credential for its host when there is one (ssh remotes use the user's own
/// ssh setup). The header travels in the environment, not in argv, so the token
/// never shows up in a process list.
fn run_network(
    git: &GitCli,
    repo: &Repository,
    url: &str,
    credential_resolver: CredentialResolver,
    args: &[&str],
) -> Result<Output> {
    let mut command = git.command();
    command.current_dir(repo.workdir().unwrap_or_else(|| repo.path()));
    // Messages are matched below, so they must not be translated.
    command.env("LC_ALL", "C");
    if let Some((user, pass)) = resolve_stored(url, credential_resolver) {
        if let Some((key, value)) = auth_config(&http_auth_args_for_credentials(url, &user, &pass)) {
            // Entry 0 is `GitCli`'s own empty `credential.helper`.
            command.env("GIT_CONFIG_COUNT", "2");
            command.env("GIT_CONFIG_KEY_1", key);
            command.env("GIT_CONFIG_VALUE_1", value);
        }
    }
    command.args(args).output().map_err(GitError::Io)
}

/// The `http.<host>.extraHeader` pair among the `-c …` auth arguments.
fn auth_config(args: &[String]) -> Option<(String, String)> {
    args.iter().find_map(|arg| {
        let (key, value) = arg.split_once(".extraHeader=")?;
        Some((format!("{key}.extraHeader"), value.to_string()))
    })
}

/// The error for a failed network subcommand. Authentication failures are worded
/// to name "credentials": the backend retries with a renewed token on that.
fn network_error(what: &str, url: &str, stderr: &str) -> GitError {
    if stderr.contains("Authentication failed") {
        return GitError::Other(
            "HTTP auth failed — server rejected the token. Verify scopes/expiry in Settings → Credentials."
                .into(),
        );
    }
    if stderr.contains("could not read Username") || stderr.contains("terminal prompts disabled") {
        return GitError::Other(format!(
            "No token stored for '{url}'. Add a Personal Access Token in Settings → Credentials."
        ));
    }
    let detail: Vec<&str> = stderr
        .split(['\n', '\r'])
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.contains("% ("))
        .collect();
    GitError::Other(format!("git {what} failed: {}", detail.join("\n")))
}

// ---------------------------------------------------------------------------
// Fetch (synchronous — async wrapper lives in commands)
// ---------------------------------------------------------------------------

pub fn fetch(
    git: &GitCli,
    repo: &Repository,
    remote_name: &str,
    credential_resolver: CredentialResolver,
) -> Result<FetchResult> {
    let url = repo.find_remote(remote_name)?.url().unwrap_or("").to_string();

    // All branches with an explicit wildcard rather than the configured refspec:
    // a `--single-branch` clone would otherwise update only one ref.
    let all_heads = format!("+refs/heads/*:refs/remotes/{remote_name}/*");
    let keep_tags = format!("remote.{remote_name}.pruneTags=false");
    let out = run_network(git, repo, &url, credential_resolver, &[
        "-c", "fetch.pruneTags=false", "-c", &keep_tags,
        "fetch", "--prune", "--progress", "--no-recurse-submodules",
        "--", remote_name, &all_heads,
    ])?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        return Err(network_error("fetch", &url, &stderr));
    }
    let (received_objects, received_bytes) = transfer_stats(&stderr);

    // Tags in a pass of their own, forced: a tag deleted and re-created on the
    // remote otherwise keeps pointing at the old commit. No pruning here — it
    // would delete the local tags that were simply never pushed.
    let out = run_network(git, repo, &url, credential_resolver, &[
        "-c", "fetch.pruneTags=false", "-c", &keep_tags,
        "fetch", "--no-prune", "--no-tags", "--progress", "--no-recurse-submodules",
        "--", remote_name, "+refs/tags/*:refs/tags/*",
    ])?;
    let tag_stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        return Err(network_error("fetch", &url, &tag_stderr));
    }
    let (tag_objects, tag_bytes) = transfer_stats(&tag_stderr);

    Ok(FetchResult {
        remote: remote_name.to_string(),
        received_objects: received_objects + tag_objects,
        indexed_objects: received_objects + tag_objects,
        received_bytes: received_bytes + tag_bytes,
    })
}

/// Objects and bytes received, read from git's last progress line:
/// `Receiving objects: 100% (12/12), 1.23 MiB | …` (`Unpacking` for small packs).
fn transfer_stats(stderr: &str) -> (usize, usize) {
    let Some(line) = stderr
        .split(['\n', '\r'])
        .filter(|l| l.starts_with("Receiving objects:") || l.starts_with("Unpacking objects:"))
        .next_back()
    else {
        return (0, 0);
    };
    let objects = line
        .split_once('(')
        .and_then(|(_, rest)| rest.split_once('/'))
        .and_then(|(n, _)| n.parse().ok())
        .unwrap_or(0);
    let bytes = line
        .split_once("), ")
        .and_then(|(_, rest)| {
            let mut words = rest.split([' ', ',']);
            let amount: f64 = words.next()?.parse().ok()?;
            let unit = match words.next()? {
                "bytes" => 1.0,
                "KiB" => 1024.0,
                "MiB" => 1024.0 * 1024.0,
                "GiB" => 1024.0 * 1024.0 * 1024.0,
                _ => return None,
            };
            Some((amount * unit) as usize)
        })
        .unwrap_or(0);
    (objects, bytes)
}

// ---------------------------------------------------------------------------
// Push
// ---------------------------------------------------------------------------

pub fn push(
    git: &GitCli,
    repo: &Repository,
    remote_name: &str,
    refspec: &str,
    force: bool,
    credential_resolver: CredentialResolver,
) -> Result<()> {
    let url = {
        let remote = repo.find_remote(remote_name)?;
        remote.pushurl().or_else(|| remote.url()).unwrap_or("").to_string()
    };
    let spec = if force { format!("+{refspec}") } else { refspec.to_string() };

    let out = run_network(git, repo, &url, credential_resolver, &[
        "push", "--porcelain", "--recurse-submodules=no", "--", remote_name, &spec,
    ])?;
    if let Some(err) = rejected_push(&String::from_utf8_lossy(&out.stdout)) {
        return Err(err);
    }
    if !out.status.success() {
        return Err(network_error("push", &url, &String::from_utf8_lossy(&out.stderr)));
    }

    // git only updates the tracking ref covered by the configured fetch refspec, so
    // set it here too: the sidebar drops the "local" badge at once.
    let src = refspec.trim_start_matches('+');
    if let Some(branch_name) = src.strip_prefix("refs/heads/") {
        if let Ok(local_ref) = repo.find_reference(src) {
            if let Some(oid) = local_ref.target() {
                let tracking = format!("refs/remotes/{remote_name}/{branch_name}");
                let _ = repo.reference(&tracking, oid, true, "push: update remote-tracking ref");
            }
        }
    }

    Ok(())
}

/// The first ref `git push --porcelain` reports as refused
/// (`!<TAB>src:dst<TAB>[reason] (detail)`), as an error.
fn rejected_push(porcelain: &str) -> Option<GitError> {
    let line = porcelain.lines().find(|l| l.starts_with('!'))?;
    let mut fields = line.split('\t').skip(1);
    let refs = fields.next()?;
    let refname = refs.rsplit(':').next().unwrap_or(refs);
    let reason = fields.next()?;
    let detail = reason
        .split_once('(')
        .map(|(_, d)| d.trim_end_matches(')'))
        .unwrap_or(reason);
    Some(GitError::Other(if reason.starts_with("[remote rejected]") {
        format!("remote rejected push of '{refname}': {detail}")
    } else if detail == "non-fast-forward" || detail == "fetch first" {
        // `rename_remote_branch` matches on "non-fastforwardable".
        format!("push of '{refname}' is non-fastforwardable: the remote has commits you don't have — pull first")
    } else {
        format!("push of '{refname}' was rejected: {detail}")
    }))
}

// ---------------------------------------------------------------------------
// Pull (fetch + fast-forward or merge)
// ---------------------------------------------------------------------------

pub fn pull(
    git: &GitCli,
    repo: &Repository,
    remote_name: &str,
    credential_resolver: CredentialResolver,
) -> Result<()> {
    fetch(git, repo, remote_name, credential_resolver)?;

    let head = repo.head()?;
    let branch_name = head
        .shorthand()
        .ok_or_else(|| GitError::Other("detached HEAD".into()))?;

    // Prefer the configured upstream tracking ref (branch.<name>.merge + remote).
    // Fall back to the conventional refs/remotes/<remote>/<branch> pattern.
    let fetch_head_id = {
        let from_config = repo
            .find_branch(branch_name, git2::BranchType::Local)
            .ok()
            .and_then(|b| b.upstream().ok())
            .and_then(|u| u.get().target());

        match from_config {
            Some(id) => id,
            None => repo
                .refname_to_id(&format!("refs/remotes/{remote_name}/{branch_name}"))
                // No upstream config AND no conventional remote-tracking ref:
                // after the fetch above, that means the branch simply isn't on
                // the remote — it's local-only, so there's nothing to pull.
                // (Suggesting `--set-upstream-to` here would be misleading: the
                // ref it points at doesn't exist.)
                .map_err(|_| GitError::Other(format!(
                    "Branch '{branch_name}' is local-only — there's nothing to pull \
                     (no '{remote_name}/{branch_name}' on the remote). Push it first, then pull."
                )))?,
        }
    };

    let fetch_commit = repo.find_annotated_commit(fetch_head_id)?;

    let (merge_analysis, _) = repo.merge_analysis(&[&fetch_commit])?;

    if merge_analysis.is_up_to_date() {
        return Ok(());
    }

    if merge_analysis.is_fast_forward() {
        // Delegate the fast-forward to the git CLI (same pattern as the
        // normal-merge branch below). libgit2's `checkout_tree(SAFE)` has
        // a rougher edge-case handling of untracked/ignored-yet-colliding
        // files than the CLI does — spent a full debugging session
        // chasing false "1 conflict prevents checkout" errors where git
        // CLI would happily fast-forward. The CLI also produces readable
        // error messages ("untracked working tree files would be
        // overwritten") when a real conflict exists, which we propagate
        // unchanged up the PullResult chain.
        //
        // We still avoid `--force` semantics: `--ff-only` refuses the
        // operation when the merge isn't purely a fast-forward, giving us
        // the same safety net against silent data loss that drove the
        // removal of libgit2's `.force()` checkout.
        let workdir = repo.workdir().ok_or_else(|| {
            GitError::Other("bare repository has no working directory".into())
        })?;

        // `git.command()` already applies `no_window()`, so the CLI shell-out
        // stays console-less on Windows just like the pre-extraction code.
        let out = git.command()
            .args(["merge", "--ff-only", &fetch_head_id.to_string()])
            .current_dir(workdir)
            .output()
            .map_err(GitError::Io)?;

        if out.status.success() {
            return Ok(());
        }

        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let msg = if !stderr.trim().is_empty() { stderr.to_string() } else { stdout.to_string() };
        return Err(GitError::Other(format!(
            "fast-forward failed: {msg}"
        )));
    }

    // Non-fast-forward: delegate to the git CLI for the merge so git's own
    // three-way merge strategy, conflict handling, and MERGE_MSG/MERGE_HEAD
    // state files are all handled correctly.
    // --no-edit: keep the auto-generated merge commit message without opening
    // an interactive editor (which would block a GUI subprocess).
    if merge_analysis.is_normal() {
        let workdir = repo.workdir().ok_or_else(|| {
            GitError::Other("bare repository has no working directory".into())
        })?;

        let out = git.command()
            .args(["merge", "--no-edit", &fetch_head_id.to_string()])
            .current_dir(workdir)
            .output()
            .map_err(GitError::Io)?;

        if out.status.success() {
            return Ok(());
        }

        // Non-zero exit can mean either merge conflicts or a hard error.
        // Conflicts leave MERGE_HEAD in the git dir — use that to distinguish.
        if repo.path().join("MERGE_HEAD").exists() {
            return Err(GitError::Other(
                "Pull produced merge conflicts. Resolve conflicts in the working tree, \
                 then commit to complete the merge."
                    .into(),
            ));
        }

        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let msg = if !stderr.trim().is_empty() {
            stderr.to_string()
        } else {
            stdout.to_string()
        };
        return Err(GitError::Other(format!("git merge failed: {msg}")));
    }

    Err(GitError::Other(
        "Cannot determine merge strategy for this branch state.".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_last_progress_line() {
        let err = "Receiving objects:  50% (6/12)\rReceiving objects: 100% (12/12), 2.00 KiB | 1.00 MiB/s, done.\n";
        assert_eq!(transfer_stats(err), (12, 2048));
        assert_eq!(transfer_stats(""), (0, 0));
    }

    #[test]
    fn words_a_refused_push() {
        let out = "To url\n!\trefs/heads/a:refs/heads/b\t[rejected] (fetch first)\nDone\n";
        assert!(rejected_push(out).unwrap().to_string().contains("non-fastforwardable"));
        let out = "!\trefs/heads/a:refs/heads/a\t[remote rejected] (protected branch)\n";
        assert_eq!(
            rejected_push(out).unwrap().to_string(),
            "remote rejected push of 'refs/heads/a': protected branch"
        );
        assert!(rejected_push(" \trefs/heads/a:refs/heads/a\t1..2\n").is_none());
    }

    #[test]
    fn keeps_only_the_auth_header() {
        let args = http_auth_args_for_credentials("https://github.com/a/b.git", "u", "p");
        let (key, value) = auth_config(&args).unwrap();
        assert_eq!(key, "http.https://github.com/.extraHeader");
        assert!(value.starts_with("Authorization: Basic "));
    }
}
