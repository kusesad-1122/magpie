//! Extract design tokens from `internal/gui/assets`.
//!
//! The parser reads every stylesheet under the assets directory, resolves the
//! light and dark theme variable blocks, and collects the radii, shadows,
//! font sizes, spacing values, colour literals, media queries and SVG icon
//! list that `DESIGN_TOKENS.md` and the iced theme are built from.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

/// Errors returned while extracting design tokens.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    /// A file or directory could not be read.
    #[error("failed to read {path}: {source}")]
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },
    /// No `.css` file exists under the assets directory.
    #[error("no CSS stylesheets found under {0}")]
    NoStylesheets(PathBuf),
    /// Braces in a stylesheet are unbalanced.
    #[error("unbalanced CSS braces in {0}")]
    UnbalancedBraces(PathBuf),
}

/// Theme variable definitions for one colour scheme.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ThemeTokens {
    /// CSS custom properties in declaration order (last declaration wins).
    pub variables: BTreeMap<String, String>,
}

/// Spacing-related declarations grouped by property family.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SpacingTokens {
    /// `gap`, `row-gap` and `column-gap` values with occurrence counts.
    pub gap: BTreeMap<String, usize>,
    /// `padding` and `padding-*` values with occurrence counts.
    pub padding: BTreeMap<String, usize>,
    /// `margin` and `margin-*` values with occurrence counts.
    pub margin: BTreeMap<String, usize>,
}

/// One SVG icon discovered under the assets directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IconAsset {
    /// Path relative to the assets directory, using `/` separators.
    pub path: String,
    /// File size in bytes.
    pub bytes: u64,
}

/// File counts by asset kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AssetSummary {
    /// Every file under the assets directory.
    pub total_files: usize,
    /// `.css` stylesheets.
    pub css_files: usize,
    /// `.js`, `.mjs` and `.cjs` scripts.
    pub js_files: usize,
    /// `.svg` vector assets.
    pub svg_files: usize,
    /// Everything else (PNG, fonts, HTML, media, JSON).
    pub other_files: usize,
}

/// Complete design-token snapshot of the upstream frontend assets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DesignTokens {
    /// Light-theme variables (default `:root` and `[data-theme="light"]`).
    pub light: ThemeTokens,
    /// Dark-theme variables (`prefers-color-scheme: dark` and `[data-theme="dark"]`).
    pub dark: ThemeTokens,
    /// `border-radius` values and their occurrence counts.
    pub radii: BTreeMap<String, usize>,
    /// `box-shadow` values and their occurrence counts.
    pub shadows: BTreeMap<String, usize>,
    /// `font-size` values and their occurrence counts.
    pub font_sizes: BTreeMap<String, usize>,
    /// Gap, padding and margin values.
    pub spacing: SpacingTokens,
    /// Hex and rgb/hsl colour literals found in declarations.
    pub color_literals: BTreeMap<String, usize>,
    /// Font-family variables (`--font`, `--code`, any `*font*` variable).
    pub fonts: BTreeMap<String, String>,
    /// Distinct `@media` preludes found in stylesheets.
    pub media_queries: BTreeSet<String>,
    /// Every `.svg` asset, sorted by path.
    pub icons: Vec<IconAsset>,
    /// File counts by asset kind.
    pub assets: AssetSummary,
}

/// Saved appearance preference. `System` resolves only at render time so a
/// live macOS appearance change does not rewrite the user's configuration.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ThemePreference {
    /// Force the light palette.
    Light,
    /// Force the dark palette.
    Dark,
    /// Follow the operating system.
    #[default]
    System,
}

impl ThemePreference {
    /// Parse the values accepted by `settings.json` (`theme`).
    pub fn parse(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("light") => Self::Light,
            Some("dark") => Self::Dark,
            _ => Self::System,
        }
    }

    /// Serialize to the string stored in `settings.json`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::System => "system",
        }
    }

    /// Resolve `System` against the current OS appearance.
    pub const fn resolve(self, system_is_dark: bool) -> ThemeMode {
        match self {
            Self::Light => ThemeMode::Light,
            Self::Dark => ThemeMode::Dark,
            Self::System if system_is_dark => ThemeMode::Dark,
            Self::System => ThemeMode::Light,
        }
    }
}

/// Concrete palette selected for painting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    /// Light appearance.
    Light,
    /// Dark appearance.
    Dark,
}

/// Complete semantic colour palette used by the iced widgets.
///
/// Values are the exact custom properties from `internal/gui/assets/app.css`
/// and `context.css`. Literal values are retained (including CSS alpha
/// strings) so round-trip and source-parity tests compare the same facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SemanticPalette {
    /// Page background (`--bg`).
    pub bg: &'static str,
    /// Card background (`--card`).
    pub card: &'static str,
    /// Recessed card background (`--card-2`).
    pub card_2: &'static str,
    /// Accent colour (`--accent`).
    pub accent: &'static str,
    /// Soft accent fill (`--accent-soft`).
    pub accent_soft: &'static str,
    /// Foreground on accent (`--accent-fg`).
    pub accent_fg: &'static str,
    /// Primary border (`--line`).
    pub line: &'static str,
    /// Secondary border (`--line-2`).
    pub line_2: &'static str,
    /// Primary text (`--fg`).
    pub fg: &'static str,
    /// Secondary text (`--fg-2`).
    pub fg_2: &'static str,
    /// Muted text (`--muted`).
    pub muted: &'static str,
    /// Quiet caption text (`--faint`).
    pub faint: &'static str,
    /// Success text (`--green`).
    pub green: &'static str,
    /// Success tint (`--green-soft`).
    pub green_soft: &'static str,
    /// Warning text (`--amber`).
    pub amber: &'static str,
    /// Warning tint (`--amber-soft`).
    pub amber_soft: &'static str,
    /// Error text (`--red`).
    pub red: &'static str,
    /// Error tint (`--red-soft`).
    pub red_soft: &'static str,
    /// Drift text (`--drift`).
    pub drift: &'static str,
    /// Drift tint (`--drift-soft`).
    pub drift_soft: &'static str,
    /// Neutral pill fill (`--pill`).
    pub pill: &'static str,
    /// Neutral pill hover (`--pill-hover`).
    pub pill_hover: &'static str,
    /// Selected row fill (`--sel`).
    pub sel: &'static str,
    /// Floating popover background (`--pop-bg`).
    pub pop_bg: &'static str,
    /// Ink of the chosen/open row (`--mark`, graphite `--fg` by default).
    pub mark: &'static str,
    /// Quiet control text (`--ctl-fg`).
    pub ctl_fg: &'static str,
    /// Segmented-control track (`--seg-track`).
    pub seg_track: &'static str,
    /// Segmented-control thumb (`--seg-thumb`).
    pub seg_thumb: &'static str,
    /// Chart series colours after applying the Colorblind preference.
    pub series: [&'static str; 7],
}

/// Normalize an upstream accent hex (or 3-digit shorthand) and return the
/// `(accent, accent-soft)` static tokens. Preset values match
/// `internal/gui/assets/appearance.js`; custom colours are interned once in
/// a bounded cache so the palette can keep `&'static str` tokens.
fn accent_tokens(accent: &str) -> Option<(&'static str, &'static str)> {
    let lower = accent.trim().to_ascii_lowercase();
    let body = lower.strip_prefix('#')?;
    let hex = match body.len() {
        3 if body.chars().all(|ch| ch.is_ascii_hexdigit()) => {
            let mut expanded = String::with_capacity(7);
            expanded.push('#');
            for ch in body.chars() {
                expanded.push(ch);
                expanded.push(ch);
            }
            expanded
        }
        6 if body.chars().all(|ch| ch.is_ascii_hexdigit()) => lower.clone(),
        _ => return None,
    };
    match hex.as_str() {
        "#4f46e5" => return Some(("#4f46e5", "#eef2ff")),
        "#2563eb" => return Some(("#2563eb", "#eff6ff")),
        "#0d9488" => return Some(("#0d9488", "#f0fdfa")),
        "#16a34a" => return Some(("#16a34a", "#f0fdf4")),
        "#ea580c" => return Some(("#ea580c", "#fff7ed")),
        "#db2777" => return Some(("#db2777", "#fdf2f8")),
        "#52525b" => return Some(("#52525b", "#f4f4f5")),
        _ => {}
    }
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::BTreeMap<String, (&'static str, &'static str)>>,
    > = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::BTreeMap::new()));
    if let Some(found) = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&hex)
        .copied()
    {
        return Some(found);
    }
    let parse = |range: std::ops::Range<usize>| u8::from_str_radix(&hex[range], 16).ok();
    let (r, g, b) = (parse(1..3)?, parse(3..5)?, parse(5..7)?);
    let soft_channel = |ch: u8| -> u8 { ((ch as f32 * 0.12) + (255.0 * 0.88)).round() as u8 };
    let soft = format!(
        "#{:02x}{:02x}{:02x}",
        soft_channel(r),
        soft_channel(g),
        soft_channel(b)
    );
    let plain_static: &'static str = Box::leak(hex.clone().into_boxed_str());
    let soft_static: &'static str = Box::leak(soft.into_boxed_str());
    let pair = (plain_static, soft_static);
    cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(hex, pair);
    Some(pair)
}

impl SemanticPalette {
    /// Apply an upstream accent colour (preset or any valid custom hex) over
    /// the theme default.
    pub fn with_accent(mut self, accent: &str) -> Self {
        let Some((plain, soft)) = accent_tokens(accent) else {
            return self;
        };
        self.accent = plain;
        self.accent_soft = soft;
        self
    }

    /// Strengthen foreground and border contrast without changing the base
    /// Light/Dark hue family. The default palette remains byte-for-byte the
    /// upstream token set.
    pub fn with_increased_contrast(mut self, enabled: bool) -> Self {
        if !enabled {
            return self;
        }
        if self.bg == "#1a1a1e" {
            self.mark = "#ffffff";
            self.ctl_fg = "#d6d6e0";
            self.fg = "#ffffff";
            self.fg_2 = "#e6e6ed";
            self.muted = "#c9c9d3";
            self.faint = "#bdbdc9";
            self.line = "#666672";
            self.line_2 = "#52525e";
        } else {
            self.mark = "#000000";
            self.ctl_fg = "#33333a";
            self.fg = "#000000";
            self.fg_2 = "#292930";
            self.muted = "#44444d";
            self.faint = "#50505a";
            self.line = "#b9b9c5";
            self.line_2 = "#d2d2dc";
        }
        self
    }

    /// Exact light palette from the default `:root` block.
    pub const fn light() -> Self {
        Self {
            bg: "#f4f4f6",
            card: "#ffffff",
            card_2: "#f9f9fb",
            accent: "#4f46e5",
            accent_soft: "#eeedfd",
            accent_fg: "#ffffff",
            line: "#e3e3e8",
            line_2: "#ececf0",
            fg: "#1c1c21",
            fg_2: "#4b4b53",
            muted: "#68686f",
            faint: "#6e6e76",
            green: "#189a58",
            green_soft: "#e4f6ec",
            amber: "#b45309",
            amber_soft: "#fbf0df",
            red: "#c13232",
            red_soft: "#fbe9e9",
            drift: "#ce2c31",
            drift_soft: "#feebec",
            pill: "#f1f1f4",
            pill_hover: "#e9e9ee",
            sel: "#ecebfb",
            pop_bg: "rgba(255, 255, 255, .94)",
            mark: "#1c1c21",
            ctl_fg: "#63636b",
            seg_track: "#e6e6eb",
            seg_thumb: "#ffffff",
            series: [
                "#2563eb", "#d97706", "#059669", "#db2777", "#0891b2", "#7c3aed", "#64748b",
            ],
        }
    }

    /// Exact dark palette from the `[data-theme="dark"]` block.
    pub const fn dark() -> Self {
        Self {
            bg: "#1a1a1e",
            card: "#232327",
            card_2: "#1f1f23",
            accent: "#a5b4fc",
            accent_soft: "#2b2c47",
            accent_fg: "#14142a",
            line: "#333339",
            line_2: "#2c2c32",
            fg: "#ededf1",
            fg_2: "#b9b9c1",
            muted: "#9c9ca6",
            faint: "#90909a",
            green: "#6fd99b",
            green_soft: "#1e3a2b",
            amber: "#f2b544",
            amber_soft: "#3f3220",
            red: "#f28b82",
            red_soft: "#45272a",
            drift: "#ff9592",
            drift_soft: "#3b1219",
            pill: "#2d2d33",
            pill_hover: "#36363d",
            sel: "#33345a",
            pop_bg: "rgba(38, 38, 43, .96)",
            mark: "#ededf1",
            ctl_fg: "#a1a1aa",
            seg_track: "rgba(255, 255, 255, .035)",
            seg_thumb: "rgba(255, 255, 255, .15)",
            series: [
                "#60a5fa", "#fbbf24", "#34d399", "#f472b6", "#22d3ee", "#a78bfa", "#94a3b8",
            ],
        }
    }

    /// Resolve appearance and Colorblind preferences into one complete palette.
    pub const fn resolve(
        preference: ThemePreference,
        colorblind: bool,
        system_is_dark: bool,
    ) -> Self {
        let mode = preference.resolve(system_is_dark);
        let mut palette = match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
        };
        if colorblind {
            palette.series = match mode {
                ThemeMode::Light => [
                    "#0072b2", "#e69f00", "#009e73", "#d55e00", "#cc79a7", "#56b4e9", "#64748b",
                ],
                ThemeMode::Dark => [
                    "#56b4e9", "#fbbf24", "#2dd4bf", "#fb7185", "#e879f9", "#f0e442", "#94a3b8",
                ],
            };
        }
        palette
    }
}

/// Radii used by cards, controls, pills and dialogs.
pub const RADII: [f32; 7] = [5.0, 6.0, 7.0, 8.0, 10.0, 12.0, 999.0];
/// Layout spacing scale from the upstream stylesheets.
pub const SPACING: [f32; 7] = [4.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0];
/// Typography scale from the upstream stylesheets.
pub const FONT_SIZES: [f32; 9] = [10.5, 11.0, 11.5, 12.0, 12.5, 13.0, 14.0, 15.0, 22.0];
/// System UI stack; no font bytes are bundled.
pub const SYSTEM_FONT_STACK: &str =
    "-apple-system, BlinkMacSystemFont, \"SF Pro Text\", \"PingFang SC\", sans-serif";
/// System monospace stack; no font bytes are bundled.
pub const MONO_FONT_STACK: &str = "\"SF Mono\", Menlo, monospace";
/// Three elevation levels mirrored by the upstream `--shadow` and card-edge rules.
pub const SHADOW_LEVELS: [&str; 3] = [
    "0 1px 2px rgba(20, 22, 30, .06)",
    "0 6px 18px rgba(20, 22, 30, .12), 0 0 0 1px var(--line)",
    "0 16px 44px rgba(20, 22, 30, .16), 0 2px 8px rgba(20, 22, 30, .06), 0 0 0 .5px rgba(20, 22, 30, .1)",
];

/// Convert an opaque `#rrggbb` design token into an iced colour.
pub fn iced_color(hex: &str) -> Result<iced::Color, String> {
    let value = hex
        .strip_prefix('#')
        .ok_or_else(|| format!("expected #rrggbb colour, got {hex:?}"))?;
    if value.len() != 6 {
        return Err(format!("expected #rrggbb colour, got {hex:?}"));
    }
    let red = u8::from_str_radix(&value[0..2], 16)
        .map_err(|_| format!("invalid red channel in {hex:?}"))?;
    let green = u8::from_str_radix(&value[2..4], 16)
        .map_err(|_| format!("invalid green channel in {hex:?}"))?;
    let blue = u8::from_str_radix(&value[4..6], 16)
        .map_err(|_| format!("invalid blue channel in {hex:?}"))?;
    Ok(iced::Color::from_rgb8(red, green, blue))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ThemeKind {
    Light,
    Dark,
}

#[derive(Debug, Clone)]
struct CssRule {
    selector: String,
    declarations: Vec<(String, String)>,
    media: Option<String>,
}

static HEX_COLOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})\b")
        .expect("hex colour regex must compile")
});
static FUNC_COLOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:rgba?|hsla?)\([^)]*\)").expect("function colour regex must compile")
});

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), ParseError> {
    let entries = fs::read_dir(dir)
        .map_err(|source| ParseError::Io {
            path: dir.to_path_buf(),
            source,
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|source| ParseError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
    let mut entries = entries;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let file_type = entry.file_type().map_err(|source| ParseError::Io {
            path: path.clone(),
            source,
        })?;
        if file_type.is_dir() {
            collect_files(&path, out)?;
        } else if file_type.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn strip_comments(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let byte = bytes[i];
        if let Some(q) = quote {
            out.push(byte);
            if byte == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i + 1]);
                i += 2;
                continue;
            }
            if byte == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if byte == b'"' || byte == b'\'' {
            quote = Some(byte);
            out.push(byte);
            i += 1;
            continue;
        }
        if byte == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    out.push(b'\n');
                }
                i += 1;
            }
            if i + 1 < bytes.len() {
                i += 2;
            } else {
                i = bytes.len();
            }
            continue;
        }
        out.push(byte);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_default()
}

fn matching_brace(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let byte = bytes[i];
        if let Some(q) = quote {
            if byte == b'\\' {
                i += 2;
                continue;
            }
            if byte == q {
                quote = None;
            }
        } else if byte == b'"' || byte == b'\'' {
            quote = Some(byte);
        } else if byte == b'{' {
            depth += 1;
        } else if byte == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn push_declaration(part: &str, out: &mut Vec<(String, String)>) {
    if let Some((prop, value)) = part.split_once(':') {
        let prop = prop.trim().to_ascii_lowercase();
        let value = value.trim();
        if !prop.is_empty() && !value.is_empty() {
            out.push((prop, value.to_string()));
        }
    }
}

fn parse_declarations(body: &str) -> Vec<(String, String)> {
    let bytes = body.as_bytes();
    let mut declarations = Vec::new();
    let mut start = 0;
    let mut paren = 0i32;
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        if let Some(q) = quote {
            if byte == b'\\' {
                i += 2;
                continue;
            }
            if byte == q {
                quote = None;
            }
        } else if byte == b'"' || byte == b'\'' {
            quote = Some(byte);
        } else if byte == b'(' {
            paren += 1;
        } else if byte == b')' {
            paren = paren.saturating_sub(1);
        } else if byte == b';' && paren == 0 {
            push_declaration(&body[start..i], &mut declarations);
            start = i + 1;
        }
        i += 1;
    }
    if start < body.len() {
        push_declaration(&body[start..], &mut declarations);
    }
    declarations
}

fn is_nested_at_rule(prelude_lower: &str) -> bool {
    prelude_lower.starts_with("@media")
        || prelude_lower.starts_with("@supports")
        || prelude_lower.starts_with("@layer")
        || prelude_lower.starts_with("@container")
        || prelude_lower.starts_with("@document")
}

fn is_keyframes_rule(prelude_lower: &str) -> bool {
    prelude_lower.starts_with("@keyframes") || prelude_lower.starts_with("@-webkit-keyframes")
}

#[allow(clippy::too_many_arguments)]
fn parse_range(
    src: &str,
    start: usize,
    end: usize,
    media: Option<&str>,
    rules: &mut Vec<CssRule>,
    path: &Path,
) -> Result<(), ParseError> {
    let bytes = src.as_bytes();
    let mut i = start;
    while i < end {
        while i < end && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= end {
            break;
        }

        let prelude_start = i;
        let mut paren = 0i32;
        let mut quote: Option<u8> = None;
        let mut found_brace = None;
        while i < end {
            let byte = bytes[i];
            if let Some(q) = quote {
                if byte == b'\\' {
                    i += 2;
                    continue;
                }
                if byte == q {
                    quote = None;
                }
            } else if byte == b'"' || byte == b'\'' {
                quote = Some(byte);
            } else if byte == b'(' {
                paren += 1;
            } else if byte == b')' {
                paren = paren.saturating_sub(1);
            } else if byte == b'{' && paren == 0 {
                found_brace = Some(i);
                break;
            } else if byte == b';' && paren == 0 {
                break;
            }
            i += 1;
        }

        let Some(open) = found_brace else {
            i += 1;
            continue;
        };
        let prelude = src[prelude_start..open].trim().to_string();
        let close = matching_brace(bytes, open)
            .filter(|close| *close < end)
            .ok_or_else(|| ParseError::UnbalancedBraces(path.to_path_buf()))?;
        let inner_start = open + 1;
        let inner_end = close;
        let prelude_lower = prelude.to_ascii_lowercase();

        if is_nested_at_rule(&prelude_lower) {
            let current_media = if prelude_lower.starts_with("@media") {
                Some(prelude.clone())
            } else {
                media.map(str::to_string)
            };
            parse_range(
                src,
                inner_start,
                inner_end,
                current_media.as_deref(),
                rules,
                path,
            )?;
        } else if is_keyframes_rule(&prelude_lower) {
            parse_range(src, inner_start, inner_end, media, rules, path)?;
        } else {
            let declarations = parse_declarations(&src[inner_start..inner_end]);
            rules.push(CssRule {
                selector: prelude,
                declarations,
                media: media.map(str::to_string),
            });
        }
        i = close + 1;
    }
    Ok(())
}

fn theme_of_selector(selector: &str, media: Option<&str>) -> Option<ThemeKind> {
    if media.is_some_and(|value| !value.contains("prefers-color-scheme")) {
        return None;
    }
    let media_dark = media.is_some_and(|value| value.contains("dark"));

    let mut result: Option<ThemeKind> = None;
    for part in selector.split(',') {
        let sel = part.trim();
        if !sel.starts_with(":root") {
            continue;
        }
        if sel.contains(char::is_whitespace)
            || sel.contains('>')
            || sel.contains(".win")
            || sel.contains(":lang")
            || sel.contains("data-colorblind")
        {
            continue;
        }
        let theme = if sel.contains("[data-theme=\"dark\"]")
            || sel.contains(":not([data-theme=\"light\"])")
        {
            ThemeKind::Dark
        } else if sel.contains("[data-theme=\"light\"]") {
            ThemeKind::Light
        } else if media_dark {
            ThemeKind::Dark
        } else {
            ThemeKind::Light
        };
        match result {
            Some(previous) if previous != theme => return None,
            Some(_) => {}
            None => result = Some(theme),
        }
    }
    result
}

fn count_colors(value: &str, counts: &mut BTreeMap<String, usize>) {
    for matched in HEX_COLOR.find_iter(value) {
        *counts
            .entry(matched.as_str().to_ascii_lowercase())
            .or_default() += 1;
    }
    for matched in FUNC_COLOR.find_iter(value) {
        let normalized = matched
            .as_str()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        *counts.entry(normalized).or_default() += 1;
    }
}

fn relative_slash_path(path: &Path, base: &Path) -> String {
    path.strip_prefix(base)
        .unwrap_or(path)
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Extract design tokens from every stylesheet and SVG under `assets_dir`.
///
/// Returns [`ParseError::NoStylesheets`] when the directory holds no CSS, and
/// [`ParseError::UnbalancedBraces`] when a stylesheet cannot be parsed.
pub fn extract_design_tokens(assets_dir: &Path) -> Result<DesignTokens, ParseError> {
    if !assets_dir.is_dir() {
        return Err(ParseError::Io {
            path: assets_dir.to_path_buf(),
            source: io::Error::new(io::ErrorKind::NotFound, "assets directory not found"),
        });
    }

    let mut files = Vec::new();
    collect_files(assets_dir, &mut files)?;
    files.sort_by_key(|path| relative_slash_path(path, assets_dir));

    let mut css_files = 0usize;
    let mut js_files = 0usize;
    let mut svg_files = 0usize;
    let mut other_files = 0usize;
    let mut icons = Vec::new();

    for file in &files {
        let extension = file
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        match extension.as_str() {
            "css" => css_files += 1,
            "js" | "mjs" | "cjs" => js_files += 1,
            "svg" => {
                svg_files += 1;
                let bytes = fs::metadata(file).map(|meta| meta.len()).unwrap_or(0);
                icons.push(IconAsset {
                    path: relative_slash_path(file, assets_dir),
                    bytes,
                });
            }
            _ => other_files += 1,
        }
    }
    icons.sort_by(|a, b| a.path.cmp(&b.path));

    if css_files == 0 {
        return Err(ParseError::NoStylesheets(assets_dir.to_path_buf()));
    }

    let mut light = ThemeTokens::default();
    let mut dark = ThemeTokens::default();
    let mut radii: BTreeMap<String, usize> = BTreeMap::new();
    let mut shadows: BTreeMap<String, usize> = BTreeMap::new();
    let mut font_sizes: BTreeMap<String, usize> = BTreeMap::new();
    let mut spacing = SpacingTokens::default();
    let mut color_literals: BTreeMap<String, usize> = BTreeMap::new();
    let mut media_queries: BTreeSet<String> = BTreeSet::new();

    for file in &files {
        if !file
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("css"))
        {
            continue;
        }
        let raw = fs::read_to_string(file).map_err(|source| ParseError::Io {
            path: file.clone(),
            source,
        })?;
        let cleaned = strip_comments(&raw);
        let mut rules = Vec::new();
        parse_range(&cleaned, 0, cleaned.len(), None, &mut rules, file)?;

        for rule in &rules {
            if let Some(media) = &rule.media {
                media_queries.insert(media.clone());
            }
            if let Some(theme) = theme_of_selector(&rule.selector, rule.media.as_deref()) {
                let variables = match theme {
                    ThemeKind::Light => &mut light.variables,
                    ThemeKind::Dark => &mut dark.variables,
                };
                for (prop, value) in &rule.declarations {
                    if prop.starts_with("--") {
                        variables.insert(prop.clone(), value.clone());
                        count_colors(value, &mut color_literals);
                    }
                }
            }
            for (prop, value) in &rule.declarations {
                if prop.starts_with("--") {
                    continue;
                }
                match prop.as_str() {
                    "border-radius" => *radii.entry(value.clone()).or_default() += 1,
                    "box-shadow" => *shadows.entry(value.clone()).or_default() += 1,
                    "font-size" => *font_sizes.entry(value.clone()).or_default() += 1,
                    "gap" | "row-gap" | "column-gap" => {
                        *spacing.gap.entry(value.clone()).or_default() += 1;
                    }
                    prop if prop.starts_with("padding") => {
                        *spacing.padding.entry(value.clone()).or_default() += 1;
                    }
                    prop if prop.starts_with("margin") => {
                        *spacing.margin.entry(value.clone()).or_default() += 1;
                    }
                    _ => {}
                }
                count_colors(value, &mut color_literals);
            }
        }
    }

    let fonts = light
        .variables
        .iter()
        .filter(|(name, _)| name.contains("font") || name.as_str() == "--code")
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();

    Ok(DesignTokens {
        light,
        dark,
        radii,
        shadows,
        font_sizes,
        spacing,
        color_literals,
        fonts,
        media_queries,
        icons,
        assets: AssetSummary {
            total_files: files.len(),
            css_files,
            js_files,
            svg_files,
            other_files,
        },
    })
}

fn count_block(map: &BTreeMap<String, usize>) -> String {
    let mut items: Vec<_> = map.iter().collect();
    items.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    let body = items
        .iter()
        .map(|(value, count)| format!("{value} ×{count}"))
        .collect::<Vec<_>>()
        .join(" · ");
    format!("```text\n{body}\n```\n")
}

fn md_cell(value: &str) -> String {
    value.replace('|', "\\|").replace('\n', " ")
}

fn is_data_uri(value: &str) -> bool {
    value.starts_with("url(") && value.len() > 80
}

/// Render a deterministic Markdown report for `DESIGN_TOKENS.md`.
pub fn render_markdown(tokens: &DesignTokens, assets_label: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();

    let _ = writeln!(out, "# MagpieRS Design Tokens\n");
    let _ = writeln!(
        out,
        "> 自动生成：`magpie-rs design-tokens --assets {assets_label} --markdown rust/DESIGN_TOKENS.md`。"
    );
    let _ = writeln!(
        out,
        "> 事实源：上游 `{assets_label}/`（只读；Go 原版 1:1 视觉事实源）。\n"
    );

    let _ = writeln!(out, "## 1. 资产总览\n");
    let _ = writeln!(out, "| 类别 | 数量 |");
    let _ = writeln!(out, "|---|---:|");
    let _ = writeln!(out, "| 全部文件 | {} |", tokens.assets.total_files);
    let _ = writeln!(out, "| CSS 样式表 | {} |", tokens.assets.css_files);
    let _ = writeln!(out, "| JS/MJS/CJS 脚本 | {} |", tokens.assets.js_files);
    let _ = writeln!(out, "| SVG 图标 | {} |", tokens.assets.svg_files);
    let _ = writeln!(
        out,
        "| 其他（PNG/字体/HTML/媒体/JSON） | {} |\n",
        tokens.assets.other_files
    );

    let _ = writeln!(out, "## 2. 深浅主题色板\n");
    let _ = writeln!(
        out,
        "浅色取自默认 `:root`，深色取自 `@media (prefers-color-scheme: dark)` 与 `:root[data-theme=\"dark\"]`。"
    );
    let _ = writeln!(
        out,
        "`data-theme=\"light\"` / `data-theme=\"dark\"` 由 `theme.js` 写在 `<html>` 上；`data-colorblind=\"1\"` 切换色盲友好配色。\n"
    );
    let mut names: BTreeSet<&String> = BTreeSet::new();
    names.extend(tokens.light.variables.keys());
    names.extend(tokens.dark.variables.keys());

    let _ = writeln!(out, "| 变量 | Light | Dark |");
    let _ = writeln!(out, "|---|---|---|");
    let mut long_values: Vec<(String, &'static str, String)> = Vec::new();
    for name in &names {
        let light_value = tokens.light.variables.get(*name);
        let dark_value = tokens.dark.variables.get(*name);
        let light_cell = match light_value {
            Some(value) if is_data_uri(value) => {
                long_values.push(((*name).clone(), "Light", value.clone()));
                "（见下方 data-URI 变量）".to_string()
            }
            Some(value) => md_cell(value),
            None => "—".to_string(),
        };
        let dark_cell = match dark_value {
            Some(value) if is_data_uri(value) => {
                long_values.push(((*name).clone(), "Dark", value.clone()));
                "（见下方 data-URI 变量）".to_string()
            }
            Some(value) => md_cell(value),
            None if light_value.is_some() => "—（继承浅色）".to_string(),
            None => "—".to_string(),
        };
        let _ = writeln!(out, "| `{name}` | {light_cell} | {dark_cell} |");
    }
    let _ = writeln!(out);
    if !long_values.is_empty() {
        let _ = writeln!(out, "### data-URI 变量（完整值）\n");
        for (name, theme, value) in long_values {
            let _ = writeln!(out, "- `{name}`（{theme}）:\n\n```text\n{value}\n```\n");
        }
    }

    let _ = writeln!(out, "## 3. 字体\n");
    let _ = writeln!(out, "| 变量 | 值 |");
    let _ = writeln!(out, "|---|---|");
    for (name, value) in &tokens.fonts {
        let _ = writeln!(out, "| `{name}` | {} |", md_cell(value));
    }
    let _ = writeln!(
        out,
        "\n> macOS 上 `system-ui`/`-apple-system` 解析为 SF Pro Text，中文回落到系统 PingFang SC；MagpieRS 不打包字体文件。\n"
    );

    let _ = writeln!(out, "## 4. 圆角（`border-radius`）\n");
    let _ = writeln!(out, "去重 {} 个值。\n", tokens.radii.len());
    let _ = write!(out, "{}", count_block(&tokens.radii));

    let _ = writeln!(out, "\n## 5. 阴影（`box-shadow`）\n");
    let _ = writeln!(out, "去重 {} 个值。\n", tokens.shadows.len());
    let _ = write!(out, "{}", count_block(&tokens.shadows));

    let _ = writeln!(out, "\n## 6. 字号（`font-size`）\n");
    let _ = writeln!(out, "去重 {} 个值。\n", tokens.font_sizes.len());
    let _ = write!(out, "{}", count_block(&tokens.font_sizes));

    let _ = writeln!(out, "\n## 7. 间距\n");
    let _ = writeln!(out, "### gap（去重 {} 个）\n", tokens.spacing.gap.len());
    let _ = write!(out, "{}", count_block(&tokens.spacing.gap));
    let _ = writeln!(
        out,
        "\n### padding（去重 {} 个）\n",
        tokens.spacing.padding.len()
    );
    let _ = write!(out, "{}", count_block(&tokens.spacing.padding));
    let _ = writeln!(
        out,
        "\n### margin（去重 {} 个）\n",
        tokens.spacing.margin.len()
    );
    let _ = write!(out, "{}", count_block(&tokens.spacing.margin));

    let _ = writeln!(out, "\n## 8. 颜色字面量\n");
    let _ = writeln!(
        out,
        "去重 {} 个（十六进制与 rgb/hsl 函数）。\n",
        tokens.color_literals.len()
    );
    let _ = writeln!(out, "<details><summary>展开完整列表</summary>\n");
    let _ = write!(out, "{}", count_block(&tokens.color_literals));
    let _ = writeln!(out, "\n</details>\n");

    let _ = writeln!(out, "## 9. 响应式与动效媒体查询\n");
    let _ = writeln!(out, "```text");
    for query in &tokens.media_queries {
        let _ = writeln!(out, "{query}");
    }
    let _ = writeln!(out, "```\n");

    let _ = writeln!(out, "## 10. SVG 图标清单\n");
    let _ = writeln!(out, "共 {} 个 SVG。\n", tokens.icons.len());
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for icon in &tokens.icons {
        let path = Path::new(&icon.path);
        let dir = path
            .parent()
            .map(|parent| parent.to_string_lossy().replace('\\', "/"))
            .filter(|parent| !parent.is_empty())
            .unwrap_or_else(|| ".".to_string());
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        groups.entry(dir).or_default().push(name);
    }
    for (dir, names) in &groups {
        let _ = writeln!(out, "**{dir}/**（{} 个）\n", names.len());
        let _ = writeln!(out, "```text");
        let _ = writeln!(out, "{}", names.join(", "));
        let _ = writeln!(out, "```\n");
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(path, content).expect("write fixture");
    }

    #[test]
    fn semantic_palettes_match_upstream_hex_values() {
        let light = SemanticPalette::resolve(ThemePreference::System, false, false);
        assert_eq!(light.bg, "#f4f4f6");
        assert_eq!(light.card, "#ffffff");
        assert_eq!(light.card_2, "#f9f9fb");
        assert_eq!(light.accent, "#4f46e5");
        assert_eq!(light.accent_soft, "#eeedfd");
        assert_eq!(light.line, "#e3e3e8");
        assert_eq!(light.fg, "#1c1c21");
        assert_eq!(light.muted, "#68686f");
        assert_eq!(light.green, "#189a58");
        assert_eq!(light.amber, "#b45309");
        assert_eq!(light.red, "#c13232");
        assert_eq!(light.pill, "#f1f1f4");
        assert_eq!(light.sel, "#ecebfb");
        assert_eq!(
            light.series,
            [
                "#2563eb", "#d97706", "#059669", "#db2777", "#0891b2", "#7c3aed", "#64748b"
            ]
        );

        let dark = SemanticPalette::resolve(ThemePreference::System, false, true);
        assert_eq!(dark.bg, "#1a1a1e");
        assert_eq!(dark.card, "#232327");
        assert_eq!(dark.card_2, "#1f1f23");
        assert_eq!(dark.accent, "#a5b4fc");
        assert_eq!(dark.accent_soft, "#2b2c47");
        assert_eq!(dark.line, "#333339");
        assert_eq!(dark.fg, "#ededf1");
        assert_eq!(dark.muted, "#9c9ca6");
        assert_eq!(dark.green, "#6fd99b");
        assert_eq!(dark.amber, "#f2b544");
        assert_eq!(dark.red, "#f28b82");
        assert_eq!(dark.pill, "#2d2d33");
        assert_eq!(dark.sel, "#33345a");
    }

    #[test]
    fn colorblind_palettes_and_preferences_are_exact() {
        let cb_light = SemanticPalette::resolve(ThemePreference::Light, true, true);
        assert_eq!(cb_light.bg, "#f4f4f6");
        assert_eq!(
            cb_light.series,
            [
                "#0072b2", "#e69f00", "#009e73", "#d55e00", "#cc79a7", "#56b4e9", "#64748b"
            ]
        );
        let cb_dark = SemanticPalette::resolve(ThemePreference::Dark, true, false);
        assert_eq!(cb_dark.bg, "#1a1a1e");
        assert_eq!(
            cb_dark.series,
            [
                "#56b4e9", "#fbbf24", "#2dd4bf", "#fb7185", "#e879f9", "#f0e442", "#94a3b8"
            ]
        );
        assert_eq!(
            ThemePreference::parse(Some("light")),
            ThemePreference::Light
        );
        assert_eq!(ThemePreference::parse(Some("dark")), ThemePreference::Dark);
        assert_eq!(
            ThemePreference::parse(Some("unknown")),
            ThemePreference::System
        );
        assert_eq!(ThemePreference::System.resolve(true), ThemeMode::Dark);
        assert_eq!(RADII, [5., 6., 7., 8., 10., 12., 999.]);
        assert_eq!(SPACING, [4., 6., 8., 10., 12., 14., 16.]);
        assert_eq!(FONT_SIZES[0], 10.5);
        assert_eq!(FONT_SIZES[8], 22.0);
        assert!(SYSTEM_FONT_STACK.contains("SF Pro Text"));
        assert!(SYSTEM_FONT_STACK.contains("PingFang SC"));
        assert!(MONO_FONT_STACK.contains("SF Mono"));
        let color = iced_color("#4f46e5").expect("token");
        assert!((color.r - 79.0 / 255.0).abs() < f32::EPSILON);
        assert!((color.g - 70.0 / 255.0).abs() < f32::EPSILON);
        assert!((color.b - 229.0 / 255.0).abs() < f32::EPSILON);
    }

    #[test]
    fn increased_contrast_strengthens_text_without_changing_defaults() {
        let light = SemanticPalette::light();
        assert_eq!(light.with_increased_contrast(false), light);
        let high_light = light.with_increased_contrast(true);
        assert_eq!(high_light.bg, light.bg);
        assert_eq!(high_light.fg, "#000000");
        assert_ne!(high_light.line, light.line);
        let high_dark = SemanticPalette::dark().with_increased_contrast(true);
        assert_eq!(high_dark.bg, SemanticPalette::dark().bg);
        assert_eq!(high_dark.fg, "#ffffff");
    }

    #[test]
    fn parses_light_dark_tokens_and_metrics() {
        let dir = tempfile::tempdir().expect("tempdir");
        let assets = dir.path();
        write(
            &assets.join("app.css"),
            r#"
:root {
  --bg: #f4f4f6;
  --accent: #4f46e5;
  --font: -apple-system, "SF Pro Text", sans-serif;
  border-radius: 8px;
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]) {
    --bg: #1a1a1e;
    --accent: #a5b4fc;
  }
}
:root[data-theme="dark"] {
  --bg: #1a1a1e;
  --accent: #a5b4fc;
}
.card {
  border-radius: 8px;
  box-shadow: 0 1px 2px rgba(0, 0, 0, .1);
  font-size: 12px;
  gap: 6px;
  padding: 0 8px;
  margin-top: 4px;
  color: #FF00AA;
}
@media (max-width: 600px) {
  .card { padding: 4px; }
}
"#,
        );
        write(
            &assets.join("icons/logo.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"></svg>"#,
        );
        write(&assets.join("app.js"), "console.log('ok');\n");

        let tokens = extract_design_tokens(assets).expect("extract");
        assert_eq!(
            tokens.light.variables.get("--bg").map(String::as_str),
            Some("#f4f4f6")
        );
        assert_eq!(
            tokens.dark.variables.get("--bg").map(String::as_str),
            Some("#1a1a1e")
        );
        assert_eq!(
            tokens.light.variables.get("--accent").map(String::as_str),
            Some("#4f46e5")
        );
        assert_eq!(
            tokens.dark.variables.get("--accent").map(String::as_str),
            Some("#a5b4fc")
        );
        assert_eq!(tokens.radii.get("8px"), Some(&2));
        assert!(tokens.shadows.contains_key("0 1px 2px rgba(0, 0, 0, .1)"));
        assert_eq!(tokens.font_sizes.get("12px"), Some(&1));
        assert_eq!(tokens.spacing.gap.get("6px"), Some(&1));
        assert_eq!(tokens.spacing.padding.get("0 8px"), Some(&1));
        assert_eq!(tokens.spacing.margin.get("4px"), Some(&1));
        assert_eq!(tokens.color_literals.get("#ff00aa"), Some(&1));
        assert!(tokens.fonts.contains_key("--font"));
        assert!(
            tokens
                .media_queries
                .iter()
                .any(|q| q.contains("prefers-color-scheme: dark"))
        );
        assert!(
            tokens
                .media_queries
                .iter()
                .any(|q| q.contains("max-width: 600px"))
        );
        assert_eq!(tokens.icons.len(), 1);
        assert_eq!(tokens.icons[0].path, "icons/logo.svg");
        assert_eq!(tokens.assets.total_files, 3);
        assert_eq!(tokens.assets.css_files, 1);
        assert_eq!(tokens.assets.js_files, 1);
        assert_eq!(tokens.assets.svg_files, 1);

        let markdown = render_markdown(&tokens, "assets");
        assert!(markdown.contains("| `--bg` | #f4f4f6 | #1a1a1e |"));
        assert!(markdown.contains("icons/logo.svg") || markdown.contains("logo.svg"));
    }

    #[test]
    fn missing_stylesheets_is_an_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let error = extract_design_tokens(dir.path()).expect_err("no css");
        assert!(matches!(error, ParseError::NoStylesheets(_)));
    }

    #[test]
    fn real_assets_snapshot_matches_upstream_baseline() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../internal/gui/assets");
        let tokens = extract_design_tokens(&assets).expect("extract upstream assets");

        assert_eq!(
            tokens.light.variables.get("--bg").map(String::as_str),
            Some("#f4f4f6")
        );
        assert_eq!(
            tokens.dark.variables.get("--bg").map(String::as_str),
            Some("#1a1a1e")
        );
        assert_eq!(
            tokens.light.variables.get("--accent").map(String::as_str),
            Some("#4f46e5")
        );
        assert_eq!(
            tokens.dark.variables.get("--accent").map(String::as_str),
            Some("#a5b4fc")
        );
        assert_eq!(
            tokens.light.variables.get("--fg").map(String::as_str),
            Some("#1c1c21")
        );
        assert_eq!(
            tokens.dark.variables.get("--fg").map(String::as_str),
            Some("#ededf1")
        );
        assert_eq!(tokens.light.variables.len(), 78);
        assert_eq!(tokens.dark.variables.len(), 46);

        assert_eq!(tokens.assets.total_files, 533);
        assert_eq!(tokens.assets.css_files, 12);
        assert_eq!(tokens.assets.js_files, 267);
        assert_eq!(tokens.assets.svg_files, 216);
        assert_eq!(tokens.icons.len(), 216);

        assert!(tokens.radii.contains_key("7px"));
        assert!(tokens.shadows.contains_key("var(--shadow)"));
        assert!(tokens.font_sizes.contains_key("12px"));
        assert!(tokens.spacing.gap.contains_key("8px"));
        assert!(
            tokens
                .fonts
                .get("--font")
                .is_some_and(|value| value.contains("SF Pro Text"))
        );
        assert!(
            tokens
                .media_queries
                .iter()
                .any(|query| query.contains("prefers-color-scheme: dark"))
        );
    }
}
