//! Config-directory resolution compatible with the installed `magpie` app.
//!
//! `magpie` keeps its state in `~/.config/magpie` and lets development and
//! acceptance runs point at an isolated directory through
//! `MAGPIE_CONFIG_DIR`. MagpieRS keeps the exact same rules so a config
//! directory can be shared read-only during differential testing.

use std::path::{Path, PathBuf};

/// Environment variable that overrides the config directory.
pub const CONFIG_DIR_ENV: &str = "MAGPIE_CONFIG_DIR";

/// Port used by the installed `magpie` app on this machine.
pub const DEFAULT_GATEWAY_PORT: u16 = 3425;

/// Isolated port reserved for MagpieRS development and acceptance runs.
pub const ISOLATED_TEST_PORT: u16 = 13425;

/// Settings file name inside the config directory.
pub const SETTINGS_FILE: &str = "settings.json";

/// Credential-bearing files that must never be copied into the repository.
pub const SENSITIVE_CONFIG_FILES: &[&str] = &[
    "logins.json",
    "caller-keys.json",
    "plugin-auth.json",
    "mcp-signins.json",
    "self-secret",
];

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
}
