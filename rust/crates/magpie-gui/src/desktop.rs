//! Pure-CPU iced desktop shell, menu-bar daemon and close lifecycle.

use std::fmt;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use iced::widget::{button, column, container, row, scrollable, space, svg, text, text_input};
use iced::window::{self, screenshot::Screenshot};
use iced::{
    Alignment, Background, Border, Color, Element, Font, Length, Padding, Shadow, Size,
    Subscription, Task, Theme, Vector,
};
use magpie_core::load_settings;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::catalogs::{
    CatalogLoadResult, CatalogState, PluginExtras, fetch_plugin_extras, fetch_plugin_icon,
    load_catalogs,
};
use crate::design_tokens::{SemanticPalette, ThemePreference, iced_color};
use crate::desktop_backend::{
    DataSnapshot, GroupDraft, GroupRow, PluginRow, ProviderDraft, ProviderRow, RuntimeController,
    SettingsView, View, export_usage_csv_to_file, load_data_snapshot, persist_appearance,
    persist_gateway_settings, persist_settings, remove_plugin_package, save_group_draft,
    save_provider_draft, set_group_active, set_masking_flag, set_provider_active,
    wire_agent_in_isolated_root,
};
use crate::icons::IconCache;
use crate::ramuse::{MemorySample, sample_current_process};
use crate::uilang::{Language, TextKey, env_locale, parse_apple_languages, text as tr};
use modals::{ModalKind, ModalState};

mod modals;
mod pages;

const WINDOW_WIDTH: f32 = 1180.0;
const WINDOW_HEIGHT: f32 = 760.0;
const SIDEBAR_WIDTH: f32 = 212.0;
const TOPBAR_HEIGHT: f32 = 46.0;
const FINAL_CLOSE_DWELL: Duration = Duration::from_secs(10);

/// Launch mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopMode {
    /// Open the main window on launch.
    Gui,
    /// Start as a menu-bar-only `LSUIElement` daemon.
    Tray,
}

/// Isolated desktop launch configuration.
#[derive(Debug, Clone)]
pub struct DesktopConfig {
    /// Explicit config directory. Callers must resolve it from
    /// `--config-dir` or `MAGPIE_CONFIG_DIR`; the GUI never falls back to
    /// the real `~/.config/magpie`.
    pub config_dir: PathBuf,
    /// Gateway host.
    pub host: String,
    /// Gateway port.
    pub port: u16,
    /// Window or tray start.
    pub mode: DesktopMode,
    /// Start the gateway immediately.
    pub auto_start_gateway: bool,
    /// Optional deterministic tour directory for native acceptance runs.
    pub tour_dir: Option<PathBuf>,
    /// Exit gracefully after the screenshot tour completes.
    pub tour_exit: bool,
    /// Deterministic open/close cycles used by the memory acceptance harness.
    pub close_rounds: usize,
    /// Delay used between open and close (and between close and reopen).
    pub cycle_delay: Duration,
    /// Marker log for the open/close acceptance harness.
    pub cycle_log: Option<PathBuf>,
    /// Exit after the final ten-second close dwell.
    pub cycle_exit: bool,
}

impl DesktopConfig {
    /// Construct a desktop configuration for an already-isolated directory.
    pub fn new(
        config_dir: impl Into<PathBuf>,
        host: impl Into<String>,
        port: u16,
        mode: DesktopMode,
    ) -> Self {
        let tour_dir = std::env::var_os("MAGPIE_PHASE3_SHOT_DIR").map(PathBuf::from);
        let close_rounds = std::env::var("MAGPIE_PHASE3_CLOSE_ROUNDS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        let cycle_delay_ms = std::env::var("MAGPIE_PHASE3_CYCLE_DELAY_MS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(900);
        let cycle_log = std::env::var_os("MAGPIE_PHASE3_CYCLE_LOG").map(PathBuf::from);
        let tour_exit = std::env::var("MAGPIE_PHASE3_TOUR_EXIT").as_deref() == Ok("1");
        let cycle_exit = std::env::var("MAGPIE_PHASE3_CYCLE_EXIT").as_deref() == Ok("1");
        Self {
            config_dir: config_dir.into(),
            host: host.into(),
            port,
            mode,
            auto_start_gateway: true,
            tour_dir,
            tour_exit,
            close_rounds,
            cycle_delay: Duration::from_millis(cycle_delay_ms),
            cycle_log,
            cycle_exit,
        }
    }
}

/// Secret editor value whose debug representation never prints the secret.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SecretText(String);

impl SecretText {
    /// Borrow the underlying input value for rendering or saving.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretText {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("<redacted>")
    }
}

/// Error-free marker shared by a UI state and its tests.
#[derive(Debug, Clone, Default)]
pub struct DropSignal(Arc<AtomicBool>);

impl DropSignal {
    /// Whether the owning UI state has been dropped.
    pub fn is_dropped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    fn arm(&self) {
        self.0.store(false, Ordering::SeqCst);
    }

    fn trigger(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Evidence recorded when a window is closed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CloseReport {
    /// Whether a UI state existed before the close request.
    pub had_ui: bool,
    /// Decoded icon cache entries before close.
    pub icons_before: usize,
    /// Decoded icon cache entries after explicit clear/drop.
    pub icons_after: usize,
    /// Whether the UI-state Drop ran.
    pub ui_dropped: bool,
    /// Whether a window id existed.
    pub had_window: bool,
}

/// Settings tabs in upstream order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    /// General.
    #[default]
    General,
    /// Allowances.
    Allowances,
    /// Network and sharing.
    Network,
    /// Models.
    Models,
    /// Privacy and security.
    Privacy,
    /// Observability.
    Observability,
    /// Sync and backup.
    Sync,
    /// Plugins.
    Plugins,
    /// About.
    About,
}

impl SettingsTab {
    /// Every tab.
    pub const ALL: [SettingsTab; 9] = [
        SettingsTab::General,
        SettingsTab::Allowances,
        SettingsTab::Network,
        SettingsTab::Models,
        SettingsTab::Privacy,
        SettingsTab::Observability,
        SettingsTab::Sync,
        SettingsTab::Plugins,
        SettingsTab::About,
    ];

    const fn key(self) -> TextKey {
        match self {
            Self::General => TextKey::General,
            Self::Allowances => TextKey::Allowances,
            Self::Network => TextKey::NetworkSharing,
            Self::Models => TextKey::Models,
            Self::Privacy => TextKey::PrivacySecurity,
            Self::Observability => TextKey::Observability,
            Self::Sync => TextKey::SyncBackup,
            Self::Plugins => TextKey::Plugins,
            Self::About => TextKey::About,
        }
    }
}

#[derive(Debug)]
enum EditorState {
    Provider(ProviderDraft),
    Group(GroupDraft),
}

/// All state owned by an open window. `DesktopApp::ui` takes this to `None`
/// on close so every draft, search buffer and SVG handle drops together.
pub struct DesktopUiState {
    /// Isolated config directory used for explicit saves.
    pub config_dir: PathBuf,
    /// System locale snapshot used for language resolution.
    pub system_locale: String,
    /// Current primary view.
    pub view: View,
    /// Whether Settings is open.
    pub settings_open: bool,
    /// Whether the sidebar is folded to a narrow rail.
    pub sidebar_collapsed: bool,
    /// Active Settings tab.
    pub settings_tab: SettingsTab,
    /// Active Library sub-tab (Instructions / Memory / MCP / Skills).
    pub library_tab: usize,
    /// Active Usage sub-tab (Overview / Requests / Sessions / Context).
    pub usage_tab: usize,
    /// Active Plugins sub-tab (Built-in / Discover / Installed).
    pub plugins_tab: usize,
    /// Active Masking view (By request / By value / Live).
    pub masking_tab: usize,
    /// Selected Usage time range.
    pub usage_range: usize,
    /// Whether the collapsed turned-off providers group is open.
    pub providers_show_disabled: bool,
    /// Whether the routing-group Advanced fold is open.
    pub groups_advanced_open: bool,
    /// Whether the remaining agents fold is open.
    pub agents_show_rest: bool,
    /// Whether the Quick start card was dismissed.
    pub quick_start_hidden: bool,
    /// Whether provider account keys are masked in the list.
    pub accounts_masked: bool,
    /// Whether the custom accent colour editor is open.
    pub accent_custom_open: bool,
    /// Draft hex for the custom accent colour.
    pub accent_draft: String,
    /// Plugin install input draft.
    pub install_draft: String,
    /// Search/filter draft.
    pub search: String,
    /// Port editor draft.
    pub port_draft: String,
    /// Field-level error shown below the gateway port input.
    port_error: Option<String>,
    /// Active inline add/edit editor, if any.
    editor: Option<EditorState>,
    /// Validation or persistence error beside the active editor.
    editor_error: Option<String>,
    /// Redacted data snapshot.
    pub snapshot: DataSnapshot,
    /// Official online catalogs (plugins, partners, models.dev, library).
    pub catalogs: CatalogState,
    /// Active modal / sheet / drawer, if any.
    pub modal: Option<ModalState>,
    /// Plugin Discover source filter index.
    pub plugins_source: usize,
    /// Plugin Discover sort order index.
    pub plugins_sort: usize,
    /// Lazy, bounded SVG handle cache.
    pub icons: IconCache,
    /// Last status/toast text.
    pub status: Option<String>,
    drop_signal: DropSignal,
}

impl DesktopUiState {
    /// Construct a window state from a redacted snapshot.
    pub fn new(
        config_dir: PathBuf,
        system_locale: String,
        snapshot: DataSnapshot,
        drop_signal: DropSignal,
    ) -> Self {
        drop_signal.arm();
        let port_draft = snapshot.settings.port.to_string();
        let mut ui = Self {
            config_dir,
            system_locale,
            view: View::Providers,
            settings_open: false,
            sidebar_collapsed: std::env::var("MAGPIE_START_COLLAPSED").as_deref() == Ok("1"),
            settings_tab: SettingsTab::General,
            library_tab: 2,
            usage_tab: 0,
            plugins_tab: 1,
            masking_tab: 0,
            usage_range: 0,
            providers_show_disabled: false,
            groups_advanced_open: false,
            agents_show_rest: false,
            quick_start_hidden: false,
            accounts_masked: true,
            accent_custom_open: false,
            accent_draft: String::new(),
            install_draft: String::new(),
            search: String::new(),
            port_draft,
            port_error: None,
            editor: None,
            editor_error: None,
            snapshot,
            catalogs: CatalogState::default(),
            modal: None,
            plugins_source: 0,
            plugins_sort: 0,
            icons: IconCache::default(),
            status: None,
            drop_signal,
        };
        ui.preload_view_icons();
        ui
    }

    /// Activate one of the 12 views.
    pub fn activate(&mut self, view: View) {
        self.view = view;
        self.settings_open = false;
        self.search.clear();
        self.editor = None;
        self.editor_error = None;
        self.preload_view_icons();
    }

    /// Open Settings and its chosen tab.
    /// Fold or unfold the sidebar rail when the header toggle is pressed.
    fn toggle_sidebar_collapsed(&mut self) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
    }

    pub fn open_settings(&mut self, tab: SettingsTab) {
        self.settings_open = true;
        self.settings_tab = tab;
        self.search.clear();
        self.editor = None;
        self.editor_error = None;
        self.icons.get("magpie.svg");
    }

    fn preload_view_icons(&mut self) {
        self.icons.get("magpie.svg");
        for fallback in [
            "deepseek-color.svg",
            "openai.svg",
            "anthropic.svg",
            "github.svg",
            "google-color.svg",
            "meta-color.svg",
        ] {
            self.icons.get(fallback);
        }
        for name in [
            "agents",
            "sessions",
            "library",
            "artifacts",
            "providers",
            "routing",
            "groups",
            "gateway",
            "usage",
            "masking",
            "plugins",
            "skydive",
            "bird",
            "gear",
            "sync",
            "toggle",
            "lib-router",
            "lib-library",
            "lib-discover",
            "lib-pulse",
            "toggle-empty",
        ] {
            self.icons.get_nav(name);
        }
        if self.view == View::Providers {
            let names: Vec<String> = self
                .snapshot
                .providers
                .iter()
                .filter_map(|provider| provider.icon.as_deref())
                .map(normalize_icon_name)
                .take(16)
                .collect();
            self.icons.get_many(names.iter().map(String::as_str));
        }
    }

    /// Providers matching the current search, ignoring credentials.
    pub fn filtered_providers(&self) -> Vec<&ProviderRow> {
        self.snapshot
            .providers
            .iter()
            .filter(|provider| self.provider_matches(provider, &self.search))
            .collect()
    }

    fn provider_matches(&self, provider: &ProviderRow, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        provider.id.to_lowercase().contains(&query)
            || provider.name.to_lowercase().contains(&query)
            || provider
                .models
                .iter()
                .any(|model| model.to_lowercase().contains(&query))
            || provider
                .protocols
                .iter()
                .any(|protocol| protocol.to_lowercase().contains(&query))
    }

    /// Groups matching the current search.
    pub fn filtered_groups(&self) -> Vec<&GroupRow> {
        let query = self.search.trim().to_lowercase();
        self.snapshot
            .groups
            .iter()
            .filter(|group| {
                query.is_empty()
                    || group.id.to_lowercase().contains(&query)
                    || group.name.to_lowercase().contains(&query)
                    || group
                        .routing
                        .as_deref()
                        .is_some_and(|routing| routing.to_lowercase().contains(&query))
                    || group
                        .members
                        .iter()
                        .any(|member| member.to_lowercase().contains(&query))
            })
            .collect()
    }

    /// Plugins matching the current search.
    pub fn filtered_plugins(&self) -> Vec<&PluginRow> {
        let query = self.search.trim().to_lowercase();
        self.snapshot
            .plugins
            .iter()
            .filter(|plugin| query.is_empty() || plugin.name.to_lowercase().contains(&query))
            .collect()
    }

    /// Save theme, language and Colorblind fields while preserving all other
    /// `settings.json` fields.
    pub fn save_appearance(
        &mut self,
        theme: ThemePreference,
        language: &str,
        colorblind: bool,
    ) -> Result<(), String> {
        match persist_appearance(
            &self.config_dir,
            &self.system_locale,
            theme,
            language,
            colorblind,
        ) {
            Ok(settings) => {
                self.snapshot.settings = settings;
                self.status = Some(tr(self.lang(), TextKey::Saved).to_string());
                Ok(())
            }
            Err(error) => {
                self.status = Some(error.clone());
                Err(error)
            }
        }
    }

    /// Save reduce-motion while retaining other settings.
    pub fn save_reduce_motion(&mut self, enabled: bool) -> Result<(), String> {
        let result = persist_settings(&self.config_dir, &self.system_locale, |settings| {
            settings.reduce_motion = Some(enabled);
        });
        match result {
            Ok(settings) => {
                self.snapshot.settings = settings;
                Ok(())
            }
            Err(error) => {
                self.status = Some(error.clone());
                Err(error)
            }
        }
    }

    /// Validate and save the port draft.
    pub fn save_port_draft(&mut self) -> Result<u16, String> {
        let parsed = self
            .port_draft
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|port| *port >= 1024)
            .ok_or_else(|| "网关端口必须在 1024 到 65535 之间".to_string());
        let port = match parsed {
            Ok(port) => port,
            Err(error) => {
                self.port_error = Some(error.clone());
                return Err(error);
            }
        };
        let lan = self.snapshot.settings.lan;
        match persist_gateway_settings(&self.config_dir, &self.system_locale, port, lan) {
            Ok(settings) => {
                self.snapshot.settings = settings;
                self.port_error = None;
                self.status = Some(tr(self.lang(), TextKey::Saved).to_string());
                Ok(port)
            }
            Err(error) => {
                self.port_error = Some(error.clone());
                self.status = Some(error.clone());
                Err(error)
            }
        }
    }

    /// Save the LAN sharing switch.
    pub fn save_lan(&mut self, lan: bool) -> Result<(), String> {
        let port = self.snapshot.settings.port;
        match persist_gateway_settings(&self.config_dir, &self.system_locale, port, lan) {
            Ok(settings) => {
                self.snapshot.settings = settings;
                Ok(())
            }
            Err(error) => {
                self.status = Some(error.clone());
                Err(error)
            }
        }
    }

    /// Effective language.
    pub fn lang(&self) -> Language {
        self.snapshot.settings.effective_language
    }

    fn set_port_error(&mut self, error: String) {
        self.port_error = Some(error.clone());
        self.status = Some(error);
    }

    fn open_provider_editor(&mut self, row: Option<&ProviderRow>) {
        self.editor = Some(EditorState::Provider(
            row.map(ProviderDraft::editing).unwrap_or_default(),
        ));
        self.editor_error = None;
    }

    fn open_group_editor(&mut self, row: Option<&GroupRow>) {
        self.editor = Some(EditorState::Group(
            row.map(GroupDraft::editing).unwrap_or_default(),
        ));
        self.editor_error = None;
    }

    fn close_editor(&mut self) {
        self.editor = None;
        self.editor_error = None;
    }
}

impl Drop for DesktopUiState {
    fn drop(&mut self) {
        self.icons.clear();
        self.drop_signal.trigger();
    }
}

/// Root iced daemon state. Only lightweight gateway/tray values live here.
pub struct DesktopApp {
    config: DesktopConfig,
    runtime: RuntimeController,
    appearance: SettingsView,
    system_locale: String,
    system_is_dark: bool,
    ui: Option<DesktopUiState>,
    window: Option<window::Id>,
    tray: Option<TrayState>,
    last_close: CloseReport,
    last_drop_signal: DropSignal,
    pending_runtime: Option<PendingRuntime>,
    tray_status: Option<String>,
    tour: Option<TourState>,
    cycle: Option<WindowCycleState>,
}

#[derive(Debug, Clone, Copy)]
struct PendingRuntime {
    target_running: bool,
    started: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CyclePhase {
    AwaitingOpen,
    OpenHold,
    Closing,
    ClosedWait,
    FinalDwell,
    Complete,
}

struct WindowCycleState {
    rounds: usize,
    completed: usize,
    delay: Duration,
    phase: CyclePhase,
    deadline: Option<Instant>,
    started: Instant,
    log_path: PathBuf,
    exit_when_done: bool,
}

impl WindowCycleState {
    fn new(rounds: usize, delay: Duration, log_path: PathBuf, exit_when_done: bool) -> Self {
        let state = Self {
            rounds,
            completed: 0,
            delay,
            phase: CyclePhase::AwaitingOpen,
            deadline: None,
            started: Instant::now(),
            log_path,
            exit_when_done,
        };
        state.log("cycle_start");
        state
    }

    fn log(&self, event: &str) {
        let elapsed = self.started.elapsed().as_millis();
        let rss = sample_current_process()
            .map(|sample| sample.rss_bytes / 1024)
            .unwrap_or(0);
        if let Some(parent) = self.log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_path)
        {
            let _ = writeln!(
                file,
                "{elapsed}ms rss_kib={rss} round={} {event}",
                self.completed
            );
            let _ = file.flush();
        }
    }
}

struct TrayState {
    _icon: TrayIcon,
    gateway_item: MenuItem,
    theme_item: MenuItem,
    rss_item: MenuItem,
    open_item: MenuItem,
    quit_item: MenuItem,
}

impl TrayState {
    fn refresh_labels(&self, appearance: &SettingsView, running: bool, rss: Option<&MemorySample>) {
        let lang = appearance.effective_language;
        self.open_item.set_text(tr(lang, TextKey::OpenMainWindow));
        self.gateway_item.set_text(if running {
            tr(lang, TextKey::StopGateway)
        } else {
            tr(lang, TextKey::StartGateway)
        });
        let theme = match appearance.theme {
            ThemePreference::Light => tr(lang, TextKey::Light),
            ThemePreference::Dark => tr(lang, TextKey::Dark),
            ThemePreference::System => tr(lang, TextKey::System),
        };
        self.theme_item
            .set_text(format!("{} · {theme}", tr(lang, TextKey::ToggleTheme)));
        self.rss_item.set_text(match rss {
            Some(sample) => format!("内存 · {:.1} MiB", sample.rss_mib()),
            None => tr(lang, TextKey::ViewRss).to_string(),
        });
        self.quit_item.set_text(tr(lang, TextKey::Quit));
    }
}

/// Messages driving the daemon.
#[derive(Debug, Clone)]
pub enum Message {
    /// Build the tray after the winit event loop has started.
    InitTray,
    /// Resolve system appearance once.
    SystemTheme(iced::theme::Mode),
    /// Refresh runtime/config data.
    Refresh,
    /// Poll a pending start/stop transition.
    PollRuntime,
    /// Navigate to a primary view.
    Navigate(View),
    /// Fold or unfold the sidebar rail.
    ToggleSidebar,
    /// Open Settings on a tab.
    OpenSettings(SettingsTab),
    /// Select a Library sub-tab.
    SelectLibraryTab(usize),
    /// Select a Usage sub-tab.
    SelectUsageTab(usize),
    /// Select a Plugins sub-tab.
    SelectPluginsTab(usize),
    /// Select a Masking view.
    SelectMaskingTab(usize),
    /// Select a Usage time range.
    UsageRangeChosen(usize),
    /// Expand or fold the turned-off providers group.
    ToggleDisabledProviders,
    /// Expand or fold the routing-group Advanced section.
    ToggleGroupsAdvanced,
    /// Expand or fold the remaining agents.
    ToggleAgentsRest,
    /// Dismiss the Agents quick-start card.
    HideQuickStart,
    /// Toggle the provider-key masking preview.
    ToggleAccountsMasked,
    /// Background catalog load finished.
    CatalogsLoaded(CatalogLoadResult),
    /// Request an explicit catalog reload.
    LoadCatalogs,
    /// Choose the plugin Discover source filter.
    PluginsSourceChosen(usize),
    /// Choose the plugin Discover sort order.
    PluginsSortChosen(usize),
    /// Fill the plugin install box from an official market card.
    InstallFromMarket(String),
    /// Open a modal / sheet / drawer.
    OpenModal(ModalKind),
    /// Close the active modal.
    CloseModal,
    /// Update the active modal search/filter query.
    ModalQueryChanged(String),
    /// Update the active modal primary draft input.
    ModalDraftChanged(String),
    /// Select an item inside the active modal.
    ModalSelect(usize),
    /// Run the active modal's primary action.
    ModalPrimaryAction,
    /// Run a secondary action inside the active modal.
    ModalSecondaryAction,
    /// Run a destructive action inside the active modal.
    ModalDangerAction,
    /// Close the modal and dispatch a palette result.
    PaletteAction(Box<Message>),
    /// Result of a lazy remote icon fetch.
    IconFetched(String, Result<Vec<u8>, String>),
    /// Result of an on-demand plugin README/npm metadata fetch.
    PluginExtrasLoaded(String, PluginExtras),
    /// Persist the chosen accent colour.
    AccentChosen(String),
    /// Persist the automatic routing-group preference.
    GroupAutoToggled(bool),
    /// Persist the agent-list naming mode for routing groups.
    GroupSuffixChosen(String),
    /// Persist the rate-limit behaviour for routing groups.
    GroupSinkChosen(bool),
    /// Persist the first-token patience seconds for routing groups.
    GroupFirstTokenChosen(i64),
    /// Persist the busy-member patience seconds for routing groups.
    GroupPatienceChosen(i64),
    /// Persist the plugin registry mirror switch.
    PluginMirrorToggled(bool),
    /// Update the plugin install input draft.
    InstallDraftChanged(String),
    /// Persist whether routing savings are shown.
    SavingsToggled(bool),
    /// Persist the UI font family choice.
    UiFontChosen(String),
    /// Persist the code font family choice.
    CodeFontChosen(String),
    /// Open or close the custom accent colour editor.
    AccentCustomToggle,
    /// Update the custom accent hex draft.
    AccentDraftChanged(String),
    /// Copy a short text value to the system clipboard.
    CopyText(String),
    /// Apply the custom accent hex draft.
    AccentApplyCustom,
    /// Persist the menu-bar quota visibility preference.
    MenuBarQuotaToggled(bool),
    /// Persist the menu-bar cost preference.
    MenuBarCostToggled(bool),
    /// Persist whether remaining (true) or used (false) quota is shown.
    QuotaDisplayChosen(bool),
    /// Persist the quota refresh policy (`auto` or `manual`).
    QuotaRefreshChosen(String),
    /// Persist the display currency (`USD` or `CNY`).
    CurrencyChosen(String),
    /// Persist Chinese numeric units.
    UnitsChosen(bool),
    /// Persist the hour a usage day starts.
    DayStartChosen(i64),
    /// Persist the bare model id mode (`off` / `both` / `only`).
    BareModelIdsChosen(String),
    /// Persist the HTTPS listener preference.
    HttpsToggled(bool),
    /// Persist the mutual TLS preference.
    MtlsToggled(bool),
    /// Persist plain model names.
    PlainNamesToggled(bool),
    /// Persist plain names for own models.
    PlainOwnNamesToggled(bool),
    /// Persist clickable model name links.
    NameLinksToggled(bool),
    /// Persist hiding request bodies.
    HideRequestTextToggled(bool),
    /// Persist turning off every agent's telemetry.
    AgentTelemetryOffToggled(bool),
    /// Persist masking account names.
    HideNamesToggled(bool),
    /// Persist OTLP export.
    OtelExportToggled(bool),
    /// Persist OTLP metrics export.
    OtelMetricsToggled(bool),
    /// Persist tracing agents' own sessions.
    OtelAgentSessionsToggled(bool),
    /// Persist syncing on start.
    SyncOnStartToggled(bool),
    /// Persist encrypted backups.
    SyncEncryptToggled(bool),
    /// Persist backup retention days.
    BackupKeepChosen(String),
    /// Persist the China mirror preference.
    ChinaMirrorToggled(bool),
    /// Persist disabling automatic updates.
    NoAutoUpdateToggled(bool),
    /// Persist the update channel.
    UpdateChannelChosen(String),
    /// Change search or filter draft.
    SearchChanged(String),
    /// Change port draft.
    PortChanged(String),
    /// Commit port draft.
    SavePort,
    /// Change UI text scale percentage.
    TextSizeChosen(i64),
    /// Change tray click behavior.
    TrayBehaviorChosen(String),
    /// Change increased contrast.
    ContrastToggled(bool),
    /// Toggle decorative loading bird.
    BirdToggled(bool),
    /// Change Dock visibility behavior.
    DockChosen(String),
    /// Toggle LAN sharing.
    LanToggled(bool),
    /// Choose theme.
    ThemeChosen(ThemePreference),
    /// Choose language.
    LanguageChosen(String),
    /// Toggle Colorblind mode.
    ColorblindToggled(bool),
    /// Toggle Reduce motion.
    ReduceMotionToggled(bool),
    /// Open the main window.
    OpenWindow,
    /// Window creation finished.
    WindowReady(window::Id),
    /// User requested close of a window.
    CloseRequested(window::Id),
    /// Window was destroyed.
    Closed(window::Id),
    /// Gateway toggle from tray/menu.
    ToggleGateway,
    /// Explicit gateway start.
    StartGateway,
    /// Explicit gateway stop.
    StopGateway,
    /// Restart a running (or currently stopped) gateway.
    RestartGateway,
    /// Open an inline editor for the given provider.
    EditProvider(String),
    /// Open a blank provider editor.
    AddProvider,
    /// Toggle one configured provider.
    ToggleProvider(String),
    /// Provider id draft changed.
    ProviderIdChanged(String),
    /// Provider name draft changed.
    ProviderNameChanged(String),
    /// Provider base URL changed.
    ProviderBaseUrlChanged(String),
    /// Provider models changed.
    ProviderModelsChanged(String),
    /// Provider key changed.
    ProviderKeyChanged(SecretText),
    /// Commit the inline provider editor.
    SaveProviderDraft,
    /// Open a blank routing-group editor.
    AddGroup,
    /// Open an inline editor for the given routing group.
    EditGroup(String),
    /// Toggle one configured routing group.
    ToggleGroup(String),
    /// Group id draft changed.
    GroupIdChanged(String),
    /// Group name draft changed.
    GroupNameChanged(String),
    /// Group members changed.
    GroupMembersChanged(String),
    /// Group routing strategy changed.
    GroupRoutingChanged(String),
    /// Commit the inline group editor.
    SaveGroupDraft,
    /// Close the active inline editor.
    CloseEditor,
    /// Remove an installed plugin package.
    PluginRemove(String),
    /// Result of an asynchronous plugin mutation.
    PluginMutationFinished(Result<(), String>),
    /// Sample RSS now.
    SampleRss,
    /// Tray menu event id.
    TrayMenu(String),
    /// Primary click on the menu-bar icon while it opens the main window.
    TrayIconClicked,
    /// Screenshot result from the native renderer.
    ShotReady(Screenshot),
    /// Deterministic tour tick.
    TourTick,
    /// Deterministic window open/close acceptance tick.
    CycleTick,
    /// Quit after graceful gateway shutdown.
    Quit,
    /// Wire one agent by its display label inside the isolated agent root.
    WireAgent(String),
    /// Toggle masking flag ("secrets" or "personal").
    MaskingFlagToggled(&'static str, bool),
    /// Export usage records to `<config>/exports/usage.csv`.
    ExportUsageCsv,
}

struct TourStep {
    action: Message,
    capture: Option<String>,
}

struct TourState {
    dir: PathBuf,
    steps: std::collections::VecDeque<TourStep>,
    pending_capture: Option<String>,
    in_flight: Option<String>,
    settle_ticks: u8,
    complete: bool,
    log: Vec<String>,
}

impl TourState {
    fn new(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        let mut steps = std::collections::VecDeque::new();
        let representative = |view: View| match view {
            View::Agents => Some("agents"),
            View::Sessions => Some("sessions"),
            View::Library => Some("library"),
            View::Artifacts => Some("artifacts"),
            View::Providers => Some("providers"),
            View::Routing => Some("routing"),
            View::Groups => Some("groups"),
            View::Gateway => Some("gateway"),
            View::Usage => Some("usage"),
            View::Masking => Some("masking"),
            View::Plugins => Some("plugins"),
            View::Skydive => Some("skydive"),
        };

        steps.push_back(TourStep {
            action: Message::ThemeChosen(ThemePreference::Light),
            capture: None,
        });
        for view in View::ALL {
            steps.push_back(TourStep {
                action: Message::Navigate(view),
                capture: representative(view).map(|name| format!("light_{name}.png")),
            });
        }
        steps.push_back(TourStep {
            action: Message::OpenSettings(SettingsTab::General),
            capture: Some("light_settings.png".to_string()),
        });

        let rounds = [
            (ThemePreference::Dark, Some("dark")),
            (ThemePreference::Dark, None),
            (ThemePreference::System, None),
            (ThemePreference::Light, None),
        ];
        for (theme, capture_prefix) in rounds {
            steps.push_back(TourStep {
                action: Message::ThemeChosen(theme),
                capture: None,
            });
            for view in View::ALL {
                steps.push_back(TourStep {
                    action: Message::Navigate(view),
                    capture: capture_prefix.and_then(|prefix| {
                        representative(view).map(|name| format!("{prefix}_{name}.png"))
                    }),
                });
            }
            for tab in SettingsTab::ALL {
                steps.push_back(TourStep {
                    action: Message::OpenSettings(tab),
                    capture: (capture_prefix.is_some() && tab == SettingsTab::General)
                        .then(|| format!("{}_settings.png", capture_prefix.unwrap_or("dark"))),
                });
            }
        }
        if std::env::var("MAGPIE_PHASE8_MODAL_TOUR").as_deref() == Ok("1") {
            steps.clear();
            let modals: Vec<(&str, Option<SettingsTab>, Option<View>, ModalKind)> = vec![
                (
                    "add_provider",
                    None,
                    Some(View::Providers),
                    ModalKind::AddProvider,
                ),
                (
                    "provider_detail",
                    None,
                    Some(View::Providers),
                    ModalKind::ProviderDetail("openai".to_string()),
                ),
                (
                    "command_palette",
                    None,
                    Some(View::Providers),
                    ModalKind::CommandPalette,
                ),
                (
                    "plugin_detail",
                    None,
                    Some(View::Plugins),
                    ModalKind::PluginDetail("RSSHub".to_string()),
                ),
                ("new_group", None, Some(View::Groups), ModalKind::NewGroup),
                (
                    "group_market",
                    None,
                    Some(View::Groups),
                    ModalKind::GroupMarket,
                ),
                (
                    "agent_detail",
                    None,
                    Some(View::Agents),
                    ModalKind::AgentDetail("Claude Code".to_string()),
                ),
                (
                    "agents_manage",
                    None,
                    Some(View::Agents),
                    ModalKind::AgentsManage,
                ),
                (
                    "masking_demo",
                    None,
                    Some(View::Masking),
                    ModalKind::MaskingDemo,
                ),
                (
                    "accent_custom",
                    Some(SettingsTab::General),
                    None,
                    ModalKind::AccentCustom,
                ),
                (
                    "mcp_discover",
                    None,
                    Some(View::Library),
                    ModalKind::McpDiscover,
                ),
                ("mcp_calls", None, Some(View::Library), ModalKind::McpDetail),
                ("api_keys", None, Some(View::Gateway), ModalKind::ApiKeys),
                (
                    "import_artifact",
                    None,
                    Some(View::Artifacts),
                    ModalKind::ImportArtifact,
                ),
                (
                    "share_server",
                    None,
                    Some(View::Artifacts),
                    ModalKind::ShareServer,
                ),
                (
                    "session_detail",
                    None,
                    Some(View::Sessions),
                    ModalKind::SessionDetail("none".to_string()),
                ),
                ("backup", None, Some(View::Library), ModalKind::Backup),
                (
                    "gateway_connect",
                    None,
                    Some(View::Gateway),
                    ModalKind::GatewayConnect,
                ),
                (
                    "settings_features",
                    Some(SettingsTab::General),
                    None,
                    ModalKind::SettingsFeatures,
                ),
                (
                    "plugin_uninstall",
                    None,
                    Some(View::Plugins),
                    ModalKind::PluginUninstall("rsshub".to_string()),
                ),
            ];
            for theme in [ThemePreference::Light, ThemePreference::Dark] {
                let prefix = if theme == ThemePreference::Light {
                    "light"
                } else {
                    "dark"
                };
                steps.push_back(TourStep {
                    action: Message::ThemeChosen(theme),
                    capture: None,
                });
                for (name, settings_tab, view, kind) in &modals {
                    let action = if let Some(tab) = settings_tab {
                        Message::OpenSettings(*tab)
                    } else if let Some(view) = view {
                        Message::Navigate(*view)
                    } else {
                        Message::CloseModal
                    };
                    steps.push_back(TourStep {
                        action,
                        capture: None,
                    });
                    steps.push_back(TourStep {
                        action: Message::OpenModal(kind.clone()),
                        capture: Some(format!("{prefix}_{name}.png")),
                    });
                }
                steps.push_back(TourStep {
                    action: Message::CloseModal,
                    capture: None,
                });
            }
        }
        Self {
            dir,
            steps,
            pending_capture: None,
            in_flight: None,
            settle_ticks: 0,
            complete: false,
            log: Vec::new(),
        }
    }

    fn write_log(&self) {
        let _ = std::fs::write(self.dir.join("tour.log"), self.log.join("\n") + "\n");
    }
}

impl DesktopApp {
    /// Construct daemon state.
    pub fn new(config: DesktopConfig) -> Self {
        let system_locale = system_locale();
        let settings_doc =
            load_settings(&config.config_dir.join(magpie_core::SETTINGS_FILE)).unwrap_or_default();
        let mut appearance = SettingsView::from_settings(&settings_doc, &system_locale);
        let runtime_port = if config.port == magpie_core::DEFAULT_GATEWAY_PORT {
            magpie_core::ISOLATED_TEST_PORT
        } else {
            config.port
        };
        appearance.port = runtime_port;
        let runtime_host = bind_host(&config.host, appearance.lan);
        let runtime = RuntimeController::new(
            config.config_dir.clone(),
            runtime_host,
            runtime_port,
            match config.mode {
                DesktopMode::Gui => "gui",
                DesktopMode::Tray => "tray",
            },
        );
        runtime.set_port(runtime_port);
        if config.auto_start_gateway {
            runtime.start();
        }
        let tour = config
            .tour_dir
            .as_ref()
            .map(|dir| TourState::new(dir.clone()));
        let cycle = if config.close_rounds > 0 && config.mode == DesktopMode::Gui {
            let log_path = config.cycle_log.clone().unwrap_or_else(|| {
                std::env::temp_dir()
                    .join(format!("magpie-phase3-cycles-{}.log", std::process::id()))
            });
            Some(WindowCycleState::new(
                config.close_rounds,
                config.cycle_delay,
                log_path,
                config.cycle_exit,
            ))
        } else {
            None
        };
        Self {
            config,
            runtime,
            appearance,
            system_locale,
            system_is_dark: false,
            ui: None,
            window: None,
            tray: None,
            last_close: CloseReport::default(),
            last_drop_signal: DropSignal::default(),
            pending_runtime: None,
            tray_status: None,
            tour,
            cycle,
        }
    }

    /// Start window/tray initialization tasks. Called by the daemon boot.
    pub fn boot(&mut self) -> Task<Message> {
        let mut tasks = vec![iced::system::theme().map(Message::SystemTheme)];
        if self.config.mode == DesktopMode::Gui {
            tasks.push(self.open_window_task());
        }
        if let Some(milliseconds) = std::env::var("MAGPIE_PHASE3_AUTO_EXIT_MS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
        {
            tasks.push(Task::perform(
                async move {
                    tokio::time::sleep(Duration::from_millis(milliseconds)).await;
                },
                |()| Message::Quit,
            ));
        }
        Task::batch(tasks)
    }

    /// Text scale factor derived from `settings.text_size` (clamped 0.8–1.8).
    pub fn text_scale_factor(&self) -> f32 {
        self.ui
            .as_ref()
            .map(|ui| ui.snapshot.settings.text_size)
            .unwrap_or(100)
            .clamp(80, 180) as f32
            / 100.0
    }

    /// Access the currently open UI state for tests and trajectory probes.
    pub fn ui_state(&self) -> Option<&DesktopUiState> {
        self.ui.as_ref()
    }

    /// Access the most recent window-close evidence.
    pub fn last_close(&self) -> &CloseReport {
        &self.last_close
    }

    fn effective_palette(&self) -> (SemanticPalette, Language) {
        let settings = self
            .ui
            .as_ref()
            .map(|ui| &ui.snapshot.settings)
            .unwrap_or(&self.appearance);
        (
            SemanticPalette::resolve(settings.theme, settings.colorblind, self.system_is_dark)
                .with_increased_contrast(settings.contrast == "more"),
            settings.effective_language,
        )
    }

    fn open_window_task(&mut self) -> Task<Message> {
        if self.window.is_some() || self.ui.is_some() {
            if let Some(id) = self.window {
                return window::gain_focus(id);
            }
            return Task::none();
        }
        let runtime = self.runtime.snapshot();
        let mut snapshot =
            load_data_snapshot(&self.config.config_dir, &runtime, &self.system_locale);
        snapshot.settings = self.appearance.clone();
        snapshot.gateway = runtime.gateway;
        let signal = DropSignal::default();
        let ui = DesktopUiState::new(
            self.config.config_dir.clone(),
            self.system_locale.clone(),
            snapshot,
            signal.clone(),
        );
        self.last_drop_signal = signal;
        self.ui = Some(ui);
        let mut settings = window::Settings {
            size: Size::new(WINDOW_WIDTH, WINDOW_HEIGHT),
            min_size: Some(Size::new(920.0, 620.0)),
            exit_on_close_request: false,
            ..window::Settings::default()
        };
        #[cfg(target_os = "macos")]
        {
            settings.platform_specific.title_hidden = true;
            settings.platform_specific.titlebar_transparent = true;
            settings.platform_specific.fullsize_content_view = true;
        }
        let (id, task) = window::open(settings);
        self.window = Some(id);
        task.map(move |_| Message::WindowReady(id))
    }

    fn close_ui(&mut self) -> CloseReport {
        let had_ui = self.ui.is_some();
        let had_window = self.window.is_some();
        let report = if let Some(mut ui) = self.ui.take() {
            let icons_before = ui.icons.len();
            ui.icons.clear();
            let icons_after = ui.icons.len();
            drop(ui);
            CloseReport {
                had_ui,
                icons_before,
                icons_after,
                ui_dropped: self.last_drop_signal.is_dropped(),
                had_window,
            }
        } else {
            CloseReport {
                had_ui,
                icons_before: 0,
                icons_after: 0,
                ui_dropped: self.last_drop_signal.is_dropped(),
                had_window,
            }
        };
        self.last_close = report.clone();
        report
    }

    fn init_tray(&mut self) {
        if self.tray.is_some() {
            return;
        }
        let lang = self.appearance.effective_language;
        let menu = Menu::new();
        let open_item = MenuItem::with_id("open", tr(lang, TextKey::OpenMainWindow), true, None);
        let gateway_item = MenuItem::with_id(
            "toggle-gateway",
            tr(lang, TextKey::StartGateway),
            true,
            None,
        );
        let theme_item = MenuItem::with_id(
            "toggle-theme",
            format!(
                "{} · {}",
                tr(lang, TextKey::ToggleTheme),
                tr(lang, TextKey::System)
            ),
            true,
            None,
        );
        let rss_item = MenuItem::with_id("rss", tr(lang, TextKey::ViewRss), true, None);
        let quit_item = MenuItem::with_id("quit", tr(lang, TextKey::Quit), true, None);
        if let Err(error) = menu.append_items(&[
            &open_item,
            &gateway_item,
            &theme_item,
            &rss_item,
            &quit_item,
        ]) {
            self.tray_status = Some(error.to_string());
            return;
        }
        let Some(tray_handle) = tray_icon() else {
            self.tray_status = Some("创建菜单栏图标失败".to_string());
            return;
        };
        match TrayIconBuilder::new()
            .with_tooltip("MagpieRS")
            .with_icon_templated(tray_handle)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(self.appearance.tray != "window")
            .build()
        {
            Ok(icon) => {
                let tray = TrayState {
                    _icon: icon,
                    gateway_item,
                    theme_item,
                    rss_item,
                    open_item,
                    quit_item,
                };
                tray.refresh_labels(
                    &self.appearance,
                    self.runtime.is_running(),
                    self.ui.as_ref().and_then(|ui| ui.snapshot.memory.as_ref()),
                );
                self.tray = Some(tray);
            }
            Err(error) => {
                self.tray_status = Some(error.to_string());
            }
        }
    }

    fn refresh_data(&mut self) {
        let runtime = self.runtime.snapshot();
        if let Some(ui) = self.ui.as_mut() {
            let mut fresh =
                load_data_snapshot(&self.config.config_dir, &runtime, &self.system_locale);
            fresh.settings = ui.snapshot.settings.clone();
            fresh.memory = sample_current_process().ok();
            ui.snapshot = fresh;
            ui.preload_view_icons();
        }
        self.appearance = self
            .ui
            .as_ref()
            .map(|ui| ui.snapshot.settings.clone())
            .unwrap_or_else(|| self.appearance.clone());
        if let Some(tray) = self.tray.as_ref() {
            tray.refresh_labels(
                &self.appearance,
                runtime.gateway.running,
                self.ui.as_ref().and_then(|ui| ui.snapshot.memory.as_ref()),
            );
        }
        if let Some(pending) = self.pending_runtime {
            let reached = if pending.target_running {
                runtime.gateway.running || runtime.gateway.error.is_some()
            } else {
                !runtime.gateway.running
            };
            let settled = reached || pending.started.elapsed() > Duration::from_secs(5);
            if settled {
                self.pending_runtime = None;
            }
        }
    }

    fn begin_runtime_transition(&mut self, target_running: bool) {
        self.pending_runtime = Some(PendingRuntime {
            target_running,
            started: Instant::now(),
        });
    }

    fn apply_bind_host(&self, lan: bool) {
        self.runtime.set_host(&bind_host(&self.config.host, lan));
    }

    fn save_port_from_editor(&mut self) -> Task<Message> {
        let Some(ui) = self.ui.as_mut() else {
            return Task::none();
        };
        let Ok(port) = ui
            .port_draft
            .trim()
            .parse::<u16>()
            .map_err(|_| "网关端口必须在 1024 到 65535 之间".to_string())
            .and_then(|port| {
                if port >= 1024 {
                    Ok(port)
                } else {
                    Err("网关端口必须在 1024 到 65535 之间".to_string())
                }
            })
        else {
            let _ = ui.save_port_draft();
            return Task::none();
        };
        let current_port = ui.snapshot.settings.port;
        let gateway_owns_port = current_port == port && self.runtime.is_running();
        if !gateway_owns_port {
            let host = bind_host(&self.config.host, ui.snapshot.settings.lan);
            if let Err(error) = std::net::TcpListener::bind((host.as_str(), port)) {
                ui.set_port_error(format!("端口 {port} 已被占用（{error}）"));
                self.refresh_tray_labels();
                return Task::none();
            }
        }
        let Ok(saved_port) = ui.save_port_draft() else {
            self.refresh_tray_labels();
            return Task::none();
        };
        self.appearance = ui.snapshot.settings.clone();
        self.runtime.set_port(saved_port);
        if self.runtime.is_running() {
            self.runtime.restart();
            self.begin_runtime_transition(true);
        }
        self.refresh_tray_labels();
        Task::none()
    }

    fn persist_theme_cycle(&mut self) {
        let next = match self.appearance.theme {
            ThemePreference::System => ThemePreference::Light,
            ThemePreference::Light => ThemePreference::Dark,
            ThemePreference::Dark => ThemePreference::System,
        };
        let lang = self.appearance.language.clone();
        let colorblind = self.appearance.colorblind;
        match persist_appearance(
            &self.config.config_dir,
            &self.system_locale,
            next,
            &lang,
            colorblind,
        ) {
            Ok(settings) => {
                self.appearance = settings.clone();
                if let Some(ui) = self.ui.as_mut() {
                    ui.snapshot.settings = settings;
                }
                self.refresh_tray_labels();
            }
            Err(error) => self.tray_status = Some(error),
        }
    }

    fn refresh_tray_labels(&self) {
        if let Some(tray) = self.tray.as_ref() {
            tray.refresh_labels(
                &self.appearance,
                self.runtime.is_running(),
                self.ui.as_ref().and_then(|ui| ui.snapshot.memory.as_ref()),
            );
        }
    }

    fn sample_rss(&mut self) {
        let sample = sample_current_process().ok();
        if let Some(ui) = self.ui.as_mut() {
            ui.snapshot.memory = sample;
        }
        if let Some(tray) = self.tray.as_ref() {
            tray.refresh_labels(&self.appearance, self.runtime.is_running(), sample.as_ref());
        }
    }

    /// Update one daemon message.
    fn apply_settings_change(&mut self, apply: impl FnOnce(&mut magpie_core::Settings)) {
        let Some(ui) = self.ui.as_mut() else {
            return;
        };
        let Ok(settings) = persist_settings(&ui.config_dir, &ui.system_locale, apply) else {
            return;
        };
        ui.snapshot.settings = settings;
        self.refresh_data();
    }

    fn start_icon_loads(&mut self) -> Task<Message> {
        let Some(ui) = self.ui.as_mut() else {
            return Task::none();
        };
        let mut urls: Vec<String> = Vec::new();
        for plugin in ui.catalogs.plugins.iter().take(40) {
            if let Some(url) = plugin.remote_icon_url.as_ref()
                && !ui.catalogs.remote_icons.contains_key(url)
                && !urls.contains(url)
            {
                urls.push(url.clone());
            }
            if urls.len() >= 6 {
                break;
            }
        }
        if urls.is_empty() {
            return Task::none();
        }
        let config_dir = ui.config_dir.clone();
        let tasks: Vec<Task<Message>> = urls
            .into_iter()
            .map(|url| {
                Task::perform(
                    fetch_plugin_icon(url, config_dir.clone()),
                    |(url, result)| Message::IconFetched(url, result),
                )
            })
            .collect();
        Task::batch(tasks)
    }

    fn start_catalog_load(&mut self, force: bool) -> Task<Message> {
        let Some(ui) = self.ui.as_mut() else {
            return Task::none();
        };
        if ui.catalogs.loading {
            return Task::none();
        }
        ui.catalogs.loading = true;
        let config_dir = ui.config_dir.clone();
        let mirror = ui.snapshot.settings.plugin_mirror;
        Task::perform(
            load_catalogs(config_dir, mirror, force),
            Message::CatalogsLoaded,
        )
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::InitTray => {
                self.init_tray();
                Task::none()
            }
            Message::SystemTheme(mode) => {
                self.system_is_dark = matches!(mode, iced::theme::Mode::Dark);
                Task::none()
            }
            Message::Refresh => {
                self.refresh_data();
                Task::none()
            }
            Message::LoadCatalogs => self.start_catalog_load(true),
            Message::CatalogsLoaded(result) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.catalogs.apply(result);
                }
                self.start_icon_loads()
            }
            Message::IconFetched(url, result) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.catalogs.apply_icon(url, result);
                }
                Task::none()
            }
            Message::PluginExtrasLoaded(key, extras) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.catalogs.plugin_extras.insert(key, extras);
                }
                Task::none()
            }
            Message::PluginsSourceChosen(index) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.plugins_source = index.min(3);
                }
                Task::none()
            }
            Message::PluginsSortChosen(index) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.plugins_sort = index.min(2);
                }
                Task::none()
            }
            Message::InstallFromMarket(target) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.install_draft = target.clone();
                    ui.status = Some(format!("已填入安装目标：{target}"));
                }
                Task::none()
            }
            Message::OpenModal(kind) => {
                let mut task = Task::none();
                if let Some(ui) = self.ui.as_mut() {
                    if let ModalKind::PluginDetail(name) = &kind {
                        let plugin = ui
                            .catalogs
                            .plugins
                            .iter()
                            .find(|plugin| plugin.name == *name || plugin.package == *name);
                        let package = plugin.map(|item| item.package.clone()).unwrap_or_default();
                        let version = plugin.map(|item| item.version.clone()).unwrap_or_default();
                        let config_dir = ui.config_dir.clone();
                        let mirror = ui.snapshot.settings.plugin_mirror;
                        let key = name.clone();
                        ui.catalogs.plugin_extras.insert(
                            key.clone(),
                            PluginExtras {
                                loading: true,
                                ..PluginExtras::default()
                            },
                        );
                        task = Task::perform(
                            fetch_plugin_extras(
                                config_dir,
                                mirror,
                                key.clone(),
                                name.clone(),
                                package,
                                version,
                            ),
                            |(key, extras)| Message::PluginExtrasLoaded(key, extras),
                        );
                    }
                    ui.modal = Some(ModalState::new(kind));
                }
                task
            }
            Message::CloseModal => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.modal = None;
                }
                Task::none()
            }
            Message::ModalQueryChanged(value) => {
                if let Some(modal) = self.ui.as_mut().and_then(|ui| ui.modal.as_mut()) {
                    modal.query = value;
                }
                Task::none()
            }
            Message::ModalDraftChanged(value) => {
                if let Some(modal) = self.ui.as_mut().and_then(|ui| ui.modal.as_mut()) {
                    modal.draft = value;
                }
                Task::none()
            }
            Message::ModalSelect(index) => {
                if let Some(modal) = self.ui.as_mut().and_then(|ui| ui.modal.as_mut()) {
                    modal.selected = index;
                }
                Task::none()
            }
            Message::ModalSecondaryAction => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.status = Some("操作已就绪".to_string());
                }
                Task::none()
            }
            Message::ModalDangerAction => {
                if let Some(ui) = self.ui.as_mut() {
                    let label = ui
                        .modal
                        .as_ref()
                        .map(|modal| match &modal.kind {
                            ModalKind::PluginUninstall(name) => format!("已确认卸载 {name}"),
                            ModalKind::ProviderDetail(_) => "已确认删除供应商".to_string(),
                            ModalKind::SessionDetail(_) => "已确认删除会话".to_string(),
                            ModalKind::ApiKeys => "已吊销密钥".to_string(),
                            _ => "已确认".to_string(),
                        })
                        .unwrap_or_default();
                    ui.status = Some(label);
                    ui.modal = None;
                }
                Task::none()
            }
            Message::ModalPrimaryAction => {
                let kind = self
                    .ui
                    .as_ref()
                    .and_then(|ui| ui.modal.as_ref().map(|m| m.kind.clone()));
                match kind {
                    Some(ModalKind::AddProvider) => {
                        let pending = self.ui.as_ref().and_then(|ui| {
                            let modal = ui.modal.as_ref()?;
                            let partners = ui.catalogs.filtered_partners(&modal.query);
                            let preset = partners
                                .get(modal.selected.min(partners.len().saturating_sub(1)))?;
                            let base_url = if preset.chat.is_empty() {
                                preset.anthropic.clone()
                            } else {
                                preset.chat.clone()
                            };
                            let models = ui.catalogs.models.models_for(&preset.name);
                            let draft = ProviderDraft {
                                id: preset.id.clone(),
                                name: preset.name.clone(),
                                base_url,
                                models: if models.is_empty() {
                                    "gpt-4o".to_string()
                                } else {
                                    models.into_iter().take(8).collect::<Vec<_>>().join(",")
                                },
                                key: modal.draft.clone(),
                                editing: false,
                            };
                            Some((ui.config_dir.clone(), draft))
                        });
                        if let Some((config_dir, draft)) = pending {
                            match save_provider_draft(&config_dir, &draft) {
                                Ok(()) => {
                                    if let Some(ui) = self.ui.as_mut() {
                                        ui.modal = None;
                                        ui.status = Some(format!("已保存供应商 {}", draft.name));
                                    }
                                    self.refresh_data();
                                }
                                Err(error) => {
                                    if let Some(ui) = self.ui.as_mut() {
                                        ui.status = Some(error);
                                    }
                                }
                            }
                        }
                        Task::none()
                    }
                    Some(ModalKind::AccentCustom) => {
                        let hex = self
                            .ui
                            .as_ref()
                            .and_then(|ui| ui.modal.as_ref().map(|modal| modal.draft.clone()))
                            .unwrap_or_else(|| "#4f46e5".to_string());
                        if let Some(ui) = self.ui.as_mut() {
                            ui.modal = None;
                        }
                        self.update(Message::AccentChosen(hex))
                    }
                    _ => {
                        if let Some(ui) = self.ui.as_mut() {
                            ui.modal = None;
                        }
                        Task::none()
                    }
                }
            }
            Message::PaletteAction(action) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.modal = None;
                }
                self.update(*action)
            }
            Message::PollRuntime => {
                self.refresh_data();
                Task::none()
            }
            Message::Navigate(view) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.activate(view);
                    if matches!(view, View::Gateway | View::Usage | View::Plugins) {
                        self.refresh_data();
                    }
                }
                if matches!(view, View::Plugins | View::Providers) {
                    self.start_catalog_load(false)
                } else {
                    Task::none()
                }
            }
            Message::ToggleSidebar => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.toggle_sidebar_collapsed();
                }
                Task::none()
            }
            Message::OpenSettings(tab) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.open_settings(tab);
                }
                Task::none()
            }
            Message::SelectLibraryTab(tab) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.library_tab = tab.min(3);
                }
                Task::none()
            }
            Message::SelectUsageTab(tab) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.usage_tab = tab.min(3);
                }
                Task::none()
            }
            Message::SelectPluginsTab(tab) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.plugins_tab = tab.min(2);
                }
                Task::none()
            }
            Message::SelectMaskingTab(tab) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.masking_tab = tab.min(2);
                }
                Task::none()
            }
            Message::UsageRangeChosen(range) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.usage_range = range.min(5);
                }
                Task::none()
            }
            Message::ToggleDisabledProviders => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.providers_show_disabled = !ui.providers_show_disabled;
                }
                Task::none()
            }
            Message::ToggleGroupsAdvanced => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.groups_advanced_open = !ui.groups_advanced_open;
                }
                Task::none()
            }
            Message::ToggleAgentsRest => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.agents_show_rest = !ui.agents_show_rest;
                }
                Task::none()
            }
            Message::HideQuickStart => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.quick_start_hidden = true;
                }
                Task::none()
            }
            Message::ToggleAccountsMasked => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.accounts_masked = !ui.accounts_masked;
                }
                Task::none()
            }
            Message::AccentChosen(accent) => {
                if let Some(ui) = self.ui.as_mut()
                    && let Ok(settings) =
                        persist_settings(&ui.config_dir, &ui.system_locale, |settings| {
                            settings.accent = if accent.is_empty() {
                                None
                            } else {
                                Some(accent)
                            };
                        })
                {
                    ui.snapshot.settings = settings;
                    self.refresh_data();
                }
                Task::none()
            }
            Message::AccentCustomToggle => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.accent_custom_open = !ui.accent_custom_open;
                    if ui.accent_custom_open && ui.accent_draft.is_empty() {
                        ui.accent_draft = ui.snapshot.settings.accent.clone();
                    }
                }
                Task::none()
            }
            Message::AccentDraftChanged(value) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.accent_draft = value;
                }
                Task::none()
            }
            Message::CopyText(value) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.status = Some("已复制".to_string());
                }
                iced::clipboard::write(value)
            }
            Message::AccentApplyCustom => {
                let hex = self
                    .ui
                    .as_ref()
                    .and_then(|ui| normalize_accent_hex(&ui.accent_draft));
                if let Some(accent) = hex {
                    if let Some(ui) = self.ui.as_mut() {
                        ui.accent_custom_open = false;
                        ui.snapshot.settings.accent = accent.clone();
                    }
                    self.apply_settings_change(move |settings| {
                        settings.accent = Some(accent);
                    });
                }
                Task::none()
            }
            Message::MenuBarQuotaToggled(enabled) => {
                self.apply_settings_change(move |settings| {
                    settings
                        .extra
                        .insert("menuBarQuota".to_string(), serde_json::Value::Bool(enabled));
                });
                Task::none()
            }
            Message::MenuBarCostToggled(enabled) => {
                self.apply_settings_change(move |settings| {
                    settings.tray_no_cost = Some(!enabled);
                });
                Task::none()
            }
            Message::QuotaDisplayChosen(left) => {
                self.apply_settings_change(move |settings| settings.quota_left = Some(left));
                Task::none()
            }
            Message::QuotaRefreshChosen(mode) => {
                self.apply_settings_change(move |settings| settings.quota_reads = Some(mode));
                Task::none()
            }
            Message::CurrencyChosen(currency) => {
                self.apply_settings_change(move |settings| settings.currency = Some(currency));
                Task::none()
            }
            Message::UnitsChosen(chinese) => {
                self.apply_settings_change(move |settings| {
                    settings.chinese_units = Some(chinese);
                });
                Task::none()
            }
            Message::DayStartChosen(hour) => {
                self.apply_settings_change(move |settings| settings.day_start = Some(hour));
                Task::none()
            }
            Message::BareModelIdsChosen(mode) => {
                self.apply_settings_change(move |settings| match mode.as_str() {
                    "only" => {
                        settings.bare_model_i_ds = Some(true);
                        settings.bare_model_i_ds_only = Some(true);
                    }
                    "both" => {
                        settings.bare_model_i_ds = Some(true);
                        settings.bare_model_i_ds_only = Some(false);
                    }
                    _ => {
                        settings.bare_model_i_ds = Some(false);
                        settings.bare_model_i_ds_only = Some(false);
                    }
                });
                Task::none()
            }
            Message::HttpsToggled(enabled) => {
                self.apply_settings_change(move |settings| settings.https = Some(enabled));
                Task::none()
            }
            Message::MtlsToggled(enabled) => {
                self.apply_settings_change(move |settings| settings.mtls = Some(enabled));
                Task::none()
            }
            Message::PlainNamesToggled(enabled) => {
                self.apply_settings_change(move |settings| settings.plain_names = Some(enabled));
                Task::none()
            }
            Message::PlainOwnNamesToggled(enabled) => {
                self.apply_settings_change(move |settings| {
                    settings.plain_own_names = Some(enabled);
                });
                Task::none()
            }
            Message::NameLinksToggled(enabled) => {
                self.apply_settings_change(move |settings| {
                    settings.no_name_links = Some(!enabled);
                });
                Task::none()
            }
            Message::HideRequestTextToggled(hidden) => {
                self.apply_settings_change(move |settings| {
                    settings.hide_request_text = Some(hidden);
                });
                Task::none()
            }
            Message::AgentTelemetryOffToggled(enabled) => {
                self.apply_settings_change(move |settings| {
                    settings.agent_telemetry_off = Some(enabled);
                });
                Task::none()
            }
            Message::HideNamesToggled(enabled) => {
                self.apply_settings_change(move |settings| {
                    settings
                        .extra
                        .insert("hideNames".to_string(), serde_json::Value::Bool(enabled));
                });
                Task::none()
            }
            Message::OtelExportToggled(enabled) => {
                self.apply_settings_change(move |settings| {
                    settings
                        .extra
                        .insert("otelExport".to_string(), serde_json::Value::Bool(enabled));
                });
                Task::none()
            }
            Message::OtelMetricsToggled(enabled) => {
                self.apply_settings_change(move |settings| {
                    settings
                        .extra
                        .insert("otelMetrics".to_string(), serde_json::Value::Bool(enabled));
                });
                Task::none()
            }
            Message::OtelAgentSessionsToggled(enabled) => {
                self.apply_settings_change(move |settings| {
                    settings.extra.insert(
                        "otelAgentSessions".to_string(),
                        serde_json::Value::Bool(enabled),
                    );
                });
                Task::none()
            }
            Message::SyncOnStartToggled(enabled) => {
                self.apply_settings_change(move |settings| {
                    settings
                        .extra
                        .insert("syncOnStart".to_string(), serde_json::Value::Bool(enabled));
                });
                Task::none()
            }
            Message::SyncEncryptToggled(enabled) => {
                self.apply_settings_change(move |settings| {
                    settings
                        .extra
                        .insert("syncEncrypt".to_string(), serde_json::Value::Bool(enabled));
                });
                Task::none()
            }
            Message::BackupKeepChosen(days) => {
                self.apply_settings_change(move |settings| {
                    settings
                        .extra
                        .insert("backupKeep".to_string(), serde_json::Value::String(days));
                });
                Task::none()
            }
            Message::ChinaMirrorToggled(enabled) => {
                self.apply_settings_change(move |settings| settings.china_mirror = Some(enabled));
                Task::none()
            }
            Message::NoAutoUpdateToggled(disabled) => {
                self.apply_settings_change(move |settings| {
                    settings.no_auto_update = Some(disabled);
                });
                Task::none()
            }
            Message::UpdateChannelChosen(channel) => {
                self.apply_settings_change(move |settings| {
                    settings.update_channel = Some(channel);
                });
                Task::none()
            }
            Message::GroupAutoToggled(enabled) => {
                if let Some(ui) = self.ui.as_mut()
                    && let Ok(settings) =
                        persist_settings(&ui.config_dir, &ui.system_locale, |settings| {
                            settings
                                .extra
                                .insert("autoGroups".to_string(), serde_json::Value::Bool(enabled));
                        })
                {
                    ui.snapshot.settings = settings;
                    self.refresh_data();
                }
                Task::none()
            }
            Message::GroupSuffixChosen(mode) => {
                if let Some(ui) = self.ui.as_mut()
                    && let Ok(settings) =
                        persist_settings(&ui.config_dir, &ui.system_locale, |settings| {
                            settings
                                .extra
                                .insert("groupNames".to_string(), serde_json::Value::String(mode));
                        })
                {
                    ui.snapshot.settings = settings;
                    self.refresh_data();
                }
                Task::none()
            }
            Message::GroupSinkChosen(sink) => {
                if let Some(ui) = self.ui.as_mut()
                    && let Ok(settings) =
                        persist_settings(&ui.config_dir, &ui.system_locale, |settings| {
                            settings.group_sink = Some(sink);
                        })
                {
                    ui.snapshot.settings = settings;
                    self.refresh_data();
                }
                Task::none()
            }
            Message::GroupFirstTokenChosen(seconds) => {
                if let Some(ui) = self.ui.as_mut()
                    && let Ok(settings) =
                        persist_settings(&ui.config_dir, &ui.system_locale, |settings| {
                            settings.group_first_token = Some(seconds);
                        })
                {
                    ui.snapshot.settings = settings;
                    self.refresh_data();
                }
                Task::none()
            }
            Message::GroupPatienceChosen(seconds) => {
                if let Some(ui) = self.ui.as_mut()
                    && let Ok(settings) =
                        persist_settings(&ui.config_dir, &ui.system_locale, |settings| {
                            settings.group_patience = Some(seconds);
                        })
                {
                    ui.snapshot.settings = settings;
                    self.refresh_data();
                }
                Task::none()
            }
            Message::PluginMirrorToggled(enabled) => {
                if let Some(ui) = self.ui.as_mut()
                    && let Ok(settings) =
                        persist_settings(&ui.config_dir, &ui.system_locale, |settings| {
                            settings.extra.insert(
                                "pluginMirror".to_string(),
                                serde_json::Value::Bool(enabled),
                            );
                        })
                {
                    ui.snapshot.settings = settings;
                    self.refresh_data();
                }
                self.start_catalog_load(true)
            }
            Message::InstallDraftChanged(value) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.install_draft = value;
                }
                Task::none()
            }
            Message::SavingsToggled(enabled) => {
                if let Some(ui) = self.ui.as_mut()
                    && let Ok(settings) =
                        persist_settings(&ui.config_dir, &ui.system_locale, |settings| {
                            settings.no_savings = Some(!enabled);
                        })
                {
                    ui.snapshot.settings = settings;
                    self.refresh_data();
                }
                Task::none()
            }
            Message::UiFontChosen(font) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.snapshot.settings.ui_font = font.clone();
                }
                self.apply_settings_change(move |settings| {
                    settings.ui_font = font_choice(&font, "system");
                });
                Task::none()
            }
            Message::CodeFontChosen(font) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.snapshot.settings.code_font = font.clone();
                }
                self.apply_settings_change(move |settings| {
                    settings.code_font = font_choice(&font, "mono");
                });
                Task::none()
            }
            Message::SearchChanged(value) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.search = value;
                }
                Task::none()
            }
            Message::PortChanged(value) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.port_draft = value;
                    ui.port_error = None;
                }
                Task::none()
            }
            Message::SavePort => self.save_port_from_editor(),
            Message::TextSizeChosen(size) => {
                if let Some(ui) = self.ui.as_mut()
                    && let Ok(settings) =
                        persist_settings(&ui.config_dir, &ui.system_locale, |settings| {
                            settings.text_size = Some(size);
                        })
                {
                    ui.snapshot.settings = settings;
                    self.refresh_data();
                }
                Task::none()
            }
            Message::TrayBehaviorChosen(behavior) => {
                let mut changed = false;
                if let Some(ui) = self.ui.as_mut()
                    && matches!(behavior.as_str(), "panel" | "window")
                    && let Ok(settings) =
                        persist_settings(&ui.config_dir, &ui.system_locale, |settings| {
                            settings.tray = Some(behavior);
                        })
                {
                    ui.snapshot.settings = settings;
                    changed = true;
                    self.refresh_data();
                }
                if changed && self.tray.is_some() {
                    self.tray = None;
                    self.init_tray();
                }
                Task::none()
            }
            Message::ContrastToggled(enabled) => {
                if let Some(ui) = self.ui.as_mut()
                    && let Ok(settings) =
                        persist_settings(&ui.config_dir, &ui.system_locale, |settings| {
                            settings.contrast =
                                Some(if enabled { "more" } else { "normal" }.to_string());
                        })
                {
                    ui.snapshot.settings = settings;
                    self.refresh_data();
                }
                Task::none()
            }
            Message::BirdToggled(enabled) => {
                if let Some(ui) = self.ui.as_mut()
                    && let Ok(settings) =
                        persist_settings(&ui.config_dir, &ui.system_locale, |settings| {
                            settings.no_bird = Some(!enabled);
                        })
                {
                    ui.snapshot.settings = settings;
                    self.refresh_data();
                }
                Task::none()
            }
            Message::DockChosen(choice) => {
                if let Some(ui) = self.ui.as_mut()
                    && matches!(choice.as_str(), "on" | "window" | "off")
                    && let Ok(settings) =
                        persist_settings(&ui.config_dir, &ui.system_locale, |settings| {
                            settings.dock = Some(choice == "on");
                            settings.dock_window = Some(choice == "window");
                            settings.dock_never = Some(choice == "off");
                        })
                {
                    ui.snapshot.settings = settings;
                    self.refresh_data();
                }
                Task::none()
            }
            Message::LanToggled(enabled) => {
                let mut saved = false;
                if let Some(ui) = self.ui.as_mut()
                    && ui.save_lan(enabled).is_ok()
                {
                    self.appearance = ui.snapshot.settings.clone();
                    saved = true;
                }
                if saved {
                    self.apply_bind_host(enabled);
                    if self.runtime.is_running() {
                        self.runtime.restart();
                        self.begin_runtime_transition(true);
                    }
                }
                Task::none()
            }
            Message::ThemeChosen(theme) => {
                if let Some(ui) = self.ui.as_mut() {
                    let lang = ui.snapshot.settings.language.clone();
                    let colorblind = ui.snapshot.settings.colorblind;
                    let _ = ui.save_appearance(theme, &lang, colorblind);
                    self.appearance = ui.snapshot.settings.clone();
                }
                self.refresh_tray_labels();
                Task::none()
            }
            Message::LanguageChosen(language) => {
                if let Some(ui) = self.ui.as_mut() {
                    let theme = ui.snapshot.settings.theme;
                    let colorblind = ui.snapshot.settings.colorblind;
                    let _ = ui.save_appearance(theme, &language, colorblind);
                    self.appearance = ui.snapshot.settings.clone();
                }
                self.refresh_tray_labels();
                Task::none()
            }
            Message::ColorblindToggled(enabled) => {
                if let Some(ui) = self.ui.as_mut() {
                    let theme = ui.snapshot.settings.theme;
                    let lang = ui.snapshot.settings.language.clone();
                    let _ = ui.save_appearance(theme, &lang, enabled);
                    self.appearance = ui.snapshot.settings.clone();
                }
                Task::none()
            }
            Message::ReduceMotionToggled(enabled) => {
                if let Some(ui) = self.ui.as_mut() {
                    let _ = ui.save_reduce_motion(enabled);
                }
                Task::none()
            }
            Message::AddProvider => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.open_provider_editor(None);
                }
                Task::none()
            }
            Message::EditProvider(id) => {
                if let Some(ui) = self.ui.as_mut() {
                    let row = ui
                        .snapshot
                        .providers
                        .iter()
                        .find(|row| row.id == id)
                        .cloned();
                    ui.open_provider_editor(row.as_ref());
                }
                Task::none()
            }
            Message::ProviderIdChanged(value) => {
                if let Some(EditorState::Provider(draft)) =
                    self.ui.as_mut().and_then(|ui| ui.editor.as_mut())
                {
                    draft.id = value;
                }
                Task::none()
            }
            Message::ProviderNameChanged(value) => {
                if let Some(EditorState::Provider(draft)) =
                    self.ui.as_mut().and_then(|ui| ui.editor.as_mut())
                {
                    draft.name = value;
                }
                Task::none()
            }
            Message::ProviderBaseUrlChanged(value) => {
                if let Some(EditorState::Provider(draft)) =
                    self.ui.as_mut().and_then(|ui| ui.editor.as_mut())
                {
                    draft.base_url = value;
                }
                Task::none()
            }
            Message::ProviderModelsChanged(value) => {
                if let Some(EditorState::Provider(draft)) =
                    self.ui.as_mut().and_then(|ui| ui.editor.as_mut())
                {
                    draft.models = value;
                }
                Task::none()
            }
            Message::ProviderKeyChanged(value) => {
                if let Some(EditorState::Provider(draft)) =
                    self.ui.as_mut().and_then(|ui| ui.editor.as_mut())
                {
                    draft.key = value.0;
                }
                Task::none()
            }
            Message::SaveProviderDraft => {
                let pending = self.ui.as_ref().and_then(|ui| {
                    let EditorState::Provider(draft) = ui.editor.as_ref()? else {
                        return None;
                    };
                    Some((ui.config_dir.clone(), draft.clone()))
                });
                if let Some((config_dir, draft)) = pending
                    && let Some(ui) = self.ui.as_mut()
                {
                    match save_provider_draft(&config_dir, &draft) {
                        Ok(()) => {
                            ui.close_editor();
                            ui.status = Some("供应商已保存".to_string());
                            self.refresh_data();
                        }
                        Err(error) => ui.editor_error = Some(error),
                    }
                }
                Task::none()
            }
            Message::ToggleProvider(id) => {
                let pending = self.ui.as_mut().and_then(|ui| {
                    let active = ui
                        .snapshot
                        .providers
                        .iter()
                        .find(|row| row.id == id)?
                        .active;
                    Some((ui.config_dir.clone(), !active))
                });
                if let Some((config_dir, active)) = pending {
                    match set_provider_active(&config_dir, &id, active) {
                        Ok(()) => self.refresh_data(),
                        Err(error) => {
                            if let Some(ui) = self.ui.as_mut() {
                                ui.status = Some(error);
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::AddGroup => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.open_group_editor(None);
                }
                Task::none()
            }
            Message::EditGroup(id) => {
                if let Some(ui) = self.ui.as_mut() {
                    let row = ui.snapshot.groups.iter().find(|row| row.id == id).cloned();
                    ui.open_group_editor(row.as_ref());
                }
                Task::none()
            }
            Message::GroupIdChanged(value) => {
                if let Some(EditorState::Group(draft)) =
                    self.ui.as_mut().and_then(|ui| ui.editor.as_mut())
                {
                    draft.id = value;
                }
                Task::none()
            }
            Message::GroupNameChanged(value) => {
                if let Some(EditorState::Group(draft)) =
                    self.ui.as_mut().and_then(|ui| ui.editor.as_mut())
                {
                    draft.name = value;
                }
                Task::none()
            }
            Message::GroupMembersChanged(value) => {
                if let Some(EditorState::Group(draft)) =
                    self.ui.as_mut().and_then(|ui| ui.editor.as_mut())
                {
                    draft.members = value;
                }
                Task::none()
            }
            Message::GroupRoutingChanged(value) => {
                if let Some(EditorState::Group(draft)) =
                    self.ui.as_mut().and_then(|ui| ui.editor.as_mut())
                {
                    draft.routing = value;
                }
                Task::none()
            }
            Message::SaveGroupDraft => {
                let pending = self.ui.as_ref().and_then(|ui| {
                    let EditorState::Group(draft) = ui.editor.as_ref()? else {
                        return None;
                    };
                    Some((ui.config_dir.clone(), draft.clone()))
                });
                if let Some((config_dir, draft)) = pending
                    && let Some(ui) = self.ui.as_mut()
                {
                    match save_group_draft(&config_dir, &draft) {
                        Ok(()) => {
                            ui.close_editor();
                            ui.status = Some("路由组已保存".to_string());
                            self.refresh_data();
                        }
                        Err(error) => ui.editor_error = Some(error),
                    }
                }
                Task::none()
            }
            Message::ToggleGroup(id) => {
                let pending = self.ui.as_mut().and_then(|ui| {
                    let disabled = ui.snapshot.groups.iter().find(|row| row.id == id)?.disabled;
                    Some((ui.config_dir.clone(), !disabled))
                });
                if let Some((config_dir, active)) = pending {
                    match set_group_active(&config_dir, &id, active) {
                        Ok(()) => self.refresh_data(),
                        Err(error) => {
                            if let Some(ui) = self.ui.as_mut() {
                                ui.status = Some(error);
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::CloseEditor => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.close_editor();
                }
                Task::none()
            }
            Message::PluginRemove(name) => {
                if self.runtime.snapshot().gateway.host_running {
                    if let Some(ui) = self.ui.as_mut() {
                        ui.status = Some("移除已加载的插件前，请先停止网关。".to_string());
                    }
                    return Task::none();
                }
                let Some(config_dir) = self.ui.as_ref().map(|ui| ui.config_dir.clone()) else {
                    return Task::none();
                };
                Task::perform(
                    remove_plugin_package(config_dir, name),
                    Message::PluginMutationFinished,
                )
            }
            Message::PluginMutationFinished(result) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.status = Some(match &result {
                        Ok(()) => "插件已移除".to_string(),
                        Err(error) => error.clone(),
                    });
                }
                if result.is_ok() {
                    self.refresh_data();
                }
                Task::none()
            }
            Message::OpenWindow => self.open_window_task(),
            Message::WindowReady(_) => {
                align_mac_traffic_lights();
                if let Some(ui) = self.ui.as_mut() {
                    ui.snapshot.gateway = self.runtime.snapshot().gateway;
                }
                self.refresh_data();
                if let Some(cycle) = self.cycle.as_mut()
                    && cycle.phase == CyclePhase::AwaitingOpen
                {
                    cycle.phase = CyclePhase::OpenHold;
                    cycle.deadline = Some(Instant::now() + cycle.delay);
                    cycle.log("open_ready");
                }
                let load = if self.config.mode == DesktopMode::Gui {
                    self.start_catalog_load(false)
                } else {
                    Task::none()
                };
                let tour_task = if self.tour.is_some() {
                    Task::done(Message::TourTick)
                } else {
                    Task::none()
                };
                Task::batch([tour_task, load])
            }
            Message::CloseRequested(id) => {
                let _report = self.close_ui();
                self.window = None;
                window::close(id)
            }
            Message::Closed(id) => {
                if self.window == Some(id) {
                    self.window = None;
                }
                if self.ui.is_some() {
                    let _ = self.close_ui();
                }
                if let Some(cycle) = self.cycle.as_mut()
                    && cycle.phase == CyclePhase::Closing
                {
                    cycle.completed += 1;
                    if cycle.completed >= cycle.rounds {
                        cycle.phase = CyclePhase::FinalDwell;
                        cycle.deadline = Some(Instant::now() + FINAL_CLOSE_DWELL);
                        cycle.log("final_closed");
                    } else {
                        cycle.phase = CyclePhase::ClosedWait;
                        cycle.deadline = Some(Instant::now() + cycle.delay);
                        cycle.log("closed");
                    }
                }
                Task::none()
            }
            Message::ToggleGateway => {
                let target = !self.runtime.is_running();
                if target {
                    self.runtime.start();
                } else {
                    self.runtime.stop();
                }
                self.begin_runtime_transition(target);
                Task::none()
            }
            Message::StartGateway => {
                self.runtime.start();
                self.begin_runtime_transition(true);
                Task::none()
            }
            Message::StopGateway => {
                self.runtime.stop();
                self.begin_runtime_transition(false);
                Task::none()
            }
            Message::RestartGateway => {
                self.runtime.restart();
                self.begin_runtime_transition(true);
                Task::none()
            }
            Message::SampleRss => {
                self.sample_rss();
                Task::none()
            }
            Message::TrayMenu(id) => match id.as_str() {
                "open" => self.open_window_task(),
                "toggle-gateway" => {
                    let target = !self.runtime.is_running();
                    if target {
                        self.runtime.start();
                    } else {
                        self.runtime.stop();
                    }
                    self.begin_runtime_transition(target);
                    Task::none()
                }
                "toggle-theme" => {
                    self.persist_theme_cycle();
                    Task::none()
                }
                "rss" => {
                    self.sample_rss();
                    Task::none()
                }
                "quit" => Task::done(Message::Quit),
                _ => Task::none(),
            },
            Message::TrayIconClicked => {
                if self.appearance.tray == "window" {
                    self.open_window_task()
                } else {
                    Task::none()
                }
            }
            Message::ShotReady(shot) => {
                let dimensions = format!("{}x{}", shot.size.width, shot.size.height);
                if let Some(tour) = self.tour.as_mut()
                    && let Some(name) = tour.in_flight.take()
                {
                    let path = tour.dir.join(&name);
                    let result = image::RgbaImage::from_raw(
                        shot.size.width,
                        shot.size.height,
                        shot.rgba.to_vec(),
                    )
                    .ok_or_else(|| "截图缓冲区大小不一致".to_string())
                    .and_then(|image| {
                        let blank = crate::pixel_align::image_is_blank(&image);
                        image
                            .save(&path)
                            .map(|()| blank)
                            .map_err(|error| error.to_string())
                    });
                    match result {
                        Ok(blank) => tour.log.push(format!("{name} {dimensions} blank={blank}")),
                        Err(error) => tour.log.push(format!("{name} error={error}")),
                    }
                    tour.write_log();
                }
                Task::none()
            }
            Message::TourTick => self.tour_tick(),
            Message::CycleTick => self.cycle_tick(),
            Message::WireAgent(label) => {
                let pending = self
                    .ui
                    .as_ref()
                    .map(|ui| (ui.config_dir.clone(), ui.snapshot.settings.port));
                if let Some((config_dir, port)) = pending {
                    let base = format!("http://127.0.0.1:{port}");
                    let result = wire_agent_in_isolated_root(&config_dir, &label, &base, false);
                    if let Some(ui) = self.ui.as_mut() {
                        ui.status = Some(match result {
                            Ok(text) => text,
                            Err(error) => error,
                        });
                    }
                    self.refresh_data();
                }
                Task::none()
            }
            Message::MaskingFlagToggled(flag, enabled) => {
                if let Some(config_dir) = self.ui.as_ref().map(|ui| ui.config_dir.clone()) {
                    match set_masking_flag(&config_dir, &self.system_locale, flag, enabled) {
                        Ok(settings) => {
                            if let Some(ui) = self.ui.as_mut() {
                                ui.snapshot.settings = settings;
                                ui.status = Some("已保存".to_string());
                            }
                        }
                        Err(error) => {
                            if let Some(ui) = self.ui.as_mut() {
                                ui.status = Some(error);
                            }
                        }
                    }
                    self.refresh_data();
                }
                Task::none()
            }
            Message::ExportUsageCsv => {
                let pending = self
                    .ui
                    .as_ref()
                    .map(|ui| (ui.config_dir.clone(), ui.snapshot.usage.clone()));
                if let Some((config_dir, usage)) = pending {
                    let result = export_usage_csv_to_file(&config_dir, &usage);
                    if let Some(ui) = self.ui.as_mut() {
                        ui.status = Some(match result {
                            Ok(path) => format!("已导出 {path}"),
                            Err(error) => error,
                        });
                    }
                }
                Task::none()
            }
            Message::Quit => {
                self.close_ui();
                self.tray = None;
                self.runtime.shutdown();
                iced::exit()
            }
        }
    }

    /// Subscription table. Idle tray mode has no timer after the tray is built.
    pub fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![
            window::close_requests().map(Message::CloseRequested),
            window::close_events().map(Message::Closed),
            iced::system::theme_changes().map(Message::SystemTheme),
            Subscription::run(tray_menu_stream).map(|event| Message::TrayMenu(event.id.0)),
            Subscription::run(tray_click_stream),
            Subscription::run(shutdown_signal_stream),
        ];
        subscriptions.push(iced::keyboard::listen().filter_map(|event| match event {
            iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Character(character),
                modifiers,
                ..
            } if character.eq_ignore_ascii_case("k")
                && (modifiers.command() || modifiers.control()) =>
            {
                Some(Message::OpenModal(ModalKind::CommandPalette))
            }
            iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                ..
            } => Some(Message::CloseModal),
            _ => None,
        }));
        if self.tray.is_none() {
            subscriptions
                .push(iced::time::every(Duration::from_millis(20)).map(|_| Message::InitTray));
        }
        if self.pending_runtime.is_some() {
            subscriptions
                .push(iced::time::every(Duration::from_millis(80)).map(|_| Message::PollRuntime));
        }
        if self.tour.as_ref().is_some_and(|tour| !tour.complete) && self.window.is_some() {
            subscriptions
                .push(iced::time::every(Duration::from_millis(160)).map(|_| Message::TourTick));
        }
        let cycle_active = self.cycle.as_ref().is_some_and(|cycle| {
            matches!(
                cycle.phase,
                CyclePhase::OpenHold | CyclePhase::ClosedWait | CyclePhase::FinalDwell
            )
        });
        if cycle_active {
            subscriptions
                .push(iced::time::every(Duration::from_millis(100)).map(|_| Message::CycleTick));
        }
        Subscription::batch(subscriptions)
    }

    /// iced custom theme derived from the exact semantic palette.
    pub fn theme(&self, _window: window::Id) -> Option<Theme> {
        let (palette, _) = self.effective_palette();
        let iced_palette = iced::theme::Palette {
            background: color(palette.bg),
            text: color(palette.fg),
            primary: color(palette.accent),
            success: color(palette.green),
            warning: color(palette.amber),
            danger: color(palette.red),
        };
        Some(Theme::custom(
            if palette.bg == SemanticPalette::light().bg {
                "magpie-light"
            } else {
                "magpie-dark"
            },
            iced_palette,
        ))
    }

    /// Render the one window owned by the daemon.
    pub fn view(&self, _window: window::Id) -> Element<'_, Message> {
        let Some(ui) = self.ui.as_ref() else {
            return container(space::vertical()).into();
        };
        render_window(ui, self.system_is_dark)
    }

    fn tour_tick(&mut self) -> Task<Message> {
        let Some(window_id) = self.window else {
            return Task::none();
        };
        let Some(tour) = self.tour.as_mut() else {
            return Task::none();
        };
        if tour.complete || tour.in_flight.is_some() {
            return Task::none();
        }
        if tour.pending_capture.is_some() {
            if tour.settle_ticks > 0 {
                tour.settle_ticks -= 1;
                return Task::none();
            }
            if let Some(name) = tour.pending_capture.take() {
                tour.in_flight = Some(name);
                // Reject any capture name that could escape the scratch shots dir.
                return window::screenshot(window_id).map(Message::ShotReady);
            }
        }
        let Some(step) = tour.steps.pop_front() else {
            tour.complete = true;
            tour.log.push("complete".to_string());
            tour.write_log();
            let _ = std::fs::write(tour.dir.join("tour_complete"), "complete\n");
            if self.config.tour_exit {
                return Task::done(Message::Quit);
            }
            return Task::none();
        };
        tour.pending_capture = step.capture;
        if tour.pending_capture.is_some() {
            // Let the new page/modal paint at least a few frames before
            // grabbing the window screenshot; the first modal capture used
            // to race the first text/modal frame and came out blank.
            tour.settle_ticks = 3;
        }
        self.update(step.action)
    }

    /// Standalone capture entry point for acceptance tooling: enqueue a named
    /// screenshot into the active tour (or start a fresh single-shot tour).
    pub fn capture_acceptance_shot(&mut self, name: &str) -> Task<Message> {
        let safe = name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'));
        if !safe || name.contains("..") || name.is_empty() {
            return Task::none();
        }
        let Some(window_id) = self.window else {
            return Task::none();
        };
        if self.tour.is_none() {
            self.tour = Some(TourState::new(
                self.config.tour_dir.clone().unwrap_or_default(),
            ));
        }
        if let Some(tour) = self.tour.as_mut() {
            tour.complete = false;
            tour.in_flight = Some(format!("{safe}.png"));
        }
        window::screenshot(window_id).map(Message::ShotReady)
    }

    fn cycle_tick(&mut self) -> Task<Message> {
        let Some(cycle) = self.cycle.as_mut() else {
            return Task::none();
        };
        let Some(deadline) = cycle.deadline else {
            return Task::none();
        };
        if Instant::now() < deadline {
            return Task::none();
        }
        match cycle.phase {
            CyclePhase::OpenHold => {
                cycle.phase = CyclePhase::Closing;
                cycle.deadline = None;
                cycle.log("closing");
                let window_id = self.window.take();
                let _ = self.close_ui();
                window_id.map(window::close).unwrap_or_else(Task::none)
            }
            CyclePhase::ClosedWait => {
                cycle.phase = CyclePhase::AwaitingOpen;
                cycle.deadline = None;
                self.open_window_task()
            }
            CyclePhase::FinalDwell => {
                cycle.phase = CyclePhase::Complete;
                cycle.deadline = None;
                cycle.log("dwell_complete");
                if cycle.exit_when_done {
                    Task::done(Message::Quit)
                } else {
                    Task::none()
                }
            }
            _ => Task::none(),
        }
    }
}

impl Drop for DesktopApp {
    fn drop(&mut self) {
        let _ = self.close_ui();
        self.tray = None;
        self.runtime.shutdown();
    }
}

fn tray_menu_stream() -> impl iced::futures::Stream<Item = MenuEvent> {
    iced::futures::stream::unfold((), |()| async {
        loop {
            if let Ok(event) = MenuEvent::receiver().try_recv() {
                return Some((event, ()));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
}

fn tray_click_stream() -> impl iced::futures::Stream<Item = Message> {
    iced::futures::stream::unfold((), |()| async {
        loop {
            if let Ok(event) = TrayIconEvent::receiver().try_recv()
                && matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                )
            {
                return Some((Message::TrayIconClicked, ()));
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
}

fn shutdown_signal_stream() -> impl iced::futures::Stream<Item = Message> {
    iced::futures::stream::once(async {
        let ctrl_c = async {
            let _ = tokio::signal::ctrl_c().await;
        };
        #[cfg(unix)]
        let terminate = async {
            if let Ok(mut signal) =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            {
                signal.recv().await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        #[cfg(not(unix))]
        let terminate = std::future::pending::<()>();
        tokio::select! {
            _ = ctrl_c => {},
            _ = terminate => {},
        }
        Message::Quit
    })
}

/// Run the native `iced::daemon` desktop shell until Quit.
pub fn run_desktop(config: DesktopConfig) -> iced::Result {
    let boot_config = config.clone();
    iced::daemon(
        move || {
            let mut app = DesktopApp::new(boot_config.clone());
            let task = app.boot();
            (app, task)
        },
        DesktopApp::update,
        DesktopApp::view,
    )
    .title("magpie")
    .antialiasing(true)
    .scale_factor(|app: &DesktopApp, _window| app.text_scale_factor())
    .subscription(DesktopApp::subscription)
    .theme(DesktopApp::theme)
    .run()
}

fn tray_icon() -> Option<Icon> {
    let size = 32u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 5..27 {
        let half = ((y as i32 - 16).abs() / 2).max(1);
        for x in (16 - half)..(16 + half) {
            let index = ((y * size + x as u32) * 4) as usize;
            rgba[index..index + 4].copy_from_slice(&[0, 0, 0, 255]);
        }
    }
    Icon::from_rgba(rgba, size, size).ok()
}

fn system_locale() -> String {
    if let Some(locale) = env_locale(|key| std::env::var(key).ok()) {
        return locale;
    }
    std::process::Command::new("defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| {
            parse_apple_languages(&String::from_utf8_lossy(&output.stdout))
                .into_iter()
                .next()
        })
        .unwrap_or_else(|| "en-US".to_string())
}

fn bind_host(configured: &str, lan: bool) -> String {
    if lan {
        "0.0.0.0".to_string()
    } else {
        configured.to_string()
    }
}

/// Move the standard macOS traffic-light buttons down so their centre matches
/// the upstream window header (`cy = 25.75pt`). Iced's transparent titlebar
/// leaves them at the system default (~15.5pt), which would sit above the
/// 26pt `.side-top` controls.
#[cfg(target_os = "macos")]
fn align_mac_traffic_lights() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSWindowButton};
    use objc2_foundation::NSPoint;

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let windows = app.windows();
    for index in 0..windows.count() {
        let window = windows.objectAtIndex(index);
        let frame = window.frame();
        if (frame.size.width - f64::from(WINDOW_WIDTH)).abs() > 1.0
            || (frame.size.height - f64::from(WINDOW_HEIGHT)).abs() > 1.0
        {
            continue;
        }
        for kind in [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ] {
            if let Some(button) = window.standardWindowButton(kind) {
                let origin = button.frame().origin;
                button.setFrameOrigin(NSPoint::new(origin.x, origin.y - 10.25));
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn align_mac_traffic_lights() {}

/// Top inset of the sidebar header: keeps the toggle aligned with the
/// macOS traffic-light centre at the current window scale.
fn side_top_inset(window_scale: f32) -> f32 {
    let scale = if window_scale.is_finite() && window_scale > 0.0 {
        window_scale
    } else {
        1.0
    };
    3.0 / scale
}

fn normalize_accent_hex(value: &str) -> Option<String> {
    let trimmed = value.trim().to_ascii_lowercase();
    let body = trimmed.strip_prefix('#')?;
    match body.len() {
        3 if body.chars().all(|ch| ch.is_ascii_hexdigit()) => {
            let mut out = String::from("#");
            for ch in body.chars() {
                out.push(ch);
                out.push(ch);
            }
            Some(out)
        }
        6 if body.chars().all(|ch| ch.is_ascii_hexdigit()) => Some(trimmed),
        _ => None,
    }
}

fn font_choice(font: &str, default: &str) -> Option<magpie_core::settings::FontFace> {
    if font == default || font.trim().is_empty() {
        return None;
    }
    Some(magpie_core::settings::FontFace {
        family: Some(font.to_string()),
        name: Some(font.to_string()),
        weight: Some(400.0),
        style: Some("normal".to_string()),
        stretch: Some(100.0),
        extra: Default::default(),
    })
}

fn normalize_icon_name(name: &str) -> String {
    let tail = name.rsplit('/').next().unwrap_or(name);
    if tail.ends_with(".svg") {
        tail.to_string()
    } else {
        format!("{tail}.svg")
    }
}

fn color(hex: &str) -> Color {
    iced_color(hex).unwrap_or(Color::BLACK)
}

fn alpha(color: Color, alpha: f32) -> Color {
    Color { a: alpha, ..color }
}

fn card_style(palette: SemanticPalette, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        text_color: Some(color(palette.fg)),
        background: Some(Background::Color(color(palette.card))),
        border: Border {
            color: color(palette.line),
            width: 1.0,
            radius: radius.into(),
        },
        shadow: Shadow {
            color: alpha(Color::BLACK, 0.06),
            offset: Vector::new(0.0, 1.0),
            blur_radius: 2.0,
        },
        ..container::Style::default()
    }
}

fn subtle_style(palette: SemanticPalette, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        text_color: Some(color(palette.fg)),
        background: Some(Background::Color(color(palette.card_2))),
        border: Border {
            color: color(palette.line_2),
            width: 1.0,
            radius: radius.into(),
        },
        ..container::Style::default()
    }
}

fn pill_style(
    _palette: SemanticPalette,
    fill: &'static str,
    ink: &'static str,
) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        text_color: Some(color(ink)),
        background: Some(Background::Color(color(fill))),
        border: Border {
            radius: 999.into(),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

fn button_style(
    palette: SemanticPalette,
    primary: bool,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (background, ink, border_color) = if primary {
            (
                if hovered {
                    color(palette.accent).scale_alpha(0.88)
                } else {
                    color(palette.accent)
                },
                color(palette.accent_fg),
                color(palette.accent),
            )
        } else if active {
            (color(palette.sel), color(palette.fg), color(palette.line))
        } else if hovered {
            (color(palette.pill), color(palette.fg), color(palette.pill))
        } else {
            (color(palette.fg), color(palette.fg_2), color(palette.fg))
        };
        button::Style {
            background: if matches!(status, button::Status::Disabled) {
                Some(Background::Color(color(palette.pill)))
            } else if !primary && !active && !hovered {
                None
            } else {
                Some(Background::Color(background))
            },
            text_color: if matches!(status, button::Status::Disabled) {
                color(palette.muted)
            } else {
                ink
            },
            border: Border {
                color: border_color,
                width: if !primary && !active && !hovered {
                    0.0
                } else {
                    1.0
                },
                radius: 7.0.into(),
            },
            shadow: if primary {
                Shadow {
                    color: alpha(Color::BLACK, 0.10),
                    offset: Vector::new(0.0, 1.0),
                    blur_radius: 2.0,
                }
            } else {
                Shadow::default()
            },
            ..button::Style::default()
        }
    }
}

fn text_input_style(
    palette: SemanticPalette,
) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, status| text_input::Style {
        background: Background::Color(color(palette.card)),
        border: Border {
            color: if matches!(status, text_input::Status::Focused { .. }) {
                color(palette.accent)
            } else {
                color(palette.line)
            },
            width: if matches!(status, text_input::Status::Focused { .. }) {
                1.5
            } else {
                1.0
            },
            radius: 7.0.into(),
        },
        icon: color(palette.muted),
        placeholder: color(palette.muted),
        value: color(palette.fg),
        selection: color(palette.accent_soft),
    }
}

fn ui_card<'a>(
    content: impl Into<Element<'a, Message>>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    container(content)
        .padding(14)
        .width(Length::Fill)
        .style(card_style(palette, 12.0))
        .into()
}

fn ui_subtle<'a>(
    content: impl Into<Element<'a, Message>>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    container(content)
        .padding(10)
        .width(Length::Fill)
        .style(subtle_style(palette, 8.0))
        .into()
}

fn badge<'a>(
    label: impl Into<String>,
    foreground: &'static str,
    background: &'static str,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let label = label.into();
    container(
        text(label)
            .size(10.5)
            .line_height(1.15)
            .color(color(foreground)),
    )
    .height(Length::Fixed(22.0))
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .padding(Padding::from([0.0, 8.0]))
    .style(pill_style(palette, background, foreground))
    .into()
}

fn primary_button<'a>(
    label: impl Into<String>,
    message: Message,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let label: String = label.into();
    button(text(label).size(12.5).color(color(palette.accent_fg)))
        .padding(Padding::from([7.0, 12.0]))
        .on_press(message)
        .style(button_style(palette, true, false))
        .into()
}

fn secondary_button<'a>(
    label: impl Into<String>,
    message: Option<Message>,
    active: bool,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let label: String = label.into();
    button(text(label).size(12.0))
        .padding(Padding::from([6.0, 10.0]))
        .on_press_maybe(message)
        .style(button_style(palette, false, active))
        .into()
}

fn section_label<'a>(label: &'a str, palette: SemanticPalette) -> Element<'a, Message> {
    text(label)
        .size(11.0)
        .line_height(1.4)
        .font(Font {
            weight: iced::font::Weight::Semibold,
            ..Font::DEFAULT
        })
        .color(color(palette.muted))
        .into()
}

fn empty_state<'a>(
    title: impl Into<String>,
    body: impl Into<String>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    container(
        column![
            text(title.into())
                .size(14)
                .font(Font {
                    weight: iced::font::Weight::Semibold,
                    ..Font::DEFAULT
                })
                .color(color(palette.fg)),
            text(body.into()).size(12).color(color(palette.muted)),
        ]
        .spacing(6)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .padding(Padding::from([28.0, 16.0]))
    .into()
}

fn render_window(ui: &DesktopUiState, system_is_dark: bool) -> Element<'_, Message> {
    let palette = ui.snapshot.palette(system_is_dark);
    let sidebar = sidebar(ui, palette);
    let main = container(
        column![topbar(ui, palette), scrollable(page(ui, palette))]
            .spacing(0)
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill);
    let base: Element<'_, Message> = row![sidebar, main]
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    if ui.modal.is_some() {
        iced::widget::stack![base, modals::modal_overlay_view(ui, palette)]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        base
    }
}

fn nav_icon_name(view: View) -> &'static str {
    match view {
        View::Agents => "agents",
        View::Sessions => "sessions",
        View::Library => "library",
        View::Artifacts => "artifacts",
        View::Providers => "providers",
        View::Routing => "routing",
        View::Groups => "groups",
        View::Gateway => "gateway",
        View::Usage => "usage",
        View::Masking => "masking",
        View::Plugins => "plugins",
        View::Skydive => "skydive",
    }
}

fn nav_button_style(
    palette: SemanticPalette,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (background, border_color, border_width) = if active {
            (Some(color(palette.card)), color(palette.line), 1.0)
        } else if hovered {
            (Some(color(palette.pill)), color(palette.pill), 0.0)
        } else {
            (None, color(palette.fg), 0.0)
        };
        button::Style {
            background: background.map(Background::Color),
            text_color: color(if active { palette.fg } else { palette.fg_2 }),
            border: Border {
                color: border_color,
                width: border_width,
                radius: 7.0.into(),
            },
            shadow: if active {
                Shadow {
                    color: alpha(Color::BLACK, 0.08),
                    offset: Vector::new(0.0, 1.0),
                    blur_radius: 2.0,
                }
            } else {
                Shadow::default()
            },
            ..button::Style::default()
        }
    }
}

fn icon_button_style(
    palette: SemanticPalette,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let background = if active || hovered {
            Some(color(palette.pill))
        } else {
            None
        };
        button::Style {
            background: background.map(Background::Color),
            text_color: color(if active { palette.fg } else { palette.muted }),
            border: Border {
                radius: 7.0.into(),
                ..Border::default()
            },
            ..button::Style::default()
        }
    }
}

fn icon_button<'a>(
    handle: iced::widget::svg::Handle,
    size: f32,
    message: Option<Message>,
    palette: SemanticPalette,
    active: bool,
) -> Element<'a, Message> {
    let tint = if active { palette.mark } else { palette.muted };
    button(
        container(
            svg::Svg::new(handle)
                .width(size)
                .height(size)
                .style(move |_, _| svg::Style {
                    color: Some(color(tint)),
                }),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center),
    )
    .width(Length::Fixed(26.0))
    .height(Length::Fixed(26.0))
    .padding(0)
    .on_press_maybe(message)
    .style(icon_button_style(palette, active))
    .into()
}

const CLIPBOARD_ICON: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="5.5" y="5.5" width="8" height="9" rx="1.5"/><path d="M10.5 5.5V3.8A1.3 1.3 0 0 0 9.2 2.5H4.3A1.3 1.3 0 0 0 3 3.8v7.4a1.3 1.3 0 0 0 1.3 1.3h1.2"/></svg>"##;

/// Clipboard-shaped copy button built on top of [`icon_button`].
fn clipboard_icon_button<'a>(value: &str, palette: SemanticPalette) -> Element<'a, Message> {
    let handle = svg::Handle::from_memory(CLIPBOARD_ICON.to_vec());
    icon_button(
        handle,
        13.0,
        Some(Message::CopyText(value.to_string())),
        palette,
        false,
    )
}

fn nav_svg<'a>(
    ui: &'a DesktopUiState,
    name: &str,
    size: f32,
    tint: &'static str,
) -> Element<'a, Message> {
    match ui.icons.peek_nav(name) {
        Some(handle) => svg::Svg::new(handle)
            .width(size)
            .height(size)
            .style(move |_, _| svg::Style {
                color: Some(color(tint)),
            })
            .into(),
        None => space::horizontal()
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .into(),
    }
}

/// Center a label inside a fill-height row container (sidebar rows, foot rows).
fn centered_row<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Start)
        .align_y(Alignment::Center)
        .into()
}

fn sidebar(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    if ui.sidebar_collapsed {
        return space::horizontal().width(Length::Fixed(0.0)).into();
    }
    let lang = ui.lang();
    let mut nav = column![].spacing(1);
    for view in View::ALL {
        if view == View::Sessions {
            nav = nav.push(nav_group(TextKey::MyData, lang, palette, true));
        } else if view == View::Providers {
            nav = nav.push(nav_group(TextKey::MyModels, lang, palette, false));
        } else if view == View::Usage {
            nav = nav.push(nav_group(TextKey::Insights, lang, palette, false));
        } else if view == View::Plugins {
            nav = nav.push(nav_group(TextKey::Extend, lang, palette, false));
        }
        nav = nav.push(nav_button(ui, view, palette));
        if !ui.settings_open
            && ui.view == view
            && let Some(sub) = sidebar_subnav(ui, view, palette)
        {
            nav = nav.push(sub);
        }
    }

    // Settings sub-navigation, shown above the foot's Settings row (.nav-sub).
    let settings_sub = if ui.settings_open {
        let mut tabs = column![].spacing(1);
        for tab in SettingsTab::ALL {
            let selected = ui.settings_tab == tab;
            tabs = tabs.push(
                button(centered_row(
                    text(tr(lang, tab.key()))
                        .size(12.5)
                        .line_height(1.15)
                        .color(color(if selected { palette.fg } else { palette.ctl_fg }))
                        .font(if selected {
                            Font {
                                weight: iced::font::Weight::Medium,
                                ..Font::DEFAULT
                            }
                        } else {
                            Font::DEFAULT
                        })
                        .into(),
                ))
                .width(Length::Fill)
                .height(Length::Fixed(26.0))
                .padding(Padding::from([0.0, 10.0]))
                .on_press(Message::OpenSettings(tab))
                .style({
                    move |_, status| {
                        let hovered =
                            matches!(status, button::Status::Hovered | button::Status::Pressed);
                        button::Style {
                            background: if selected {
                                Some(Background::Color(color(palette.card)))
                            } else if hovered {
                                Some(Background::Color(color(palette.pill)))
                            } else {
                                None
                            },
                            text_color: color(if selected { palette.fg } else { palette.ctl_fg }),
                            border: Border {
                                radius: 6.0.into(),
                                ..Border::default()
                            },
                            ..button::Style::default()
                        }
                    }
                }),
            );
        }
        Element::from(
            row![
                container(space::vertical())
                    .width(Length::Fixed(1.0))
                    .height(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(color(palette.line))),
                        ..container::Style::default()
                    }),
                tabs,
            ]
            .spacing(8)
            .padding(Padding {
                top: 4.0,
                right: 0.0,
                bottom: 2.0,
                left: 16.0,
            }),
        )
    } else {
        Element::from(column![].height(Length::Fixed(0.0)))
    };

    let settings_row_anchor = button(centered_row(
        row![
            nav_svg(
                ui,
                "gear",
                15.0,
                if ui.settings_open {
                    palette.mark
                } else {
                    palette.muted
                }
            ),
            text(tr(lang, TextKey::Settings))
                .size(13)
                .line_height(1.15)
                .color(color(if ui.settings_open {
                    palette.fg
                } else {
                    palette.fg_2
                })),
        ]
        .spacing(9)
        .align_y(Alignment::Center)
        .into(),
    ))
    .width(Length::Fill)
    .height(Length::Fixed(30.0))
    .padding(Padding::from([0.0, 8.0]))
    .on_press(Message::OpenSettings(SettingsTab::General))
    .style(nav_button_style(palette, ui.settings_open));

    let gateway = &ui.snapshot.gateway;
    let gateway_addr = gateway
        .addr
        .clone()
        .unwrap_or_else(|| format!("127.0.0.1:{}", ui.snapshot.settings.port));
    let dot_fill = if gateway.running {
        palette.green
    } else {
        palette.faint
    };
    let dot_ring = if gateway.running {
        palette.green_soft
    } else {
        palette.pill
    };
    let gateway_row = button(centered_row(
        row![
            container(
                container(space::vertical())
                    .width(Length::Fixed(7.0))
                    .height(Length::Fixed(7.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(color(dot_fill))),
                        border: Border {
                            radius: 999.0.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    }),
            )
            .width(Length::Fixed(13.0))
            .height(Length::Fixed(13.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                background: Some(Background::Color(color(dot_ring))),
                border: Border {
                    radius: 999.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            }),
            text(if gateway.running {
                format!("{} {}", tr(lang, TextKey::Gateway), gateway_addr)
            } else {
                tr(lang, TextKey::GatewayStopped).to_string()
            })
            .size(11.5)
            .line_height(1.15)
            .color(color(palette.muted)),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into(),
    ))
    .width(Length::Fill)
    .height(Length::Fixed(26.0))
    .padding(Padding::from([0.0, 9.0]))
    .on_press(Message::Navigate(View::Gateway))
    .style({
        move |_, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: if hovered {
                    Some(Background::Color(color(palette.pill)))
                } else {
                    None
                },
                text_color: color(palette.muted),
                border: Border {
                    radius: 6.0.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            }
        }
    });

    let settings_row = settings_row_anchor;
    let collapse = ui
        .icons
        .peek_nav("toggle")
        .map(|handle| icon_button(handle, 15.0, Some(Message::ToggleSidebar), palette, false))
        .unwrap_or_else(|| space::horizontal().width(Length::Fixed(26.0)).into());
    let side_top = container(
        row![
            collapse,
            space::horizontal().width(Length::Fixed(8.0)),
            nav_svg(ui, "bird", 18.0, palette.fg),
            space::horizontal().width(Length::Fixed(7.0)),
            text("magpie")
                .size(13.5)
                .line_height(1.15)
                .font(Font {
                    weight: iced::font::Weight::Semibold,
                    ..Font::DEFAULT
                })
                .color(color(palette.fg)),
        ]
        .spacing(0)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fixed(50.0))
    .align_x(Alignment::Start)
    .align_y(Alignment::Center)
    .padding(Padding {
        top: side_top_inset(1.0),
        right: 0.0,
        bottom: 0.0,
        left: 96.0,
    });

    let foot = column![
        container(space::vertical().height(1.0))
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(color(palette.line_2))),
                ..container::Style::default()
            }),
        settings_sub,
        settings_row,
        gateway_row,
    ]
    .spacing(1)
    .padding(Padding {
        top: 8.0,
        right: 10.0,
        bottom: 10.0,
        left: 10.0,
    });

    let body = column![
        side_top,
        container(nav)
            .height(Length::Fill)
            .width(Length::Fill)
            .padding(Padding {
                top: 0.0,
                right: 10.0,
                bottom: 10.0,
                left: 10.0,
            }),
        foot,
    ]
    .height(Length::Fill)
    .width(Length::Fixed(SIDEBAR_WIDTH - 1.0));

    row![
        container(body)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(color(palette.bg))),
                ..container::Style::default()
            }),
        container(space::vertical())
            .width(Length::Fixed(1.0))
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(color(palette.line))),
                ..container::Style::default()
            }),
    ]
    .width(Length::Fixed(SIDEBAR_WIDTH))
    .height(Length::Fill)
    .into()
}

fn sidebar_subnav(
    ui: &DesktopUiState,
    view: View,
    palette: SemanticPalette,
) -> Option<Element<'_, Message>> {
    let (labels, icons, active, messages): (
        Vec<&'static str>,
        Vec<&'static str>,
        usize,
        Vec<Message>,
    ) = match view {
        View::Library => (
            vec!["指令", "记忆", "MCP 服务器", "技能"],
            vec!["≡", "◉", "⚙", "✦"],
            ui.library_tab,
            (0..4).map(Message::SelectLibraryTab).collect(),
        ),
        View::Usage => (
            vec!["概览", "请求", "会话", "上下文"],
            vec!["▦", "≡", "◉", "▤"],
            ui.usage_tab,
            (0..4).map(Message::SelectUsageTab).collect(),
        ),
        View::Plugins => (
            vec!["内置", "发现", "已安装"],
            vec!["▣", "◎", "◈"],
            ui.plugins_tab,
            (0..3).map(Message::SelectPluginsTab).collect(),
        ),
        _ => return None,
    };
    let mut rows = column![].spacing(1);
    for (index, label) in labels.into_iter().enumerate() {
        let selected = index == active;
        let message = messages.get(index).cloned()?;
        let glyph = icons.get(index).copied().unwrap_or("·");
        rows = rows.push(
            button(centered_row(
                row![
                    text(glyph).size(11.0).color(color(palette.muted)),
                    text(label)
                        .size(12.5)
                        .line_height(1.15)
                        .color(color(if selected { palette.fg } else { palette.ctl_fg })),
                ]
                .spacing(7)
                .align_y(Alignment::Center)
                .into(),
            ))
            .width(Length::Fill)
            .height(Length::Fixed(26.0))
            .padding(Padding::from([0.0, 10.0]))
            .on_press(message)
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: if selected {
                        Some(Background::Color(color(palette.card)))
                    } else if hovered {
                        Some(Background::Color(color(palette.pill)))
                    } else {
                        None
                    },
                    text_color: color(if selected { palette.fg } else { palette.ctl_fg }),
                    border: Border {
                        radius: 6.0.into(),
                        ..Border::default()
                    },
                    ..button::Style::default()
                }
            }),
        );
    }
    Some(
        row![
            container(space::vertical())
                .width(Length::Fixed(1.0))
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(color(palette.line))),
                    ..container::Style::default()
                }),
            rows,
        ]
        .spacing(8)
        .padding(Padding {
            top: 2.0,
            right: 0.0,
            bottom: 4.0,
            left: 16.0,
        })
        .into(),
    )
}

fn nav_group<'a>(
    key: TextKey,
    lang: Language,
    palette: SemanticPalette,
    _first: bool,
) -> Element<'a, Message> {
    container(section_label(tr(lang, key), palette))
        .padding(Padding {
            top: 14.0,
            right: 8.0,
            bottom: 4.0,
            left: 8.0,
        })
        .into()
}

fn nav_button<'a>(
    ui: &'a DesktopUiState,
    view: View,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let active = !ui.settings_open && ui.view == view;
    let label = tr(ui.lang(), view_key(view));
    let icon = nav_svg(
        ui,
        nav_icon_name(view),
        16.0,
        if active { palette.mark } else { palette.muted },
    );
    let mut nav_row = row![
        icon,
        text(label)
            .size(13)
            .line_height(1.4)
            .color(color(if active { palette.fg } else { palette.fg_2 }))
            .font(if active {
                Font {
                    weight: iced::font::Weight::Medium,
                    ..Font::DEFAULT
                }
            } else {
                Font::DEFAULT
            }),
    ]
    .spacing(9)
    .align_y(Alignment::Center);
    if active && matches!(view, View::Library | View::Usage | View::Plugins) {
        nav_row = nav_row
            .push(space::horizontal())
            .push(text("⌃").size(11.0).color(color(palette.muted)));
    }
    button(centered_row(nav_row.into()))
        .width(Length::Fill)
        .height(Length::Fixed(30.0))
        .padding(Padding::from([0.0, 8.0]))
        .on_press(Message::Navigate(view))
        .style(nav_button_style(palette, active))
        .into()
}

fn crumb_group(view: View) -> Option<TextKey> {
    match view {
        View::Sessions | View::Library | View::Artifacts => Some(TextKey::MyData),
        View::Providers | View::Routing | View::Groups | View::Gateway => Some(TextKey::MyModels),
        View::Usage | View::Masking => Some(TextKey::Insights),
        View::Plugins | View::Skydive => Some(TextKey::Extend),
        View::Agents => None,
    }
}

fn topbar(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let mut crumb_items: Vec<Element<'_, Message>> = Vec::new();
    let separator = |palette: SemanticPalette| -> Element<'_, Message> {
        text("/")
            .size(13.5)
            .line_height(1.15)
            .color(color(palette.faint))
            .into()
    };
    let strong = |label: &'static str, palette: SemanticPalette| -> Element<'_, Message> {
        text(label)
            .size(13.5)
            .line_height(1.15)
            .font(Font {
                weight: iced::font::Weight::Semibold,
                ..Font::DEFAULT
            })
            .color(color(palette.fg))
            .into()
    };
    if ui.settings_open {
        crumb_items.push(
            text(tr(lang, TextKey::Settings))
                .size(13.5)
                .line_height(1.15)
                .color(color(palette.muted))
                .into(),
        );
        crumb_items.push(separator(palette));
        crumb_items.push(strong(tr(lang, ui.settings_tab.key()), palette));
    } else if let Some(group) = crumb_group(ui.view) {
        crumb_items.push(
            text(tr(lang, group))
                .size(13.5)
                .line_height(1.15)
                .color(color(palette.muted))
                .into(),
        );
        crumb_items.push(separator(palette));
        crumb_items.push(strong(tr(lang, view_key(ui.view)), palette));
        if let Some(sub) = subpage_crumb(ui) {
            crumb_items.push(separator(palette));
            crumb_items.push(strong(sub, palette));
        }
    } else {
        crumb_items.push(strong(tr(lang, view_key(ui.view)), palette));
        if let Some(sub) = subpage_crumb(ui) {
            crumb_items.push(separator(palette));
            crumb_items.push(strong(sub, palette));
        }
    }
    let mut crumb_row = row![].spacing(7).align_y(Alignment::Center);
    for item in crumb_items {
        crumb_row = crumb_row.push(item);
    }
    let crumb: Element<'_, Message> = crumb_row.into();

    let sync = ui
        .icons
        .peek_nav("sync")
        .map(|handle| icon_button(handle, 14.0, Some(Message::Refresh), palette, false))
        .unwrap_or_else(|| space::horizontal().width(Length::Fixed(26.0)).into());
    let search_handle = svg::Handle::from_memory(crate::widgets::SEARCH_ICON.to_vec());
    let search = icon_button(
        search_handle,
        14.0,
        Some(Message::OpenModal(ModalKind::CommandPalette)),
        palette,
        false,
    );
    let mut trailing: Vec<Element<'_, Message>> = Vec::new();
    if ui.settings_open {
        trailing.push(crate::widgets::search_input_pill(
            "查找设置",
            &ui.search,
            Message::SearchChanged,
            palette,
        ));
    } else if ui.view == View::Library {
        trailing.push(secondary_button("资源库文件夹", None, false, palette));
        trailing.push(secondary_button(
            "备份",
            Some(Message::OpenModal(ModalKind::Backup)),
            false,
            palette,
        ));
    }
    trailing.push(sync);
    trailing.push(search);

    let collapsed = ui.sidebar_collapsed;
    let mut top_row = row![].spacing(0).align_y(Alignment::Center);
    if collapsed {
        let toggle_handle = ui
            .icons
            .peek_nav("toggle-empty")
            .or_else(|| ui.icons.peek_nav("toggle"));
        if let Some(handle) = toggle_handle {
            top_row = top_row.push(icon_button(
                handle,
                15.0,
                Some(Message::ToggleSidebar),
                palette,
                false,
            ));
        }
        top_row = top_row
            .push(space::horizontal().width(Length::Fixed(8.0)))
            .push(nav_svg(ui, "bird", 18.0, palette.fg))
            .push(space::horizontal().width(Length::Fixed(7.0)))
            .push(
                container(
                    text("magpie")
                        .size(13.5)
                        .line_height(1.15)
                        .font(Font {
                            weight: iced::font::Weight::Semibold,
                            ..Font::DEFAULT
                        })
                        .color(color(palette.fg)),
                )
                .padding(Padding {
                    top: 2.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 0.0,
                }),
            )
            .push(space::horizontal().width(Length::Fixed(10.0)))
            .push(crumb);
    } else {
        top_row = top_row.push(crumb);
    }
    top_row = top_row.push(space::horizontal());
    for item in trailing {
        top_row = top_row.push(item);
    }
    let bar_height = if collapsed { 50.0 } else { TOPBAR_HEIGHT };
    let bar_left = if collapsed { 96.0 } else { 20.0 };
    container(column![
        container(top_row.padding(Padding {
            top: 2.0,
            right: 10.0,
            bottom: 0.0,
            left: bar_left,
        }))
        .height(Length::Fixed(bar_height))
        .width(Length::Fill)
        .align_y(Alignment::Center),
        container(space::vertical().height(1.0))
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(color(palette.line))),
                ..container::Style::default()
            }),
    ])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(Background::Color(color(palette.bg))),
        ..container::Style::default()
    })
    .into()
}

fn subpage_crumb(ui: &DesktopUiState) -> Option<&'static str> {
    match ui.view {
        View::Agents => Some("本机"),
        View::Library => Some(["指令", "记忆", "MCP 服务器", "技能"][ui.library_tab.min(3)]),
        View::Usage => Some(["概览", "请求", "会话", "上下文"][ui.usage_tab.min(3)]),
        View::Plugins => Some(["内置", "发现", "已安装"][ui.plugins_tab.min(2)]),
        _ => None,
    }
}

fn view_key(view: View) -> TextKey {
    match view {
        View::Agents => TextKey::Agents,
        View::Sessions => TextKey::Sessions,
        View::Library => TextKey::Library,
        View::Artifacts => TextKey::Artifacts,
        View::Providers => TextKey::Providers,
        View::Routing => TextKey::Routing,
        View::Groups => TextKey::RoutingGroups,
        View::Gateway => TextKey::Gateway,
        View::Usage => TextKey::Usage,
        View::Masking => TextKey::Masking,
        View::Plugins => TextKey::Plugins,
        View::Skydive => TextKey::Skydive,
    }
}

fn page<'a>(ui: &'a DesktopUiState, palette: SemanticPalette) -> Element<'a, Message> {
    if ui.settings_open {
        return pages::settings_page(ui, palette);
    }
    let content = match ui.view {
        View::Agents => pages::agents_page(ui, palette),
        View::Sessions => pages::sessions_page(ui, palette),
        View::Library => pages::library_page(ui, palette),
        View::Artifacts => pages::artifacts_page(ui, palette),
        View::Providers => pages::providers_page(ui, palette),
        View::Routing => pages::routing_page(ui, palette),
        View::Groups => pages::groups_page(ui, palette),
        View::Gateway => pages::gateway_page(ui, palette),
        View::Usage => pages::usage_page(ui, palette),
        View::Masking => pages::masking_page(ui, palette),
        View::Plugins => pages::plugins_page(ui, palette),
        View::Skydive => pages::skydive_page(ui, palette),
    };
    container(container(content).max_width(1200.0).width(Length::Fill))
        .width(Length::Fill)
        .align_x(Alignment::Center)
        .padding(Padding {
            top: 3.0,
            right: 12.0,
            bottom: 4.0,
            left: 12.0,
        })
        .into()
}

fn metric_card<'a>(
    label: impl Into<String>,
    value: impl Into<String>,
    hint: impl Into<String>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    container(
        column![
            text(label.into()).size(11).color(color(palette.muted)),
            text(value.into()).size(22).font(Font {
                weight: iced::font::Weight::Semibold,
                ..Font::DEFAULT
            }),
            text(hint.into()).size(11).color(color(palette.faint)),
        ]
        .spacing(3),
    )
    .width(Length::Fill)
    .padding(Padding::from([10.0, 14.0]))
    .align_x(Alignment::Start)
    .align_y(Alignment::Center)
    .into()
}
fn editor_field<'a>(
    label: &'a str,
    input: Element<'a, Message>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    column![text(label).size(11.5).color(color(palette.muted)), input,]
        .spacing(4)
        .width(Length::Fill)
        .into()
}

fn editor_text<'a>(
    label: &'a str,
    value: &'a str,
    placeholder: &'a str,
    on_input: fn(String) -> Message,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    editor_field(
        label,
        text_input(placeholder, value)
            .on_input(on_input)
            .padding(Padding::from([7.0, 10.0]))
            .size(12.5)
            .style(text_input_style(palette))
            .into(),
        palette,
    )
}

fn editor_error<'a>(
    error: Option<&'a String>,
    palette: SemanticPalette,
) -> Option<Element<'a, Message>> {
    error.map(|error| {
        text(error.clone())
            .size(11.5)
            .color(color(palette.red))
            .into()
    })
}

fn provider_editor<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Option<Element<'a, Message>> {
    let Some(EditorState::Provider(draft)) = ui.editor.as_ref() else {
        return None;
    };
    let id_input: Element<'a, Message> = if draft.editing {
        text_input("供应商标识", &draft.id)
            .padding(Padding::from([7.0, 10.0]))
            .size(12.5)
            .style(text_input_style(palette))
            .into()
    } else {
        text_input("供应商标识", &draft.id)
            .on_input(Message::ProviderIdChanged)
            .padding(Padding::from([7.0, 10.0]))
            .size(12.5)
            .style(text_input_style(palette))
            .into()
    };
    let key_input = text_input(
        if draft.editing {
            "留空则保留已存密钥"
        } else {
            "可选 API 密钥"
        },
        draft.key.as_str(),
    )
    .secure(true)
    .on_input(|value| Message::ProviderKeyChanged(SecretText(value)))
    .padding(Padding::from([7.0, 10.0]))
    .size(12.5)
    .style(text_input_style(palette));
    let mut card = column![
        row![
            text(if draft.editing {
                tr(ui.lang(), TextKey::EditProvider)
            } else {
                tr(ui.lang(), TextKey::AddProvider)
            })
            .size(14),
            space::horizontal(),
            secondary_button(
                tr(ui.lang(), TextKey::CloseWindow),
                Some(Message::CloseEditor),
                false,
                palette
            ),
        ]
        .align_y(Alignment::Center),
        row![
            editor_field("供应商标识", id_input, palette),
            editor_text(
                "显示名称",
                &draft.name,
                "供应商名称",
                Message::ProviderNameChanged,
                palette,
            ),
        ]
        .spacing(10),
        row![
            editor_text(
                "接口地址",
                &draft.base_url,
                if draft.editing {
                    "留空则保留原有地址"
                } else {
                    "https://api.example.com/v1"
                },
                Message::ProviderBaseUrlChanged,
                palette,
            ),
            editor_field("API 密钥", key_input.into(), palette),
        ]
        .spacing(10),
        editor_text(
            "模型",
            &draft.models,
            "gpt-5, gpt-5-mini",
            Message::ProviderModelsChanged,
            palette,
        ),
    ]
    .spacing(9);
    if let Some(error) = editor_error(ui.editor_error.as_ref(), palette) {
        card = card.push(error);
    }
    card = card.push(
        row![
            primary_button("保存供应商", Message::SaveProviderDraft, palette),
            secondary_button("取消", Some(Message::CloseEditor), false, palette),
        ]
        .spacing(7),
    );
    Some(ui_card(card, palette))
}

fn group_editor<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Option<Element<'a, Message>> {
    let Some(EditorState::Group(draft)) = ui.editor.as_ref() else {
        return None;
    };
    let id_input: Element<'a, Message> = if draft.editing {
        text_input("路由组标识", &draft.id)
            .padding(Padding::from([7.0, 10.0]))
            .size(12.5)
            .style(text_input_style(palette))
            .into()
    } else {
        text_input("路由组标识", &draft.id)
            .on_input(Message::GroupIdChanged)
            .padding(Padding::from([7.0, 10.0]))
            .size(12.5)
            .style(text_input_style(palette))
            .into()
    };
    let mut card = column![
        row![
            text(if draft.editing {
                "编辑路由组"
            } else {
                "新建路由组"
            })
            .size(14),
            space::horizontal(),
            secondary_button("关闭", Some(Message::CloseEditor), false, palette),
        ]
        .align_y(Alignment::Center),
        row![
            editor_field("路由组标识", id_input, palette),
            editor_text(
                "显示名称",
                &draft.name,
                "快速响应",
                Message::GroupNameChanged,
                palette,
            ),
        ]
        .spacing(10),
        row![
            editor_text(
                "成员",
                &draft.members,
                "供应商/模型，多个用逗号隔开",
                Message::GroupMembersChanged,
                palette,
            ),
            editor_text(
                "路由策略",
                &draft.routing,
                "优先 / 加权",
                Message::GroupRoutingChanged,
                palette,
            ),
        ]
        .spacing(10),
    ]
    .spacing(9);
    if let Some(error) = editor_error(ui.editor_error.as_ref(), palette) {
        card = card.push(error);
    }
    card = card.push(
        row![
            primary_button("保存路由组", Message::SaveGroupDraft, palette),
            secondary_button("取消", Some(Message::CloseEditor), false, palette),
        ]
        .spacing(7),
    );
    Some(ui_card(card, palette))
}

fn theme_fg_color(palette: SemanticPalette) -> &'static str {
    palette.fg
}

/// Normalize a bucket's tokens against the cycle maximum (0..=100).
/// Returns `100` for the maximum bucket and `0` when `tokens == 0`.
pub fn usage_bar_pct(tokens: u64, max_tokens: u64) -> u32 {
    if tokens == 0 || max_tokens == 0 {
        return 0;
    }
    let pct = ((tokens as f64 / max_tokens as f64) * 100.0).round() as u32;
    pct.min(100)
}

fn permission_row<'a>(
    title: &'a str,
    detail: &'a str,
    palette: SemanticPalette,
    lang: Language,
) -> Element<'a, Message> {
    ui_subtle(
        row![
            column![
                text(title).size(12.5),
                text(detail).size(11).color(color(palette.muted)),
            ]
            .spacing(2)
            .width(Length::Fill),
            badge(
                tr(lang, TextKey::NotGranted),
                palette.amber,
                palette.amber_soft,
                palette
            ),
            secondary_button(tr(lang, TextKey::OpenSettingsBtn), None, false, palette),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        palette,
    )
}

fn human_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn setting_choices<'a>(
    title: impl Into<String>,
    detail: impl Into<String>,
    choices: Vec<(String, Message, bool)>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let active = choices.iter().position(|(_, _, active)| *active);
    let labels: Vec<String> = choices.iter().map(|(label, _, _)| label.clone()).collect();
    let messages: Vec<Message> = choices.into_iter().map(|(_, message, _)| message).collect();
    let control = crate::widgets::segmented_control(
        &labels,
        active,
        move |index| {
            messages
                .get(index)
                .cloned()
                .unwrap_or_else(|| Message::Refresh)
        },
        palette,
    );
    row![
        column![
            text(title.into()).size(12.5),
            text(detail.into()).size(11.5).color(color(palette.muted)),
        ]
        .spacing(2)
        .width(Length::Fill),
        control,
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into()
}

fn short_path(path: &str) -> String {
    if path.chars().count() <= 30 {
        return path.to_string();
    }
    let tail: String = path
        .chars()
        .rev()
        .take(29)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("…{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn isolated_app() -> (tempfile::TempDir, DesktopApp) {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("providers.json"),
            r#"{
              "providers":[
                {"id":"openai","name":"OpenAI","icon":"openai","models":["gpt-5"],"chat":"http://127.0.0.1:9/v1"},
                {"id":"anthropic","name":"Anthropic","icon":"anthropic","models":["claude"],"anthropic":"http://127.0.0.1:9/v1"}
              ],
              "groups":[{"id":"fast","name":"Fast","members":["openai/gpt-5"],"routing":"priority"}]
            }"#,
        )
        .expect("providers");
        std::fs::write(
            dir.path().join("settings.json"),
            r#"{"theme":"system","lang":"zh","colorblind":false,"port":13425,"unknownField":42}"#,
        )
        .expect("settings");
        let mut config = DesktopConfig::new(dir.path(), "127.0.0.1", 13425, DesktopMode::Gui);
        config.auto_start_gateway = false;
        config.tour_dir = None;
        (dir, DesktopApp::new(config))
    }

    #[test]
    fn navigation_search_and_settings_state_machine_cover_required_rounds() {
        let (_dir, mut app) = isolated_app();
        let _ = app.open_window_task();
        assert!(app.ui_state().is_some());
        for round in 0..5 {
            for view in View::ALL {
                let ui = app.ui.as_mut().expect("ui");
                ui.activate(view);
                assert_eq!(ui.view, view);
                assert!(!ui.settings_open);
            }
            for tab in SettingsTab::ALL {
                let ui = app.ui.as_mut().expect("ui");
                ui.open_settings(tab);
                assert!(ui.settings_open);
                assert_eq!(ui.settings_tab, tab);
            }
            assert!(round < 5);
        }
        let ui = app.ui.as_mut().expect("ui");
        ui.activate(View::Providers);
        ui.search = "claude".to_string();
        let providers = ui.filtered_providers();
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].id, "anthropic");
        ui.search = "no-such-model".to_string();
        assert!(ui.filtered_providers().is_empty());
        ui.activate(View::Groups);
        ui.search = "priority".to_string();
        assert_eq!(ui.filtered_groups().len(), 1);
        ui.search = "no-such-group".to_string();
        assert!(ui.filtered_groups().is_empty());
    }

    #[test]
    fn close_takes_ui_clears_icon_cache_and_runs_drop() {
        let (_dir, mut app) = isolated_app();
        let _ = app.open_window_task();
        let ui = app.ui_state().expect("open ui");
        assert!(!ui.icons.is_empty(), "view icon must be loaded lazily");
        let loaded_before = ui.icons.len();
        let report = app.close_ui();
        assert!(report.had_ui);
        assert!(report.had_window);
        assert_eq!(report.icons_before, loaded_before);
        assert_eq!(report.icons_after, 0);
        assert!(report.ui_dropped);
        assert!(app.ui_state().is_none());
        assert!(app.last_close().ui_dropped);
        assert!(app.last_drop_signal.is_dropped());
    }

    #[test]
    fn settings_round_trip_updates_live_state_and_keeps_unknown_fields() {
        let (dir, mut app) = isolated_app();
        let _ = app.open_window_task();
        app.ui
            .as_mut()
            .expect("ui")
            .save_appearance(ThemePreference::Dark, "en", true)
            .expect("save appearance");
        assert_eq!(
            app.ui.as_ref().unwrap().snapshot.settings.theme,
            ThemePreference::Dark
        );
        assert_eq!(
            app.ui
                .as_ref()
                .unwrap()
                .snapshot
                .settings
                .effective_language,
            Language::En
        );
        assert!(app.ui.as_ref().unwrap().snapshot.settings.colorblind);
        let stored = load_settings(&dir.path().join("settings.json")).expect("reload");
        assert_eq!(stored.theme.as_deref(), Some("dark"));
        assert_eq!(stored.lang.as_deref(), Some("en"));
        assert_eq!(stored.colorblind, Some(true));
        assert_eq!(stored.extra["unknownField"], 42);
    }

    #[test]
    fn provider_editor_operation_persists_and_closes_cleanly() {
        let (dir, mut app) = isolated_app();
        let _ = app.open_window_task();
        let _ = app.update(Message::AddProvider);
        let _ = app.update(Message::ProviderIdChanged("local-test".to_string()));
        let _ = app.update(Message::ProviderNameChanged("Local Test".to_string()));
        let _ = app.update(Message::ProviderBaseUrlChanged(
            "http://127.0.0.1:18424/v1".to_string(),
        ));
        let _ = app.update(Message::ProviderModelsChanged("m1, m2".to_string()));
        let _ = app.update(Message::ProviderKeyChanged(SecretText(
            "synthetic-new-key".to_string(),
        )));
        let debug = format!("{:?}", app.ui_state().unwrap().editor.as_ref());
        assert!(!debug.contains("synthetic-new-key"));
        let _ = app.update(Message::SaveProviderDraft);
        assert!(app.ui_state().unwrap().editor.is_none());
        let providers =
            magpie_core::load_providers(&dir.path().join("providers.json")).expect("providers");
        let added = providers
            .providers
            .unwrap()
            .into_iter()
            .find(|provider| provider.id.as_deref() == Some("local-test"))
            .expect("added provider");
        assert_eq!(added.key.as_deref(), Some("synthetic-new-key"));
        assert_eq!(added.models.as_deref().unwrap(), ["m1", "m2"]);
        assert!(!format!("{:?}", app.ui_state().unwrap().snapshot).contains("synthetic-new-key"));
    }

    #[test]
    fn occupied_port_sets_field_error_and_does_not_save_settings() {
        let (dir, mut app) = isolated_app();
        let _ = app.open_window_task();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("occupied listener");
        let port = listener.local_addr().expect("addr").port();
        let _ = app.update(Message::PortChanged(port.to_string()));
        let _ = app.update(Message::SavePort);
        let ui = app.ui_state().expect("ui");
        assert!(
            ui.port_error
                .as_deref()
                .is_some_and(|error| error.contains("already in use"))
        );
        assert_eq!(ui.snapshot.settings.port, 13425);
        let stored = load_settings(&dir.path().join("settings.json")).expect("settings");
        assert_eq!(stored.port, Some(13425));
    }

    #[test]
    fn usage_bar_pct_is_normalized_to_cycle_max() {
        let buckets = [
            ("2026-12-24", 400u64),
            ("2026-12-25", 800),
            ("2026-12-26", 200),
        ];
        let max = buckets
            .iter()
            .map(|(_, tokens)| *tokens)
            .max()
            .unwrap_or(1)
            .max(1);
        let pcts: Vec<u32> = buckets
            .iter()
            .map(|(_, tokens)| usage_bar_pct(*tokens, max))
            .collect();
        assert_eq!(pcts, vec![50, 100, 25]);
        assert_eq!(pcts.iter().copied().max(), Some(100));
        assert!(pcts.iter().all(|pct| *pct <= 100));
        assert_eq!(usage_bar_pct(0, 0), 0);
        assert_eq!(usage_bar_pct(0, 100), 0);
    }

    #[test]
    fn short_path_never_slices_inside_utf8() {
        let path = "/tmp/隔离目录/这是一个很长的测试路径/abcdefghijklmnopqrstuvwxyz";
        let shortened = short_path(path);
        assert!(shortened.starts_with('…'));
        assert!(shortened.chars().count() <= 30);
    }
}
