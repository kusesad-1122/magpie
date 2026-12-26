//! Agent wiring, session management, masking and artifact/library helpers
//! (Phase 4).
//!
//! - [`masking`]: secret/PII/word/custom-rule masking with deterministic
//!   placeholders and lossless restore.
//! - [`agents`]: discovery and isolated config wiring for Claude Code, Codex
//!   and Claude Desktop with `--dry-run` plans and `.bak` backups.
//! - [`sessions`]: session folder scanning and bounded detail views.
//! - [`library`]: `library.json` counts, `SKILL.md` scanning and MCP listing.
//! - [`artifacts`]: SQLite `docs`/`totals` catalogue with path-traversal
//!   guards and bounded export.

pub mod agents;
pub mod artifacts;
pub mod library;
pub mod masking;
pub mod sessions;
pub mod termsafe_lite;

pub use agents::{
    AgentError, AgentKind, AgentStatus, SUPPORTED_AGENTS, WireOutcome, WirePlan, apply_wiring,
    discover, ensure_isolated_root, plan_wiring,
};
pub use artifacts::{
    ArtifactBody, ArtifactError, ArtifactListing, ArtifactMeta, export_artifact,
    is_safe_artifact_path, list_artifacts, read_artifact, sanitize_export_name,
};
pub use library::{
    LibrarySnapshot, McpServer, SkillEntry, library_counts, load_snapshot, parse_frontmatter,
    scan_mcp_file, scan_skills,
};
pub use masking::{
    CustomRule, MaskError, MaskStats, MaskedText, MaskingConfig, MaskingEngine, mask_json_strings,
    normalize_kind, placeholder_for, restore_json_strings,
};
pub use sessions::{SessionDetail, SessionMessage, SessionSummary, read_session, scan_sessions};
pub use termsafe_lite::{sanitize, sanitize_line};
