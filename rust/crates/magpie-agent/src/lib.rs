//! Agent wiring, session management and privacy redaction (Phase 4).
//!
//! Covers Claude Code, Codex and Claude Desktop configuration wiring, session
//! readers, PII redaction and MCP helper servers. Phase 0 only names the
//! supported agents so downstream crates can refer to them.

use serde::{Deserialize, Serialize};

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

/// Every agent kind that must be supported in Phase 4.
pub const SUPPORTED_AGENTS: &[AgentKind] = &[
    AgentKind::ClaudeCode,
    AgentKind::Codex,
    AgentKind::ClaudeDesktop,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_agents_are_listed() {
        assert_eq!(SUPPORTED_AGENTS.len(), 3);
        let json = serde_json::to_string(&AgentKind::ClaudeCode).expect("serialize");
        assert_eq!(json, "\"claude-code\"");
    }
}
