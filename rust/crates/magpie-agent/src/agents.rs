//! Agent discovery and configuration wiring for Claude Code, Codex and Claude
//! Desktop. All writes are rooted at an explicit isolated `root` directory;
//! the real home directory (`~/.claude`, `~/.codex`,
//! `~/Library/Application Support/Claude`) is refused before any IO.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use magpie_storage::write_atomic_private;

/// Agent applications that MagpieRS can wire to its local gateway.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentKind {
    /// Anthropic Claude Code CLI.
    ClaudeCode,
    /// OpenAI Codex CLI.
    Codex,
    /// Anthropic Claude Desktop app.
    ClaudeDesktop,
}

impl AgentKind {
    /// Every agent kind supported in Phase 4.
    pub const ALL: [AgentKind; 3] = [
        AgentKind::ClaudeCode,
        AgentKind::Codex,
        AgentKind::ClaudeDesktop,
    ];

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::ClaudeDesktop => "Claude Desktop",
        }
    }

    /// Environment variable the agent reads for its API base URL.
    pub fn env_var(self) -> &'static str {
        match self {
            Self::ClaudeCode | Self::ClaudeDesktop => "ANTHROPIC_BASE_URL",
            Self::Codex => "OPENAI_BASE_URL",
        }
    }

    /// Config path relative to the home directory.
    pub fn config_relpath(self) -> &'static str {
        match self {
            Self::ClaudeCode => ".claude/settings.json",
            Self::Codex => ".codex/config.toml",
            Self::ClaudeDesktop => "Library/Application Support/Claude/claude_desktop_config.json",
        }
    }
}

/// Every agent kind that must be supported in Phase 4.
pub const SUPPORTED_AGENTS: &[AgentKind] = &[
    AgentKind::ClaudeCode,
    AgentKind::Codex,
    AgentKind::ClaudeDesktop,
];

/// Agent wiring errors.
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    /// Refused to operate on the real home directory.
    #[error("refusing to touch the real home directory; pass an isolated --root directory")]
    RealHome,
    /// Filesystem failure.
    #[error("io error: {0}")]
    Io(String),
    /// Malformed JSON/TOML in an agent config.
    #[error("invalid config: {0}")]
    InvalidConfig(String),
}

impl From<std::io::Error> for AgentError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

/// Discovery record for one agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentStatus {
    /// Agent kind.
    pub agent: AgentKind,
    /// Display label.
    pub label: String,
    /// Config path relative to the isolated root.
    pub config_path: String,
    /// Whether the config file currently exists.
    pub exists: bool,
    /// Environment variable that controls the base URL.
    pub env_var: String,
    /// Whether that environment variable is set in this process.
    pub env_set: bool,
    /// Base URL found in the config (URL only, never a secret).
    pub configured_base: Option<String>,
    /// Whether the config points at the expected gateway URL.
    pub matches_gateway: bool,
    /// `configured`, `not-configured`, `missing` or `invalid`.
    pub state: String,
}

/// Wiring plan for one agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WirePlan {
    /// Agent kind.
    pub agent: AgentKind,
    /// Absolute target path under the isolated root.
    pub path: String,
    /// Existing file content, when present (contains no injected secrets).
    pub before: Option<String>,
    /// Content that will be written.
    pub after: String,
    /// Whether applying the plan changes anything.
    pub changed: bool,
}

/// Result of applying a wiring plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireOutcome {
    /// Agent kind.
    pub agent: AgentKind,
    /// Target path.
    pub path: String,
    /// Whether this was a dry run.
    pub dry_run: bool,
    /// Whether the file was (or would be) changed.
    pub changed: bool,
    /// Backup file path created before overwriting.
    pub backup_path: Option<String>,
}

/// Reject the real home directory and empty paths.
pub fn ensure_isolated_root(root: &Path) -> Result<(), AgentError> {
    if root.as_os_str().is_empty() {
        return Err(AgentError::RealHome);
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        let home_path = PathBuf::from(home);
        if root == home_path {
            return Err(AgentError::RealHome);
        }
        if let (Ok(a), Ok(b)) = (root.canonicalize(), home_path.canonicalize())
            && a == b
        {
            return Err(AgentError::RealHome);
        }
    }
    Ok(())
}

fn normalize_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_lowercase()
}

/// Discover all agents under an isolated root.
pub fn discover(root: &Path, expected_base: &str) -> Result<Vec<AgentStatus>, AgentError> {
    ensure_isolated_root(root)?;
    let mut out = Vec::new();
    for agent in AgentKind::ALL {
        let relpath = agent.config_relpath();
        let path = root.join(relpath);
        let exists = path.exists();
        let mut state = "missing".to_string();
        let mut configured_base = None;
        if exists {
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    let parsed = match agent {
                        AgentKind::Codex => parse_toml_base(&text),
                        _ => parse_json_base(&text),
                    };
                    match parsed {
                        Some(base) => {
                            configured_base = Some(base);
                            state = "configured".to_string();
                        }
                        None => state = "not-configured".to_string(),
                    }
                }
                Err(_) => state = "invalid".to_string(),
            }
        }
        let matches_gateway = configured_base
            .as_deref()
            .is_some_and(|base| normalize_url(base) == normalize_url(expected_base));
        out.push(AgentStatus {
            agent,
            label: agent.label().to_string(),
            config_path: relpath.to_string(),
            exists,
            env_var: agent.env_var().to_string(),
            env_set: std::env::var(agent.env_var()).is_ok(),
            configured_base,
            matches_gateway,
            state,
        });
    }
    Ok(out)
}

fn parse_json_base(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    for key in [
        "baseUrl",
        "base_url",
        "api_base",
        "ANTHROPIC_BASE_URL",
        "OPENAI_BASE_URL",
    ] {
        if let Some(found) = value.get(key).and_then(Value::as_str) {
            return Some(found.to_string());
        }
    }
    if let Some(env) = value.get("env").and_then(Value::as_object) {
        for key in ["ANTHROPIC_BASE_URL", "OPENAI_BASE_URL"] {
            if let Some(found) = env.get(key).and_then(Value::as_str) {
                return Some(found.to_string());
            }
        }
    }
    None
}

fn parse_toml_base(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("base_url")
            && let Some(eq) = rest.find('=')
        {
            let raw = rest[eq + 1..].trim();
            let value = raw.trim_matches('"').trim_matches('\'').to_string();
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    None
}

fn plan_for(
    agent: AgentKind,
    path: &Path,
    existing: Option<&str>,
    base_url: &str,
) -> Result<String, AgentError> {
    match agent {
        AgentKind::ClaudeCode | AgentKind::ClaudeDesktop => {
            let mut value: Value = match existing {
                Some(text) if !text.trim().is_empty() => serde_json::from_str(text)
                    .map_err(|error| AgentError::InvalidConfig(error.to_string()))?,
                _ => serde_json::json!({}),
            };
            let Some(object) = value.as_object_mut() else {
                return Err(AgentError::InvalidConfig(
                    "config root must be a JSON object".to_string(),
                ));
            };
            let env = object
                .entry("env".to_string())
                .or_insert_with(|| serde_json::json!({}));
            let Some(env_object) = env.as_object_mut() else {
                return Err(AgentError::InvalidConfig(
                    "env field must be a JSON object".to_string(),
                ));
            };
            env_object.insert(
                agent.env_var().to_string(),
                Value::String(base_url.to_string()),
            );
            let mut bytes = serde_json::to_vec_pretty(&value)
                .map_err(|error| AgentError::InvalidConfig(error.to_string()))?;
            bytes.push(b'\n');
            String::from_utf8(bytes).map_err(|error| AgentError::InvalidConfig(error.to_string()))
        }
        AgentKind::Codex => {
            let existing = existing.unwrap_or("").to_string();
            let line_re = regex::Regex::new(r#"(?m)^(\s*base_url\s*=\s*).*$"#)
                .map_err(|error| AgentError::InvalidConfig(error.to_string()))?;
            let quoted = format!("base_url = {}", toml_quote(base_url));
            if line_re.is_match(&existing) {
                let replaced = line_re
                    .replacen(
                        &existing,
                        1,
                        format!("{}{}", "$1", toml_quote(base_url)).as_str(),
                    )
                    .to_string();
                Ok(replaced)
            } else {
                let mut out = existing;
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(&quoted);
                out.push('\n');
                Ok(out)
            }
        }
    }
    .inspect(|_| {
        let _ = path;
    })
}

fn toml_quote(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// Build a wiring plan without writing anything.
pub fn plan_wiring(root: &Path, agent: AgentKind, base_url: &str) -> Result<WirePlan, AgentError> {
    ensure_isolated_root(root)?;
    if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
        return Err(AgentError::InvalidConfig(
            "base URL must start with http:// or https://".to_string(),
        ));
    }
    let path = root.join(agent.config_relpath());
    let existing = match std::fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let after = plan_for(agent, &path, existing.as_deref(), base_url)?;
    let changed = existing.as_deref() != Some(after.as_str());
    Ok(WirePlan {
        agent,
        path: path.display().to_string(),
        before: existing,
        after,
        changed,
    })
}

/// Apply a plan. With `dry_run` nothing is written. An existing file is copied
/// to `<path>.bak` before the atomic private write.
pub fn apply_wiring(
    root: &Path,
    plan: &WirePlan,
    dry_run: bool,
) -> Result<WireOutcome, AgentError> {
    ensure_isolated_root(root)?;
    let path = root.join(plan.agent.config_relpath());
    if dry_run || !plan.changed {
        return Ok(WireOutcome {
            agent: plan.agent,
            path: path.display().to_string(),
            dry_run,
            changed: plan.changed,
            backup_path: None,
        });
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut backup_path = None;
    if path.exists() {
        let backup = PathBuf::from(format!("{}.bak", path.display()));
        std::fs::copy(&path, &backup)?;
        backup_path = Some(backup.display().to_string());
    }
    write_atomic_private(&path, plan.after.as_bytes())?;
    Ok(WireOutcome {
        agent: plan.agent,
        path: path.display().to_string(),
        dry_run: false,
        changed: true,
        backup_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_agents_are_listed_and_serde_stable() {
        assert_eq!(SUPPORTED_AGENTS.len(), 3);
        let json = serde_json::to_string(&AgentKind::ClaudeCode).expect("serialize");
        assert_eq!(json, "\"claude-code\"");
        for agent in AgentKind::ALL {
            assert!(!agent.label().is_empty());
            assert!(!agent.env_var().is_empty());
        }
    }

    #[test]
    fn discovery_plan_apply_backup_and_rollback_data() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let statuses = discover(root, "http://127.0.0.1:13425").expect("discover");
        assert_eq!(statuses.len(), 3);
        assert!(statuses.iter().all(|status| status.state == "missing"));

        // Plan and dry-run: nothing written.
        let plan =
            plan_wiring(root, AgentKind::ClaudeCode, "http://127.0.0.1:13425").expect("plan");
        assert!(plan.changed);
        let dry = apply_wiring(root, &plan, true).expect("dry");
        assert!(dry.dry_run && dry.changed && dry.backup_path.is_none());
        assert!(!root.join(".claude/settings.json").exists());

        // Apply: creates the file with the gateway URL.
        let outcome = apply_wiring(root, &plan, false).expect("apply");
        assert!(outcome.changed && !outcome.dry_run);
        let statuses = discover(root, "http://127.0.0.1:13425").expect("discover");
        let claude = statuses
            .iter()
            .find(|s| s.agent == AgentKind::ClaudeCode)
            .expect("claude");
        assert!(claude.exists);
        assert!(claude.matches_gateway);
        assert_eq!(claude.state, "configured");

        // A second plan with a new URL updates the file and creates a .bak.
        let plan2 =
            plan_wiring(root, AgentKind::ClaudeCode, "http://127.0.0.1:13426").expect("plan2");
        let outcome2 = apply_wiring(root, &plan2, false).expect("apply2");
        assert!(outcome2.backup_path.is_some());
        assert!(root.join(".claude/settings.json.bak").exists());
        let status = discover(root, "http://127.0.0.1:13426").expect("discover2");
        assert!(
            status
                .iter()
                .find(|s| s.agent == AgentKind::ClaudeCode)
                .map(|s| s.matches_gateway)
                .unwrap_or(false)
        );
    }

    #[test]
    fn codex_toml_is_updated_and_other_keys_preserved() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        std::fs::create_dir_all(root.join(".codex")).expect("dir");
        std::fs::write(
            root.join(".codex/config.toml"),
            "model = \"gpt-5\"\n\n[profiles.default]\nbase_url = \"https://api.openai.com/v1\"\n",
        )
        .expect("write");
        let statuses = discover(root, "http://127.0.0.1:13425").expect("discover");
        let codex = statuses
            .iter()
            .find(|s| s.agent == AgentKind::Codex)
            .expect("codex");
        assert_eq!(codex.state, "configured");
        assert!(!codex.matches_gateway);

        let plan = plan_wiring(root, AgentKind::Codex, "http://127.0.0.1:13425").expect("plan");
        apply_wiring(root, &plan, false).expect("apply");
        let text = std::fs::read_to_string(root.join(".codex/config.toml")).expect("read");
        assert!(text.contains("model = \"gpt-5\""));
        assert!(text.contains("base_url = \"http://127.0.0.1:13425\""));
        assert!(!text.contains("api.openai.com"));
    }

    #[test]
    fn real_home_root_is_refused() {
        if let Ok(home) = std::env::var("HOME") {
            let result = discover(Path::new(&home), "http://127.0.0.1:13425");
            assert!(matches!(result, Err(AgentError::RealHome)));
            let result = plan_wiring(
                Path::new(&home),
                AgentKind::ClaudeCode,
                "http://127.0.0.1:13425",
            );
            assert!(matches!(result, Err(AgentError::RealHome)));
        }
    }

    #[test]
    fn invalid_base_url_is_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(plan_wiring(dir.path(), AgentKind::ClaudeCode, "file:///etc/passwd").is_err());
    }
}
