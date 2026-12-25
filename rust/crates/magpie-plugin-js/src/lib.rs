//! Single-file `moejs` middleware engine (Phase 2).
//!
//! Single-file plugins (`onRequest` / `onEvent` / `onResponse`) run in an
//! embedded `rquickjs` engine by default. When loading or execution detects
//! an unsupported `Intl` / ES / built-in API feature, the plugin is routed to
//! `magpie-plugin-bun` and the fallback verdict is cached.

/// Execution engine chosen for a single-file plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsEngine {
    /// Embedded QuickJS (rquickjs) without CLDR tables.
    QuickJs,
    /// Bun host fallback for plugins that need full Bun/Intl support.
    BunFallback,
}

impl JsEngine {
    /// Choose the engine for a plugin load.
    ///
    /// `fallback` is the cached verdict from a previous `rquickjs`
    /// incompatibility detection.
    pub fn select(fallback: bool) -> Self {
        if fallback {
            Self::BunFallback
        } else {
            Self::QuickJs
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_quickjs_until_fallback_is_cached() {
        assert_eq!(JsEngine::select(false), JsEngine::QuickJs);
        assert_eq!(JsEngine::select(true), JsEngine::BunFallback);
    }
}
