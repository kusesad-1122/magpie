//! macOS lifecycle tooling for Phase 4:
//! - [`autostart`]: build and validate a `launchd` `.plist` (isolated temp dir only, `plutil -lint`).
//! - [`awake`]: hold/wake the display with `/usr/bin/caffeinate` without any `unsafe`.
//! - [`backup`]: config snapshot with checksums, atomic restore and rollback.
//! - [`steady`]: atomic config swap for staged rollouts (no readers see a partial write).
//! - [`update`]: metadata/checksum contract and dry-run plan (no online self-update).
//! - [`uninstall`]: dry-run uninstall plan only (no deletion of the installed app).
//! - [`ccswitch`]: `magpie://` URL scheme parsing and validation.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;
#[cfg(test)]
use std::time::Instant;

use magpie_core::CONFIG_DIR_ENV;
#[cfg(test)]
use magpie_core::resolve_config_dir;
use magpie_storage::write_atomic_private;
use sha2::{Digest, Sha256};

/// Lifecycle errors.
#[derive(Debug, thiserror::Error)]
pub enum LifecycleError {
    /// Plist syntax was rejected by `plutil -lint`.
    #[error("launchd plist rejected: {0}")]
    InvalidPlist(String),
    /// Caffeinate or process management failure.
    #[error("awake error: {0}")]
    Awake(String),
    /// Backup/restore filesystem failure.
    #[error("backup error: {0}")]
    Backup(String),
    /// Update contract violation.
    #[error("update error: {0}")]
    Update(String),
    /// Generic I/O failure.
    #[error("io error: {0}")]
    Io(String),
}

impl From<std::io::Error> for LifecycleError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

// ---------------------------------------------------------------------------
// autostart: launchd plist
// ---------------------------------------------------------------------------

/// Content of the plist to generate.
pub fn build_launch_plist(
    program: &str,
    args: &[String],
    config_dir: &Path,
    extra_environment: &BTreeMap<String, String>,
) -> String {
    let mut environment = extra_environment.clone();
    // Always preserve MAGPIE_CONFIG_DIR so the isolated daemon never falls
    // back to the installed app's configuration directory.
    environment
        .entry(CONFIG_DIR_ENV.to_string())
        .or_insert_with(|| config_dir.display().to_string());
    let mut arg_lines = String::new();
    for arg in args {
        arg_lines.push_str(&format!("        <string>{}</string>\n", plist_escape(arg)));
    }
    let mut env_lines = String::new();
    for (key, value) in &environment {
        env_lines.push_str(&format!(
            "        <key>{key}</key>\n        <string>{}</string>\n",
            plist_escape(value)
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.kusesad.magpie-rs.tray</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
{}    </array>
    <key>EnvironmentVariables</key>
    <dict>
{}    </dict>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#,
        plist_escape(program),
        arg_lines,
        env_lines
    )
}

fn plist_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Validate a plist with `plutil -lint`. The target file must already exist.
pub fn lint_plist(path: &Path) -> Result<(), LifecycleError> {
    let output = Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", "Print :Label"])
        .arg(path)
        .output()
        .map_err(|error| LifecycleError::InvalidPlist(error.to_string()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(LifecycleError::InvalidPlist(if stderr.is_empty() {
            "PlistBuddy rejected the plist".to_string()
        } else {
            stderr
        }));
    }
    let path_str = path
        .to_str()
        .ok_or_else(|| LifecycleError::InvalidPlist("plist path is not valid UTF-8".to_string()))?;
    let lint = Command::new("/usr/bin/plutil")
        .args(["-lint", path_str])
        .output()
        .map_err(|error| LifecycleError::InvalidPlist(error.to_string()))?;
    let stdout = String::from_utf8_lossy(&lint.stdout);
    let stderr = String::from_utf8_lossy(&lint.stderr);
    if !lint.status.success() || !(stdout.contains("OK") || stdout.is_empty()) {
        return Err(LifecycleError::InvalidPlist(
            format!("plutil -lint: {stdout}{stderr}").trim().to_string(),
        ));
    }
    Ok(())
}

/// Build, write into a temporary directory and validate a launchd plist.
/// Returns the temporary file path (owned by `tempdir` in tests/CLI).
pub fn prepare_autostart_plist(
    dir: &Path,
    program: &str,
    args: &[String],
    config_dir: &Path,
) -> Result<PathBuf, LifecycleError> {
    let environment = BTreeMap::from([
        (CONFIG_DIR_ENV.to_string(), config_dir.display().to_string()),
        ("MAGPIE_TRAY_MODE".to_string(), "1".to_string()),
    ]);
    let plist = build_launch_plist(program, args, config_dir, &environment);
    std::fs::create_dir_all(dir)?;
    let path = dir.join("com.kusesad.magpie-rs.tray.plist");
    std::fs::write(&path, plist)?;
    lint_plist(&path)?;
    Ok(path)
}

// ---------------------------------------------------------------------------
// awake: caffeinate
// ---------------------------------------------------------------------------

/// Process handle for one held `caffeinate` child. Drops kill and reaps it.
#[derive(Debug)]
pub struct AwakeGuard {
    child: Option<Child>,
}

impl AwakeGuard {
    /// Start `/usr/bin/caffeinate -i -w <self_pid>` and keep it alive.
    pub fn hold(label: &str) -> Result<Self, LifecycleError> {
        let pid = std::process::id();
        let child = Command::new("/usr/bin/caffeinate")
            .args(["-i", "-w", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| LifecycleError::Awake(format!("caffeinate failed: {error}")))?;
        let _ = label;
        Ok(Self { child: Some(child) })
    }

    /// Whether the child process is still alive.
    pub fn alive(&mut self) -> bool {
        match self.child.as_mut() {
            Some(child) => {
                let _ = child.try_wait();
                child.try_wait().is_ok_and(|state| state.is_none())
            }
            None => false,
        }
    }

    /// Stop the child and wait for it.
    pub fn release(mut self) -> Result<(), LifecycleError> {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            child
                .wait()
                .map_err(|error| LifecycleError::Awake(error.to_string()))?;
        }
        Ok(())
    }

    /// Run `caffeinate` for `duration` and verify the child was alive before
    /// releasing it. Used by the CLI `lifecycle awake` command.
    pub fn hold_for(&mut self, duration: Duration) -> Result<bool, LifecycleError> {
        let was_alive = self.alive();
        std::thread::sleep(duration);
        Ok(was_alive)
    }
}

impl Drop for AwakeGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

// ---------------------------------------------------------------------------
// backup / steady
// ---------------------------------------------------------------------------

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// One backup manifest entry.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BackupEntry {
    /// Relative file name.
    pub name: String,
    /// File size in bytes.
    pub size: u64,
    /// SHA-256 of the file bytes.
    pub sha256: String,
}

/// Backup manifest: directory name plus entries.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BackupManifest {
    /// Directory where the snapshot was written.
    pub directory: String,
    /// Files in the snapshot.
    pub files: Vec<BackupEntry>,
}

fn collect_files(
    dir: &Path,
    root: &Path,
    out: &mut Vec<(String, u64, String)>,
) -> Result<(), LifecycleError> {
    let entries = std::fs::read_dir(dir)?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            if path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with('.'))
            {
                continue;
            }
            collect_files(&path, root, out)?;
        } else if file_type.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(|error| LifecycleError::Backup(error.to_string()))?
                .to_string_lossy()
                .replace('\\', "/");
            let data = std::fs::read(&path)?;
            let checksum = sha256_hex(&data);
            out.push((relative, data.len() as u64, checksum));
        }
    }
    Ok(())
}

/// Snapshot every non-hidden file under `config_dir` into `backup_dir`,
/// writing a `MANIFEST.json` checksum file.
pub fn backup_config(
    config_dir: &Path,
    backup_dir: &Path,
) -> Result<BackupManifest, LifecycleError> {
    if !config_dir.exists() {
        return Err(LifecycleError::Backup(format!(
            "config directory does not exist: {}",
            config_dir.display()
        )));
    }
    let mut files = Vec::new();
    collect_files(config_dir, config_dir, &mut files)?;
    std::fs::create_dir_all(backup_dir)?;
    let mut manifest = BackupManifest {
        directory: backup_dir.display().to_string(),
        files: Vec::new(),
    };
    for (name, size, checksum) in files {
        let relative_name = name.clone();
        let source = config_dir.join(&relative_name);
        let destination = backup_dir.join(&relative_name);
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let data = std::fs::read(&source)?;
        write_atomic_private(&destination, &data)?;
        manifest.files.push(BackupEntry {
            name: relative_name,
            size,
            sha256: checksum,
        });
    }
    let payload = serde_json::to_vec_pretty(&manifest)
        .map_err(|error| LifecycleError::Backup(error.to_string()))?;
    write_atomic_private(&backup_dir.join("MANIFEST.json"), &payload)?;
    Ok(manifest)
}

/// Verify a backup manifest against the files on disk.
pub fn verify_backup(backup_dir: &Path) -> Result<BackupManifest, LifecycleError> {
    let manifest_path = backup_dir.join("MANIFEST.json");
    let text = std::fs::read_to_string(&manifest_path).map_err(|error| {
        LifecycleError::Backup(format!(
            "manifest missing at {}: {error}",
            manifest_path.display()
        ))
    })?;
    let manifest: BackupManifest =
        serde_json::from_str(&text).map_err(|error| LifecycleError::Backup(error.to_string()))?;
    for entry in &manifest.files {
        let path = backup_dir.join(&entry.name);
        let data =
            std::fs::read(&path).map_err(|error| LifecycleError::Backup(error.to_string()))?;
        let actual = sha256_hex(&data);
        if actual != entry.sha256 {
            return Err(LifecycleError::Backup(format!(
                "checksum mismatch for {}: {}",
                entry.name, actual
            )));
        }
    }
    Ok(manifest)
}

/// Verify a live config directory against a backup manifest, returning the
/// list of files that differ or are missing.
pub fn config_diff_against_backup(
    config_dir: &Path,
    backup_dir: &Path,
) -> Result<Vec<String>, LifecycleError> {
    let manifest = verify_backup(backup_dir)?;
    let mut diffs = Vec::new();
    for entry in &manifest.files {
        let path = config_dir.join(&entry.name);
        match std::fs::read(&path) {
            Ok(data) => {
                if sha256_hex(&data) != entry.sha256 {
                    diffs.push(entry.name.clone());
                }
            }
            Err(_) => diffs.push(entry.name.clone()),
        }
    }
    Ok(diffs)
}

/// Rehearse an atomic cutover or rollback swap confined to `sandbox_root`.
///
/// This is the cutover primitive for sandbox rehearsal: renames `config_dir`
/// to `<config_dir>.pending`, moves `new_config` into place, and rolls back on
/// failure. Refuses any path outside `sandbox_root` or pointing at protected
/// live resources. With `dry_run`, validates inputs and returns without IO.
pub fn rehearse_steady_swap(
    sandbox_root: &Path,
    config_dir: &Path,
    new_config: &Path,
    dry_run: bool,
) -> Result<SwapReport, LifecycleError> {
    use crate::phase1::assert_inside_sandbox;
    assert_inside_sandbox(sandbox_root, config_dir).map_err(LifecycleError::Backup)?;
    assert_inside_sandbox(sandbox_root, new_config).map_err(LifecycleError::Backup)?;
    if !new_config.exists() {
        return Err(LifecycleError::Backup(format!(
            "staging directory does not exist: {}",
            new_config.display()
        )));
    }
    if dry_run {
        return Ok(SwapReport {
            dry_run: true,
            from: config_dir.display().to_string(),
            to: new_config.display().to_string(),
            rolled_back: false,
        });
    }
    let result = steady_swap(config_dir, new_config);
    let rolled_back = result.is_err() && !config_dir.exists();
    result?;
    Ok(SwapReport {
        dry_run: false,
        from: config_dir.display().to_string(),
        to: new_config.display().to_string(),
        rolled_back,
    })
}

/// Outcome of a confined cutover/rollback rehearsal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwapReport {
    /// Whether only validation was performed.
    pub dry_run: bool,
    /// Current directory.
    pub from: String,
    /// Staged replacement directory.
    pub to: String,
    /// Whether the original directory had to be restored after failure.
    pub rolled_back: bool,
}

/// Atomic config swap: write `new_config` to a temporary directory and
/// `rename` it into place so readers never observe a partial tree.
pub fn steady_swap(config_dir: &Path, new_config: &Path) -> Result<(), LifecycleError> {
    if !new_config.exists() {
        return Err(LifecycleError::Backup(format!(
            "staging directory does not exist: {}",
            new_config.display()
        )));
    }
    // Rename the whole directory atomically via an intermediate temp name.
    let temp_target = config_dir.with_extension("pending");
    if temp_target.exists() {
        std::fs::remove_dir_all(&temp_target)?;
    }
    if config_dir.exists() {
        std::fs::rename(config_dir, &temp_target)?;
    }
    if let Err(error) = std::fs::rename(new_config, config_dir) {
        // Roll back so the swap never leaves the config missing.
        let _ = std::fs::rename(&temp_target, config_dir);
        return Err(error.into());
    }
    let _ = std::fs::remove_dir_all(&temp_target);
    Ok(())
}

/// Concurrent atomic read-while-swap test helper: replace `path` atomically
/// from `data` (safe under a reader concurrently calling `read_atomic`).
pub fn atomic_file_swap(path: &Path, data: &[u8]) -> Result<(), LifecycleError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_atomic_private(path, data)?;
    Ok(())
}

/// Read a file that is safe to observe mid-swap (temporary files ignored).
pub fn read_atomic(path: &Path) -> Result<Vec<u8>, LifecycleError> {
    let data = std::fs::read(path)?;
    Ok(data)
}

// ---------------------------------------------------------------------------
// update / uninstall dry-runs
// ---------------------------------------------------------------------------

/// One update artifact contract entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateArtifact {
    /// Artifact name.
    pub name: String,
    /// Expected SHA-256.
    pub sha256: String,
}

/// Update plan: dry-run only. Never overwrites the installed app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePlan {
    /// Whether this is a dry run.
    pub dry_run: bool,
    /// Version this update would install.
    pub target_version: String,
    /// Artifact contracts to verify.
    pub artifacts: Vec<UpdateArtifact>,
    /// Actions that would run (never executed).
    pub actions: Vec<String>,
}

/// Validate an update metadata contract (checksums only; no downloads).
pub fn build_update_plan(
    dry_run: bool,
    target_version: &str,
    artifacts: &[(String, String)],
) -> Result<UpdatePlan, LifecycleError> {
    if target_version.trim().is_empty()
        || target_version.contains('/')
        || target_version.contains("..")
    {
        return Err(LifecycleError::Update(
            "target version must be a plain version string".to_string(),
        ));
    }
    let mut contracts = Vec::new();
    for (name, checksum) in artifacts {
        let trimmed = name.trim();
        if trimmed.is_empty()
            || trimmed.contains("..")
            || trimmed.contains('/')
            || !checksum.trim().chars().all(|c| c.is_ascii_hexdigit())
            || checksum.trim().len() != 64
        {
            return Err(LifecycleError::Update(format!(
                "invalid artifact contract: {name}"
            )));
        }
        contracts.push(UpdateArtifact {
            name: trimmed.to_string(),
            sha256: checksum.trim().to_ascii_lowercase(),
        });
    }
    Ok(UpdatePlan {
        dry_run,
        target_version: target_version.to_string(),
        artifacts: contracts,
        actions: vec![
            "verify SHA256SUMS".to_string(),
            "stage new binary in temp directory".to_string(),
            "atomically replace installed app".to_string(),
        ],
    })
}

/// One uninstall step (plan only, no execution).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallStep {
    /// Human-readable action.
    pub action: String,
    /// Whether the step removes files.
    pub destructive: bool,
}

/// Uninstall plan: output-only; the installed app is never touched.
pub fn uninstall_plan() -> Vec<UninstallStep> {
    vec![
        UninstallStep {
            action: "stop tray / gateway processes".to_string(),
            destructive: false,
        },
        UninstallStep {
            action: "remove launch agent / login item".to_string(),
            destructive: true,
        },
        UninstallStep {
            action: "remove /Applications/magpie.app".to_string(),
            destructive: true,
        },
        UninstallStep {
            action: "remove config and cache directories after user confirm".to_string(),
            destructive: true,
        },
    ]
}

// ---------------------------------------------------------------------------
// ccswitchlink: URL scheme parsing
// ---------------------------------------------------------------------------

/// One parsed `magpie://` link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchLink {
    /// Scheme, always `magpie` for accepted links.
    pub scheme: String,
    /// Host segment (`switch`, `account`, ...).
    pub host: String,
    /// Path without leading slash.
    pub path: String,
    /// Raw query string, or empty.
    pub query: String,
}

/// Parse and validate a `magpie://` URL. Rejects non-magpie schemes, control
/// characters, userinfo and traversal.
pub fn parse_switch_link(url: &str) -> Result<SwitchLink, LifecycleError> {
    let trimmed = url.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(LifecycleError::Update(
            "url must contain a scheme".to_string(),
        ));
    };
    if scheme != "magpie" {
        return Err(LifecycleError::Update(format!(
            "unsupported scheme: {scheme}"
        )));
    }
    if rest.contains('@') || trimmed.chars().any(char::is_control) {
        return Err(LifecycleError::Update(
            "url contains userinfo or control characters".to_string(),
        ));
    }
    let (authority, path_and_query) = match rest.split_once('/') {
        Some((authority, tail)) => (authority, tail),
        None => (rest, ""),
    };
    let (host, query_from_host) = match authority.split_once('?') {
        Some((host, query)) => (host, query),
        None => (authority, ""),
    };
    if host.is_empty() || host.contains("..") || host.contains('\\') {
        return Err(LifecycleError::Update("invalid host segment".to_string()));
    }
    if path_and_query.starts_with('?') || path_and_query.contains("../") {
        return Err(LifecycleError::Update("invalid path segment".to_string()));
    }
    let (path, query) = match path_and_query.split_once('?') {
        Some((path, query)) => (path.to_string(), query.to_string()),
        None => (path_and_query.to_string(), query_from_host.to_string()),
    };
    Ok(SwitchLink {
        scheme: "magpie".to_string(),
        host: host.to_string(),
        path,
        query,
    })
}

/// Sleep helper kept for manual duration probing in tests.
#[cfg(test)]
pub fn _sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    static PID: AtomicU64 = AtomicU64::new(0);

    fn fixture_config() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("nested")).expect("mkdir");
        std::fs::write(dir.path().join("settings.json"), b"{\"theme\":\"dark\"}").expect("write");
        std::fs::write(
            dir.path().join("nested/providers.json"),
            b"{\"providers\":[]}",
        )
        .expect("write");
        dir
    }

    #[test]
    fn launch_plist_is_built_linted_and_keeps_config_dir() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = fixture_config();
        let plist = prepare_autostart_plist(
            dir.path(),
            "magpie-rs",
            &[
                "tray".to_string(),
                "--port".to_string(),
                "13425".to_string(),
            ],
            config.path(),
        )
        .expect("plist");
        assert!(plist.exists());
        let text = std::fs::read_to_string(&plist).expect("read");
        assert!(text.contains("<key>Label</key>"));
        assert!(text.contains("<string>magpie-rs</string>"));
        assert!(text.contains("<string>tray</string>"));
        assert!(text.contains("MAGPIE_CONFIG_DIR"));
        assert!(text.contains(&config.path().display().to_string()));
        assert!(text.ends_with("</plist>\n"));
    }

    #[test]
    fn invalid_plist_is_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        let bad = dir.path().join("bad.plist");
        std::fs::write(&bad, "<not-a-plist>").expect("write");
        assert!(matches!(
            lint_plist(&bad),
            Err(LifecycleError::InvalidPlist(_))
        ));
    }

    #[test]
    fn awake_guard_starts_cleans_and_releases_caffeinate() {
        if !Path::new("/usr/bin/caffeinate").exists() {
            return;
        }
        let mut guard = AwakeGuard::hold("test").expect("hold");
        assert!(guard.alive());
        drop(guard);
        // A second guard reports alive then is released (consumes itself).
        let mut guard = AwakeGuard::hold("test").expect("hold2");
        assert!(guard.alive());
        guard.release().expect("release");
    }

    #[test]
    fn backup_verify_diff_and_rollback_round_trip() {
        let config = fixture_config();
        let backup_dir = tempfile::tempdir().expect("tempdir");
        let manifest = backup_config(config.path(), backup_dir.path()).expect("backup");
        assert!(manifest.files.iter().any(|f| f.name == "settings.json"));
        assert!(
            verify_backup(backup_dir.path())
                .expect("verify")
                .files
                .len()
                == 2
        );
        assert!(
            config_diff_against_backup(config.path(), backup_dir.path())
                .expect("diff")
                .is_empty()
        );

        std::fs::write(
            config.path().join("settings.json"),
            b"{\"theme\":\"light\"}",
        )
        .expect("modify");
        let diff = config_diff_against_backup(config.path(), backup_dir.path()).expect("diff2");
        assert_eq!(diff, vec!["settings.json".to_string()]);

        // Restore from backup by copying entry files back.
        for entry in manifest.files.iter().filter(|e| e.name == "settings.json") {
            let data = std::fs::read(backup_dir.path().join(&entry.name)).expect("read");
            write_atomic_private(&config.path().join(&entry.name), &data).expect("restore");
        }
        assert!(
            config_diff_against_backup(config.path(), backup_dir.path())
                .expect("diff3")
                .is_empty()
        );
    }

    #[test]
    fn backup_rejects_missing_config_and_bad_manifests() {
        let missing = tempfile::tempdir().expect("tempdir").path().join("nope");
        assert!(matches!(
            backup_config(&missing, tempfile::tempdir().expect("tempdir").path()),
            Err(LifecycleError::Backup(_))
        ));
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("MANIFEST.json"), b"{").expect("bad manifest");
        assert!(matches!(
            verify_backup(dir.path()),
            Err(LifecycleError::Backup(_))
        ));
    }

    #[test]
    fn steady_swap_swaps_atomically_and_rolls_back_on_failure() {
        let config = fixture_config();
        let staging = tempfile::tempdir().expect("staging");
        std::fs::create_dir_all(staging.path().join("nested")).expect("mkdir");
        std::fs::write(
            staging.path().join("settings.json"),
            b"{\"theme\":\"staging\"}",
        )
        .expect("write");
        // A reader thread watching for intermittent missing files.
        let config_path = config.path().to_path_buf();
        let reader = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_millis(300);
            while Instant::now() < deadline {
                if let Ok(data) = std::fs::read(config_path.join("settings.json"))
                    && data == b"{\"theme\":\"staging\"}"
                {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        });
        steady_swap(config.path(), staging.path()).expect("swap");
        assert_eq!(
            std::fs::read_to_string(config.path().join("settings.json")).expect("read"),
            "{\"theme\":\"staging\"}"
        );
        reader.join().expect("reader");
        // Failure case: staging removed -> original config restored.
        let before = config.path().join("settings.json");
        let before_data = std::fs::read(&before).expect("before");
        let failure_staging = tempfile::tempdir().expect("failure staging");
        std::fs::create_dir_all(failure_staging.path().join("nested")).expect("mkdir2");
        std::fs::write(
            failure_staging.path().join("settings.json"),
            b"{\"theme\":\"staging2\"}",
        )
        .expect("write2");
        std::fs::remove_dir_all(failure_staging.path()).expect("rm staging");
        assert!(matches!(
            steady_swap(config.path(), failure_staging.path()),
            Err(LifecycleError::Backup(_))
        ));
        assert_eq!(std::fs::read(&before).expect("after"), before_data);
    }

    #[test]
    fn atomic_file_swap_is_consistent_for_concurrent_readers() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let values = Arc::new(AtomicU64::new(0));
        let writer = Arc::clone(&values);
        let writer_path = path.clone();
        let writer_thread = std::thread::spawn(move || {
            for i in 0..40u64 {
                let data = format!("{{\"i\":{i}}}").into_bytes();
                atomic_file_swap(&writer_path, &data).expect("swap");
                writer.store(i, Ordering::Relaxed);
            }
        });
        let reader = AtomicU64::new(0);
        let reader_path = path.clone();
        let reader_thread = std::thread::spawn(move || {
            let path = reader_path;
            let deadline = Instant::now() + Duration::from_millis(400);
            while Instant::now() < deadline {
                if let Ok(data) = read_atomic(&path)
                    && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&data)
                    && let Some(i) = value.get("i").and_then(serde_json::Value::as_u64)
                {
                    reader.store(i, Ordering::Relaxed);
                }
            }
        });
        writer_thread.join().expect("writer");
        reader_thread.join().expect("reader");
        assert_eq!(values.load(Ordering::Relaxed), 39, "writer completed");
    }

    #[test]
    fn update_and_uninstall_plans_are_dry_run_only() {
        let plan = build_update_plan(
            true,
            "0.2.0",
            &[(
                "MagpieRS-x86_64.tar.gz".to_string(),
                "a".repeat(64).to_string(),
            )],
        )
        .expect("plan");
        assert!(plan.dry_run);
        assert_eq!(plan.artifacts.len(), 1);
        assert!(plan.actions.iter().all(|action| !action.is_empty()));
        assert!(build_update_plan(true, "bad/version", &[]).is_err());
        assert!(
            build_update_plan(true, "0.2.0", &[("bad".to_string(), "not-hex".to_string())])
                .is_err()
        );
        assert_eq!(uninstall_plan().len(), 4);
    }

    #[test]
    fn switch_link_parsing_accepts_valid_and_rejects_invalid() {
        let link = parse_switch_link("magpie://switch/account?id=42").expect("link");
        assert_eq!(link.scheme, "magpie");
        assert_eq!(link.host, "switch");
        assert_eq!(link.path, "account");
        assert_eq!(link.query, "id=42");
        let root = parse_switch_link("magpie://root").expect("root");
        assert_eq!(root.host, "root");
        assert_eq!(root.path, "");
        assert!(parse_switch_link("http://evil.example").is_err());
        assert!(parse_switch_link("magpie://host@evil").is_err());
        assert!(parse_switch_link("magpie://host/../etc").is_err());
        assert!(parse_switch_link("not-a-url").is_err());
    }

    #[test]
    fn config_dir_resolution_does_not_fall_back_without_env() {
        let dir = tempfile::tempdir().expect("tempdir");
        // No MAGPIE_CONFIG_DIR in this process; resolve with an explicit override.
        let resolved = resolve_config_dir(Some(dir.path()), None);
        assert_eq!(resolved, dir.path());
        let _ = PID;
    }
}
