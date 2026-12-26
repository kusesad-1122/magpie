//! System-font validation for custom font choices.
//!
//! MagpieRS deliberately bundles no font files. The shell asks macOS for
//! SF Pro Text, PingFang SC and SF Mono/Menlo through the platform stack, so
//! a chosen face is stored as a validated family/style name only.

use crate::design_tokens::{MONO_FONT_STACK, SYSTEM_FONT_STACK};

/// One installed face as stored in settings.
#[derive(Debug, Clone, PartialEq)]
pub struct FontFace {
    /// Font family name.
    pub family: String,
    /// Face name within the family.
    pub name: String,
    /// OpenType weight (1–1000).
    pub weight: f64,
    /// CSS slope: `normal`, `italic` or `oblique`.
    pub style: String,
    /// Width percentage (zero or positive).
    pub stretch: f64,
}

/// Validate a custom face using the same rules as Go's `internal/fonts`.
pub fn validate_face(face: &FontFace) -> Result<(), String> {
    if !valid_name(&face.family) || !valid_name(&face.name) {
        return Err(
            "font family and style must be nonempty names without control characters".to_string(),
        );
    }
    if !face.weight.is_finite() || !(1.0..=1000.0).contains(&face.weight) {
        return Err("font weight must be between 1 and 1000".to_string());
    }
    if !matches!(face.style.as_str(), "normal" | "italic" | "oblique") {
        return Err("font style must be normal, italic or oblique".to_string());
    }
    if !face.stretch.is_finite() || face.stretch < 0.0 {
        return Err("font stretch must be a finite nonnegative percentage".to_string());
    }
    Ok(())
}

/// Validate a fallback family chosen by name alone.
pub fn validate_family(name: &str) -> Result<(), String> {
    if name.is_empty() || valid_name(name) {
        Ok(())
    } else {
        Err("a fallback font must be a family name without control characters".to_string())
    }
}

fn valid_name(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
}

/// Platform UI stack used by widgets.
pub const fn ui_stack() -> &'static str {
    SYSTEM_FONT_STACK
}

/// Platform code stack used by the Gateway and Usage pages.
pub const fn code_stack() -> &'static str {
    MONO_FONT_STACK
}

/// MagpieRS embeds no font payloads.
pub const fn bundled_font_count() -> usize {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_upstream_font_rules_and_keeps_system_stacks() {
        let valid = FontFace {
            family: "SF Pro Text".to_string(),
            name: "Regular".to_string(),
            weight: 400.0,
            style: "normal".to_string(),
            stretch: 100.0,
        };
        assert!(validate_face(&valid).is_ok());
        assert!(validate_family("PingFang SC").is_ok());
        assert!(validate_family("").is_ok());

        let mut bad = valid.clone();
        bad.weight = 0.0;
        assert!(validate_face(&bad).is_err());
        bad = valid.clone();
        bad.style = "slanted".to_string();
        assert!(validate_face(&bad).is_err());
        bad = valid;
        bad.stretch = -1.0;
        assert!(validate_face(&bad).is_err());
        assert!(validate_family("bad\nname").is_err());
        assert!(ui_stack().contains("SF Pro Text"));
        assert!(ui_stack().contains("PingFang SC"));
        assert!(code_stack().contains("SF Mono"));
        assert_eq!(bundled_font_count(), 0);
    }
}
