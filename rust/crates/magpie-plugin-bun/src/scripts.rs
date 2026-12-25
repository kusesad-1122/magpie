//! Materializes the embedded upstream host scripts into an isolated directory.

use std::path::{Path, PathBuf};

use magpie_storage::write_atomic;
use sha2::{Digest, Sha256};

use crate::error::BunError;

/// Directory name under config_dir that holds the materialized scripts.
pub const PLUGIN_HOST_DIR: &str = "plugin-host";

/// Paths of the three materialized host scripts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostScripts {
    /// Directory holding the scripts.
    pub dir: PathBuf,
    /// Materialized host.js.
    pub host: PathBuf,
    /// Materialized opens.js (Bun --preload).
    pub opens: PathBuf,
    /// Materialized pi.js.
    pub pi: PathBuf,
}

impl HostScripts {
    /// Write (or verify) host.js, opens.js and pi.js under config_dir/plugin-host.
    ///
    /// Files are content-addressed (first 6 bytes of SHA-256, like upstream)
    /// and replaced atomically; existing files with matching content are reused.
    pub fn materialize(config_dir: &Path) -> Result<Self, BunError> {
        let dir = config_dir.join(PLUGIN_HOST_DIR);
        std::fs::create_dir_all(&dir)?;
        let host = write_script(&dir, "host", crate::UPSTREAM_HOST_JS)?;
        let opens = write_script(&dir, "opens", crate::UPSTREAM_OPENS_JS)?;
        let pi = write_script(&dir, "pi", crate::UPSTREAM_PI_JS)?;
        Ok(Self {
            dir,
            host,
            opens,
            pi,
        })
    }
}

/// Content-addressed script name: <name>-<first 12 hex chars of sha256>.js.
pub fn script_name(name: &str, bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut prefix = String::new();
    for byte in &digest[..6] {
        prefix.push_str(&format!("{byte:02x}"));
    }
    format!("{name}-{prefix}.js")
}

fn write_script(dir: &Path, name: &str, bytes: &str) -> Result<PathBuf, BunError> {
    let path = dir.join(script_name(name, bytes.as_bytes()));
    if let Ok(existing) = std::fs::read(&path) {
        if existing == bytes.as_bytes() {
            return Ok(path);
        }
        return Err(BunError::ScriptHashMismatch { path });
    }
    write_atomic(&path, bytes.as_bytes())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn materializes_content_addressed_scripts_and_reuses_them() {
        let dir = tempfile::tempdir().expect("tempdir");
        let first = HostScripts::materialize(dir.path()).expect("materialize");
        assert!(first.host.starts_with(dir.path().join(PLUGIN_HOST_DIR)));
        let host_name = first.host.file_name().unwrap().to_string_lossy();
        assert!(host_name.starts_with("host-"));
        assert!(host_name.ends_with(".js"));
        assert_eq!(host_name.len(), "host-".len() + 12 + ".js".len());
        assert_eq!(
            std::fs::read_to_string(&first.host).expect("read host"),
            crate::UPSTREAM_HOST_JS
        );
        assert!(first.opens.exists());
        assert!(first.pi.exists());

        let second = HostScripts::materialize(dir.path()).expect("second");
        assert_eq!(first, second);
        let count = std::fs::read_dir(&first.dir).expect("read dir").count();
        assert_eq!(count, 3);
    }

    #[test]
    fn detects_tampered_script() {
        let dir = tempfile::tempdir().expect("tempdir");
        let scripts = HostScripts::materialize(dir.path()).expect("materialize");
        std::fs::write(&scripts.host, b"tampered").expect("tamper");
        let error = HostScripts::materialize(dir.path()).expect_err("must fail");
        assert!(matches!(error, BunError::ScriptHashMismatch { .. }));
    }
}
