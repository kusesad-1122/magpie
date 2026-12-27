//! Thread-safe desktop data source and gateway controller.
//!
//! The UI state receives only redacted DTOs. Secrets stay in configuration
//! files and are never cloned into the window state or rendered strings.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use magpie_core::{
    GATEWAY_FILE, LibraryConfig, Provider, ProvidersConfig, RoutingGroup, Settings, load_library,
    load_providers, load_settings, save_providers, save_settings,
};
use magpie_gateway::{GatewayRuntime, GatewayState, LedgerSnapshot};
use magpie_plugin_bun::{
    BunRuntime, PackageManager, PluginHostManager, list_installed, load_plugin_providers,
};
use magpie_storage::Database;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::design_tokens::{SemanticPalette, ThemePreference};
use crate::ramuse::{MemorySample, sample_current_process};
use crate::uilang::{Language, pick};

/// Top-level navigation, in the exact order of `index.html`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum View {
    /// Agent connections (Phase 4 backend).
    Agents,
    /// Agent sessions (Phase 4 backend).
    Sessions,
    /// Shared library (only existing library.json is read in Phase 3).
    Library,
    /// Artifact catalogue (Phase 4 backend).
    Artifacts,
    /// Provider accounts and keys.
    #[default]
    Providers,
    /// Routing overview.
    Routing,
    /// Routing groups.
    Groups,
    /// Running gateway and connection guide.
    Gateway,
    /// Usage ledger.
    Usage,
    /// Masking overview (Phase 4 backend).
    Masking,
    /// Installed plugins and discovery shell.
    Plugins,
    /// Skydive controls shell (Phase 4 backend).
    Skydive,
}

impl View {
    /// Every primary view.
    pub const ALL: [View; 12] = [
        View::Agents,
        View::Sessions,
        View::Library,
        View::Artifacts,
        View::Providers,
        View::Routing,
        View::Groups,
        View::Gateway,
        View::Usage,
        View::Masking,
        View::Plugins,
        View::Skydive,
    ];

    /// Stable `data-view` identifier from upstream.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Agents => "agents",
            Self::Sessions => "sessions",
            Self::Library => "library",
            Self::Artifacts => "artifacts",
            Self::Providers => "providers",
            Self::Routing => "routing",
            Self::Groups => "groups",
            Self::Gateway => "gateway",
            Self::Usage => "usage",
            Self::Masking => "masking",
            Self::Plugins => "plugins",
            Self::Skydive => "skydive",
        }
    }

    /// Whether the view has its real Phase 1/2/4 backend wired.
    pub const fn has_live_backend(self) -> bool {
        matches!(
            self,
            Self::Providers
                | Self::Routing
                | Self::Groups
                | Self::Gateway
                | Self::Plugins
                | Self::Usage
                | Self::Agents
                | Self::Sessions
                | Self::Library
                | Self::Artifacts
                | Self::Masking
        )
    }
}

/// Settings values safe to keep in the UI state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsView {
    /// Saved appearance preference.
    pub theme: ThemePreference,
    /// Saved language preference (`system`, `zh`, `en`, ...).
    pub language: String,
    /// Effective UI language.
    pub effective_language: Language,
    /// Colorblind-safe chart palette.
    pub colorblind: bool,
    /// Reduce motion preference.
    pub reduce_motion: bool,
    /// UI text scale percentage accepted by the upstream settings UI.
    pub text_size: i64,
    /// Tray click behavior (`panel` or `window`).
    pub tray: String,
    /// Increased contrast preference.
    pub contrast: String,
    /// Whether the decorative loading bird is allowed.
    pub no_bird: bool,
    /// Dock visibility preference (`on`, `window` or `off`).
    pub dock: String,
    /// Custom accent override stored by upstream (hex or empty for theme).
    pub accent: String,
    /// Configured gateway port.
    pub port: u16,
    /// LAN sharing switch.
    pub lan: bool,
    /// Optional gateway mode string.
    pub gateway_mode: Option<String>,
    /// Retry count from settings.
    pub retry_count: Option<i64>,
    /// Retry codes from settings.
    pub retry_codes: Option<String>,
    /// Automatic routing-group creation preference.
    pub group_auto: bool,
    /// Routing-group naming mode in agent lists (`off` / `custom` / `on`).
    pub group_names: String,
    /// Move rate-limited accounts to the end (`groupSink`).
    pub group_sink: bool,
    /// First-token patience seconds (`groupFirstToken`, 0 = wait).
    pub group_first_token: i64,
    /// Busy-member patience seconds (`groupPatience`, 0 = off).
    pub group_patience: i64,
    /// Plugin registry mirror switch (stored in the lossless extra map).
    pub plugin_mirror: bool,
    /// Whether routing savings are shown (`!noSavings`).
    pub savings_shown: bool,
    /// UI font family preference (`system` when unset).
    pub ui_font: String,
    /// Code font family preference (`mono` when unset).
    pub code_font: String,
    /// Show quota numbers beside the menu-bar icon.
    pub menu_bar_quota: bool,
    /// Show request cost beside `trayNoCost` toggles it off.
    pub menu_bar_cost: bool,
    /// Quota display mode (true = remaining, false = used).
    pub quota_left: bool,
    /// Quota refresh policy (`auto` or `manual`).
    pub quota_reads: String,
    /// Display currency (`USD` or `CNY`).
    pub currency: String,
    /// Use Chinese numeric units (万/亿) instead of K/M/B.
    pub chinese_units: bool,
    /// Hour at which a usage day starts (0–6).
    pub day_start: i64,
    /// Bare model id mode (`off` / `both` / `only`).
    pub bare_model_ids: String,
    /// HTTPS listener preference.
    pub https: bool,
    /// Mutual TLS preference.
    pub mtls: bool,
    /// Plain model names without provider suffix.
    pub plain_names: bool,
    /// Plain names for own models.
    pub plain_own_names: bool,
    /// Show clickable model name links.
    pub name_links: bool,
    /// Hide request bodies from recent-requests pages.
    pub hide_request_text: bool,
    /// Turn off telemetry for every agent.
    pub agent_telemetry_off: bool,
    /// Mask account names across pages.
    pub hide_names: bool,
    /// OTLP export switch (lossless settings extra map).
    pub otel_export: bool,
    /// Export timing/token histograms with OTLP.
    pub otel_metrics: bool,
    /// Trace agents' own local sessions.
    pub otel_agent_sessions: bool,
    /// Sync on app start (lossless settings extra map).
    pub sync_on_start: bool,
    /// Encrypt backup archives (lossless settings extra map).
    pub sync_encrypt: bool,
    /// Backup retention in days (lossless settings extra map).
    pub backup_keep: String,
    /// Prefer the China plugin/update mirror.
    pub china_mirror: bool,
    /// Disable automatic update checks.
    pub no_auto_update: bool,
    /// Update channel (`stable` / `daily` / `beta`).
    pub update_channel: String,
}

impl SettingsView {
    /// Read only non-secret fields from the full settings document.
    pub fn from_settings(settings: &Settings, system_locale: &str) -> Self {
        let language = settings
            .lang
            .clone()
            .unwrap_or_else(|| "system".to_string());
        let extra_bool = |key: &str, default: bool| {
            settings
                .extra
                .get(key)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(default)
        };
        let extra_str = |key: &str, default: &str| {
            settings
                .extra
                .get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or(default)
                .to_string()
        };
        Self {
            theme: ThemePreference::parse(settings.theme.as_deref()),
            effective_language: pick(&language, system_locale),
            language,
            colorblind: settings.colorblind.unwrap_or(false),
            reduce_motion: settings.reduce_motion.unwrap_or(false),
            text_size: settings.text_size.unwrap_or(100),
            tray: settings.tray.clone().unwrap_or_else(|| "panel".to_string()),
            contrast: settings
                .contrast
                .clone()
                .unwrap_or_else(|| "normal".to_string()),
            no_bird: settings.no_bird.unwrap_or(false),
            dock: if settings.dock_never.unwrap_or(false) {
                "off".to_string()
            } else if settings.dock_window.unwrap_or(false) {
                "window".to_string()
            } else if settings.dock.unwrap_or(false) {
                "on".to_string()
            } else {
                "window".to_string()
            },
            accent: settings.accent.clone().unwrap_or_default(),
            port: settings
                .port
                .and_then(|port| u16::try_from(port).ok())
                .filter(|port| *port >= 1024)
                .unwrap_or(13425),
            lan: settings.lan.unwrap_or(false),
            gateway_mode: settings.gateway_mode.clone(),
            retry_count: settings.retry_count,
            retry_codes: settings.retry_codes.clone(),
            group_auto: settings
                .extra
                .get("autoGroups")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
            group_names: settings
                .extra
                .get("groupNames")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("off")
                .to_string(),
            group_sink: settings.group_sink.unwrap_or(false),
            group_first_token: settings.group_first_token.unwrap_or(0),
            group_patience: settings.group_patience.unwrap_or(0),
            plugin_mirror: settings
                .extra
                .get("pluginMirror")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            savings_shown: !settings.no_savings.unwrap_or(false),
            ui_font: settings
                .ui_font
                .as_ref()
                .and_then(|face| face.name.clone().or_else(|| face.family.clone()))
                .unwrap_or_else(|| "system".to_string()),
            code_font: settings
                .code_font
                .as_ref()
                .and_then(|face| face.name.clone().or_else(|| face.family.clone()))
                .unwrap_or_else(|| "mono".to_string()),
            menu_bar_quota: extra_bool("menuBarQuota", true),
            menu_bar_cost: !settings.tray_no_cost.unwrap_or(false),
            quota_left: settings.quota_left.unwrap_or(false),
            quota_reads: settings
                .quota_reads
                .clone()
                .unwrap_or_else(|| "auto".to_string()),
            currency: settings
                .currency
                .clone()
                .unwrap_or_else(|| "USD".to_string()),
            chinese_units: settings.chinese_units.unwrap_or(false),
            day_start: settings.day_start.unwrap_or(0),
            bare_model_ids: if settings.bare_model_i_ds_only.unwrap_or(false) {
                "only".to_string()
            } else if settings.bare_model_i_ds.unwrap_or(false) {
                "both".to_string()
            } else {
                "off".to_string()
            },
            https: settings.https.unwrap_or(false),
            mtls: settings.mtls.unwrap_or(false),
            plain_names: settings.plain_names.unwrap_or(false),
            plain_own_names: settings.plain_own_names.unwrap_or(false),
            name_links: !settings.no_name_links.unwrap_or(false),
            hide_request_text: settings.hide_request_text.unwrap_or(false),
            agent_telemetry_off: settings.agent_telemetry_off.unwrap_or(false),
            hide_names: extra_bool("hideNames", true),
            otel_export: extra_bool("otelExport", false),
            otel_metrics: extra_bool("otelMetrics", false),
            otel_agent_sessions: extra_bool("otelAgentSessions", false),
            sync_on_start: extra_bool("syncOnStart", false),
            sync_encrypt: extra_bool("syncEncrypt", false),
            backup_keep: extra_str("backupKeep", "30"),
            china_mirror: settings.china_mirror.unwrap_or(false),
            no_auto_update: settings.no_auto_update.unwrap_or(false),
            update_channel: settings
                .update_channel
                .clone()
                .unwrap_or_else(|| "stable".to_string()),
        }
    }
}

/// Redacted provider row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderRow {
    /// Provider id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Optional upstream SVG icon filename.
    pub icon: Option<String>,
    /// Advertised model ids.
    pub models: Vec<String>,
    /// Configured base URLs/protocol labels (never credentials).
    pub protocols: Vec<String>,
    /// Whether the provider is active.
    pub active: bool,
    /// Whether the row came from a plugin.
    pub plugin: bool,
    /// Upstream host shown under the provider name (`api.openai.com`).
    pub host: String,
    /// Masked key preview; the raw secret never enters the UI state.
    pub key_masked: String,
}

/// Redacted routing-group row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupRow {
    /// Group id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Member provider/model identifiers.
    pub members: Vec<String>,
    /// Optional routing strategy.
    pub routing: Option<String>,
    /// Whether disabled.
    pub disabled: bool,
}

/// One installed plugin row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginRow {
    /// Package name.
    pub name: String,
    /// Package version.
    pub version: String,
    /// Whether package declares a gateway hook.
    pub gateway_hook: bool,
}

/// Gateway and ledger data copied for painting.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GatewaySnapshot {
    /// Whether the in-process gateway is running.
    pub running: bool,
    /// Bound address.
    pub addr: Option<String>,
    /// Last startup/stop error.
    pub error: Option<String>,
    /// Number of active providers.
    pub providers: usize,
    /// Number of advertised models.
    pub models: usize,
    /// Current in-flight requests.
    pub in_flight: u64,
    /// Settled requests in this process.
    pub requests: u64,
    /// Settled tokens in this process.
    pub tokens: u64,
    /// Settled cost in USD.
    pub cost_usd: f64,
    /// Whether the Bun plugin host is running.
    pub host_running: bool,
    /// Bun host RSS bytes.
    pub host_rss_bytes: u64,
    /// Bounded recent routing trace rows (Phase 4, no payload text).
    pub routing_traces: Vec<RoutingTraceRow>,
}

/// One agent status row for the Agents page (redacted: no secrets).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRow {
    /// Agent label, e.g. `Claude Code`.
    pub label: String,
    /// Config path relative to the isolated root.
    pub config_path: String,
    /// Discovery state: `configured`, `not-configured`, `missing`, `invalid`.
    pub state: String,
    /// Whether it already points at the local gateway.
    pub matches_gateway: bool,
    /// Whether its environment variable is set in this process.
    pub env_set: bool,
}

/// One session summary row for the Sessions page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRow {
    /// Stable session id.
    pub id: String,
    /// Agent or group folder.
    pub agent: String,
    /// Relative path under the session root.
    pub path: String,
    /// Sanitized first user message preview.
    pub preview: String,
    /// File size in bytes.
    pub size_bytes: u64,
    /// Last modified Unix milliseconds.
    pub modified_ms: i64,
    /// Parsed line count.
    pub lines: usize,
}

/// One artifact document row for the Artifacts page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactRow {
    /// Document path.
    pub path: String,
    /// Collection path.
    pub coll: String,
    /// Body length in bytes.
    pub bytes: usize,
    /// Version counter.
    pub version: i64,
    /// Last update Unix milliseconds.
    pub updated: i64,
}

/// Usage aggregates for the Usage page (all read from SQLite).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsageAggregate {
    /// Total requests in the window.
    pub requests: u64,
    /// Total tokens.
    pub tokens: u64,
    /// Prompt tokens.
    pub prompt_tokens: u64,
    /// Completion tokens.
    pub completion_tokens: u64,
    /// Cached tokens.
    pub cached_tokens: u64,
    /// Estimated cost in USD.
    pub cost_usd: f64,
    /// Average latency in milliseconds.
    pub avg_latency_ms: f64,
    /// Error count.
    pub errors: u64,
    /// Per-day buckets: (day, tokens, requests).
    pub buckets: Vec<(String, u64, u64)>,
    /// Per-model rows: (model, requests, tokens, cost).
    pub models: Vec<(String, u64, u64, f64)>,
    /// Recent request rows (newest first, bounded).
    pub recent: Vec<UsageRecentRow>,
}

/// One recent usage row (redacted: caller ids are kept as keys, never secrets).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsageRecentRow {
    /// Unix milliseconds.
    pub ts_ms: i64,
    /// Provider id, if known.
    pub provider_id: Option<String>,
    /// Model id.
    pub model: Option<String>,
    /// Wire protocol.
    pub protocol: Option<String>,
    /// Caller key id.
    pub caller_key_id: Option<String>,
    /// Prompt tokens.
    pub prompt_tokens: u64,
    /// Completion tokens.
    pub completion_tokens: u64,
    /// Total tokens.
    pub total_tokens: u64,
    /// Cost in USD.
    pub cost_usd: f64,
    /// HTTP status, if recorded.
    pub status: Option<i64>,
}

/// Masking configuration summary shown on the Masking page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MaskingSummary {
    /// Whether secrets are masked.
    pub secrets: bool,
    /// Whether personal data is masked.
    pub personal: bool,
    /// Number of user words.
    pub words: usize,
    /// Number of enabled custom rules.
    pub rules: usize,
    /// Whether masking is disabled as a whole.
    pub masking_off: bool,
}

/// One routing trace row shown on the Routing page (no payload text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingTraceRow {
    /// Request id.
    pub request_id: String,
    /// Unix milliseconds.
    pub ts_ms: i64,
    /// Requested model.
    pub model: String,
    /// Endpoint protocol label.
    pub endpoint: String,
    /// Candidate account that answered (or `none`).
    pub account: String,
    /// Provider id.
    pub provider: String,
    /// Final status, when completed.
    pub status: Option<u16>,
    /// Total tokens.
    pub total_tokens: u64,
    /// Whether a circuit breaker opened.
    pub circuit_opened: bool,
}

/// Safe data snapshot consumed by every view.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DataSnapshot {
    /// Isolated config directory.
    pub config_dir: String,
    /// Non-secret settings subset.
    pub settings: SettingsView,
    /// Providers, including turned-off rows separately marked.
    pub providers: Vec<ProviderRow>,
    /// Routing groups.
    pub groups: Vec<GroupRow>,
    /// Installed plugins.
    pub plugins: Vec<PluginRow>,
    /// Dynamic plugin providers.
    pub dynamic_providers: usize,
    /// Gateway and ledger state.
    pub gateway: GatewaySnapshot,
    /// Counts from `library.json`.
    pub library_counts: BTreeMap<String, usize>,
    /// Rows readable from `<config>/usage.db` (never created just to read).
    pub usage_rows: i64,
    /// Artifact document count from `usage.db`.
    pub artifact_docs: i64,
    /// Artifact document bytes from `usage.db`.
    pub artifact_bytes: i64,
    /// Current-process RSS snapshot.
    pub memory: Option<MemorySample>,
    /// Non-secret load warnings.
    pub warnings: Vec<String>,
    /// Agent discovery rows (Phase 4).
    pub agents: Vec<AgentRow>,
    /// Session summary rows (Phase 4).
    pub sessions: Vec<SessionRow>,
    /// Scanned skills (Phase 4).
    pub skills: Vec<(String, String, String)>,
    /// Scanned MCP servers (Phase 4, credentials redacted).
    pub mcp_servers: Vec<(String, String, usize, bool)>,
    /// Artifact document rows (Phase 4).
    pub artifacts: Vec<ArtifactRow>,
    /// SQLite usage aggregates (Phase 4).
    pub usage: UsageAggregate,
    /// Masking configuration summary (Phase 4).
    pub masking: MaskingSummary,
    /// Bounded routing trace rows (Phase 4).
    pub routing_traces: Vec<RoutingTraceRow>,
}

/// Editable provider fields. The API key is deliberately omitted from
/// `Debug` output; an empty key while editing means "keep the stored key".
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProviderDraft {
    /// Provider id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// OpenAI-compatible chat URL. Blank while editing keeps the old URL.
    pub base_url: String,
    /// Comma- or newline-separated model ids.
    pub models: String,
    /// New API key. Never prefilled into UI state.
    pub key: String,
    /// Whether an existing provider is being edited.
    pub editing: bool,
}

impl fmt::Debug for ProviderDraft {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderDraft")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("base_url", &"<redacted-or-empty>")
            .field("models", &self.models)
            .field("key", &self.key.chars().count())
            .field("editing", &self.editing)
            .finish()
    }
}

impl ProviderDraft {
    /// Create a blank new-provider draft.
    pub fn new() -> Self {
        Self::default()
    }

    /// Create an edit draft without copying any credential into the UI.
    pub fn editing(row: &ProviderRow) -> Self {
        Self {
            id: row.id.clone(),
            name: row.name.clone(),
            base_url: String::new(),
            models: row.models.join(", "),
            key: String::new(),
            editing: true,
        }
    }
}

/// Editable routing-group fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupDraft {
    /// Group id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Comma- or newline-separated member ids.
    pub members: String,
    /// Optional routing strategy.
    pub routing: String,
    /// Whether an existing group is being edited.
    pub editing: bool,
}

impl GroupDraft {
    /// Create an edit draft from a redacted row.
    pub fn editing(row: &GroupRow) -> Self {
        Self {
            id: row.id.clone(),
            name: row.name.clone(),
            members: row.members.join(", "),
            routing: row.routing.clone().unwrap_or_default(),
            editing: true,
        }
    }
}

impl Default for SettingsView {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            language: "system".to_string(),
            effective_language: Language::Zh,
            colorblind: false,
            reduce_motion: false,
            text_size: 100,
            tray: "panel".to_string(),
            contrast: "normal".to_string(),
            no_bird: false,
            dock: "window".to_string(),
            accent: String::new(),
            port: 13425,
            lan: false,
            gateway_mode: None,
            retry_count: None,
            retry_codes: None,
            group_auto: true,
            group_names: "off".to_string(),
            group_sink: false,
            group_first_token: 0,
            group_patience: 0,
            plugin_mirror: false,
            savings_shown: true,
            ui_font: "system".to_string(),
            code_font: "mono".to_string(),
            menu_bar_quota: true,
            menu_bar_cost: true,
            quota_left: false,
            quota_reads: "auto".to_string(),
            currency: "USD".to_string(),
            chinese_units: false,
            day_start: 0,
            bare_model_ids: "off".to_string(),
            https: false,
            mtls: false,
            plain_names: false,
            plain_own_names: false,
            name_links: true,
            hide_request_text: false,
            agent_telemetry_off: false,
            hide_names: true,
            otel_export: false,
            otel_metrics: false,
            otel_agent_sessions: false,
            sync_on_start: false,
            sync_encrypt: false,
            backup_keep: "30".to_string(),
            china_mirror: false,
            no_auto_update: false,
            update_channel: "stable".to_string(),
        }
    }
}

impl DataSnapshot {
    /// Current palette resolved from settings and system appearance.
    pub fn palette(&self, system_is_dark: bool) -> SemanticPalette {
        SemanticPalette::resolve(
            self.settings.theme,
            self.settings.colorblind,
            system_is_dark,
        )
        .with_accent(&self.settings.accent)
        .with_increased_contrast(self.settings.contrast == "more")
    }
}

/// Read a redacted snapshot from an isolated directory.
pub fn load_data_snapshot(
    config_dir: &Path,
    runtime: &RuntimeSnapshot,
    system_locale: &str,
) -> DataSnapshot {
    let mut warnings = Vec::new();
    let settings_doc =
        load_settings(&config_dir.join(magpie_core::SETTINGS_FILE)).unwrap_or_else(|error| {
            warnings.push(format!("settings.json: {error}"));
            Settings::default()
        });
    let settings = SettingsView::from_settings(&settings_doc, system_locale);
    let providers_doc = load_providers(&config_dir.join(magpie_core::PROVIDERS_FILE))
        .unwrap_or_else(|error| {
            warnings.push(format!("providers.json: {error}"));
            ProvidersConfig::default()
        });
    let (mut providers, groups) = provider_rows(&providers_doc);

    match load_plugin_providers(config_dir) {
        Ok(plugin_providers) => {
            for entry in plugin_providers {
                let models = entry.model_ids();
                let name = entry.name.clone().unwrap_or_else(|| entry.id.clone());
                providers.push(ProviderRow {
                    id: entry.id.clone(),
                    name,
                    icon: Some("openai.svg".to_string()),
                    models,
                    protocols: vec!["plugin".to_string()],
                    active: true,
                    plugin: true,
                    host: "plugin".to_string(),
                    key_masked: String::new(),
                });
            }
        }
        Err(error) => warnings.push(format!("plugin-providers.json: {error}")),
    }
    let dynamic_providers = providers.iter().filter(|row| row.plugin).count();

    let plugins = list_installed(config_dir)
        .map(|packages| {
            packages
                .into_iter()
                .filter(|package| package.is_plugin())
                .map(|package| {
                    let gateway_hook = package.gateway_path().is_some();
                    PluginRow {
                        name: package.name,
                        version: package.version,
                        gateway_hook,
                    }
                })
                .collect()
        })
        .unwrap_or_else(|error| {
            warnings.push(format!("plugins: {error}"));
            Vec::new()
        });
    let library_counts = load_library(&config_dir.join(magpie_core::LIBRARY_FILE))
        .map(|library| library_counts(&library))
        .unwrap_or_else(|error| {
            warnings.push(format!("library.json: {error}"));
            BTreeMap::new()
        });
    let (usage_rows, artifact_docs, artifact_bytes) = database_counts(&config_dir.join("usage.db"));
    let memory = sample_current_process().ok();
    let (agents, sessions, skills, mcp_servers) = load_agent_data(config_dir);
    let artifacts = artifact_rows(&config_dir.join("usage.db"));
    let usage = load_usage_aggregate(&config_dir.join("usage.db"));
    let masking = load_masking_summary(&config_dir.join("settings.json"));
    let routing_traces = routing_trace_rows(&runtime.gateway);
    DataSnapshot {
        config_dir: config_dir.display().to_string(),
        settings,
        providers,
        groups,
        plugins,
        dynamic_providers,
        gateway: runtime.gateway.clone(),
        library_counts,
        usage_rows,
        artifact_docs,
        artifact_bytes,
        memory,
        warnings,
        agents,
        sessions,
        skills,
        mcp_servers,
        artifacts,
        usage,
        masking,
        routing_traces,
    }
}

fn provider_rows(config: &ProvidersConfig) -> (Vec<ProviderRow>, Vec<GroupRow>) {
    let providers = config
        .providers
        .iter()
        .flatten()
        .map(|provider| {
            let mut protocols = Vec::new();
            if provider.chat.is_some() {
                protocols.push("chat".to_string());
            }
            if provider.responses.is_some() {
                protocols.push("responses".to_string());
            }
            if provider.anthropic.is_some() {
                protocols.push("anthropic".to_string());
            }
            if provider.gemini.is_some() {
                protocols.push("gemini".to_string());
            }
            ProviderRow {
                id: provider.id.clone().unwrap_or_default(),
                name: provider
                    .display_name
                    .clone()
                    .or_else(|| provider.name.clone())
                    .or_else(|| provider.id.clone())
                    .unwrap_or_else(|| "Unnamed provider".to_string()),
                icon: provider.icon.clone(),
                models: provider.model_ids(),
                protocols,
                active: !provider.is_off() && !provider.hidden.unwrap_or(false),
                plugin: false,
                host: provider_host(provider),
                key_masked: masked_key(provider.key.as_deref()),
            }
        })
        .collect();
    let groups = config
        .groups
        .iter()
        .flatten()
        .map(|group| GroupRow {
            id: group.id.clone().unwrap_or_default(),
            name: group
                .name
                .clone()
                .or_else(|| group.id.clone())
                .unwrap_or_else(|| "Unnamed group".to_string()),
            members: group.members.clone().unwrap_or_default(),
            routing: group.routing.clone(),
            disabled: group.disabled.unwrap_or(false),
        })
        .collect();
    (providers, groups)
}

fn provider_host(provider: &Provider) -> String {
    let raw = provider
        .base_api
        .as_deref()
        .or(provider.chat.as_deref())
        .or(provider.responses.as_deref())
        .or(provider.anthropic.as_deref())
        .or(provider.gemini.as_deref())
        .unwrap_or("");
    let without_scheme = raw.split_once("://").map_or(raw, |(_, rest)| rest);
    let host = without_scheme.split('/').next().unwrap_or(without_scheme);
    host.split('@').next_back().unwrap_or(host).to_string()
}

fn masked_key(key: Option<&str>) -> String {
    let Some(key) = key.map(str::trim).filter(|key| !key.is_empty()) else {
        return String::new();
    };
    let tail: String = key
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if key.starts_with("sk-") {
        format!("sk-…{tail}")
    } else {
        format!("…{tail}")
    }
}

fn library_counts(library: &LibraryConfig) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    counts.insert(
        "MCP servers".to_string(),
        library.mcp.as_ref().map_or(0, Vec::len),
    );
    counts.insert(
        "Skills".to_string(),
        library.skills.as_ref().map_or(0, Vec::len),
    );
    counts.insert(
        "Projects".to_string(),
        library.projects.as_ref().map_or(0, Vec::len),
    );
    counts.insert(
        "Hooks".to_string(),
        library.hooks.as_ref().map_or(0, Vec::len),
    );
    counts.insert(
        "Environment variables".to_string(),
        library.env.as_ref().map_or(0, Vec::len),
    );
    counts.insert(
        "Subagents".to_string(),
        library.subagents.as_ref().map_or(0, Vec::len),
    );
    counts.insert(
        "Slash commands".to_string(),
        library.commands.as_ref().map_or(0, Vec::len),
    );
    counts.insert(
        "Rules".to_string(),
        library.rules.as_ref().map_or(0, Vec::len),
    );
    counts
}

/// Agent discovery + session scanning + skill/MCP listing from the isolated root.
type AgentData = (
    Vec<AgentRow>,
    Vec<SessionRow>,
    Vec<(String, String, String)>,
    Vec<(String, String, usize, bool)>,
);

fn load_agent_data(config_dir: &Path) -> AgentData {
    let root = config_dir.join("agent-root");
    let base_url = format!("http://127.0.0.1:{}", 13425);
    let mut agents = Vec::new();
    if let Ok(statuses) = magpie_agent::discover(&root, &base_url) {
        for status in statuses {
            agents.push(AgentRow {
                label: status.label,
                config_path: status.config_path,
                state: status.state,
                matches_gateway: status.matches_gateway,
                env_set: status.env_set,
            });
        }
    }
    let sessions_root = root.join("sessions");
    let sessions = magpie_agent::scan_sessions(&sessions_root, None, "")
        .into_iter()
        .map(|item| SessionRow {
            id: item.id,
            agent: item.agent,
            path: item.path,
            preview: item.preview,
            size_bytes: item.size_bytes,
            modified_ms: item.modified_ms,
            lines: item.lines,
        })
        .collect();
    let skills_dirs = [config_dir.join("library/skills"), config_dir.join("skills")];
    let mut skills: Vec<(String, String, String)> = Vec::new();
    for dir in skills_dirs.iter() {
        for entry in magpie_agent::scan_skills(dir) {
            skills.push((entry.name, entry.description, entry.path));
        }
    }
    let mut mcp_servers = Vec::new();
    for file in [config_dir.join("library.json"), config_dir.join("mcp.json")] {
        if let Ok(servers) = magpie_agent::scan_mcp_file(&file) {
            for server in servers {
                mcp_servers.push((
                    server.name,
                    server.command,
                    server.arg_count,
                    server.has_env,
                ));
            }
        }
    }
    (agents, sessions, skills, mcp_servers)
}

fn artifact_rows(db_path: &Path) -> Vec<ArtifactRow> {
    if !db_path.exists() {
        return Vec::new();
    }
    let Ok(database) = Database::open(db_path) else {
        return Vec::new();
    };
    let Ok(mut statement) = database.conn().prepare(
        "SELECT path, coll, length(body), version, updated FROM docs ORDER BY updated DESC, path LIMIT 200",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = statement.query_map([], |row| {
        Ok(ArtifactRow {
            path: row.get(0)?,
            coll: row.get(1)?,
            bytes: row.get::<_, i64>(2)?.max(0) as usize,
            version: row.get(3)?,
            updated: row.get(4)?,
        })
    }) else {
        return Vec::new();
    };
    rows.filter_map(Result::ok).collect()
}

fn load_usage_aggregate(db_path: &Path) -> UsageAggregate {
    let mut aggregate = UsageAggregate::default();
    if !db_path.exists() {
        return aggregate;
    }
    let Ok(database) = Database::open(db_path) else {
        return aggregate;
    };
    let conn = database.conn();
    if let Ok(mut statement) = conn.prepare(
        "SELECT COALESCE(COUNT(*),0), COALESCE(SUM(prompt_tokens),0), COALESCE(SUM(completion_tokens),0),
                COALESCE(SUM(cache_read_tokens),0), COALESCE(SUM(total_tokens),0), COALESCE(SUM(cost_usd),0),
                COALESCE(AVG(latency_ms),0), COALESCE(SUM(CASE WHEN status >= 400 THEN 1 ELSE 0 END),0)
         FROM usage_records",
    ) && let Ok(mut rows) = statement.query([]) && let Ok(Some(row)) = rows.next() {
        aggregate.requests = row.get::<_, i64>(0).unwrap_or(0).max(0) as u64;
        aggregate.prompt_tokens = row.get::<_, i64>(1).unwrap_or(0).max(0) as u64;
        aggregate.completion_tokens = row.get::<_, i64>(2).unwrap_or(0).max(0) as u64;
        aggregate.cached_tokens = row.get::<_, i64>(3).unwrap_or(0).max(0) as u64;
        aggregate.tokens = row.get::<_, i64>(4).unwrap_or(0).max(0) as u64;
        aggregate.cost_usd = row.get::<_, f64>(5).unwrap_or(0.0);
        aggregate.avg_latency_ms = row.get::<_, f64>(6).unwrap_or(0.0);
        aggregate.errors = row.get::<_, i64>(7).unwrap_or(0).max(0) as u64;
    }
    if let Ok(mut statement) = conn.prepare(
        "SELECT date(ts_ms / 1000, 'unixepoch') AS day, COALESCE(SUM(total_tokens),0) AS tokens, COUNT(*) AS requests
         FROM usage_records GROUP BY day ORDER BY day LIMIT 120",
    ) && let Ok(mut rows) = statement.query([]) {
        while let Ok(Some(row)) = rows.next() {
            let day = row.get::<_, Option<String>>(0).unwrap_or_default().unwrap_or_default();
            let tokens = row.get::<_, i64>(1).unwrap_or(0).max(0) as u64;
            let requests = row.get::<_, i64>(2).unwrap_or(0).max(0) as u64;
            aggregate.buckets.push((day, tokens, requests));
        }
    }
    if let Ok(mut statement) = conn.prepare(
        "SELECT COALESCE(model, 'unknown') AS model, COUNT(*), COALESCE(SUM(total_tokens),0) AS tokens, COALESCE(SUM(cost_usd),0) AS cost
         FROM usage_records GROUP BY model ORDER BY tokens DESC LIMIT 50",
    ) && let Ok(mut rows) = statement.query([]) {
        while let Ok(Some(row)) = rows.next() {
            let model = row.get::<_, String>(0).unwrap_or_default();
            let requests = row.get::<_, i64>(1).unwrap_or(0).max(0) as u64;
            let tokens = row.get::<_, i64>(2).unwrap_or(0).max(0) as u64;
            let cost = row.get::<_, f64>(3).unwrap_or(0.0);
            aggregate.models.push((model, requests, tokens, cost));
        }
    }
    if let Ok(mut statement) = conn.prepare(
        "SELECT ts_ms, provider_id, model, protocol, caller_key_id, prompt_tokens, completion_tokens, total_tokens, cost_usd, status
         FROM usage_records ORDER BY ts_ms DESC LIMIT 25",
    ) && let Ok(mut rows) = statement.query([]) {
        while let Ok(Some(row)) = rows.next() {
            aggregate.recent.push(UsageRecentRow {
                ts_ms: row.get(0).unwrap_or(0),
                provider_id: row.get(1).unwrap_or_default(),
                model: row.get(2).unwrap_or_default(),
                protocol: row.get(3).unwrap_or_default(),
                caller_key_id: row.get(4).unwrap_or_default(),
                prompt_tokens: row.get::<_, i64>(5).unwrap_or(0).max(0) as u64,
                completion_tokens: row.get::<_, i64>(6).unwrap_or(0).max(0) as u64,
                total_tokens: row.get::<_, i64>(7).unwrap_or(0).max(0) as u64,
                cost_usd: row.get(8).unwrap_or(0.0),
                status: row.get(9).unwrap_or_default(),
            });
        }
    }
    aggregate
}

fn load_masking_summary(settings_path: &Path) -> MaskingSummary {
    let Ok(settings) = load_settings(settings_path) else {
        return MaskingSummary {
            secrets: false,
            personal: false,
            words: 0,
            rules: 0,
            masking_off: false,
        };
    };
    let rules = settings
        .redact_rules
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter(|rule| {
            rule.regex
                .as_deref()
                .is_some_and(|pattern| !pattern.is_empty())
        })
        .count();
    MaskingSummary {
        secrets: settings.redact.unwrap_or(false),
        personal: settings.redact_personal.unwrap_or(false),
        words: settings.redact_words.as_deref().unwrap_or_default().len(),
        rules,
        masking_off: settings.masking_off.unwrap_or(false),
    }
}

fn routing_trace_rows(gateway: &GatewaySnapshot) -> Vec<RoutingTraceRow> {
    gateway.routing_traces.clone()
}

fn database_counts(path: &Path) -> (i64, i64, i64) {
    if !path.is_file() {
        return (0, 0, 0);
    }
    let Ok(database) = Database::open(path) else {
        return (0, 0, 0);
    };
    let usage = database.usage_count().unwrap_or(0);
    let (docs, bytes) = database.artifact_totals().unwrap_or((0, 0));
    (usage, docs, bytes)
}

/// Persist one UI setting while preserving every other known, unknown and
/// secret field in `settings.json`.
pub fn persist_settings(
    config_dir: &Path,
    system_locale: &str,
    update: impl FnOnce(&mut Settings),
) -> Result<SettingsView, String> {
    let path = config_dir.join(magpie_core::SETTINGS_FILE);
    let mut settings =
        load_settings(&path).map_err(|error| format!("failed to read settings.json: {error}"))?;
    update(&mut settings);
    save_settings(&path, &settings)
        .map_err(|error| format!("failed to save settings.json: {error}"))?;
    let reloaded =
        load_settings(&path).map_err(|error| format!("failed to reload settings.json: {error}"))?;
    Ok(SettingsView::from_settings(&reloaded, system_locale))
}

/// Update theme, language and Colorblind preferences as one atomic save.
pub fn persist_appearance(
    config_dir: &Path,
    system_locale: &str,
    theme: ThemePreference,
    language: &str,
    colorblind: bool,
) -> Result<SettingsView, String> {
    persist_settings(config_dir, system_locale, |settings| {
        settings.theme = Some(theme.as_str().to_string());
        settings.lang = Some(language.to_string());
        settings.colorblind = Some(colorblind);
    })
}

/// Update gateway port and LAN switch.
pub fn persist_gateway_settings(
    config_dir: &Path,
    system_locale: &str,
    port: u16,
    lan: bool,
) -> Result<SettingsView, String> {
    if port < 1024 {
        return Err("gateway port must be between 1024 and 65535".to_string());
    }
    persist_settings(config_dir, system_locale, |settings| {
        settings.port = Some(i64::from(port));
        settings.lan = Some(lan);
    })
}

fn split_list(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    for item in value
        .split([',', '\n'])
        .map(str::trim)
        .filter(|item| !item.is_empty())
    {
        if !out.iter().any(|existing| existing == item) {
            out.push(item.to_string());
        }
    }
    out
}

fn validate_id(id: &str, noun: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 128 || id.chars().any(char::is_control) {
        return Err(format!("{noun} id must be a nonempty, control-free name"));
    }
    Ok(())
}

/// Add or update one provider, preserving unrelated document fields and
/// every stored secret not explicitly replaced by the draft.
pub fn save_provider_draft(config_dir: &Path, draft: &ProviderDraft) -> Result<(), String> {
    let path = config_dir.join(magpie_core::PROVIDERS_FILE);
    let mut document =
        load_providers(&path).map_err(|error| format!("failed to read providers.json: {error}"))?;
    let id = draft.id.trim();
    validate_id(id, "provider")?;
    if id.chars().any(char::is_whitespace) {
        return Err("provider id must not contain whitespace".to_string());
    }
    let models = split_list(&draft.models);
    let base_url = draft.base_url.trim();
    let entries = document.providers.get_or_insert_with(Vec::new);
    if draft.editing {
        let provider = entries
            .iter_mut()
            .find(|provider| provider.id.as_deref() == Some(id))
            .ok_or_else(|| format!("provider '{id}' is no longer present in providers.json"))?;
        let name = draft.name.trim();
        if !name.is_empty() {
            provider.name = Some(name.to_string());
            if provider.display_name.is_some() {
                provider.display_name = Some(name.to_string());
            }
        }
        provider.models = Some(models);
        if !base_url.is_empty() {
            provider.chat = Some(base_url.to_string());
        }
        if !draft.key.is_empty() {
            provider.key = Some(draft.key.clone());
        }
    } else {
        if entries
            .iter()
            .any(|provider| provider.id.as_deref() == Some(id))
        {
            return Err(format!("provider '{id}' already exists"));
        }
        if base_url.is_empty() {
            return Err("a new provider needs a chat base URL".to_string());
        }
        let name = draft.name.trim();
        entries.push(Provider {
            id: Some(id.to_string()),
            name: Some(if name.is_empty() { id } else { name }.to_string()),
            display_name: (!name.is_empty()).then(|| name.to_string()),
            chat: Some(base_url.to_string()),
            models: Some(models),
            key: (!draft.key.is_empty()).then(|| draft.key.clone()),
            off: Some(false),
            ..Provider::default()
        });
    }
    save_providers(&path, &document)
        .map_err(|error| format!("failed to save providers.json: {error}"))
}

/// Wire an agent to the isolated gateway URL (always rooted in `<config>/agent-root`).
pub fn wire_agent_in_isolated_root(
    config_dir: &Path,
    label: &str,
    base_url: &str,
    dry_run: bool,
) -> Result<String, String> {
    let root = config_dir.join("agent-root");
    let agent = magpie_agent::AgentKind::ALL
        .into_iter()
        .find(|kind| kind.label() == label)
        .ok_or_else(|| format!("unknown agent label: {label}"))?;
    let plan =
        magpie_agent::plan_wiring(&root, agent, base_url).map_err(|error| error.to_string())?;
    let outcome =
        magpie_agent::apply_wiring(&root, &plan, dry_run).map_err(|error| error.to_string())?;
    Ok(format!(
        "{} {} -> {} (dry_run={}, changed={}, backup={})",
        agent.label(),
        outcome.path,
        if dry_run { "planned" } else { "wired" },
        outcome.dry_run,
        outcome.changed,
        outcome.backup_path.unwrap_or_else(|| "none".to_string())
    ))
}

/// Toggle a masking setting (`secrets` or `personal`) in `settings.json`.
pub fn set_masking_flag(
    config_dir: &Path,
    system_locale: &str,
    flag: &str,
    enabled: bool,
) -> Result<SettingsView, String> {
    persist_settings(config_dir, system_locale, |settings| match flag {
        "secrets" => settings.redact = Some(enabled),
        "personal" => settings.redact_personal = Some(enabled),
        "off" => settings.masking_off = Some(enabled),
        _ => {}
    })
}

/// Export recent SQLite usage rows to `<config>/exports/usage.csv`.
pub fn export_usage_csv_to_file(
    config_dir: &Path,
    usage: &UsageAggregate,
) -> Result<String, String> {
    let out_dir = config_dir.join("exports");
    std::fs::create_dir_all(&out_dir).map_err(|error| error.to_string())?;
    let path = out_dir.join("usage.csv");
    let mut csv = String::from(
        "ts_ms,provider_id,model,protocol,prompt_tokens,completion_tokens,total_tokens,cost_usd,status\n",
    );
    for row in &usage.recent {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{:.6},{}\n",
            row.ts_ms,
            row.provider_id.as_deref().unwrap_or(""),
            row.model.as_deref().unwrap_or(""),
            row.protocol.as_deref().unwrap_or(""),
            row.prompt_tokens,
            row.completion_tokens,
            row.total_tokens,
            row.cost_usd,
            row.status.map_or_else(String::new, |s| s.to_string())
        ));
    }
    magpie_storage::write_atomic_private(&path, csv.as_bytes())
        .map_err(|error| error.to_string())?;
    Ok(path.display().to_string())
}

/// Enable or disable one provider while retaining all other fields.
pub fn set_provider_active(config_dir: &Path, id: &str, active: bool) -> Result<(), String> {
    let path = config_dir.join(magpie_core::PROVIDERS_FILE);
    let mut document =
        load_providers(&path).map_err(|error| format!("failed to read providers.json: {error}"))?;
    let provider = document
        .providers
        .as_mut()
        .and_then(|providers| {
            providers
                .iter_mut()
                .find(|provider| provider.id.as_deref() == Some(id))
        })
        .ok_or_else(|| format!("provider '{id}' is not stored in providers.json"))?;
    provider.off = Some(!active);
    save_providers(&path, &document)
        .map_err(|error| format!("failed to save providers.json: {error}"))
}

/// Add or update one routing group while preserving unknown fields.
pub fn save_group_draft(config_dir: &Path, draft: &GroupDraft) -> Result<(), String> {
    let path = config_dir.join(magpie_core::PROVIDERS_FILE);
    let mut document =
        load_providers(&path).map_err(|error| format!("failed to read providers.json: {error}"))?;
    let id = draft.id.trim();
    validate_id(id, "group")?;
    if id.chars().any(char::is_whitespace) {
        return Err("group id must not contain whitespace".to_string());
    }
    let members = split_list(&draft.members);
    let routing = (!draft.routing.trim().is_empty()).then(|| draft.routing.trim().to_string());
    let entries = document.groups.get_or_insert_with(Vec::new);
    if draft.editing {
        let group = entries
            .iter_mut()
            .find(|group| group.id.as_deref() == Some(id))
            .ok_or_else(|| format!("group '{id}' is no longer present in providers.json"))?;
        if !draft.name.trim().is_empty() {
            group.name = Some(draft.name.trim().to_string());
        }
        group.members = Some(members);
        group.routing = routing;
    } else {
        if entries.iter().any(|group| group.id.as_deref() == Some(id)) {
            return Err(format!("group '{id}' already exists"));
        }
        let name = draft.name.trim();
        entries.push(RoutingGroup {
            id: Some(id.to_string()),
            name: Some(if name.is_empty() { id } else { name }.to_string()),
            members: Some(members),
            routing,
            disabled: Some(false),
            ..RoutingGroup::default()
        });
    }
    save_providers(&path, &document)
        .map_err(|error| format!("failed to save providers.json: {error}"))
}

/// Enable or disable one routing group while retaining all other fields.
pub fn set_group_active(config_dir: &Path, id: &str, active: bool) -> Result<(), String> {
    let path = config_dir.join(magpie_core::PROVIDERS_FILE);
    let mut document =
        load_providers(&path).map_err(|error| format!("failed to read providers.json: {error}"))?;
    let group = document
        .groups
        .as_mut()
        .and_then(|groups| {
            groups
                .iter_mut()
                .find(|group| group.id.as_deref() == Some(id))
        })
        .ok_or_else(|| format!("group '{id}' is not stored in providers.json"))?;
    group.disabled = Some(!active);
    save_providers(&path, &document)
        .map_err(|error| format!("failed to save providers.json: {error}"))
}

/// Remove an installed plugin package through the Phase 2 Bun manager.
pub async fn remove_plugin_package(config_dir: PathBuf, name: String) -> Result<(), String> {
    let runtime = tokio::task::spawn_blocking(BunRuntime::require)
        .await
        .map_err(|error| format!("Bun discovery task failed: {error}"))?
        .map_err(|error| error.to_string())?;
    PackageManager::from_runtime(&config_dir, &runtime)
        .remove(&name)
        .await
        .map_err(|error| error.to_string())?;
    Ok(())
}

type RuntimeCommand = StartCommand;

#[derive(Debug)]
enum StartCommand {
    Start {
        host: String,
        port: u16,
        serves: String,
    },
    Stop,
    Shutdown,
}

#[derive(Debug, Clone, Default)]
pub struct RuntimeSnapshot {
    /// Live gateway figures.
    pub gateway: GatewaySnapshot,
    /// Monotonic completion counter for tests.
    pub generation: u64,
}

#[derive(Default)]
struct RuntimeShared {
    state: Option<Arc<GatewayState>>,
    host: Option<Arc<PluginHostManager>>,
    addr: Option<String>,
    serves: Option<String>,
    error: Option<String>,
    generation: u64,
}

/// Owns the background Tokio runtime that can start and stop one gateway.
pub struct RuntimeController {
    commands: UnboundedSender<RuntimeCommand>,
    shared: Arc<Mutex<RuntimeShared>>,
    worker: Option<JoinHandle<()>>,
    defaults: Arc<Mutex<RuntimeDefaults>>,
}

#[derive(Debug, Clone)]
struct RuntimeDefaults {
    host: String,
    port: u16,
    serves: String,
}

impl RuntimeController {
    /// Spawn the lightweight command worker. No gateway starts until requested.
    pub fn new(config_dir: PathBuf, host: String, port: u16, serves: &str) -> Self {
        let (commands, receiver) = unbounded_channel();
        let shared = Arc::new(Mutex::new(RuntimeShared::default()));
        let worker_shared = shared.clone();
        let worker = std::thread::Builder::new()
            .name("magpie-gateway-runtime".to_string())
            .spawn(move || run_runtime_worker(config_dir, receiver, worker_shared))
            .ok();
        let defaults = Arc::new(Mutex::new(RuntimeDefaults {
            host,
            port,
            serves: serves.to_string(),
        }));
        Self {
            commands,
            shared,
            worker,
            defaults,
        }
    }

    /// Request gateway start on the configured host/port.
    pub fn start(&self) {
        let defaults = self
            .defaults
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let _ = self.commands.send(RuntimeCommand::Start {
            host: defaults.host,
            port: defaults.port,
            serves: defaults.serves,
        });
    }

    /// Change the port used by the next start.
    pub fn set_port(&self, port: u16) {
        self.defaults
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .port = port;
    }

    /// Change the listen host used by the next start (for LAN sharing).
    pub fn set_host(&self, host: &str) {
        self.defaults
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .host = host.to_string();
    }

    /// Request gateway shutdown and plugin-host cleanup.
    pub fn stop(&self) {
        let _ = self.commands.send(RuntimeCommand::Stop);
    }

    /// Stop, then start with the current defaults (used after a port change).
    pub fn restart(&self) {
        self.stop();
        self.start();
    }

    /// Whether the bound listener is currently announced as running.
    pub fn is_running(&self) -> bool {
        self.shared
            .lock()
            .map(|guard| guard.state.is_some())
            .unwrap_or(false)
    }

    /// Redacted live gateway snapshot.
    pub fn snapshot(&self) -> RuntimeSnapshot {
        let (state, host, addr, error, generation) = {
            let guard = self
                .shared
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            (
                guard.state.clone(),
                guard.host.clone(),
                guard.addr.clone(),
                guard.error.clone(),
                guard.generation,
            )
        };
        let mut gateway = GatewaySnapshot {
            running: state.is_some(),
            addr,
            error,
            ..GatewaySnapshot::default()
        };
        if let Some(state) = state {
            let ledger: LedgerSnapshot = state.ledger.total_snapshot();
            gateway.providers = state.provider_ids().len();
            gateway.models = state.models().len();
            gateway.in_flight = ledger.in_flight;
            gateway.requests = ledger.requests;
            gateway.tokens = ledger.used_tokens;
            gateway.cost_usd = ledger.cost_usd;
            gateway.routing_traces = state
                .recent_traces()
                .into_iter()
                .map(|trace| RoutingTraceRow {
                    request_id: trace.request_id,
                    ts_ms: trace.ts_ms,
                    model: trace.model,
                    endpoint: trace.endpoint,
                    account: trace.account,
                    provider: trace.provider,
                    status: trace.status,
                    total_tokens: trace.total_tokens,
                    circuit_opened: trace.circuit_opened,
                })
                .collect();
        }
        if let Some(host) = host {
            let metrics = host.metrics();
            gateway.host_running = metrics.running;
            gateway.host_rss_bytes = metrics.rss_bytes;
        }
        RuntimeSnapshot {
            gateway,
            generation,
        }
    }

    /// Stop and join the worker, guaranteeing plugin-host cleanup.
    pub fn shutdown(&mut self) {
        let _ = self.commands.send(RuntimeCommand::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for RuntimeController {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_runtime_worker(
    config_dir: PathBuf,
    mut receiver: UnboundedReceiver<RuntimeCommand>,
    shared: Arc<Mutex<RuntimeShared>>,
) {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        if let Ok(mut guard) = shared.lock() {
            guard.error = Some("failed to start Tokio runtime".to_string());
            guard.generation += 1;
        }
        return;
    };
    runtime.block_on(async move {
        let mut running: Option<GatewayRuntime> = None;
        while let Some(command) = receiver.recv().await {
            match command {
                RuntimeCommand::Start { host, port, serves } => {
                    if let Some(existing) = running.take()
                        && let Err(error) = existing.shutdown().await
                        && let Ok(mut guard) = shared.lock()
                    {
                        guard.error = Some(error.to_string());
                    }
                    match GatewayRuntime::start(&config_dir, &host, port, &serves).await {
                        Ok(gateway) => {
                            if let Ok(mut guard) = shared.lock() {
                                guard.state = Some(gateway.state());
                                guard.host = Some(gateway.host_manager());
                                guard.addr = Some(gateway.addr().to_string());
                                guard.serves = Some(serves);
                                guard.error = None;
                                guard.generation += 1;
                            }
                            running = Some(gateway);
                        }
                        Err(error) => {
                            if let Ok(mut guard) = shared.lock() {
                                guard.state = None;
                                guard.host = None;
                                guard.addr = None;
                                guard.error = Some(error.to_string());
                                guard.generation += 1;
                            }
                        }
                    }
                }
                RuntimeCommand::Stop => {
                    if let Some(gateway) = running.take() {
                        let error = gateway
                            .shutdown()
                            .await
                            .err()
                            .map(|error| error.to_string());
                        if let Ok(mut guard) = shared.lock() {
                            guard.state = None;
                            guard.host = None;
                            guard.addr = None;
                            guard.error = error;
                            guard.generation += 1;
                        }
                    }
                }
                RuntimeCommand::Shutdown => {
                    if let Some(gateway) = running.take() {
                        let _ = gateway.shutdown().await;
                    }
                    if let Ok(mut guard) = shared.lock() {
                        guard.state = None;
                        guard.host = None;
                        guard.addr = None;
                        guard.generation += 1;
                    }
                    break;
                }
            }
        }
        if let Some(gateway) = running.take() {
            let _ = gateway.shutdown().await;
        }
    });
}

/// Test and acceptance helper: read and validate `gateway.json` without
/// touching the running controller.
pub fn announced_gateway(config_dir: &Path) -> Option<magpie_core::GatewayFile> {
    magpie_core::load_gateway_file(&config_dir.join(GATEWAY_FILE)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_host_and_mask_are_safe() {
        let masked = masked_key(Some("sk-abcdefgh1234"));
        assert!(masked.starts_with("sk-…"));
        assert!(!masked.contains("abcdefgh"));
        assert_eq!(masked_key(None), "");
    }
    #[test]
    fn settings_preferences_fonts_and_custom_accent_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let locale = "en-US";
        let face = |name: &str| magpie_core::settings::FontFace {
            family: Some(name.to_string()),
            name: Some(name.to_string()),
            weight: Some(400.0),
            style: Some("normal".to_string()),
            stretch: Some(100.0),
            extra: Default::default(),
        };
        let view = persist_settings(dir.path(), locale, |settings| {
            settings.accent = Some("#123abc".to_string());
            settings.ui_font = Some(face("SF Pro Text"));
            settings.code_font = Some(face("Menlo"));
            settings.quota_left = Some(true);
            settings.quota_reads = Some("manual".to_string());
            settings.currency = Some("CNY".to_string());
            settings.chinese_units = Some(true);
            settings.day_start = Some(2);
            settings.tray_no_cost = Some(false);
            settings.bare_model_i_ds = Some(true);
            settings.bare_model_i_ds_only = Some(false);
            settings.https = Some(true);
            settings.mtls = Some(true);
            settings.plain_names = Some(true);
            settings.plain_own_names = Some(true);
            settings.no_name_links = Some(false);
            settings.hide_request_text = Some(true);
            settings.agent_telemetry_off = Some(true);
            settings.china_mirror = Some(true);
            settings.no_auto_update = Some(true);
            settings.update_channel = Some("beta".to_string());
            for (key, value) in [
                ("otelExport", true),
                ("otelMetrics", true),
                ("otelAgentSessions", true),
                ("syncOnStart", true),
                ("syncEncrypt", true),
            ] {
                settings
                    .extra
                    .insert(key.to_string(), serde_json::Value::Bool(value));
            }
            settings.extra.insert(
                "backupKeep".to_string(),
                serde_json::Value::String("90".to_string()),
            );
        })
        .unwrap();
        assert_eq!(view.accent, "#123abc");
        assert_eq!(view.ui_font, "SF Pro Text");
        assert_eq!(view.code_font, "Menlo");
        assert!(view.quota_left);
        assert_eq!(view.quota_reads, "manual");
        assert_eq!(view.currency, "CNY");
        assert!(view.chinese_units);
        assert_eq!(view.day_start, 2);
        assert!(view.menu_bar_cost);
        assert_eq!(view.bare_model_ids, "both");
        assert!(view.https);
        assert!(view.mtls);
        assert!(view.plain_names);
        assert!(view.plain_own_names);
        assert!(view.name_links);
        assert!(view.hide_request_text);
        assert!(view.agent_telemetry_off);
        assert!(view.china_mirror);
        assert!(view.no_auto_update);
        assert_eq!(view.update_channel, "beta");
        assert!(view.otel_export);
        assert!(view.otel_metrics);
        assert!(view.otel_agent_sessions);
        assert!(view.sync_on_start);
        assert!(view.sync_encrypt);
        assert_eq!(view.backup_keep, "90");

        let loaded = load_settings(&dir.path().join(magpie_core::SETTINGS_FILE)).unwrap();
        let round = SettingsView::from_settings(&loaded, locale);
        assert_eq!(round.ui_font, "SF Pro Text");
        assert_eq!(round.code_font, "Menlo");
        assert_eq!(round.currency, "CNY");
        assert_eq!(round.bare_model_ids, "both");
        assert_eq!(round.backup_keep, "90");
        let palette = DataSnapshot {
            settings: round,
            ..DataSnapshot::default()
        }
        .palette(false);
        assert_eq!(palette.accent, "#123abc");
    }

    use std::fs;

    #[test]
    fn all_twelve_views_have_unique_upstream_ids() {
        let ids: std::collections::BTreeSet<_> = View::ALL.iter().map(|view| view.id()).collect();
        assert_eq!(View::ALL.len(), 12);
        assert_eq!(ids.len(), 12);
        assert_eq!(
            ids.into_iter().collect::<Vec<_>>(),
            [
                "agents",
                "artifacts",
                "gateway",
                "groups",
                "library",
                "masking",
                "plugins",
                "providers",
                "routing",
                "sessions",
                "skydive",
                "usage"
            ]
        );
    }

    #[test]
    fn snapshot_reads_real_data_and_never_copies_secrets() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(
            dir.path().join("settings.json"),
            r#"{"theme":"dark","lang":"en","colorblind":true,"port":13425,"unknown":"keep","lanKey":"synthetic-lan-secret-9"}"#,
        )
        .expect("settings");
        fs::write(
            dir.path().join("providers.json"),
            r#"{
              "providers":[{"id":"p1","name":"Provider One","key":"synthetic-key-secret-7","models":["m1"],"chat":"http://127.0.0.1:9/v1"}],
              "groups":[{"id":"g1","name":"Fast","members":["p1/m1"],"routing":"weighted"}]
            }"#,
        )
        .expect("providers");
        let snapshot = load_data_snapshot(dir.path(), &RuntimeSnapshot::default(), "zh_CN.UTF-8");
        assert_eq!(snapshot.settings.theme, ThemePreference::Dark);
        assert_eq!(snapshot.settings.effective_language, Language::En);
        assert!(snapshot.settings.colorblind);
        assert_eq!(snapshot.providers.len(), 1);
        assert_eq!(snapshot.providers[0].models, ["m1"]);
        assert_eq!(snapshot.groups[0].members, ["p1/m1"]);
        let debug = format!("{snapshot:?}");
        assert!(!debug.contains("synthetic-key-secret-7"));
        assert!(!debug.contains("synthetic-lan-secret-9"));
    }

    #[test]
    fn appearance_round_trip_preserves_unknown_fields_and_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r#"{"unknown":"preserve","githubToken":"synthetic-token-keep"}"#,
        )
        .expect("seed");
        let view = persist_appearance(
            dir.path(),
            "zh_CN.UTF-8",
            ThemePreference::Light,
            "zh",
            true,
        )
        .expect("save");
        assert_eq!(view.theme, ThemePreference::Light);
        assert_eq!(view.effective_language, Language::Zh);
        assert!(view.colorblind);
        let stored = load_settings(&path).expect("reload");
        assert_eq!(stored.extra["unknown"], "preserve");
        assert_eq!(
            stored.git_hub_token.as_deref(),
            Some("synthetic-token-keep")
        );
        assert_eq!(stored.theme.as_deref(), Some("light"));
        assert_eq!(stored.lang.as_deref(), Some("zh"));
        assert_eq!(stored.colorblind, Some(true));
    }

    #[test]
    fn provider_and_group_edits_round_trip_without_touching_secrets() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("providers.json");
        fs::write(
            &path,
            r#"{
              "futureRoot": 1,
              "providers": [{
                "id": "p1",
                "name": "Old",
                "key": "synthetic-secret-keep",
                "chat": "http://127.0.0.1:9/v1",
                "models": ["old-model"],
                "futureProvider": "keep"
              }],
              "groups": [{
                "id": "g1",
                "name": "Old group",
                "members": ["p1/old-model"],
                "routing": "priority",
                "futureGroup": true
              }]
            }"#,
        )
        .expect("seed");
        let snapshot = load_data_snapshot(dir.path(), &RuntimeSnapshot::default(), "en-US");
        let row = &snapshot.providers[0];
        let mut provider = ProviderDraft::editing(row);
        assert_eq!(provider.key, "");
        assert!(!format!("{provider:?}").contains("synthetic-secret-keep"));
        provider.name = "Renamed".to_string();
        provider.models = "new-a, new-b\nnew-a".to_string();
        save_provider_draft(dir.path(), &provider).expect("edit provider");
        set_provider_active(dir.path(), "p1", false).expect("disable provider");

        let mut group = GroupDraft::editing(&snapshot.groups[0]);
        group.routing = "weighted".to_string();
        save_group_draft(dir.path(), &group).expect("edit group");
        set_group_active(dir.path(), "g1", false).expect("disable group");

        let mut added = ProviderDraft::new();
        added.id = "p2".to_string();
        added.name = "New provider".to_string();
        added.base_url = "http://127.0.0.1:10/v1".to_string();
        added.models = "m1, m2".to_string();
        added.key = "synthetic-secret-new".to_string();
        assert!(!format!("{added:?}").contains("synthetic-secret-new"));
        save_provider_draft(dir.path(), &added).expect("add provider");

        let stored = load_providers(&path).expect("reload");
        assert_eq!(stored.extra["futureRoot"], 1);
        let first = stored
            .providers
            .as_ref()
            .unwrap()
            .iter()
            .find(|provider| provider.id.as_deref() == Some("p1"))
            .unwrap();
        assert_eq!(first.name.as_deref(), Some("Renamed"));
        assert_eq!(
            first.key.as_deref(),
            Some("synthetic-secret-keep"),
            "an empty edit key must preserve the stored credential"
        );
        assert_eq!(first.chat.as_deref(), Some("http://127.0.0.1:9/v1"));
        assert_eq!(first.models.as_deref().unwrap(), ["new-a", "new-b"]);
        assert_eq!(first.off, Some(true));
        assert_eq!(first.extra["futureProvider"], "keep");
        let group = &stored.groups.as_ref().unwrap()[0];
        assert_eq!(group.routing.as_deref(), Some("weighted"));
        assert_eq!(group.disabled, Some(true));
        assert_eq!(group.extra["futureGroup"], true);
        let debug = format!("{stored:?}");
        assert!(!debug.contains("synthetic-secret"));
    }

    #[test]
    fn controller_starts_reports_and_stops_gateway() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut controller =
            RuntimeController::new(dir.path().to_path_buf(), "127.0.0.1".to_string(), 0, "test");
        controller.start();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let snapshot = controller.snapshot();
            if snapshot.gateway.running {
                assert!(snapshot.gateway.addr.is_some());
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "gateway start timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        controller.stop();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while controller.is_running() {
            assert!(
                std::time::Instant::now() < deadline,
                "gateway stop timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        controller.shutdown();
    }
}
