//! Repository `.gitignore` security baseline.
//!
//! Magpie keeps credentials, cookies, provider configs and backups under
//! `~/.config/magpie/`. None of those may ever reach the public fork, so this
//! module owns the managed block that excludes them while preserving every
//! line the user (or upstream) already wrote.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use crate::atomic::write_atomic;

/// Marker line that opens the managed security block.
pub const SECURITY_BLOCK_START: &str =
    "# >>> MagpieRS security baseline (managed by write_safe_gitignore) >>>";
/// Marker line that closes the managed security block.
pub const SECURITY_BLOCK_END: &str = "# <<< MagpieRS security baseline <<<";

/// Patterns that exclude credentials, cookies, runtime config, backups,
/// `gemini-signatures`, private keys and Rust build output.
pub const SECURITY_PATTERNS: &[&str] = &[
    "# Rust build output and local scratch files",
    "target/",
    ".DS_Store",
    ".tmp/",
    "# Magpie credentials and session state",
    "logins.json",
    "logins.json.*",
    "**/logins.json",
    "**/logins.json.*",
    "caller-keys.json",
    "caller-keys.json.*",
    "**/caller-keys.json",
    "**/caller-keys.json.*",
    "plugin-auth.json",
    "plugin-auth.json.*",
    "**/plugin-auth.json",
    "**/plugin-auth.json.*",
    "mcp-signins.json",
    "mcp-signins.json.*",
    "**/mcp-signins.json",
    "**/mcp-signins.json.*",
    "self-secret",
    "self-secret.*",
    "**/self-secret",
    "gemini-signatures/",
    "**/gemini-signatures/",
    "*.token",
    "*.token.*",
    "**/*.token",
    "**/*.token.*",
    "cookies.json",
    "cookies*.json",
    "**/cookies.json",
    "**/cookies*.json",
    "*.cookies",
    "**/*.cookies",
    "# Magpie config snapshots and runtime state",
    "settings.json",
    "settings.json.*",
    "**/settings.json",
    "**/settings.json.*",
    "providers.json",
    "providers.json.*",
    "**/providers.json",
    "**/providers.json.*",
    "plugins.json",
    "plugins.json.*",
    "**/plugins.json",
    "**/plugins.json.*",
    "plugins.yml",
    "**/plugins.yml",
    "library.json",
    "**/library.json",
    "usage.jsonl",
    "**/usage.jsonl",
    "affinity.json",
    "**/affinity.json",
    "rests.json",
    "**/rests.json",
    "served.json",
    "**/served.json",
    "stash.json",
    "**/stash.json",
    "# Backups",
    "*.bak",
    "*.bak-*",
    "*.bak.*",
    "**/*.bak",
    "**/*.bak-*",
    "backups/",
    "**/backups/",
    "auto-backups/",
    "**/auto-backups/",
    "# Private keys and environment files",
    ".env",
    ".env.*",
    "*.pem",
    "*.p12",
    "*.pfx",
    "*.key",
    "id_rsa",
    "id_rsa.*",
    "id_ed25519",
    "id_ed25519.*",
    "**/*.pem",
    "**/*.p12",
    "**/*.pfx",
    "**/*.key",
];

fn strip_managed_block(content: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut in_block = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == SECURITY_BLOCK_START {
            in_block = true;
            continue;
        }
        if trimmed == SECURITY_BLOCK_END {
            in_block = false;
            continue;
        }
        if !in_block {
            lines.push(line.to_string());
        }
    }
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    lines
}

/// Atomically write `repo/.gitignore` with the managed security block.
///
/// Existing user lines are preserved verbatim. Patterns already present
/// outside the managed block are not duplicated. Re-running with the same
/// arguments is a no-op; running with different `extra_patterns` rebuilds the
/// managed block without touching user lines.
pub fn write_safe_gitignore(repo: &Path, extra_patterns: &[&str]) -> std::io::Result<()> {
    let path = repo.join(".gitignore");
    let original = match fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };

    let user_lines = strip_managed_block(&original);
    let existing: BTreeSet<String> = user_lines
        .iter()
        .map(|line| line.trim().to_string())
        .collect();

    let mut additions = Vec::new();
    let mut seen = BTreeSet::new();
    for pattern in SECURITY_PATTERNS.iter().chain(extra_patterns.iter()) {
        let trimmed = pattern.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_string();
        if existing.contains(&key) || !seen.insert(key) {
            continue;
        }
        additions.push(trimmed.to_string());
    }

    let mut output = user_lines.join("\n");
    if !additions.is_empty() {
        if !output.is_empty() {
            output.push('\n');
            output.push('\n');
        }
        output.push_str(SECURITY_BLOCK_START);
        output.push('\n');
        output.push_str(&additions.join("\n"));
        output.push('\n');
        output.push_str(SECURITY_BLOCK_END);
    }
    if !output.is_empty() {
        output.push('\n');
    }

    if output == original {
        return Ok(());
    }
    write_atomic(&path, output.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn security_patterns_cover_required_categories() {
        for required in [
            "logins.json",
            "caller-keys.json",
            "plugin-auth.json",
            "mcp-signins.json",
            "gemini-signatures/",
            "*.token",
            "cookies*.json",
            "*.bak",
            "**/backups/",
            "settings.json",
            "providers.json",
            ".env",
            "*.pem",
        ] {
            assert!(
                SECURITY_PATTERNS.contains(&required),
                "missing security pattern: {required}"
            );
        }
    }

    #[test]
    fn preserves_existing_lines_and_is_idempotent() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gitignore = dir.path().join(".gitignore");
        fs::write(&gitignore, "/magpie\n/dist/\n").expect("seed");

        write_safe_gitignore(dir.path(), &["*.secret"]).expect("first write");
        let first = fs::read_to_string(&gitignore).expect("read");
        assert!(first.starts_with("/magpie\n/dist/\n"));
        assert!(first.contains(SECURITY_BLOCK_START));
        assert!(first.contains("logins.json"));
        assert!(first.contains("gemini-signatures/"));
        assert!(first.contains("*.secret"));
        assert_eq!(first.matches(SECURITY_BLOCK_START).count(), 1);

        write_safe_gitignore(dir.path(), &["*.secret"]).expect("second write");
        let second = fs::read_to_string(&gitignore).expect("read");
        assert_eq!(first, second);
        assert_eq!(
            second
                .lines()
                .filter(|line| line.trim() == "logins.json")
                .count(),
            1
        );
    }

    #[test]
    fn existing_patterns_are_not_duplicated() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gitignore = dir.path().join(".gitignore");
        fs::write(&gitignore, "*.token\n").expect("seed");

        write_safe_gitignore(dir.path(), &[]).expect("write");
        let content = fs::read_to_string(&gitignore).expect("read");
        let managed = content
            .split(SECURITY_BLOCK_START)
            .nth(1)
            .expect("managed block");
        assert!(!managed.lines().any(|line| line.trim() == "*.token"));
    }

    #[test]
    fn creates_gitignore_when_missing() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_safe_gitignore(dir.path(), &[]).expect("write");
        let content = fs::read_to_string(dir.path().join(".gitignore")).expect("read");
        assert!(content.starts_with(SECURITY_BLOCK_START));
        assert!(content.ends_with(&format!("{SECURITY_BLOCK_END}\n")));
    }
}
