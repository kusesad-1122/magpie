//! Bun plugin host supervision (Phase 2).
//!
//! Embeds the pinned upstream host scripts from internal/plugin/ so the Rust
//! host runs the exact JavaScript contract shipped by yetone/magpie. Provides
//! lazy Bun discovery, content-addressed script materialization, JSON-Lines
//! RPC multiplexing with credit backpressure, safe idle reclamation, memory
//! recycling and plugin package management.

pub mod discovery;
pub mod error;
pub mod host;
pub mod packages;
pub mod providers;
pub mod scripts;

pub use discovery::{BunRuntime, BunSource};
pub use error::BunError;
pub use host::{
    FetchItem, FetchStream, HostConfig, HostLaunch, HostMetrics, PluginEntry, PluginHostManager,
    StreamHead,
};
pub use magpie_core::catalog::CatalogClient;
pub use packages::{PLUGINS_DIR, PackageManager, PluginPackage, list_installed, plugins_dir};
pub use providers::{PluginProviderEntry, load_plugin_providers};
pub use scripts::HostScripts;

/// Upstream host.js pinned at the Phase 0 baseline.
pub const UPSTREAM_HOST_JS: &str = include_str!("../../../../internal/plugin/host.js");
/// Upstream opens.js pinned at the Phase 0 baseline.
pub const UPSTREAM_OPENS_JS: &str = include_str!("../../../../internal/plugin/opens.js");
/// Upstream pi.js pinned at the Phase 0 baseline.
pub const UPSTREAM_PI_JS: &str = include_str!("../../../../internal/plugin/pi.js");

/// Default idle timeout before a request-only plugin host is reclaimed.
pub const IDLE_TIMEOUT_DEFAULT_SECS: u64 = 300;
/// Resident-set threshold that triggers a graceful host recycle.
pub const RSS_RECYCLE_THRESHOLD_BYTES: u64 = 256 * 1024 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_the_upstream_credit_protocol() {
        assert!(UPSTREAM_HOST_JS.contains("method: \"credit\""));
        assert!(UPSTREAM_HOST_JS.contains("method: \"abort\""));
        assert!(UPSTREAM_HOST_JS.contains("event: \"head\""));
        assert!(UPSTREAM_HOST_JS.contains("event: \"chunk\""));
        assert!(!UPSTREAM_OPENS_JS.is_empty());
        assert!(!UPSTREAM_PI_JS.is_empty());
    }

    #[test]
    fn memory_policy_defaults_match_the_approved_plan() {
        assert_eq!(IDLE_TIMEOUT_DEFAULT_SECS, 300);
        assert_eq!(RSS_RECYCLE_THRESHOLD_BYTES, 256 * 1024 * 1024);
    }
}
