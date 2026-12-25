//! Bun plugin host supervision (Phase 2).
//!
//! Phase 0 embeds the pinned upstream host scripts from `internal/plugin/`
//! so the Rust host runs the exact JavaScript contract shipped by
//! `yetone/magpie`. Phase 2 adds `tokio::process` lifecycle management, the
//! JSON-Lines RPC loop, credit backpressure, multi-account slots, safe idle
//! reclamation and `bun add` / marketplace installation.

/// Upstream `host.js` pinned at the Phase 0 baseline.
pub const UPSTREAM_HOST_JS: &str = include_str!("../../../../internal/plugin/host.js");
/// Upstream `opens.js` pinned at the Phase 0 baseline.
pub const UPSTREAM_OPENS_JS: &str = include_str!("../../../../internal/plugin/opens.js");
/// Upstream `pi.js` pinned at the Phase 0 baseline.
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
