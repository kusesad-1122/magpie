//! Library (`library.json`) counts, skill scanning (`internal/skillscan`) and
//! MCP server listing. Environment values are never exposed, only whether a
//! server has environment entries.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use magpie_core::library::LibraryConfig;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One scanned skill (`SKILL.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillEntry {
    /// Skill name from frontmatter or heading.
    pub name: String,
    /// Short description.
    pub description: String,
    /// Relative path to the skill file.
    pub path: String,
    /// Parent group folder, if any.
    pub group: String,
}

/// One MCP server entry (never includes env values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServer {
    /// Server name.
    pub name: String,
    /// Command or URL (no credentials).
    pub command: String,
    /// Number of args.
    pub arg_count: usize,
    /// Whether the server sets environment variables.
    pub has_env: bool,
    /// Source file label.
    pub source: String,
}

/// Aggregated library view for GUI/Web.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibrarySnapshot {
    /// Counts per `library.json` category.
    pub counts: BTreeMap<String, usize>,
    /// Scanned skills.
    pub skills: Vec<SkillEntry>,
    /// Scanned MCP servers.
    pub mcp: Vec<McpServer>,
    /// Non-fatal read warnings.
    pub warnings: Vec<String>,
}

/// Count non-empty categories in `library.json`.
pub fn library_counts(config: &LibraryConfig) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    macro_rules! count_list {
        ($name:literal, $field:expr) => {
            if let Some(items) = &$field {
                counts.insert($name.to_string(), items.len());
            }
        };
    }
    count_list!("mcp", config.mcp);
    count_list!("skills", config.skills);
    count_list!("projects", config.projects);
    count_list!("hooks", config.hooks);
    count_list!("env", config.env);
    count_list!("subagents", config.subagents);
    count_list!("commands", config.commands);
    count_list!("rules", config.rules);
    count_list!("plugins", config.plugins);
    count_list!("away", config.away);
    count_list!("skill_groups", config.skill_groups);
    if let Some(applied) = &config.applied {
        counts.insert("applied".to_string(), applied.len());
    }
    if let Some(icons) = &config.icons {
        counts.insert("icons".to_string(), icons.len());
    }
    counts
}

/// Build a snapshot from `library.json`, skill folders and MCP config files.
pub fn load_snapshot(
    library_path: &Path,
    skill_dirs: &[PathBuf],
    mcp_files: &[PathBuf],
) -> LibrarySnapshot {
    let mut snapshot = LibrarySnapshot::default();
    match magpie_core::library::load_library(library_path) {
        Ok(config) => snapshot.counts = library_counts(&config),
        Err(error) => snapshot.warnings.push(format!("library.json: {error}")),
    }
    for dir in skill_dirs {
        snapshot.skills.extend(scan_skills(dir));
    }
    snapshot
        .skills
        .sort_by(|a, b| a.name.cmp(&b.name).then(a.path.cmp(&b.path)));
    for file in mcp_files {
        match scan_mcp_file(file) {
            Ok(servers) => snapshot.mcp.extend(servers),
            Err(error) => snapshot
                .warnings
                .push(format!("{}: {error}", file.display())),
        }
    }
    snapshot
        .mcp
        .sort_by(|a, b| a.name.cmp(&b.name).then(a.source.cmp(&b.source)));
    snapshot
}

/// Recursively scan `dir` for `SKILL.md` files.
pub fn scan_skills(dir: &Path) -> Vec<SkillEntry> {
    let mut files = Vec::new();
    collect_skill_files(dir, 0, &mut files);
    let mut out = Vec::new();
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let (name, description) = parse_frontmatter(&text);
        let relative = path
            .strip_prefix(dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let group = relative
            .split('/')
            .next()
            .filter(|first| *first != "SKILL.md")
            .unwrap_or("")
            .to_string();
        let fallback_name = path
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("skill")
            .to_string();
        out.push(SkillEntry {
            name: name.unwrap_or(fallback_name),
            description: description.unwrap_or_default(),
            path: relative,
            group,
        });
    }
    out
}

fn collect_skill_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_skill_files(&path, depth + 1, out);
        } else if file_type.is_file()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case("SKILL.md"))
        {
            out.push(path);
        }
    }
}

/// Parse YAML-like frontmatter between `---` fences for `name` and `description`.
pub fn parse_frontmatter(text: &str) -> (Option<String>, Option<String>) {
    let mut lines = text.lines();
    let Some(first) = lines.next() else {
        return (None, None);
    };
    if first.trim() != "---" {
        let heading = text
            .lines()
            .find_map(|line| line.trim().strip_prefix("# "))
            .map(str::to_string);
        return (heading, None);
    }
    let mut name = None;
    let mut description = None;
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" {
            break;
        }
        if let Some(value) = trimmed.strip_prefix("name:") {
            name = Some(
                value
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .to_string(),
            );
        } else if let Some(value) = trimmed.strip_prefix("description:") {
            description = Some(
                value
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .to_string(),
            );
        }
    }
    (
        name.filter(|v| !v.is_empty()),
        description.filter(|v| !v.is_empty()),
    )
}

/// Read MCP servers from a JSON file (`mcpServers` or `servers` object).
pub fn scan_mcp_file(path: &Path) -> Result<Vec<McpServer>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let value: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let map = value
        .get("mcpServers")
        .or_else(|| value.get("servers"))
        .and_then(Value::as_object);
    let Some(map) = map else {
        return Ok(Vec::new());
    };
    let source = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("mcp.json")
        .to_string();
    let mut out = Vec::new();
    for (name, server) in map {
        let command = server
            .get("command")
            .or_else(|| server.get("url"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        // Never surface URLs with embedded credentials.
        let command = redact_url(&command);
        let arg_count = server
            .get("args")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let has_env = server
            .get("env")
            .is_some_and(|env| env.as_object().is_some_and(|object| !object.is_empty()));
        out.push(McpServer {
            name: name.clone(),
            command,
            arg_count,
            has_env,
            source: source.clone(),
        });
    }
    Ok(out)
}

fn redact_url(value: &str) -> String {
    let is_http = value.starts_with("http://") || value.starts_with("https://");
    if !is_http && !value.contains("://") {
        return value.to_string();
    }
    // Drop query/fragment first: they often carry API keys.
    let mut out = value.split(['?', '#']).next().unwrap_or(value).to_string();
    if let Some(scheme) = out.find("://")
        && let Some(at) = out[scheme + 3..].find('@')
    {
        out.replace_range(scheme + 3..scheme + 3 + at, "<credentials>");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_skills_and_parses_frontmatter() {
        let dir = tempfile::tempdir().expect("tempdir");
        let skill_dir = dir.path().join("skills/rust-review");
        std::fs::create_dir_all(&skill_dir).expect("mkdir");
        std::fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: rust-review\ndescription: \"Review Rust code\"\n---\n# Body\n",
        )
        .expect("write");
        let entries = scan_skills(&dir.path().join("skills"));
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "rust-review");
        assert_eq!(entries[0].description, "Review Rust code");
        assert_eq!(entries[0].group, "rust-review");

        let (name, description) = parse_frontmatter("# Heading\nBody");
        assert_eq!(name.as_deref(), Some("Heading"));
        assert_eq!(description, None);
    }

    #[test]
    fn scans_mcp_and_never_leaks_env_values_or_credentials() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mcp.json");
        std::fs::write(
            &path,
            serde_json::json!({
                "mcpServers": {
                    "filesystem": {"command": "npx", "args": ["-y", "server-fs"], "env": {"TOKEN": "super-secret-value"}},
                    "remote": {"url": "https://user:pass@example.com/mcp?key=secret"}
                }
            })
            .to_string(),
        )
        .expect("write");
        let servers = scan_mcp_file(&path).expect("scan");
        assert_eq!(servers.len(), 2);
        let fs = servers.iter().find(|s| s.name == "filesystem").expect("fs");
        assert_eq!(fs.arg_count, 2);
        assert!(fs.has_env);
        let remote = servers.iter().find(|s| s.name == "remote").expect("remote");
        assert!(!remote.command.contains("pass"));
        assert!(!remote.command.contains("secret"));
        for server in &servers {
            assert!(!format!("{server:?}").contains("super-secret-value"));
        }
    }

    #[test]
    fn library_counts_and_snapshot_load() {
        let dir = tempfile::tempdir().expect("tempdir");
        let library = dir.path().join("library.json");
        std::fs::write(
            &library,
            serde_json::json!({"mcp": [{"x": 1}], "skills": [{"a": 1}, {"b": 2}], "hooks": []})
                .to_string(),
        )
        .expect("write");
        let snapshot = load_snapshot(&library, &[], &[]);
        assert_eq!(snapshot.counts.get("mcp"), Some(&1));
        assert_eq!(snapshot.counts.get("skills"), Some(&2));
        assert_eq!(snapshot.counts.get("hooks"), Some(&0));
        assert!(
            load_snapshot(&dir.path().join("missing.json"), &[], &[])
                .counts
                .is_empty()
        );
    }
}
