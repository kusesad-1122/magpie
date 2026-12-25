//! Embedded Web UI and REST/WebSocket API (Phase 4).
//!
//! Serves the upstream `internal/gui/assets/` bundle through `axum` +
//! `rust-embed` with zero memory cost while no browser is connected. Phase 0
//! only embeds the entry document to prove the asset path is pinned.

/// Upstream static asset directory shipped with the Go app.
pub const UPSTREAM_ASSETS_DIR: &str = "internal/gui/assets";

/// Upstream `index.html` embedded at compile time.
pub const INDEX_HTML: &str = include_str!("../../../../internal/gui/assets/index.html");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_upstream_index_html() {
        assert!(INDEX_HTML.contains("<title>magpie</title>"));
        assert!(INDEX_HTML.contains("app.css"));
        assert_eq!(UPSTREAM_ASSETS_DIR, "internal/gui/assets");
    }
}
