//! Cross-process advisory file locks built on `std::fs::File::try_lock`.
//!
//! Mirrors `internal/filelock`: a sibling lock file is taken exclusively for
//! the duration of a read-modify-write, with a bounded wait so a stuck holder
//! cannot block a CLI invocation forever.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Errors returned while taking a file lock.
#[derive(Debug, thiserror::Error)]
pub enum LockError {
    /// Another process (or handle) currently holds the lock.
    #[error("file is locked by another process: {0}")]
    Busy(PathBuf),
    /// The lock file could not be opened or locked.
    #[error("failed to lock {path}: {source}")]
    Io {
        /// Lock file path.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },
}

/// An exclusive advisory lock; released on drop.
#[derive(Debug)]
pub struct FileLock {
    file: File,
    path: PathBuf,
}

impl FileLock {
    /// Try to take the lock without waiting.
    pub fn try_acquire(path: &Path) -> Result<Self, LockError> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent).map_err(|source| LockError::Io {
                path: path.to_path_buf(),
                source,
            })?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|source| LockError::Io {
                path: path.to_path_buf(),
                source,
            })?;
        match file.try_lock() {
            Ok(()) => Ok(Self {
                file,
                path: path.to_path_buf(),
            }),
            Err(std::fs::TryLockError::WouldBlock) => Err(LockError::Busy(path.to_path_buf())),
            Err(std::fs::TryLockError::Error(source)) => Err(LockError::Io {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    /// Try to take the lock, polling until `timeout` elapses.
    pub fn acquire_timeout(path: &Path, timeout: Duration) -> Result<Self, LockError> {
        let deadline = Instant::now() + timeout;
        loop {
            match Self::try_acquire(path) {
                Ok(lock) => return Ok(lock),
                Err(LockError::Busy(busy_path)) => {
                    if Instant::now() >= deadline {
                        return Err(LockError::Busy(busy_path));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Path of the lock file.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_handle_is_busy_until_first_is_dropped() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json.lock");
        let first = FileLock::try_acquire(&path).expect("first lock");
        assert!(matches!(
            FileLock::try_acquire(&path),
            Err(LockError::Busy(_))
        ));
        drop(first);
        let second = FileLock::try_acquire(&path).expect("lock after release");
        assert_eq!(second.path(), path.as_path());
    }

    #[test]
    fn timeout_reports_busy_after_deadline() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("logins.json.lock");
        let _held = FileLock::try_acquire(&path).expect("held");
        let started = Instant::now();
        let result = FileLock::acquire_timeout(&path, Duration::from_millis(60));
        assert!(matches!(result, Err(LockError::Busy(_))));
        assert!(started.elapsed() >= Duration::from_millis(50));
    }

    #[test]
    fn creates_missing_parent_directories() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("nested").join("file.lock");
        let lock = FileLock::try_acquire(&path).expect("lock");
        assert!(path.exists());
        drop(lock);
    }
}
