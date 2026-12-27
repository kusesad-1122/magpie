//! Lazy SVG loader with a bounded LRU cache.
//!
//! The 216 upstream SVGs are embedded as compressed bytes, but no image is
//! decoded at startup. A view asks for only the icons it paints; the cache
//! keeps at most [`DEFAULT_ICON_CACHE_CAPACITY`] handles and drops every
//! decode when the desktop window closes.

use std::collections::BTreeMap;

use iced::widget::svg::Handle;
use rust_embed::RustEmbed;

/// Maximum decoded SVG handles retained by one open window.
pub const DEFAULT_ICON_CACHE_CAPACITY: usize = 32;

#[derive(RustEmbed)]
#[folder = "../../../internal/gui/assets/icons/"]
struct EmbeddedIcons;

/// Navigation/chrome icons extracted verbatim from `index.html`
/// (`#bird`, the 12 `nav-ic` glyphs, the settings gear, sync and sidebar toggle).
#[derive(RustEmbed)]
#[folder = "assets/nav/"]
struct NavIcons;

/// Strip solid `fill` attributes from the named element inside an SVG asset
/// so the glyph renders as a stroked outline (or inherits its parent's fill).
/// Only the first element carrying `id="<element_id>"` / `id='<element_id>'`
/// is touched; when the id is absent the SVG is returned unchanged.
pub fn clear_svg_fill(svg: &str, element_id: &str) -> String {
    let escaped = regex::escape(element_id);
    let tag_pattern = format!(r#"<[^>]*\bid\s*=\s*["']{escaped}["'][^>]*>"#);
    let Ok(tag_re) = regex::Regex::new(&tag_pattern) else {
        return svg.to_string();
    };
    let Some(found) = tag_re.find(svg) else {
        return svg.to_string();
    };
    let tag = found.as_str();
    let Ok(attr_re) = regex::Regex::new(r#"\s+fill\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)"#) else {
        return svg.to_string();
    };
    let cleaned_tag = attr_re.replace_all(tag, "").into_owned();
    let mut out = String::with_capacity(svg.len());
    out.push_str(&svg[..found.start()]);
    out.push_str(&cleaned_tag);
    out.push_str(&svg[found.end()..]);
    out
}

/// Number of SVG assets available without loading or decoding them.
pub fn available_icon_count() -> usize {
    EmbeddedIcons::iter()
        .filter(|path| path.ends_with(".svg"))
        .count()
}

struct CachedIcon {
    handle: Handle,
    bytes: usize,
    last_used: u64,
}

/// Bounded on-demand cache of SVG handles.
pub struct IconCache {
    capacity: usize,
    clock: u64,
    entries: BTreeMap<String, CachedIcon>,
    loads: usize,
    evictions: usize,
    clears: usize,
}

impl IconCache {
    /// Create an empty cache. Zero is clamped to one entry.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            clock: 0,
            entries: BTreeMap::new(),
            loads: 0,
            evictions: 0,
            clears: 0,
        }
    }

    /// Cache capacity.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Current number of cached handles.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the cache is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Total number of actual embedded-byte loads.
    pub fn loads(&self) -> usize {
        self.loads
    }

    /// Total number of LRU evictions.
    pub fn evictions(&self) -> usize {
        self.evictions
    }

    /// Total explicit clears.
    pub fn clears(&self) -> usize {
        self.clears
    }

    /// Whether an icon is currently decoded.
    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    /// Borrow a cached handle without changing recency (used by `view`).
    pub fn peek(&self, name: &str) -> Option<Handle> {
        self.entries.get(name).map(|entry| entry.handle.clone())
    }

    /// Borrow a cached navigation/chrome icon without changing recency.
    pub fn peek_nav(&self, name: &str) -> Option<Handle> {
        self.entries
            .get(&format!("nav/{name}.svg"))
            .map(|entry| entry.handle.clone())
    }

    /// Load a navigation/chrome icon lazily by short name (`agents`, `bird`,
    /// `gear`, `sync`, `toggle`, ...). Shares the bounded LRU cache with brand
    /// icons under a `nav/` key prefix; unsafe names are rejected.
    pub fn get_nav(&mut self, name: &str) -> Option<Handle> {
        let key = format!("nav/{name}.svg");
        if let Some(handle) = self.touch(&key) {
            return Some(handle);
        }
        if name.is_empty()
            || !name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
        {
            return None;
        }
        let asset = NavIcons::get(&format!("{name}.svg"))?;
        let mut bytes = asset.data.into_owned();
        if name == "toggle" {
            let source = String::from_utf8_lossy(&bytes).into_owned();
            // Upstream CSS paints `.st-pane` with currentColor at 32% opacity;
            // tiny-skia needs those as explicit attributes, and any solid fill
            // copied from the asset is stripped first.
            let cleaned = clear_svg_fill(&source, "st-pane");
            let styled = cleaned.replacen(
                "id=\"st-pane\"",
                "id=\"st-pane\" fill=\"currentColor\" fill-opacity=\"0.32\"",
                1,
            );
            bytes = styled.into_bytes();
        }
        let byte_len = bytes.len();
        if self.entries.len() >= self.capacity {
            let victim = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| key.clone())?;
            self.entries.remove(&victim);
            self.evictions += 1;
        }
        self.clock = self.clock.wrapping_add(1);
        let handle = Handle::from_memory(bytes);
        self.entries.insert(
            key,
            CachedIcon {
                handle: handle.clone(),
                bytes: byte_len,
                last_used: self.clock,
            },
        );
        self.loads += 1;
        Some(handle)
    }

    /// Return an existing handle and mark it most-recently-used.
    pub fn touch(&mut self, name: &str) -> Option<Handle> {
        self.clock = self.clock.wrapping_add(1);
        let entry = self.entries.get_mut(name)?;
        entry.last_used = self.clock;
        Some(entry.handle.clone())
    }

    /// Load an icon lazily, returning `None` for unknown or unsafe names.
    pub fn get(&mut self, name: &str) -> Option<Handle> {
        if let Some(handle) = self.touch(name) {
            return Some(handle);
        }
        if name.is_empty() || name.contains('/') || name.contains('\\') || !name.ends_with(".svg") {
            return None;
        }
        let asset = EmbeddedIcons::get(name)?;
        let bytes = asset.data.into_owned();
        let byte_len = bytes.len();
        if self.entries.len() >= self.capacity {
            let victim = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| key.clone())?;
            self.entries.remove(&victim);
            self.evictions += 1;
        }
        self.clock = self.clock.wrapping_add(1);
        let handle = Handle::from_memory(bytes);
        self.entries.insert(
            name.to_string(),
            CachedIcon {
                handle: handle.clone(),
                bytes: byte_len,
                last_used: self.clock,
            },
        );
        self.loads += 1;
        Some(handle)
    }

    /// Load several icons while painting the current page.
    pub fn get_many<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) {
        for name in names {
            let _ = self.get(name);
        }
    }

    /// Total embedded SVG bytes currently held by cache entries.
    pub fn cached_bytes(&self) -> usize {
        self.entries.values().map(|entry| entry.bytes).sum()
    }

    /// Drop every decoded handle and raw SVG buffer.
    pub fn clear(&mut self) {
        if !self.entries.is_empty() {
            self.clears += 1;
        }
        self.entries.clear();
    }
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new(DEFAULT_ICON_CACHE_CAPACITY)
    }
}

impl Drop for IconCache {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_all_upstream_icons_without_loading_them() {
        assert_eq!(available_icon_count(), 216);
        let cache = IconCache::default();
        assert!(cache.is_empty());
        assert_eq!(cache.loads(), 0);
        assert_eq!(cache.cached_bytes(), 0);
    }

    #[test]
    fn clear_svg_fill_strips_only_the_named_element() {
        let source =
            r##"<svg><rect id="pane" fill="#000" x="1"/><circle fill="#111" r="2"/></svg>"##;
        let cleaned = clear_svg_fill(source, "pane");
        assert!(cleaned.contains(r##"<rect id="pane" x="1"/>"##));
        assert!(cleaned.contains(r##"<circle fill="#111" r="2"/>"##));
        assert_eq!(clear_svg_fill(source, "missing"), source);
    }

    #[test]
    fn loads_on_demand_and_evicts_least_recently_used() {
        let mut cache = IconCache::new(2);
        assert!(cache.get("openai.svg").is_some());
        assert!(cache.get("anthropic.svg").is_some());
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.loads(), 2);

        assert!(cache.get("openai.svg").is_some());
        assert_eq!(cache.loads(), 2, "cache hit must not reload bytes");
        assert!(cache.get("deepseek-color.svg").is_some());
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.loads(), 3);
        assert_eq!(cache.evictions(), 1);
        assert!(cache.contains("openai.svg"));
        assert!(!cache.contains("anthropic.svg"));
        assert!(cache.cached_bytes() > 0);
    }

    #[test]
    fn rejects_traversal_and_clears_every_handle() {
        let mut cache = IconCache::new(8);
        assert!(cache.get("../app.js").is_none());
        assert!(cache.get("missing.svg").is_none());
        cache.get_many(["openai.svg", "anthropic.svg", "magpie.svg"]);
        assert_eq!(cache.len(), 3);
        cache.clear();
        assert!(cache.is_empty());
        assert_eq!(cache.cached_bytes(), 0);
        assert_eq!(cache.clears(), 1);
    }
}
