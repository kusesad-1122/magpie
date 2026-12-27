//! Disk cache for remote catalog bodies (official plugin/model/partner
//! sources). Keys are validated source names, never user paths.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::atomic::write_atomic;

fn safe_key(key: &str) -> Option<&str> {
    if key.is_empty() || key.len() > 128 || key.contains("..") {
        return None;
    }
    if key
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        Some(key)
    } else {
        None
    }
}

/// Path of a cached body inside `cache_dir` for a validated source key.
pub fn cache_path(cache_dir: &Path, key: &str) -> Option<PathBuf> {
    Some(cache_dir.join(format!("{}.cache", safe_key(key)?)))
}

/// Read a cached body only when it exists and its modification time is
/// within `ttl`. Missing, expired, or unsafe keys return `None`.
pub fn read_fresh_cache(cache_dir: &Path, key: &str, ttl: Duration) -> Option<Vec<u8>> {
    let path = cache_path(cache_dir, key)?;
    let modified = fs::metadata(&path).ok()?.modified().ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    if age > ttl {
        return None;
    }
    fs::read(path).ok()
}

/// Read a cached body regardless of age, for offline fallback.
pub fn read_stale_cache(cache_dir: &Path, key: &str) -> Option<Vec<u8>> {
    let path = cache_path(cache_dir, key)?;
    fs::read(path).ok()
}

/// Store a downloaded catalog body atomically in `cache_dir`.
pub fn write_cache(cache_dir: &Path, key: &str, body: &[u8]) -> io::Result<PathBuf> {
    let path = cache_path(cache_dir, key)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid cache source key"))?;
    write_atomic(&path, body)?;
    Ok(path)
}

/// Store or read a small sidecar (ETag) next to the cached catalog body.
pub fn read_cache_meta(cache_dir: &Path, key: &str) -> Option<String> {
    let path = cache_path(cache_dir, key)?.with_extension("etag");
    fs::read_to_string(path).ok()
}

/// Persist an ETag sidecar for conditional revalidation.
pub fn write_cache_meta(cache_dir: &Path, key: &str, value: &str) -> io::Result<()> {
    let path = cache_path(cache_dir, key)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid cache source key"))?
        .with_extension("etag");
    write_atomic(&path, value.as_bytes())
}

/// Touch a cached body so a 304 revalidation extends its TTL.
pub fn touch_cache(cache_dir: &Path, key: &str) -> io::Result<()> {
    let path = cache_path(cache_dir, key)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid cache source key"))?;
    let body = fs::read(&path)?;
    write_atomic(&path, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_cache_round_trips_and_rejects_traversal() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_cache(dir.path(), "plugins-tagged", b"{\"ok\":true}").expect("write");
        assert_eq!(
            read_fresh_cache(dir.path(), "plugins-tagged", Duration::from_secs(60)),
            Some(b"{\"ok\":true}".to_vec())
        );
        assert_eq!(
            read_fresh_cache(dir.path(), "../escape", Duration::from_secs(60)),
            None
        );
        assert!(write_cache(dir.path(), "a/b", b"x").is_err());
    }
}
