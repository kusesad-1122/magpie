//! Phase 4 CLI commands: terminal UI, embedded web server and configuration
//! sync, all constrained to an isolated configuration directory.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use magpie_sync::{
    DEFAULT_SYNC_FILES, GitHubStore, RemoteStore, S3Store, SyncBackend, SyncTargetSummary,
    WebDavStore, diff, pull_all, push_all,
};
use magpie_tui::{TuiError, run as run_tui};
use magpie_web::{WebState, serve as serve_web};

use crate::phase1::resolve_cli_config_dir;

type AppResult<T> = Result<T, Box<dyn std::error::Error>>;

/// `magpie-rs tui` — interactive ratatui terminal UI.
pub fn cmd_tui(
    config_dir: Option<&Path>,
    port: u16,
    host: &str,
    running: bool,
) -> AppResult<ExitCode> {
    let dir = resolve_cli_config_dir(config_dir)?;
    let addr = format!("{host}:{port}");
    match run_tui(&dir, &addr, running) {
        Ok(()) => Ok(ExitCode::SUCCESS),
        Err(TuiError::NotATty) => Err(TuiError::NotATty.into()),
        Err(error) => Err(error.into()),
    }
}

/// `magpie-rs web --listen 127.0.0.1:13426` — embedded Web UI/API server.
pub async fn cmd_web(config_dir: Option<&Path>, listen: &str) -> AppResult<ExitCode> {
    let dir = resolve_cli_config_dir(config_dir)?;
    let state = WebState::new(dir.clone())?;
    let listener = tokio::net::TcpListener::bind(listen).await?;
    serve_web(listener, state).await?;
    Ok(ExitCode::SUCCESS)
}

/// `magpie-rs sync status|diff|push|pull [--dry-run] [--backend ...]`.
pub async fn cmd_sync(
    config_dir: Option<&Path>,
    command: SyncCommand,
    dry_run: bool,
    backend: SyncTarget,
) -> AppResult<ExitCode> {
    let dir = resolve_cli_config_dir(config_dir)?;
    let files: Vec<String> = DEFAULT_SYNC_FILES.iter().map(|s| s.to_string()).collect();
    let summary = backend.summary();
    println!(
        "sync backend={:?} target={} credentials_present={} dry_run={}",
        summary.backend, summary.label, summary.credentials_present, dry_run
    );
    let store = build_store(backend).map_err(Box::<dyn std::error::Error>::from)?;
    match command {
        SyncCommand::Status => {
            let report = diff(&*store, &dir, &files).await?;
            print_diff(&report);
        }
        SyncCommand::Diff => {
            let report = diff(&*store, &dir, &files).await?;
            print_diff(&report);
        }
        SyncCommand::Push => {
            let report = push_all(&*store, &dir, &files, dry_run).await?;
            print_report(&report);
        }
        SyncCommand::Pull => {
            let report = pull_all(&*store, &dir, &files, dry_run).await?;
            print_report(&report);
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// One sync subcommand.
#[derive(Debug, Clone, Copy)]
pub enum SyncCommand {
    /// Compare local and remote manifest state.
    Status,
    /// Show the same comparison with explicit file names.
    Diff,
    /// Push local changes to the remote (local wins).
    Push,
    /// Pull remote changes to the local directory (remote wins).
    Pull,
}

/// Which sync backend to use (credentials come from the environment).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncTarget {
    /// WebDAV server.
    WebDav,
    /// S3-compatible storage.
    S3,
    /// GitHub repository.
    GitHub,
}

impl SyncTarget {
    /// Parse the `--backend` spelling.
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "webdav" | "dav" => Some(Self::WebDav),
            "s3" => Some(Self::S3),
            "github" | "gh" => Some(Self::GitHub),
            _ => None,
        }
    }

    /// Redacted summary for output (never contains credentials).
    pub fn summary(&self) -> SyncTargetSummary {
        let (backend, label) = match self {
            Self::WebDav => (
                SyncBackend::WebDav,
                std::env::var("MAGPIE_DAV_URL").ok().unwrap_or_default(),
            ),
            Self::S3 => (
                SyncBackend::S3,
                std::env::var("MAGPIE_S3_ENDPOINT").ok().unwrap_or_default(),
            ),
            Self::GitHub => (
                SyncBackend::GitHub,
                std::env::var("MAGPIE_GITHUB_REPO").ok().unwrap_or_default(),
            ),
        };
        SyncTargetSummary {
            backend,
            label,
            credentials_present: matches!(
                self,
                Self::WebDav
                    if std::env::var("MAGPIE_DAV_URL").is_ok()
                        && std::env::var("MAGPIE_DAV_USER").is_ok()
            ) || matches!(self, Self::S3 if std::env::var("MAGPIE_S3_ENDPOINT").is_ok())
                || matches!(self, Self::GitHub if std::env::var("MAGPIE_GITHUB_TOKEN").is_ok()),
        }
    }
}

fn build_store(target: SyncTarget) -> Result<Box<dyn RemoteStore>, magpie_sync::SyncError> {
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|error| magpie_sync::SyncError::Http(error.to_string()))?;
    match target {
        SyncTarget::WebDav => {
            let base = std::env::var("MAGPIE_DAV_URL").map_err(|_| {
                magpie_sync::SyncError::Config("MAGPIE_DAV_URL is required for webdav".to_string())
            })?;
            let user = std::env::var("MAGPIE_DAV_USER").unwrap_or_default();
            let pass = std::env::var("MAGPIE_DAV_PASS").unwrap_or_default();
            Ok(Box::new(WebDavStore::new(
                client, base, "magpie", user, pass,
            )))
        }
        SyncTarget::S3 => {
            let endpoint = std::env::var("MAGPIE_S3_ENDPOINT").map_err(|_| {
                magpie_sync::SyncError::Config("MAGPIE_S3_ENDPOINT is required for s3".to_string())
            })?;
            let bucket =
                std::env::var("MAGPIE_S3_BUCKET").unwrap_or_else(|_| "magpie-config".to_string());
            let region =
                std::env::var("MAGPIE_S3_REGION").unwrap_or_else(|_| "us-east-1".to_string());
            let access = std::env::var("MAGPIE_S3_ACCESS_KEY").map_err(|_| {
                magpie_sync::SyncError::Config(
                    "MAGPIE_S3_ACCESS_KEY is required for s3".to_string(),
                )
            })?;
            let secret = std::env::var("MAGPIE_S3_SECRET_KEY").map_err(|_| {
                magpie_sync::SyncError::Config(
                    "MAGPIE_S3_SECRET_KEY is required for s3".to_string(),
                )
            })?;
            Ok(Box::new(S3Store::new(
                client, endpoint, bucket, "config", region, access, secret, None,
            )))
        }
        SyncTarget::GitHub => {
            let token = std::env::var("MAGPIE_GITHUB_TOKEN").map_err(|_| {
                magpie_sync::SyncError::Config(
                    "MAGPIE_GITHUB_TOKEN is required for github".to_string(),
                )
            })?;
            let repo =
                std::env::var("MAGPIE_GITHUB_REPO").unwrap_or_else(|_| "owner/repo".to_string());
            let (owner, name) = repo.split_once('/').unwrap_or(("owner", "repo"));
            let api = std::env::var("MAGPIE_GITHUB_API")
                .unwrap_or_else(|_| "https://api.github.com".to_string());
            Ok(Box::new(GitHubStore::new(
                client,
                api,
                owner,
                name,
                std::env::var("MAGPIE_GITHUB_BRANCH").unwrap_or_else(|_| "main".to_string()),
                "config",
                token,
            )))
        }
    }
}

fn print_diff(diffs: &[magpie_sync::FileDiff]) {
    println!("{:-<64}", "");
    println!(
        "{:<24} {:<14} {:<32}",
        "FILE", "STATUS", "SHA (local -> remote)"
    );
    println!("{:-<64}", "");
    for entry in diffs {
        println!(
            "{:<24} {:<14} {} -> {}",
            entry.file,
            entry.status,
            entry.local.as_deref().unwrap_or("missing"),
            entry.remote.as_deref().unwrap_or("missing")
        );
    }
}

fn print_report(report: &magpie_sync::SyncReport) {
    if report.dry_run {
        println!("[dry-run] would");
    } else {
        println!("[sync]");
    }
    println!("  unchanged : {}", report.unchanged.len());
    println!("  pushed    : {}", report.pushed.len());
    println!("  pulled    : {}", report.pulled.len());
    println!("  conflicts : {}", report.conflicts.len());
    for conflict in &report.conflicts {
        println!(
            "    - {} ({} vs {}, resolved: {})",
            conflict.file, conflict.local, conflict.remote, conflict.resolution
        );
    }
    for copy in &report.conflict_copies {
        println!("    - conflict copy: {copy}");
    }
    for missing in &report.missing {
        println!("    - missing: {missing}");
    }
}

/// Normalize a `--config-dir`/`MAGPIE_CONFIG_DIR` path to a `PathBuf`.
pub fn normalize_config_dir(config_dir: Option<&Path>) -> AppResult<PathBuf> {
    Ok(resolve_cli_config_dir(config_dir)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use magpie_sync::{ConflictPolicy, MemoryStore, sync_two_way};

    #[tokio::test]
    async fn sync_cli_commands_dry_run_and_real_round_trip() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("settings.json"), b"{\"theme\":\"light\"}").expect("write");
        let files: Vec<String> = DEFAULT_SYNC_FILES.iter().map(|s| s.to_string()).collect();
        let store = MemoryStore::default();
        // status and diff read the (empty) remote manifest without writing.
        let diffs = diff(&store, dir.path(), &files).await.expect("diff");
        assert!(
            diffs
                .iter()
                .all(|d| d.status == "absent" || d.status == "local-only")
        );
        // push dry-run writes nothing.
        let report = push_all(&store, dir.path(), &files, true)
            .await
            .expect("push");
        assert!(report.pushed.contains(&"settings.json".to_string()));
        assert!(store.get("settings.json").await.expect("get").is_none());
        // push then two-way sync.
        push_all(&store, dir.path(), &files, false)
            .await
            .expect("push");
        std::fs::write(dir.path().join("settings.json"), b"{\"theme\":\"dark\"}").expect("modify");
        let report = sync_two_way(
            &store,
            dir.path(),
            &files,
            ConflictPolicy::LocalFirst,
            false,
        )
        .await
        .expect("sync");
        assert!(report.pushed.contains(&"settings.json".to_string()));
        // remote-only change is pulled.
        store
            .put("providers.json", b"{\"remote\":true}")
            .await
            .expect("put");
        let report = sync_two_way(
            &store,
            dir.path(),
            &files,
            ConflictPolicy::LocalFirst,
            false,
        )
        .await
        .expect("sync2");
        assert!(report.pulled.contains(&"providers.json".to_string()));
        let pulled = std::fs::read(dir.path().join("providers.json")).expect("read");
        assert_eq!(pulled, b"{\"remote\":true}");
        let report = pull_all(&store, dir.path(), &files, true)
            .await
            .expect("pull");
        assert!(report.dry_run);
    }

    #[test]
    fn sync_target_parsing_and_redacted_summaries() {
        assert_eq!(SyncTarget::parse("webdav"), Some(SyncTarget::WebDav));
        assert_eq!(SyncTarget::parse("s3"), Some(SyncTarget::S3));
        assert_eq!(SyncTarget::parse("gh"), Some(SyncTarget::GitHub));
        assert_eq!(SyncTarget::parse("nope"), None);
        let summary = SyncTarget::WebDav.summary();
        assert_eq!(summary.backend, SyncBackend::WebDav);
        assert!(!summary.label.contains("user"));
    }

    #[test]
    fn normalize_config_dir_prefers_explicit_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let normalized = normalize_config_dir(Some(dir.path())).expect("resolve");
        assert_eq!(normalized, dir.path());
    }
}
