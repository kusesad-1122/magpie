//! Shared domain primitives for MagpieRS.
//!
//! Phase 0 delivers the baseline verification tools used by the workspace
//! CLI and CI gates: config-directory resolution, git repository inspection,
//! Go package inventory and secret scanning. Gateway, provider, storage and
//! plugin domain types land in their own crates in later phases.

pub mod config;
pub mod git_state;
pub mod go_inventory;
pub mod secret_scan;

pub use config::{CONFIG_DIR_ENV, DEFAULT_GATEWAY_PORT, ISOLATED_TEST_PORT, config_dir};
pub use git_state::{GitError, GitRemote, RepoState, verify_repo_state};
pub use go_inventory::{GoPackage, list_go_packages};
pub use secret_scan::{SecretFinding, SecretRule, default_rules, scan_secrets};
