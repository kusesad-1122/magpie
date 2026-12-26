//! Small, dependency-free reader for Omarchy's theme fragments.
//!
//! On macOS the override stays dormant. When `MAGPIE_OMARCHY=1` is explicit,
//! the desktop shell can read `colors.toml` / `shell.toml` fragments into CSS
//! variables; full Hyprland runtime detection remains Linux-only.

use std::path::{Path, PathBuf};

/// Parsed Omarchy theme.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Theme {
    /// Directory the theme was read from.
    pub dir: Option<PathBuf>,
    /// Flat `section.key -> value` map from the theme TOML files.
    pub values: std::collections::BTreeMap<String, String>,
}

/// Whether Omarchy is explicitly enabled or appears to be installed.
pub fn detect() -> bool {
    match std::env::var("MAGPIE_OMARCHY").as_deref() {
        Ok("1") => true,
        Ok("0") => false,
        _ => cfg!(target_os = "linux") && theme_dir().is_some(),
    }
}

/// Locate the current theme directory.
pub fn theme_dir() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("MAGPIE_OMARCHY_THEME").map(PathBuf::from)
        && explicit.join("colors.toml").is_file()
    {
        return Some(explicit);
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/state"));
    [
        state.join("omarchy/current/theme"),
        home.join(".config/omarchy/current/theme"),
    ]
    .into_iter()
    .find(|candidate| candidate.join("colors.toml").is_file())
}

/// Parse the small TOML subset used by Omarchy theme files.
pub fn parse(input: &str) -> std::collections::BTreeMap<String, String> {
    let mut values = std::collections::BTreeMap::new();
    let mut section = String::new();
    for raw in input.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            section = line.trim_matches(['[', ']']).trim().to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let mut key = key.trim().to_string();
        if !section.is_empty() {
            key = format!("{section}.{key}");
        }
        let mut value = value.trim().to_string();
        if value.starts_with('"') {
            if let Some(end) = value[1..].find('"') {
                value = value[1..end + 1].to_string();
            }
        } else if let Some(hash) = value.find('#') {
            value = value[..hash].trim().to_string();
        }
        values.insert(key, value);
    }
    values
}

/// Load `colors.toml` and optional `shell.toml`.
pub fn load(dir: &Path) -> Result<Theme, std::io::Error> {
    let mut values = parse(&std::fs::read_to_string(dir.join("colors.toml"))?);
    if let Ok(shell) = std::fs::read_to_string(dir.join("shell.toml")) {
        values.extend(parse(&shell));
    }
    Ok(Theme {
        dir: Some(dir.to_path_buf()),
        values,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sections_strings_numbers_and_comments() {
        let parsed = parse(
            r##"
# theme
background = "#1e1e2e"
foreground = "#cdd6f4"
[hyprland]
border_size = 2 # px
active = "rgb(89, 180, 250)"
"##,
        );
        assert_eq!(parsed["background"], "#1e1e2e");
        assert_eq!(parsed["foreground"], "#cdd6f4");
        assert_eq!(parsed["hyprland.border_size"], "2");
        assert_eq!(parsed["hyprland.active"], "rgb(89, 180, 250)");
    }

    #[test]
    fn loads_a_theme_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("colors.toml"), "accent = \"#89b4fa\"\n").expect("colors");
        std::fs::write(dir.path().join("shell.toml"), "[menu]\nink = \"#cdd6f4\"\n")
            .expect("shell");
        let theme = load(dir.path()).expect("theme");
        assert_eq!(theme.values["accent"], "#89b4fa");
        assert_eq!(theme.values["menu.ink"], "#cdd6f4");
    }
}
