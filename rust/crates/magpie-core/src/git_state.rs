//! Git repository state inspection for Phase 0 baseline verification.
//!
//! Shells out to `git` rather than linking libgit2: the workspace only needs
//! the branch, HEAD commit and configured remotes, and the installed `git`
//! already handles partial clones, worktrees and safety checks.

use std::path::Path;
use std::process::Command;

use serde::Serialize;

/// One configured remote of a repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitRemote {
    /// Remote name, for example `origin`.
    pub name: String,
    /// Remote URL as configured in `.git/config`.
    pub url: String,
}

/// Snapshot of a repository's current branch, HEAD commit and remotes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepoState {
    /// Current branch name; `None` when HEAD is detached.
    pub branch: Option<String>,
    /// Full commit SHA that `HEAD` points at.
    pub head: String,
    /// Configured remotes, fetch URLs first.
    pub remotes: Vec<GitRemote>,
}

/// Errors returned while reading repository state.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    /// The `git` executable could not be started in the requested directory.
    #[error("failed to run git in {path}: {source}")]
    Spawn {
        /// Directory passed to `git -C`.
        path: String,
        /// Underlying spawn error.
        #[source]
        source: std::io::Error,
    },
    /// A git command exited with a non-zero status.
    #[error("git {command} failed: {stderr}")]
    CommandFailed {
        /// Human-readable command label.
        command: &'static str,
        /// Captured standard error.
        stderr: String,
    },
    /// A git command produced output that is not valid UTF-8.
    #[error("git {command} returned non-UTF-8 output")]
    InvalidUtf8 {
        /// Human-readable command label.
        command: &'static str,
    },
    /// `git rev-parse HEAD` returned no commit id (for example an empty repo).
    #[error("repository has no HEAD commit")]
    EmptyHead,
    /// HEAD or branch does not match the approved base commit and rewrite branch.
    #[error(
        "base commit mismatch: expected branch {expected_branch} @ {expected_sha}, got {actual_branch} @ {actual_sha}"
    )]
    BaseMismatch {
        /// Approved commit SHA.
        expected_sha: String,
        /// Approved branch name.
        expected_branch: String,
        /// Observed branch name.
        actual_branch: String,
        /// Observed commit SHA.
        actual_sha: String,
    },
}

fn run_git(repo: &Path, args: &[&str], label: &'static str) -> Result<String, GitError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|source| GitError::Spawn {
            path: repo.display().to_string(),
            source,
        })?;
    if !output.status.success() {
        return Err(GitError::CommandFailed {
            command: label,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| GitError::InvalidUtf8 { command: label })
}

/// Read the current branch, HEAD commit and configured remotes of `repo`.
///
/// Returns [`GitError::EmptyHead`] for a repository without commits.
pub fn verify_repo_state(repo: &Path) -> Result<RepoState, GitError> {
    let branch_raw = run_git(
        repo,
        &["rev-parse", "--abbrev-ref", "HEAD"],
        "rev-parse --abbrev-ref HEAD",
    )?;
    let branch_raw = branch_raw.trim();
    let branch = if branch_raw.is_empty() || branch_raw == "HEAD" {
        None
    } else {
        Some(branch_raw.to_string())
    };

    let head = run_git(repo, &["rev-parse", "HEAD"], "rev-parse HEAD")?;
    let head = head.trim().to_string();
    if head.is_empty() {
        return Err(GitError::EmptyHead);
    }

    let remotes_raw = run_git(repo, &["remote", "-v"], "remote -v")?;
    let mut remotes: Vec<GitRemote> = Vec::new();
    let mut push_only: Vec<GitRemote> = Vec::new();
    for line in remotes_raw.lines() {
        let mut parts = line.split_whitespace();
        let (Some(name), Some(url), Some(kind)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let remote = GitRemote {
            name: name.to_string(),
            url: url.to_string(),
        };
        if kind == "(fetch)" {
            if !remotes.iter().any(|existing| existing.name == remote.name) {
                remotes.push(remote);
            }
        } else if kind == "(push)" {
            push_only.push(remote);
        }
    }
    for remote in push_only {
        if !remotes.iter().any(|existing| existing.name == remote.name) {
            remotes.push(remote);
        }
    }

    Ok(RepoState {
        branch,
        head,
        remotes,
    })
}

/// Verify the repository HEAD matches the approved base commit on the rewrite branch.
///
/// Reads branch and HEAD via [`verify_repo_state`] and fails with
/// [`GitError::BaseMismatch`] unless both match exactly.
pub fn verify_base_commit(
    repo_root: &Path,
    expected_sha: &str,
    expected_branch: &str,
) -> Result<(), GitError> {
    let state = verify_repo_state(repo_root)?;
    let actual_branch = state.branch.clone().unwrap_or_default();
    if state.head == expected_sha && actual_branch == expected_branch {
        Ok(())
    } else {
        Err(GitError::BaseMismatch {
            expected_sha: expected_sha.to_string(),
            expected_branch: expected_branch.to_string(),
            actual_branch,
            actual_sha: state.head,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) -> bool {
        Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    }

    #[test]
    fn reports_branch_head_and_remotes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path();
        assert!(git(path, &["init", "-b", "feat/rust-rewrite"]));
        assert!(git(
            path,
            &[
                "-c",
                "user.name=MagpieRS Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "--allow-empty",
                "-m",
                "init",
            ]
        ));
        assert!(git(
            path,
            &["remote", "add", "origin", "https://example.com/magpie.git"]
        ));

        let state = verify_repo_state(path).expect("repo state");
        assert_eq!(state.branch.as_deref(), Some("feat/rust-rewrite"));
        assert_eq!(state.head.len(), 40);
        assert!(state.head.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(
            state.remotes,
            vec![GitRemote {
                name: "origin".to_string(),
                url: "https://example.com/magpie.git".to_string(),
            }]
        );
    }

    #[test]
    fn empty_repository_reports_empty_head() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(git(dir.path(), &["init", "-b", "main"]));
        let error = verify_repo_state(dir.path()).expect_err("no commits yet");
        assert!(matches!(
            error,
            GitError::EmptyHead | GitError::CommandFailed { .. }
        ));
    }
}
