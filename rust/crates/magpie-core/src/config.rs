//! Config-directory resolution, JSON loading and caller-key helpers compatible
//! with the installed `magpie` app.
//!
//! `magpie` keeps its state in `~/.config/magpie` and lets development and
//! acceptance runs point at an isolated directory through
//! `MAGPIE_CONFIG_DIR`. MagpieRS keeps the exact same rules so a config
//! directory can be shared read-only during differential testing.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::settings::Settings;

/// Environment variable that overrides the config directory.
pub const CONFIG_DIR_ENV: &str = "MAGPIE_CONFIG_DIR";

/// Port used by the installed `magpie` app on this machine.
pub const DEFAULT_GATEWAY_PORT: u16 = 3425;

/// Isolated port reserved for MagpieRS development and acceptance runs.
pub const ISOLATED_TEST_PORT: u16 = 13425;

/// Settings file name inside the config directory.
pub const SETTINGS_FILE: &str = "settings.json";
/// Providers and routing groups document.
pub const PROVIDERS_FILE: &str = "providers.json";
/// Plugin list document.
pub const PLUGINS_FILE: &str = "plugins.json";
/// Library document.
pub const LIBRARY_FILE: &str = "library.json";
/// Running-gateway announcement document.
pub const GATEWAY_FILE: &str = "gateway.json";
/// Caller keys document.
pub const CALLER_KEYS_FILE: &str = "caller-keys.json";
/// Saved subscription logins document.
pub const LOGINS_FILE: &str = "logins.json";

/// Credential-bearing files that must never be copied into the repository.
pub const SENSITIVE_CONFIG_FILES: &[&str] = &[
    "logins.json",
    "caller-keys.json",
    "plugin-auth.json",
    "mcp-signins.json",
    "self-secret",
];

/// Errors returned while loading configuration documents.
///
/// Error messages never echo document contents, so secrets cannot leak
/// through a parse failure.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// A config file could not be read.
    #[error("failed to read {path}: {source}")]
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// A config file is not valid JSON for its schema.
    #[error("failed to parse {path}: {source}")]
    Json {
        /// Path that failed.
        path: PathBuf,
        /// Serde error (line/column only).
        #[source]
        source: serde_json::Error,
    },
    /// A config value violates a documented invariant.
    #[error("invalid config in {path}: {message}")]
    Invalid {
        /// Path that failed validation.
        path: PathBuf,
        /// Description of the violated invariant.
        message: String,
    },
}

/// Read and parse a JSON file, returning `Ok(None)` when it does not exist.
///
/// A UTF-8 BOM is stripped like the Go loaders do.
pub fn read_json_file<T: serde::de::DeserializeOwned>(
    path: &Path,
) -> Result<Option<T>, ConfigError> {
    match fs::read(path) {
        Ok(bytes) => {
            let bytes = bytes
                .strip_prefix(&[0xEF, 0xBB, 0xBF][..])
                .unwrap_or(&bytes);
            serde_json::from_slice(bytes)
                .map(Some)
                .map_err(|source| ConfigError::Json {
                    path: path.to_path_buf(),
                    source,
                })
        }
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(ConfigError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Resolve the config directory from an explicit override and the home dir.
///
/// Kept as a pure function so tests never need to mutate process globals.
pub fn resolve_config_dir(override_dir: Option<&Path>, home: Option<&Path>) -> PathBuf {
    if let Some(dir) = override_dir.filter(|path| !path.as_os_str().is_empty()) {
        return dir.to_path_buf();
    }
    if let Some(home) = home.filter(|path| !path.as_os_str().is_empty()) {
        return home.join(".config").join("magpie");
    }
    PathBuf::from(".config").join("magpie")
}

/// Resolve the active config directory for this process.
pub fn config_dir() -> PathBuf {
    let override_dir = std::env::var_os(CONFIG_DIR_ENV).map(PathBuf::from);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    resolve_config_dir(override_dir.as_deref(), home.as_deref())
}

/// Resolve the cache subdirectory for a config directory.
pub fn resolve_cache_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("cache")
}

/// Resolve `$MAGPIE_CONFIG_DIR/cache/` for the active process.
pub fn cache_dir() -> PathBuf {
    resolve_cache_dir(&config_dir())
}

/// Load a Settings JSON document from `path`, preserving unknown keys in
/// `Settings::extra` for lossless round-trip.
///
/// A missing file yields default (all-`None`) settings, matching the Go
/// loader on first run. Parse failures return [`ConfigError::Json`] without
/// echoing document content.
pub fn load_settings(path: &Path) -> Result<Settings, ConfigError> {
    Ok(read_json_file::<Settings>(path)?.unwrap_or_default())
}

/// Mask a secret for display: keep a short head and tail only.
///
/// Short secrets are fully masked; the full value is never returned.
pub fn mask_secret(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    if chars.len() <= 8 {
        return "********".to_string();
    }
    let head: String = chars.iter().take(3).collect();
    let tail: String = chars.iter().skip(chars.len() - 4).collect();
    format!("{head}…{tail}")
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// One entry of `caller-keys.json`.
///
/// `id`, `lan`, `name` and `secret` are typed; every other field (including
/// `off`, `limit`, `models`, future additions) stays in `extra` so the file
/// round-trips without losing data.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CallerKey {
    /// Stable key identifier.
    #[serde(default)]
    pub id: String,
    /// Whether the key may be used by callers on the local network.
    #[serde(default)]
    pub lan: bool,
    /// Display name shown in the UI and CLI.
    #[serde(default)]
    pub name: String,
    /// Bearer secret; never logged or printed in full.
    #[serde(default)]
    pub secret: String,
    /// Unknown and additional Go `access.Key` fields.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl CallerKey {
    /// Whether the key is switched off (`"off": true`).
    pub fn is_disabled(&self) -> bool {
        self.extra
            .get("off")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// Whether the key has admin privileges (`"admin": true`).
    pub fn is_admin(&self) -> bool {
        self.extra
            .get("admin")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// Masked form of [`CallerKey::secret`], safe to print.
    pub fn masked_secret(&self) -> String {
        mask_secret(&self.secret)
    }

    /// Constant-time comparison of a presented bearer secret.
    pub fn matches_secret(&self, candidate: &str) -> bool {
        constant_time_eq(self.secret.as_bytes(), candidate.as_bytes())
    }
}

impl std::fmt::Debug for CallerKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallerKey")
            .field("id", &self.id)
            .field("lan", &self.lan)
            .field("name", &self.name)
            .field("secret", &self.masked_secret())
            .finish_non_exhaustive()
    }
}

/// Load `caller-keys.json` (a missing file yields an empty list) into
/// [`CallerKey`] entries carrying `id`, `lan`, `name` and `secret` while
/// preserving unknown fields; parse and I/O failures return [`ConfigError`]
/// without echoing secret values.
pub fn load_caller_keys(path: &Path) -> Result<Vec<CallerKey>, ConfigError> {
    Ok(read_json_file::<Vec<CallerKey>>(path)?.unwrap_or_default())
}

/// Announcement file written by a running gateway (`gateway.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GatewayFile {
    /// Listening address, for example `127.0.0.1:3425`.
    #[serde(default)]
    pub addr: Option<String>,
    /// Process id of the running gateway.
    #[serde(default)]
    pub pid: Option<i64>,
    /// Which command serves (`serve`, `web`, ...).
    #[serde(default)]
    pub serves: Option<String>,
    /// Version of the running binary.
    #[serde(default)]
    pub version: Option<String>,
    /// RFC 3339 start timestamp.
    #[serde(default)]
    pub started: Option<String>,
    /// Host part of the listening address.
    #[serde(default)]
    pub host: Option<String>,
    /// Unknown fields kept for lossless round-trip.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Load `gateway.json`; a missing file yields an empty document.
pub fn load_gateway_file(path: &Path) -> Result<GatewayFile, ConfigError> {
    Ok(read_json_file::<GatewayFile>(path)?.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_wins_over_home() {
        let dir = resolve_config_dir(
            Some(Path::new("/tmp/magpie-isolated")),
            Some(Path::new("/Users/example")),
        );
        assert_eq!(dir, PathBuf::from("/tmp/magpie-isolated"));
    }

    #[test]
    fn home_is_used_when_override_is_empty() {
        let dir = resolve_config_dir(Some(Path::new("")), Some(Path::new("/Users/example")));
        assert_eq!(dir, PathBuf::from("/Users/example/.config/magpie"));
    }

    #[test]
    fn fallback_is_relative_when_nothing_is_set() {
        assert_eq!(
            resolve_config_dir(None, None),
            PathBuf::from(".config/magpie")
        );
    }

    #[test]
    fn isolated_port_never_collides_with_the_installed_app() {
        assert_ne!(DEFAULT_GATEWAY_PORT, ISOLATED_TEST_PORT);
    }

    #[test]
    fn mask_secret_never_returns_the_full_secret() {
        assert_eq!(mask_secret("short"), "********");
        let masked = mask_secret("synthetic-caller-secret-0001");
        assert!(masked.starts_with("syn"));
        assert!(masked.ends_with("0001"));
        assert!(!masked.contains("caller-secret"));
    }

    #[test]
    fn caller_key_debug_masks_secret() {
        let key = CallerKey {
            id: "k1".to_string(),
            lan: true,
            name: "demo".to_string(),
            secret: "synthetic-caller-secret-0001".to_string(),
            extra: BTreeMap::new(),
        };
        let printed = format!("{key:?}");
        assert!(!printed.contains("synthetic-caller-secret-0001"));
        assert!(printed.contains("syn…0001"));
        assert!(key.matches_secret("synthetic-caller-secret-0001"));
        assert!(!key.matches_secret("synthetic-caller-secret-0002"));
    }
}
