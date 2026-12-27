//! Official online catalogs rendered by the desktop UI: plugin market,
//! partner/provider presets, models.dev model index and the bundled library
//! market files. Fetching happens on a background task through
//! [`magpie_core::catalog::CatalogClient`]; parsing is typed and compact so a
//! 13 MiB plugin index never becomes a giant JSON tree in GUI memory.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

use iced::widget::svg;
use magpie_core::catalog::{
    CatalogClient, DEFAULT_CATALOG_TTL, MODELS_DEV_URL, NPM_DOWNLOADS, PARTNERS_URL,
    PLUGINS_TAGGED_SOURCES, fetch_npm_advisories, npm_package_url, plugin_readme_urls,
};
use magpie_core::resolve_cache_dir;
use serde::Deserialize;
use serde_json::Value;

/// One official plugin-market card.
#[derive(Clone)]
pub struct MarketPlugin {
    /// Display name.
    pub name: String,
    /// npm package name.
    pub package: String,
    /// Short description.
    pub description: String,
    /// Repository owner / author.
    pub owner: String,
    /// GitHub repository (`owner/repo`).
    pub repo: String,
    /// Project URL.
    pub url: String,
    /// Published version.
    pub version: String,
    /// GitHub stars (used as the popularity signal).
    pub stars: u64,
    /// Optional npm weekly downloads when the payload provides them.
    pub downloads: u64,
    /// Last push timestamp.
    pub pushed: String,
    /// License identifier.
    pub license: String,
    /// Upstream plugin kind (`middleware`, `agent`, `page`, ...).
    pub kind: String,
    /// Whether the plugin exposes tools.
    pub tool_kind: bool,
    /// `npm` / `GitHub` / `本地`.
    pub source: &'static str,
    /// Decoded inline SVG icon when present and small enough.
    pub icon: Option<svg::Handle>,
    /// Remote https icon URL fetched lazily through the official icon proxy.
    pub remote_icon_url: Option<String>,
}

impl fmt::Debug for MarketPlugin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MarketPlugin")
            .field("name", &self.name)
            .field("package", &self.package)
            .field("stars", &self.stars)
            .field("has_icon", &self.icon.is_some())
            .finish()
    }
}

impl MarketPlugin {
    /// Whether the card should show a trust warning (no license or repo).
    pub fn needs_trust_warning(&self) -> bool {
        self.license.is_empty() || self.repo.is_empty()
    }

    /// Badge labels shown under the description.
    pub fn tags(&self) -> Vec<String> {
        let mut tags = Vec::new();
        if !self.kind.is_empty() {
            tags.push(self.kind.clone());
        } else if self.tool_kind {
            tags.push("工具".to_string());
        }
        if !self.license.is_empty() {
            tags.push(self.license.clone());
        }
        if self.stars > 0 {
            tags.push(format!("★ {}", compact_count(self.stars)));
        }
        if self.downloads > 0 {
            tags.push(format!("下载 {}", compact_count(self.downloads)));
        }
        tags
    }
}

/// Compact count formatting for card metadata (`12.3k`).
pub fn compact_count(value: u64) -> String {
    if value >= 1_000_000 {
        format!("{:.1}M", value as f64 / 1_000_000.0)
    } else if value >= 1_000 {
        format!("{:.1}k", value as f64 / 1_000.0)
    } else {
        value.to_string()
    }
}

#[derive(Deserialize)]
struct RawPlugin {
    #[serde(default)]
    name: String,
    #[serde(default)]
    spec: String,
    #[serde(default)]
    package: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    summary: Value,
    #[serde(default)]
    owner: String,
    #[serde(default)]
    repo: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    license: String,
    #[serde(default)]
    stars: u64,
    #[serde(default)]
    pushed: String,
    #[serde(default)]
    kind: String,
    #[serde(default, rename = "toolKind")]
    tool_kind: Value,
    #[serde(default)]
    downloads: Option<u64>,
    #[serde(default)]
    icon: Option<String>,
}

#[derive(Deserialize)]
struct RawPluginPayload {
    #[serde(default)]
    plugins: Vec<RawPlugin>,
}

fn localized_text(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return text.trim().to_string();
    }
    if let Some(object) = value.as_object() {
        for key in ["zh", "zh-CN", "zh-TW", "en"] {
            if let Some(text) = object.get(key).and_then(Value::as_str)
                && !text.trim().is_empty()
            {
                return text.trim().to_string();
            }
        }
        for text in object.values().filter_map(Value::as_str) {
            if !text.trim().is_empty() {
                return text.trim().to_string();
            }
        }
    }
    String::new()
}

impl RawPlugin {
    fn into_market(self) -> Option<MarketPlugin> {
        let package = self.package.trim().to_string();
        let repo = self.repo.trim().to_string();
        let spec = self.spec.trim().to_string();
        let name = if !self.name.trim().is_empty() {
            self.name.trim().to_string()
        } else if !package.is_empty() {
            package.clone()
        } else if !spec.is_empty() {
            spec.clone()
        } else {
            return None;
        };
        let description = if !self.description.trim().is_empty() {
            self.description.trim().to_string()
        } else {
            localized_text(&self.summary)
        };
        let source = if !package.is_empty() {
            "npm"
        } else if !repo.is_empty() || spec.starts_with("github:") {
            "GitHub"
        } else {
            "本地"
        };
        let tool_kind = match self.tool_kind {
            Value::Bool(value) => value,
            Value::String(value) => !value.is_empty(),
            _ => false,
        };
        let remote_icon_url = self
            .icon
            .as_deref()
            .map(str::trim)
            .filter(|uri| uri.starts_with("https://"))
            .map(str::to_string);
        let icon = if remote_icon_url.is_some() {
            None
        } else {
            self.icon.as_deref().and_then(decode_icon)
        };
        Some(MarketPlugin {
            name,
            package,
            description,
            owner: self.owner.trim().to_string(),
            repo,
            url: self.url.trim().to_string(),
            version: self.version.trim().to_string(),
            stars: self.stars,
            downloads: self.downloads.unwrap_or(0),
            pushed: self.pushed.trim().to_string(),
            license: self.license.trim().to_string(),
            kind: self.kind.trim().to_string(),
            tool_kind,
            source,
            icon,
            remote_icon_url,
        })
    }
}

fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u8;
    for byte in input.bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'=' {
            break;
        }
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

fn percent_decode(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16)?;
            let low = (bytes[index + 2] as char).to_digit(16)?;
            out.push((high * 16 + low) as u8);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    Some(out)
}

fn svg_handle_if_valid(bytes: Vec<u8>) -> Option<svg::Handle> {
    if bytes.is_empty() || bytes.len() > 16_384 {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    if text.contains("<svg") || text.contains("<?xml") {
        Some(svg::Handle::from_memory(bytes))
    } else {
        None
    }
}

fn decode_icon(uri: &str) -> Option<svg::Handle> {
    let uri = uri.trim();
    if let Some(rest) = uri.strip_prefix("data:image/svg+xml;base64,") {
        if rest.len() > 24_000 {
            return None;
        }
        return svg_handle_if_valid(base64_decode(rest)?);
    }
    if let Some(rest) = uri.strip_prefix("data:image/svg+xml;utf8,") {
        if rest.len() > 12_000 {
            return None;
        }
        return svg_handle_if_valid(rest.as_bytes().to_vec());
    }
    if let Some(rest) = uri.strip_prefix("data:image/svg+xml,") {
        if rest.len() > 12_000 {
            return None;
        }
        return svg_handle_if_valid(percent_decode(rest)?);
    }
    None
}

/// Official partner / provider preset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartnerPreset {
    /// Stable preset id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// OpenAI-compatible chat URL.
    pub chat: String,
    /// Anthropic-compatible URL.
    pub anthropic: String,
    /// OpenAI Responses URL when provided.
    pub responses: String,
    /// API key page.
    pub keys_url: String,
    /// Website.
    pub website: String,
    /// Icon URL (proxied through `usemagpie.ai/api/icon` when loaded).
    pub icon_url: String,
    /// Localized note.
    pub notes: String,
    /// `official`, `builtin` or `plugin`.
    pub origin: &'static str,
}

fn json_string(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn partner_notes(value: &Value) -> String {
    let Some(notes) = value.get("notes") else {
        return String::new();
    };
    for key in ["zh", "zh-CN", "zh-TW", "en"] {
        if let Some(text) = notes.get(key).and_then(Value::as_str)
            && !text.trim().is_empty()
        {
            return text.trim().to_string();
        }
    }
    notes.as_str().unwrap_or_default().trim().to_string()
}

fn parse_partner_entry(value: &Value) -> Vec<PartnerPreset> {
    let id = json_string(value, "id");
    let name = json_string(value, "name");
    if id.is_empty() && name.is_empty() {
        return Vec::new();
    }
    let icon_url = json_string(value, "iconUrl");
    let notes = partner_notes(value);
    let keys_url = json_string(value, "keysUrl");
    let website = json_string(value, "website");
    let mut out = Vec::new();
    if let Some(regions) = value.get("regions").and_then(Value::as_array) {
        for region in regions {
            let chat = json_string(region, "chat");
            let anthropic = json_string(region, "anthropic");
            let responses = json_string(region, "responses");
            if chat.is_empty() && anthropic.is_empty() && responses.is_empty() {
                continue;
            }
            let region_name = json_string(region, "name");
            let region_id = json_string(region, "id");
            out.push(PartnerPreset {
                id: if region_id.is_empty() {
                    id.clone()
                } else {
                    format!("{id}-{region_id}")
                },
                name: if region_name.is_empty() {
                    name.clone()
                } else {
                    format!("{name} · {region_name}")
                },
                chat,
                anthropic,
                responses,
                keys_url: json_string(region, "keysUrl").if_empty(&keys_url),
                website: json_string(region, "website").if_empty(&website),
                icon_url: icon_url.clone(),
                notes: notes.clone(),
                origin: "official",
            });
        }
    }
    let chat = json_string(value, "chat");
    let anthropic = json_string(value, "anthropic");
    let responses = json_string(value, "responses");
    if out.is_empty() && (!chat.is_empty() || !anthropic.is_empty() || !responses.is_empty()) {
        out.push(PartnerPreset {
            id: id.clone(),
            name: name.clone(),
            chat,
            anthropic,
            responses,
            keys_url,
            website,
            icon_url,
            notes,
            origin: "official",
        });
    }
    out
}

trait IfEmpty {
    fn if_empty(self, fallback: &str) -> String;
}

impl IfEmpty for String {
    fn if_empty(self, fallback: &str) -> String {
        if self.is_empty() {
            fallback.to_string()
        } else {
            self
        }
    }
}

fn preset(id: &str, name: &str, chat: &str, anthropic: &str, notes: &str) -> PartnerPreset {
    PartnerPreset {
        id: id.to_string(),
        name: name.to_string(),
        chat: chat.to_string(),
        anthropic: anthropic.to_string(),
        responses: String::new(),
        keys_url: String::new(),
        website: String::new(),
        icon_url: String::new(),
        notes: notes.to_string(),
        origin: "builtin",
    }
}

/// Built-in provider presets (used offline and merged with official partners).
pub fn builtin_presets() -> Vec<PartnerPreset> {
    vec![
        preset(
            "openai",
            "OpenAI",
            "https://api.openai.com/v1",
            "",
            "官方 OpenAI API",
        ),
        preset(
            "anthropic",
            "Anthropic",
            "",
            "https://api.anthropic.com/v1",
            "Claude 官方 API",
        ),
        preset(
            "deepseek",
            "DeepSeek",
            "https://api.deepseek.com/v1",
            "",
            "DeepSeek 官方 API",
        ),
        preset(
            "gemini",
            "Gemini",
            "https://generativelanguage.googleapis.com/v1beta/openai",
            "",
            "Google Gemini 兼容 API",
        ),
        preset(
            "kimi",
            "Kimi",
            "https://api.moonshot.cn/v1",
            "",
            "Moonshot Kimi API",
        ),
        preset(
            "qwen",
            "Qwen",
            "https://dashscope.aliyuncs.com/compatible-mode/v1",
            "",
            "阿里云百炼 Qwen",
        ),
        preset(
            "glm",
            "GLM",
            "https://open.bigmodel.cn/api/paas/v4",
            "",
            "智谱 GLM",
        ),
        preset(
            "ollama",
            "Ollama",
            "http://127.0.0.1:11434/v1",
            "",
            "本机 Ollama",
        ),
        preset(
            "lmstudio",
            "LM Studio",
            "http://127.0.0.1:1234/v1",
            "",
            "本机 LM Studio",
        ),
    ]
}

fn merge_partners(official: Vec<PartnerPreset>) -> Vec<PartnerPreset> {
    let mut seen = BTreeSet::new();
    let mut merged = Vec::new();
    for preset in official.into_iter().chain(builtin_presets()) {
        if preset.id.is_empty() || !seen.insert(preset.id.clone()) {
            continue;
        }
        merged.push(preset);
    }
    merged
}

/// Compact models.dev provider/model index.
#[derive(Clone, Debug, Default)]
pub struct ModelsCatalog {
    /// Providers in catalog order.
    pub providers: Vec<ModelProviderEntry>,
}

/// One provider entry from models.dev.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelProviderEntry {
    /// Provider id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Model ids advertised by the provider.
    pub models: Vec<String>,
}

impl ModelsCatalog {
    /// Total model count across providers.
    pub fn model_count(&self) -> usize {
        self.providers
            .iter()
            .map(|provider| provider.models.len())
            .sum()
    }

    /// Look up model ids for a provider id or display name (fuzzy, lowercase).
    pub fn models_for(&self, id_or_name: &str) -> Vec<String> {
        let query = id_or_name.trim().to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        for provider in &self.providers {
            let id = provider.id.to_lowercase();
            let name = provider.name.to_lowercase();
            if id == query || name == query || name.starts_with(&query) || id.starts_with(&query) {
                return provider.models.clone();
            }
        }
        for provider in &self.providers {
            let id = provider.id.to_lowercase();
            let name = provider.name.to_lowercase();
            if name.contains(&query) || query.contains(&name) || query.contains(&id) {
                return provider.models.clone();
            }
        }
        let tokens: Vec<String> = query
            .split(|character: char| !character.is_ascii_alphanumeric())
            .filter(|token| token.len() >= 2)
            .map(str::to_string)
            .collect();
        for provider in &self.providers {
            let id = provider.id.to_lowercase();
            let name = provider.name.to_lowercase();
            if tokens
                .iter()
                .any(|token| token == &id || token == &name || id.contains(token.as_str()))
            {
                return provider.models.clone();
            }
        }
        Vec::new()
    }
}

#[derive(Deserialize)]
struct RawModelProvider {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    models: BTreeMap<String, RawModel>,
}

#[derive(Deserialize)]
struct RawModel {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

fn parse_models_json(bytes: &[u8]) -> Result<ModelsCatalog, String> {
    let raw: BTreeMap<String, RawModelProvider> =
        serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let mut providers = Vec::with_capacity(raw.len());
    for (key, provider) in raw {
        let mut models = Vec::with_capacity(provider.models.len());
        for (model_key, model) in provider.models {
            let id = model
                .id
                .filter(|value| !value.trim().is_empty())
                .unwrap_or(model_key);
            let _ = model.name;
            models.push(id);
        }
        providers.push(ModelProviderEntry {
            id: provider.id.unwrap_or_else(|| key.clone()),
            name: provider.name.unwrap_or(key),
            models,
        });
    }
    Ok(ModelsCatalog { providers })
}

fn bundled_models_catalog() -> Result<ModelsCatalog, String> {
    const BUNDLED: &[u8] = include_bytes!("../../../../internal/catalog/bundled/api.json.gz");
    let mut decoder = flate2::read::GzDecoder::new(BUNDLED);
    let mut json = Vec::new();
    decoder
        .read_to_end(&mut json)
        .map_err(|error| error.to_string())?;
    parse_models_json(&json)
}

/// One entry from the bundled library market files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarketEntry {
    /// Display title.
    pub title: String,
    /// Description / subtitle.
    pub description: String,
    /// Author / publisher.
    pub author: String,
    /// Category / kind.
    pub category: String,
    /// Project URL.
    pub url: String,
    /// Downloads / installs when present.
    pub downloads: u64,
    /// Official marker.
    pub official: bool,
}

/// Bundled MCP servers / Skills / Claude plugins / Pi plugins market.
#[derive(Clone, Debug, Default)]
pub struct LibraryMarket {
    /// MCP servers (`market_servers.json`).
    pub servers: Vec<MarketEntry>,
    /// Skills (`market_skills.json`).
    pub skills: Vec<MarketEntry>,
    /// Claude plugins (`market_claude.json`).
    pub claude: Vec<MarketEntry>,
    /// Pi plugins (`market_pi.json`).
    pub pi: Vec<MarketEntry>,
}

#[derive(Deserialize)]
struct RawServer {
    #[serde(default)]
    name: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default, rename = "websiteUrl")]
    website_url: String,
    #[serde(default)]
    repository: Option<RawRepository>,
}

#[derive(Deserialize)]
struct RawRepository {
    #[serde(default)]
    url: String,
}

#[derive(Deserialize)]
struct RawSkill {
    #[serde(default)]
    source: String,
    #[serde(default, rename = "skillId")]
    skill_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    installs: u64,
    #[serde(default, rename = "isOfficial")]
    is_official: bool,
}

#[derive(Deserialize)]
struct RawPiPlugin {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    publisher: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    homepage: String,
    #[serde(default)]
    repository: String,
}

#[derive(Deserialize)]
struct RawClaudePayload {
    #[serde(default)]
    plugins: Vec<RawClaudePlugin>,
}

#[derive(Deserialize)]
struct RawClaudePlugin {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: Option<RawClaudeAuthor>,
    #[serde(default)]
    category: String,
    #[serde(default)]
    homepage: String,
    #[serde(default)]
    source: Value,
}

#[derive(Deserialize)]
struct RawClaudeAuthor {
    #[serde(default)]
    name: String,
}

fn embedded_library_market() -> LibraryMarket {
    let servers = serde_json::from_str::<Vec<RawServer>>(include_str!(
        "../../../../internal/library/market_servers.json"
    ))
    .unwrap_or_default()
    .into_iter()
    .map(|server| {
        let repo_url = server
            .repository
            .map(|repository| repository.url)
            .unwrap_or_default();
        let author = repo_url
            .trim_end_matches('/')
            .split('/')
            .nth(3)
            .unwrap_or_default()
            .to_string();
        MarketEntry {
            title: if server.title.is_empty() {
                server.name.clone()
            } else {
                server.title
            },
            description: server.description,
            author,
            category: "MCP 服务器".to_string(),
            url: if server.website_url.is_empty() {
                repo_url
            } else {
                server.website_url
            },
            downloads: 0,
            official: false,
        }
    })
    .collect();

    let skills = serde_json::from_str::<Vec<RawSkill>>(include_str!(
        "../../../../internal/library/market_skills.json"
    ))
    .unwrap_or_default()
    .into_iter()
    .map(|skill| MarketEntry {
        title: if skill.name.is_empty() {
            skill.skill_id
        } else {
            skill.name
        },
        description: format!("来自 {}", skill.source),
        author: skill.source,
        category: "技能".to_string(),
        url: String::new(),
        downloads: skill.installs,
        official: skill.is_official,
    })
    .collect();

    let claude = serde_json::from_str::<RawClaudePayload>(include_str!(
        "../../../../internal/library/market_claude.json"
    ))
    .map(|payload| payload.plugins)
    .unwrap_or_default()
    .into_iter()
    .map(|plugin| {
        let author = plugin.author.map(|author| author.name).unwrap_or_default();
        MarketEntry {
            title: plugin.name,
            description: plugin.description,
            author,
            category: if plugin.category.is_empty() {
                "Claude 插件".to_string()
            } else {
                plugin.category
            },
            url: if plugin.homepage.is_empty() {
                plugin.source.as_str().unwrap_or_default().to_string()
            } else {
                plugin.homepage
            },
            downloads: 0,
            official: false,
        }
    })
    .collect();

    let pi = serde_json::from_str::<Vec<RawPiPlugin>>(include_str!(
        "../../../../internal/library/market_pi.json"
    ))
    .unwrap_or_default()
    .into_iter()
    .map(|plugin| MarketEntry {
        title: plugin.name,
        description: plugin.description,
        author: plugin.publisher,
        category: "Pi 插件".to_string(),
        url: if plugin.homepage.is_empty() {
            plugin.repository
        } else {
            plugin.homepage
        },
        downloads: plugin.downloads,
        official: false,
    })
    .collect();

    LibraryMarket {
        servers,
        skills,
        claude,
        pi,
    }
}

/// Asynchronously fetched plugin README / npm metadata / advisories.
#[derive(Clone, Debug, Default)]
pub struct PluginExtras {
    /// Whether the fetch is still running.
    pub loading: bool,
    /// Official README text (bounded to 12k chars).
    pub readme: String,
    /// Final README source URL.
    pub readme_source: String,
    /// npm last-week downloads when available.
    pub downloads: Option<u64>,
    /// npm `dist-tags.latest` when available.
    pub npm_version: Option<String>,
    /// Number of npm security advisories for the installed version.
    pub advisories: usize,
    /// First advisory summary (`severity: title`).
    pub advisory_text: String,
    /// Non-fatal fetch warning.
    pub error: Option<String>,
}

/// One successful plugin-catalog load.
#[derive(Clone, Debug)]
pub struct PluginFetch {
    /// Compact plugin cards.
    pub items: Vec<MarketPlugin>,
    /// Final source URL.
    pub source: String,
    /// Whether the data came from cache.
    pub from_cache: bool,
}

/// Complete background catalog load result.
#[derive(Clone, Debug)]
pub struct CatalogLoadResult {
    /// Plugin market result.
    pub plugins: Result<PluginFetch, String>,
    /// Official partners merged with built-in presets.
    pub partners: Vec<PartnerPreset>,
    /// Partner fetch warning, if any.
    pub partners_error: Option<String>,
    /// models.dev index (or bundled fallback).
    pub models: ModelsCatalog,
    /// Whether models came from the bundled fallback.
    pub models_bundled: bool,
    /// Models fetch warning, if any.
    pub models_error: Option<String>,
    /// Bundled library market entries.
    pub library: LibraryMarket,
}

/// GUI-owned catalog state.
#[derive(Clone)]
pub struct CatalogState {
    /// Whether a load has finished at least once.
    pub loaded: bool,
    /// Whether a load is currently in flight.
    pub loading: bool,
    /// Official plugin cards.
    pub plugins: Vec<MarketPlugin>,
    /// Source URL of the loaded plugin catalog.
    pub plugins_source: String,
    /// Whether plugin cards came from cache.
    pub plugins_from_cache: bool,
    /// Plugin fetch error (when no cache exists).
    pub plugins_error: Option<String>,
    /// Partner/provider presets.
    pub partners: Vec<PartnerPreset>,
    /// models.dev index.
    pub models: ModelsCatalog,
    /// Whether models are the bundled fallback.
    pub models_bundled: bool,
    /// Bundled library market.
    pub library: LibraryMarket,
    /// Last error summary for the catalogs bar.
    pub warning: Option<String>,
    /// Lazily fetched remote icons keyed by their proxied source URL.
    pub remote_icons: BTreeMap<String, Vec<u8>>,
    /// On-demand plugin README / npm metadata keyed by plugin name.
    pub plugin_extras: BTreeMap<String, PluginExtras>,
}

impl Default for CatalogState {
    fn default() -> Self {
        // Seed the UI with offline built-ins so the Add Provider sheet and
        // models.dev completions render before any network fetch finishes.
        Self {
            loaded: false,
            loading: false,
            plugins: Vec::new(),
            plugins_source: String::new(),
            plugins_from_cache: false,
            plugins_error: None,
            partners: builtin_presets(),
            models: bundled_models_catalog().unwrap_or_default(),
            models_bundled: true,
            library: embedded_library_market(),
            warning: None,
            remote_icons: BTreeMap::new(),
            plugin_extras: BTreeMap::new(),
        }
    }
}

impl CatalogState {
    /// Apply a completed background load.
    pub fn apply(&mut self, result: CatalogLoadResult) {
        self.loading = false;
        self.loaded = true;
        self.warning = None;
        match result.plugins {
            Ok(fetch) => {
                self.plugins = fetch.items;
                self.plugins_source = fetch.source;
                self.plugins_from_cache = fetch.from_cache;
                self.plugins_error = None;
            }
            Err(error) => {
                self.plugins_error = Some(error.clone());
                self.warning = Some(format!("插件市场: {error}"));
            }
        }
        self.partners = result.partners;
        if let Some(error) = result.partners_error {
            self.warning = Some(format!("官方供应商: {error}"));
        }
        self.models = result.models;
        self.models_bundled = result.models_bundled;
        if let Some(error) = result.models_error {
            self.warning = Some(format!("models.dev: {error}"));
        }
        self.library = result.library;
    }

    /// Store a lazily fetched remote icon.
    pub fn apply_icon(&mut self, url: String, result: Result<Vec<u8>, String>) {
        if let Ok(bytes) = result {
            self.remote_icons.insert(url, bytes);
        }
    }

    /// Filtered and sorted plugin cards for the Discover tab.
    pub fn filtered_plugins(&self, search: &str, source: usize, sort: usize) -> Vec<&MarketPlugin> {
        let query = search.trim().to_lowercase();
        let mut items: Vec<&MarketPlugin> = self
            .plugins
            .iter()
            .filter(|plugin| match source {
                1 => plugin.source == "npm",
                2 => plugin.source == "GitHub",
                3 => plugin.source == "本地",
                _ => true,
            })
            .filter(|plugin| {
                if query.is_empty() {
                    return true;
                }
                plugin.name.to_lowercase().contains(&query)
                    || plugin.package.to_lowercase().contains(&query)
                    || plugin.description.to_lowercase().contains(&query)
                    || plugin.owner.to_lowercase().contains(&query)
                    || plugin.repo.to_lowercase().contains(&query)
            })
            .collect();
        match sort {
            1 => items.sort_by_key(|plugin| std::cmp::Reverse(plugin.pushed.clone())),
            2 => items.sort_by_key(|plugin| plugin.name.to_lowercase()),
            _ => items.sort_by(|left, right| {
                right
                    .stars
                    .cmp(&left.stars)
                    .then_with(|| right.downloads.cmp(&left.downloads))
            }),
        }
        items
    }

    /// Providers matching a partner search query.
    pub fn filtered_partners(&self, search: &str) -> Vec<&PartnerPreset> {
        let query = search.trim().to_lowercase();
        self.partners
            .iter()
            .filter(|preset| {
                query.is_empty()
                    || preset.name.to_lowercase().contains(&query)
                    || preset.id.to_lowercase().contains(&query)
                    || preset.notes.to_lowercase().contains(&query)
            })
            .collect()
    }
}

async fn load_plugins(client: &CatalogClient) -> Result<PluginFetch, String> {
    let catalog = client
        .fetch_json(&PLUGINS_TAGGED_SOURCES)
        .await
        .map_err(|error| error.to_string())?;
    let payload = catalog
        .json::<RawPluginPayload>()
        .map_err(|error| error.to_string())?;
    let items = payload
        .plugins
        .into_iter()
        .filter_map(RawPlugin::into_market)
        .collect();
    Ok(PluginFetch {
        items,
        source: catalog.url,
        from_cache: catalog.from_cache,
    })
}

async fn load_partners(client: &CatalogClient) -> Result<Vec<PartnerPreset>, String> {
    let catalog = client
        .fetch_json(&[PARTNERS_URL])
        .await
        .map_err(|error| error.to_string())?;
    let value = catalog.value().map_err(|error| error.to_string())?;
    let mut presets = Vec::new();
    if let Some(partners) = value.get("partners").and_then(Value::as_array) {
        for partner in partners {
            presets.extend(parse_partner_entry(partner));
        }
    }
    if presets.is_empty() {
        return Err("官方 partners 响应为空".to_string());
    }
    Ok(presets)
}

async fn load_models(client: &CatalogClient) -> Result<ModelsCatalog, String> {
    let catalog = client
        .fetch_json(&[MODELS_DEV_URL])
        .await
        .map_err(|error| error.to_string())?;
    parse_models_json(&catalog.body)
}

/// Fetch official README, npm registry/downloads and security advisories for
/// one plugin on demand. Honors `chinaMirror` for npm endpoints.
pub async fn fetch_plugin_extras(
    config_dir: PathBuf,
    china_mirror: bool,
    key: String,
    name: String,
    package: String,
    version: String,
) -> (String, PluginExtras) {
    let cache_dir = resolve_cache_dir(&config_dir);
    let client =
        CatalogClient::new(cache_dir.clone(), DEFAULT_CATALOG_TTL).with_china_mirror(china_mirror);
    let mut extras = PluginExtras::default();
    let mut errors: Vec<String> = Vec::new();
    let readme_name = if package.is_empty() {
        name.clone()
    } else {
        package.clone()
    };
    for url in plugin_readme_urls(&readme_name) {
        match client.fetch_text(&url).await {
            Ok(text) if !text.trim().is_empty() => {
                extras.readme = text.chars().take(12_000).collect();
                extras.readme_source = url;
                break;
            }
            Ok(_) => {}
            Err(error) => errors.push(format!("README: {error}")),
        }
    }
    if !package.is_empty() {
        let registry = client.npm_registry();
        let metadata_url = format!("{}/latest", npm_package_url(registry, &package));
        match client.fetch_json(&[&metadata_url]).await {
            Ok(catalog) => {
                if let Ok(value) = catalog.value() {
                    extras.npm_version = value
                        .get("version")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    if extras.readme.is_empty()
                        && let Some(description) = value.get("description").and_then(Value::as_str)
                    {
                        extras.readme = description.to_string();
                    }
                }
            }
            Err(error) => errors.push(format!("npm 注册表: {error}")),
        }
        let downloads_url = format!("{NPM_DOWNLOADS}/downloads/point/last-week/{package}");
        match client.fetch_json(&[&downloads_url]).await {
            Ok(catalog) => {
                if let Ok(value) = catalog.value() {
                    extras.downloads = value.get("downloads").and_then(Value::as_u64);
                }
            }
            Err(error) => errors.push(format!("npm 下载量: {error}")),
        }
        let advisory_version = extras.npm_version.clone().unwrap_or(version);
        if !advisory_version.is_empty() {
            match fetch_npm_advisories(
                &[(package.clone(), vec![advisory_version])],
                &cache_dir,
                DEFAULT_CATALOG_TTL,
            )
            .await
            {
                Ok(value) => {
                    let list = value.get(&package).and_then(Value::as_array);
                    extras.advisories = list.map(Vec::len).unwrap_or(0);
                    if let Some(first) = list.and_then(|items| items.first()) {
                        let severity = first
                            .get("severity")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown");
                        let title = first.get("title").and_then(Value::as_str).unwrap_or("");
                        extras.advisory_text = format!("{severity}: {title}");
                    }
                }
                Err(error) => errors.push(format!("npm 安全公告: {error}")),
            }
        }
    }
    if !errors.is_empty() {
        extras.error = Some(errors.join(" · "));
    }
    (key, extras)
}

/// Lazily fetch one remote plugin icon through the official proxy.
pub async fn fetch_plugin_icon(
    url: String,
    config_dir: PathBuf,
) -> (String, Result<Vec<u8>, String>) {
    let cache_dir = resolve_cache_dir(&config_dir);
    let result = magpie_core::catalog::fetch_icon(&url, &cache_dir, DEFAULT_CATALOG_TTL)
        .await
        .map_err(|error| error.to_string());
    (url, result)
}

/// Background entry point used by `DesktopApp` tasks.
pub async fn load_catalogs(
    config_dir: PathBuf,
    china_mirror: bool,
    force: bool,
) -> CatalogLoadResult {
    let cache_dir = resolve_cache_dir(&config_dir);
    let ttl = if force {
        Duration::ZERO
    } else {
        DEFAULT_CATALOG_TTL
    };
    let client = CatalogClient::new(cache_dir, ttl).with_china_mirror(china_mirror);
    let (plugins, partners_result, models_result) = tokio::join!(
        load_plugins(&client),
        load_partners(&client),
        load_models(&client)
    );
    let (partners, partners_error) = match partners_result {
        Ok(presets) => (merge_partners(presets), None),
        Err(error) => (merge_partners(Vec::new()), Some(error)),
    };
    let (models, models_bundled, models_error) = match models_result {
        Ok(models) => (models, false, None),
        Err(error) => match bundled_models_catalog() {
            Ok(models) => (models, true, Some(error)),
            Err(bundled_error) => (
                ModelsCatalog::default(),
                true,
                Some(format!("{error}; 内置回退: {bundled_error}")),
            ),
        },
    };
    let library = tokio::task::spawn_blocking(embedded_library_market)
        .await
        .unwrap_or_default();
    CatalogLoadResult {
        plugins,
        partners,
        partners_error,
        models,
        models_bundled,
        models_error,
        library,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_payload_parses_compact_entries_and_svg_icon() {
        let icon = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciPjwvc3ZnPg==";
        let payload = format!(
            r#"{{"plugins":[{{"name":"Alpha","package":"alpha","description":"desc","owner":"me","repo":"me/alpha","stars":1234,"license":"MIT","icon":"{icon}"}}]}}"#
        );
        let parsed: RawPluginPayload = serde_json::from_str(&payload).expect("parse");
        let items: Vec<MarketPlugin> = parsed
            .plugins
            .into_iter()
            .filter_map(RawPlugin::into_market)
            .collect();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "Alpha");
        assert!(items[0].icon.is_some());
        assert!(items[0].tags().iter().any(|tag| tag.contains("1.2k")));
    }

    #[test]
    fn plugin_summary_localized_object_parses() {
        let payload = r#"{"plugins":[{"package":"demo","description":"","summary":{"zh":"中文简介","en":"English"}}]}"#;
        let parsed: RawPluginPayload = serde_json::from_str(payload).expect("parse");
        let items: Vec<MarketPlugin> = parsed
            .plugins
            .into_iter()
            .filter_map(RawPlugin::into_market)
            .collect();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].description, "中文简介");
    }

    #[test]
    fn models_catalog_lookup_is_fuzzy() {
        let json = br#"{"deepseek":{"id":"deepseek","name":"DeepSeek","models":{"deepseek-chat":{"id":"deepseek-chat"},"deepseek-reasoner":{"id":"deepseek-reasoner"}}}}"#;
        let models = parse_models_json(json).expect("models");
        assert_eq!(models.models_for("DeepSeek").len(), 2);
        assert_eq!(models.models_for("deepseek").len(), 2);
    }

    #[test]
    fn bundled_models_fallback_is_non_empty() {
        let models = bundled_models_catalog().expect("bundled");
        assert!(models.providers.len() > 100);
        assert!(models.model_count() > 500);
    }

    #[test]
    fn catalog_state_default_exposes_builtin_presets_and_models() {
        let state = CatalogState::default();
        assert!(state.filtered_partners("").len() >= 9);
        assert!(state.models.model_count() > 500);
    }

    #[test]
    fn library_market_files_are_embedded() {
        let market = embedded_library_market();
        assert!(market.servers.len() > 100);
        assert!(market.skills.len() > 100);
        assert!(market.claude.len() > 100);
        assert!(market.pi.len() > 100);
    }

    #[test]
    fn builtin_presets_cover_required_providers() {
        let ids: Vec<String> = builtin_presets()
            .into_iter()
            .map(|preset| preset.id)
            .collect();
        for required in [
            "openai",
            "anthropic",
            "deepseek",
            "gemini",
            "kimi",
            "qwen",
            "glm",
            "ollama",
            "lmstudio",
        ] {
            assert!(ids.iter().any(|id| id == required), "{required}");
        }
    }
}
