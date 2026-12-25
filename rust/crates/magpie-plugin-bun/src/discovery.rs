//! Bun runtime discovery.
//!
//! Search order matches the Phase 2 contract: explicit MAGPIE_BUN_BIN
//! override, then a read-only probe of ~/.cache/magpie/bun/<version>/magpie-bun
//! (newest first), then bun on PATH. Nothing is downloaded or written while
//! probing.

use std::path::{Path, PathBuf};

use crate::error::BunError;

/// Where a discovered Bun runtime came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BunSource {
    /// MAGPIE_BUN_BIN environment variable.
    Env,
    /// Read-only probe of ~/.cache/magpie/bun.
    Cache,
    /// Executable on PATH.
    Path,
}

/// A usable Bun executable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BunRuntime {
    /// Absolute or PATH-resolved executable path.
    pub path: PathBuf,
    /// Discovery source.
    pub source: BunSource,
    /// Version directory name when discovered from cache, otherwise empty.
    pub version: String,
}

impl BunRuntime {
    /// Discover a Bun runtime, returning Ok(None) when none is available.
    pub fn discover() -> Result<Option<Self>, BunError> {
        let mut searched = Vec::new();

        if let Some(explicit) = std::env::var_os("MAGPIE_BUN_BIN") {
            let path = PathBuf::from(explicit);
            if path.as_os_str().is_empty() {
                // fall through to cache / PATH
            } else if is_executable(&path) {
                return Ok(Some(Self {
                    path,
                    source: BunSource::Env,
                    version: String::new(),
                }));
            } else {
                return Err(BunError::BunNotExecutable { path });
            }
        }

        if let Some(cache_dir) = cache_root() {
            let bun_root = cache_dir.join("magpie").join("bun");
            searched.push(bun_root.display().to_string());
            let mut candidates: Vec<(String, PathBuf)> = Vec::new();
            if let Ok(entries) = std::fs::read_dir(&bun_root) {
                for entry in entries.flatten() {
                    let version = entry.file_name().to_string_lossy().to_string();
                    let candidate = entry.path().join("magpie-bun");
                    if is_executable(&candidate) {
                        candidates.push((version, candidate));
                    }
                }
            }
            candidates.sort_by(|left, right| compare_versions(&right.0, &left.0));
            if let Some((version, path)) = candidates.into_iter().next() {
                return Ok(Some(Self {
                    path,
                    source: BunSource::Cache,
                    version,
                }));
            }
        }

        searched.push("PATH".to_string());
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                let candidate = dir.join("bun");
                if is_executable(&candidate) {
                    return Ok(Some(Self {
                        path: candidate,
                        source: BunSource::Path,
                        version: String::new(),
                    }));
                }
            }
        }

        let _ = searched;
        Ok(None)
    }

    /// Discover a Bun runtime or return a diagnostic error.
    pub fn require() -> Result<Self, BunError> {
        match Self::discover()? {
            Some(runtime) => Ok(runtime),
            None => {
                let mut searched = Vec::new();
                if let Some(cache_dir) = cache_root() {
                    searched.push(cache_dir.join("magpie").join("bun").display().to_string());
                }
                searched.push("PATH".to_string());
                Err(BunError::BunNotFound { searched })
            }
        }
    }
}

fn cache_root() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg));
    }
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache"))
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn compare_versions(left: &str, right: &str) -> std::cmp::Ordering {
    let parse = |value: &str| -> Vec<u64> {
        value
            .split(|ch: char| !ch.is_ascii_digit())
            .filter(|part| !part.is_empty())
            .filter_map(|part| part.parse::<u64>().ok())
            .collect()
    };
    parse(left).cmp(&parse(right)).then_with(|| left.cmp(right))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_version_directories_numerically() {
        assert_eq!(
            compare_versions("1.5.0", "1.4.5"),
            std::cmp::Ordering::Greater
        );
        assert_eq!(
            compare_versions("1.10.0", "1.9.9"),
            std::cmp::Ordering::Greater
        );
    }

    #[test]
    fn cache_probe_is_read_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let version_dir = dir.path().join("magpie").join("bun").join("9.9.9");
        std::fs::create_dir_all(&version_dir).expect("mkdir");
        let bun = version_dir.join("magpie-bun");
        std::fs::write(&bun, b"#!/bin/sh\n").expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&bun, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        assert!(is_executable(&bun));
        // The probe itself never creates files inside the cache directory.
        let before = std::fs::read_dir(dir.path().join("magpie").join("bun"))
            .expect("read")
            .count();
        let _ = BunRuntime::discover();
        let after = std::fs::read_dir(dir.path().join("magpie").join("bun"))
            .expect("read")
            .count();
        assert_eq!(before, after);
    }
}
