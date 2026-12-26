//! Two-way configuration sync engine with manifest hashing and conflict
//! policies (local first, remote first, keep a conflict copy).

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::backend::{RemoteStore, SyncError};
use crate::sigv4::hash;

/// Remote manifest object name.
pub const MANIFEST_KEY: &str = "manifest.json";
/// Local record of the last synced state used for conflict detection.
pub const STATE_FILE: &str = ".magpie-sync-state.json";
/// Configuration files eligible for sync by default.
pub const DEFAULT_SYNC_FILES: &[&str] = &[
    "settings.json",
    "providers.json",
    "plugins.json",
    "library.json",
    "caller-keys.json",
    "logins.json",
];

/// What to do when local and remote both changed since the last sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictPolicy {
    /// Keep the local copy and overwrite the remote.
    LocalFirst,
    /// Keep the remote copy and overwrite the local file.
    RemoteFirst,
    /// Save the remote copy as `<file>.conflict-<hash>` and push local.
    KeepBoth,
}

impl ConflictPolicy {
    /// Parse the CLI spelling.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "local" | "local-first" => Some(Self::LocalFirst),
            "remote" | "remote-first" => Some(Self::RemoteFirst),
            "both" | "keep-both" => Some(Self::KeepBoth),
            _ => None,
        }
    }

    /// Stable label used in reports.
    pub fn label(self) -> &'static str {
        match self {
            Self::LocalFirst => "local-first",
            Self::RemoteFirst => "remote-first",
            Self::KeepBoth => "keep-both",
        }
    }
}

/// One manifest entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    /// Lowercase hex SHA-256 of the file bytes.
    pub sha256: String,
    /// File size in bytes.
    pub size: u64,
    /// Last modification time in Unix milliseconds.
    pub modified_ms: i64,
}

/// The remote/local manifest listing tracked files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Manifest format version.
    pub version: u32,
    /// Update time in Unix milliseconds.
    pub updated_ms: i64,
    /// Tracked files by relative name.
    pub files: BTreeMap<String, ManifestEntry>,
}

/// A conflict between local and remote edits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictRecord {
    /// File name.
    pub file: String,
    /// Local SHA-256 (or `missing`).
    pub local: String,
    /// Remote SHA-256 (or `missing`).
    pub remote: String,
    /// Resolution attempted.
    pub resolution: String,
}

/// Result of a sync run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncReport {
    /// Whether this run was a dry run.
    pub dry_run: bool,
    /// Files absent on both sides.
    pub missing: Vec<String>,
    /// Files identical on both sides.
    pub unchanged: Vec<String>,
    /// Files pushed to the remote.
    pub pushed: Vec<String>,
    /// Files pulled from the remote.
    pub pulled: Vec<String>,
    /// Conflicts detected and how they were resolved.
    pub conflicts: Vec<ConflictRecord>,
    /// Conflict copies created locally.
    pub conflict_copies: Vec<String>,
}

impl SyncReport {
    /// True when nothing would change.
    pub fn is_clean(&self) -> bool {
        self.pushed.is_empty()
            && self.pulled.is_empty()
            && self.conflicts.is_empty()
            && self.conflict_copies.is_empty()
            && self.missing.is_empty()
    }
}

/// Current Unix time in milliseconds.
fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn file_entry(data: &[u8], modified_ms: i64) -> ManifestEntry {
    ManifestEntry {
        sha256: hash(data),
        size: data.len() as u64,
        modified_ms,
    }
}

fn read_local(dir: &Path, name: &str) -> Result<Option<Vec<u8>>, SyncError> {
    // Reject names that would escape the sync directory.
    if name.contains("..") || name.contains('/') || name.contains('\\') {
        return Err(SyncError::Config(format!("unsafe sync file name: {name}")));
    }
    let path = dir.join(name);
    match std::fs::read(&path) {
        Ok(data) => Ok(Some(data)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn write_local_atomic(dir: &Path, name: &str, data: &[u8]) -> Result<(), SyncError> {
    if name.contains("..") || name.contains('/') || name.contains('\\') {
        return Err(SyncError::Config(format!("unsafe sync file name: {name}")));
    }
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{name}.sync-tmp"));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, dir.join(name))?;
    Ok(())
}

fn load_manifest_bytes(bytes: Option<Vec<u8>>) -> Result<Manifest, SyncError> {
    match bytes {
        None => Ok(Manifest {
            version: 1,
            updated_ms: 0,
            files: BTreeMap::new(),
        }),
        Some(data) => serde_json::from_slice(&data)
            .map_err(|error| SyncError::Decode(format!("manifest: {error}"))),
    }
}

/// Summary of local/remote state used by `status` and `diff`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    /// File name.
    pub file: String,
    /// Local SHA-256, when the file exists.
    pub local: Option<String>,
    /// Remote SHA-256 from the manifest, when tracked.
    pub remote: Option<String>,
    /// Hash recorded at the last sync, when any.
    pub base: Option<String>,
    /// `same`, `local-only`, `remote-only`, `local-changed`, `remote-changed`,
    /// `both-changed` or `absent`.
    pub status: String,
}

/// Compare the local directory with the remote manifest and last-sync state.
pub async fn diff(
    store: &dyn RemoteStore,
    dir: &Path,
    files: &[String],
) -> Result<Vec<FileDiff>, SyncError> {
    let remote = load_manifest_bytes(store.get(MANIFEST_KEY).await?)?;
    let base = load_manifest_bytes(read_local(dir, STATE_FILE)?)?;
    let mut out = Vec::new();
    for name in files {
        let local_bytes = read_local(dir, name)?;
        let local = local_bytes.as_deref().map(hash);
        let remote_hash = remote.files.get(name).map(|entry| entry.sha256.clone());
        let base_hash = base.files.get(name).map(|entry| entry.sha256.clone());
        let status = if local.is_none() && remote_hash.is_none() {
            "absent"
        } else if local == remote_hash {
            "same"
        } else {
            let changed_local = local != base_hash;
            let changed_remote = remote_hash != base_hash;
            match (changed_local, changed_remote) {
                (true, true) => "both-changed",
                (true, false) => {
                    if remote_hash.is_none() {
                        "local-only"
                    } else {
                        "local-changed"
                    }
                }
                (false, true) => {
                    if local.is_none() {
                        "remote-only"
                    } else {
                        "remote-changed"
                    }
                }
                (false, false) => {
                    if local.is_none() {
                        "remote-only"
                    } else if remote_hash.is_none() {
                        "local-only"
                    } else {
                        "local-changed"
                    }
                }
            }
        };
        out.push(FileDiff {
            file: name.clone(),
            local,
            remote: remote_hash,
            base: base_hash,
            status: status.to_string(),
        });
    }
    Ok(out)
}

/// Two-way sync: pushes local-only changes, pulls remote-only changes and
/// applies `policy` when both sides changed since the last sync.
pub async fn sync_two_way(
    store: &dyn RemoteStore,
    dir: &Path,
    files: &[String],
    policy: ConflictPolicy,
    dry_run: bool,
) -> Result<SyncReport, SyncError> {
    let mut remote_manifest = load_manifest_bytes(store.get(MANIFEST_KEY).await?)?;
    let mut base_manifest = load_manifest_bytes(read_local(dir, STATE_FILE)?)?;
    let mut report = SyncReport {
        dry_run,
        ..SyncReport::default()
    };
    let mut remote_changed = false;

    for name in files {
        let local_bytes = read_local(dir, name)?;
        let local_hash = local_bytes.as_deref().map(hash);
        let remote_bytes = store.get(name).await?;
        let remote_hash = remote_bytes.as_deref().map(hash);
        let base_hash = base_manifest
            .files
            .get(name)
            .map(|entry| entry.sha256.clone());

        if local_hash.is_none() && remote_hash.is_none() {
            report.missing.push(name.clone());
            continue;
        }
        if local_hash == remote_hash {
            report.unchanged.push(name.clone());
            // Keep the base in step so later edits are judged against reality.
            if let Some(hash_value) = local_hash
                && base_hash.as_deref() != Some(hash_value.as_str())
            {
                let size = local_bytes.as_ref().map_or(0, Vec::len) as u64;
                base_manifest.files.insert(
                    name.clone(),
                    ManifestEntry {
                        sha256: hash_value,
                        size,
                        modified_ms: now_ms(),
                    },
                );
            }
            continue;
        }

        let changed_local = local_hash != base_hash;
        let changed_remote = remote_hash != base_hash;

        if changed_local && changed_remote {
            let local_label = local_hash.clone().unwrap_or_else(|| "missing".to_string());
            let remote_label = remote_hash.clone().unwrap_or_else(|| "missing".to_string());
            match policy {
                ConflictPolicy::LocalFirst => {
                    if let Some(bytes) = &local_bytes {
                        if !dry_run {
                            store.put(name, bytes).await?;
                        }
                        let entry = file_entry(bytes, now_ms());
                        remote_manifest.files.insert(name.clone(), entry.clone());
                        base_manifest.files.insert(name.clone(), entry);
                        remote_changed = true;
                        report.pushed.push(name.clone());
                    }
                    report.conflicts.push(ConflictRecord {
                        file: name.clone(),
                        local: local_label,
                        remote: remote_label,
                        resolution: "local-first".to_string(),
                    });
                }
                ConflictPolicy::RemoteFirst => {
                    if let Some(bytes) = &remote_bytes {
                        if !dry_run {
                            write_local_atomic(dir, name, bytes)?;
                        }
                        let entry = file_entry(bytes, now_ms());
                        remote_manifest.files.insert(name.clone(), entry.clone());
                        base_manifest.files.insert(name.clone(), entry);
                        report.pulled.push(name.clone());
                    }
                    report.conflicts.push(ConflictRecord {
                        file: name.clone(),
                        local: local_label,
                        remote: remote_label,
                        resolution: "remote-first".to_string(),
                    });
                }
                ConflictPolicy::KeepBoth => {
                    let short = remote_hash
                        .as_deref()
                        .map(|value| &value[..value.len().min(8)])
                        .unwrap_or("missing");
                    let copy_name = format!("{name}.conflict-{short}");
                    if let Some(bytes) = &remote_bytes {
                        if !dry_run {
                            write_local_atomic(dir, &copy_name, bytes)?;
                        }
                        report.conflict_copies.push(copy_name);
                    }
                    if let Some(bytes) = &local_bytes {
                        if !dry_run {
                            store.put(name, bytes).await?;
                        }
                        let entry = file_entry(bytes, now_ms());
                        remote_manifest.files.insert(name.clone(), entry.clone());
                        base_manifest.files.insert(name.clone(), entry);
                        remote_changed = true;
                        report.pushed.push(name.clone());
                    }
                    report.conflicts.push(ConflictRecord {
                        file: name.clone(),
                        local: local_label,
                        remote: remote_label,
                        resolution: "keep-both".to_string(),
                    });
                }
            }
            continue;
        }

        if changed_local {
            if let Some(bytes) = &local_bytes {
                if !dry_run {
                    store.put(name, bytes).await?;
                }
                let entry = file_entry(bytes, now_ms());
                remote_manifest.files.insert(name.clone(), entry.clone());
                base_manifest.files.insert(name.clone(), entry);
                remote_changed = true;
                report.pushed.push(name.clone());
            }
            continue;
        }

        // Remote changed only.
        if let Some(bytes) = &remote_bytes {
            if !dry_run {
                write_local_atomic(dir, name, bytes)?;
            }
            let entry = file_entry(bytes, now_ms());
            remote_manifest.files.insert(name.clone(), entry.clone());
            base_manifest.files.insert(name.clone(), entry);
            report.pulled.push(name.clone());
        }
    }

    if !dry_run {
        remote_manifest.version = 1;
        remote_manifest.updated_ms = now_ms();
        if remote_changed || store.get(MANIFEST_KEY).await?.is_none() {
            let bytes = serde_json::to_vec_pretty(&remote_manifest)
                .map_err(|error| SyncError::Decode(error.to_string()))?;
            store.put(MANIFEST_KEY, &bytes).await?;
        }
        base_manifest.version = 1;
        base_manifest.updated_ms = now_ms();
        let state = serde_json::to_vec_pretty(&base_manifest)
            .map_err(|error| SyncError::Decode(error.to_string()))?;
        write_local_atomic(dir, STATE_FILE, &state)?;
    }
    Ok(report)
}

/// Force-push every selected local file to the remote (local wins).
pub async fn push_all(
    store: &dyn RemoteStore,
    dir: &Path,
    files: &[String],
    dry_run: bool,
) -> Result<SyncReport, SyncError> {
    let mut remote_manifest = load_manifest_bytes(store.get(MANIFEST_KEY).await?)?;
    let mut base_manifest = load_manifest_bytes(read_local(dir, STATE_FILE)?)?;
    let mut report = SyncReport {
        dry_run,
        ..SyncReport::default()
    };
    for name in files {
        let Some(bytes) = read_local(dir, name)? else {
            report.missing.push(name.clone());
            continue;
        };
        let entry = file_entry(&bytes, now_ms());
        let already = remote_manifest.files.get(name).map(|e| &e.sha256) == Some(&entry.sha256)
            && store.get(name).await?.as_deref().map(hash).as_deref()
                == Some(entry.sha256.as_str());
        if already {
            report.unchanged.push(name.clone());
        } else if dry_run {
            report.pushed.push(name.clone());
        } else {
            store.put(name, &bytes).await?;
            report.pushed.push(name.clone());
        }
        remote_manifest.files.insert(name.clone(), entry.clone());
        base_manifest.files.insert(name.clone(), entry);
    }
    if !dry_run {
        remote_manifest.version = 1;
        remote_manifest.updated_ms = now_ms();
        let bytes = serde_json::to_vec_pretty(&remote_manifest)
            .map_err(|error| SyncError::Decode(error.to_string()))?;
        store.put(MANIFEST_KEY, &bytes).await?;
        base_manifest.version = 1;
        base_manifest.updated_ms = now_ms();
        let state = serde_json::to_vec_pretty(&base_manifest)
            .map_err(|error| SyncError::Decode(error.to_string()))?;
        write_local_atomic(dir, STATE_FILE, &state)?;
    }
    Ok(report)
}

/// Force-pull every selected remote file to the local directory (remote wins).
pub async fn pull_all(
    store: &dyn RemoteStore,
    dir: &Path,
    files: &[String],
    dry_run: bool,
) -> Result<SyncReport, SyncError> {
    let mut remote_manifest = load_manifest_bytes(store.get(MANIFEST_KEY).await?)?;
    let mut base_manifest = load_manifest_bytes(read_local(dir, STATE_FILE)?)?;
    let mut report = SyncReport {
        dry_run,
        ..SyncReport::default()
    };
    for name in files {
        let remote_bytes = store.get(name).await?;
        let Some(bytes) = remote_bytes else {
            report.missing.push(name.clone());
            continue;
        };
        let entry = file_entry(&bytes, now_ms());
        let local_bytes = read_local(dir, name)?;
        let same = local_bytes.as_deref().map(hash).as_deref() == Some(entry.sha256.as_str());
        if same {
            report.unchanged.push(name.clone());
        } else if dry_run {
            report.pulled.push(name.clone());
        } else {
            write_local_atomic(dir, name, &bytes)?;
            report.pulled.push(name.clone());
        }
        remote_manifest.files.insert(name.clone(), entry.clone());
        base_manifest.files.insert(name.clone(), entry);
    }
    if !dry_run {
        base_manifest.version = 1;
        base_manifest.updated_ms = now_ms();
        let state = serde_json::to_vec_pretty(&base_manifest)
            .map_err(|error| SyncError::Decode(error.to_string()))?;
        write_local_atomic(dir, STATE_FILE, &state)?;
    }
    Ok(report)
}
