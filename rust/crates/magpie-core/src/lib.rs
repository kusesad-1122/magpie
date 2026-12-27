//! Shared domain primitives for MagpieRS.
//!
//! Phase 0 delivered the baseline verification tools (git state, Go package
//! inventory, secret scanning). Phase 1 adds the lossless configuration
//! schemas (`settings.json`, `providers.json`, `plugins.json`, `library.json`,
//! `caller-keys.json`, `logins.json`, `gateway.json`) and gateway domain types.

pub mod catalog;
pub mod config;
pub mod domain;
pub mod git_state;
pub mod go_inventory;
pub mod library;
pub mod logins;
pub mod package_verify;
pub mod plugins;
pub mod providers;
pub mod secret_scan;
pub mod settings;

pub use catalog::{
    Catalog, CatalogClient, FetchError, fetch_bytes, fetch_catalog, plugin_readme_urls,
};
pub use config::{
    CALLER_KEYS_FILE, CONFIG_DIR_ENV, CallerKey, ConfigError, DEFAULT_GATEWAY_PORT, GATEWAY_FILE,
    GatewayFile, ISOLATED_TEST_PORT, LIBRARY_FILE, LOGINS_FILE, PLUGINS_FILE, PROVIDERS_FILE,
    SETTINGS_FILE, cache_dir, config_dir, load_caller_keys, load_gateway_file, load_settings,
    mask_secret, resolve_cache_dir, resolve_config_dir,
};
pub use domain::{GatewayError, ModelPricing, QuotaWindow, RouteStrategy};
pub use git_state::{GitError, GitRemote, RepoState, verify_repo_state};
pub use go_inventory::{GoPackage, list_go_packages};
pub use library::{LibraryConfig, load_library};
pub use logins::{SavedLogin, load_logins};
pub use package_verify::{
    MAX_BINARY_BYTES, MAX_GUI_MEMORY_MIB, MAX_TRAY_MEMORY_MIB, MAX_WEB_MEMORY_MIB, PackageFixture,
    ValidationCheck, ValidationReport, verify_package_and_memory,
};
pub use plugins::{PluginEntry, PluginsConfig, load_plugins};
pub use providers::{Provider, ProvidersConfig, RoutingGroup, load_providers, save_providers};
pub use secret_scan::{SecretFinding, SecretRule, default_rules, scan_secrets};
pub use settings::{SETTINGS_FIELD_TAGS, Settings, StorageError, save_settings};
