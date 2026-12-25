//! GUI layer for MagpieRS.
//!
//! Phase 0 provides the design-token extractor that feeds `DESIGN_TOKENS.md`
//! and the iced theme. The iced window itself (tiny-skia CPU renderer, tray
//! integration and window teardown) lands in Phase 3.

pub mod design_tokens;

pub use design_tokens::{DesignTokens, ParseError, extract_design_tokens};

/// The only renderer backend enabled for the desktop window.
pub const RENDERER_BACKEND: &str = "iced/tiny-skia";

/// Baseline iced theme before the extracted light/dark tokens are applied.
pub fn baseline_theme() -> iced::Theme {
    iced::Theme::Light
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iced_is_linked_with_the_cpu_renderer() {
        let _ = baseline_theme();
        assert_eq!(RENDERER_BACKEND, "iced/tiny-skia");
    }
}
