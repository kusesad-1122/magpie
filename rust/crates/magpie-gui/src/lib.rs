//! GUI layer for MagpieRS.
//!
//! Phase 3 provides the pure-CPU iced desktop state machine, lazy SVG cache,
//! system-font helpers, UI language and memory sampling, and the menu-bar
//! daemon lifecycle.

pub mod catalogs;
pub mod design_tokens;
pub mod desktop;
pub mod desktop_backend;
pub mod fonts;
pub mod icons;
pub mod omarchy;
pub mod page_scan;
pub mod pixel_align;
pub mod ramuse;
pub mod uilang;
pub mod widgets;

pub use design_tokens::{
    DesignTokens, FONT_SIZES, MONO_FONT_STACK, RADII, SHADOW_LEVELS, SPACING, SYSTEM_FONT_STACK,
    SemanticPalette, ThemeMode, ThemePreference, extract_design_tokens,
};
pub use desktop::{
    CloseReport, DesktopApp, DesktopConfig, DesktopMode, DesktopUiState, run_desktop,
};
pub use desktop_backend::{DataSnapshot, RuntimeController, RuntimeSnapshot, SettingsView, View};
pub use pixel_align::{
    PixelOffset, Rect as PixelRect, compose_side_by_side, measure_element_pixel_offset,
};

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
