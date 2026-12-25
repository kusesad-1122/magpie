//! Atomic file replacement: write to a sibling temp file, fsync, rename.
//!
//! A rename on the same filesystem is atomic, so readers never observe a
//! half-written config file even if the process dies mid-write. Sensitive
//! documents use [`write_atomic_private`] to force owner-only (0600) mode.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{}-{nanos}", std::process::id())
}

/// Atomically replace `path` with `data`, creating parent directories.
///
/// The temporary file lives beside the target so the final rename stays on
/// the same filesystem. On failure the temporary file is removed and the
/// original target is left untouched.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    write_atomic_with_mode(path, data, None)
}

/// Atomically replace `path` with `data` using owner-only (0600) permissions
/// on Unix. Use for credential-bearing documents (`settings.json`,
/// `caller-keys.json`, `logins.json`, ...).
pub fn write_atomic_private(path: &Path, data: &[u8]) -> io::Result<()> {
    write_atomic_with_mode(path, data, Some(0o600))
}

/// Atomically replace `path` with `data`, optionally forcing a Unix mode.
pub fn write_atomic_with_mode(path: &Path, data: &[u8], mode: Option<u32>) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let file_name = path.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "target path has no file name")
    })?;
    let temp_path: PathBuf = parent.join(format!(
        ".{}.tmp-{}",
        file_name.to_string_lossy(),
        unique_suffix()
    ));

    let result = (|| -> io::Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if let Some(mode) = mode {
            options.mode(mode);
        }
        let mut file: File = options.open(&temp_path)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        #[cfg(unix)]
        if let Some(mode) = mode {
            // The process umask may have masked bits; enforce the exact mode.
            fs::set_permissions(&temp_path, fs::Permissions::from_mode(mode))?;
        }
        fs::rename(&temp_path, path)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_parent_directories_and_writes_content() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("nested").join("state.json");
        write_atomic(&target, b"{\"ok\":true}\n").expect("write");
        assert_eq!(
            fs::read_to_string(&target).expect("read"),
            "{\"ok\":true}\n"
        );
    }

    #[test]
    fn replaces_existing_content_without_leaving_temp_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("settings.json");
        fs::write(&target, "old").expect("seed");
        write_atomic(&target, b"new").expect("replace");
        assert_eq!(fs::read_to_string(&target).expect("read"), "new");

        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .expect("read dir")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with('.'))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temporary files left behind: {leftovers:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn private_writes_force_owner_only_permissions() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("caller-keys.json");
        write_atomic_private(&target, b"[]").expect("private write");
        let mode = fs::metadata(&target)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "expected 0600, got {mode:o}");
    }

    #[cfg(unix)]
    #[test]
    fn private_write_replaces_looser_permissions() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("logins.json");
        fs::write(&target, "old").expect("seed");
        fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).expect("chmod");
        write_atomic_private(&target, b"new").expect("replace");
        let mode = fs::metadata(&target)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
}
