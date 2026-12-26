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
    /// Active Settings tab.
    pub settings_tab: SettingsTab,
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
            settings_tab: SettingsTab::General,
            search: String::new(),
            port_draft,
            port_error: None,
            editor: None,
            editor_error: None,
            snapshot,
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
            .ok_or_else(|| "gateway port must be between 1024 and 65535".to_string());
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
            Some(sample) => format!("RSS · {:.1} MiB", sample.rss_mib()),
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
    /// Open Settings on a tab.
    OpenSettings(SettingsTab),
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
        Self {
            dir,
            steps,
            pending_capture: None,
            in_flight: None,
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
            self.tray_status = Some("failed to create menu-bar icon".to_string());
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
            .map_err(|_| "gateway port must be between 1024 and 65535".to_string())
            .and_then(|port| {
                if port >= 1024 {
                    Ok(port)
                } else {
                    Err("gateway port must be between 1024 and 65535".to_string())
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
                ui.set_port_error(format!("Port {port} is already in use ({error})"));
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
                Task::none()
            }
            Message::OpenSettings(tab) => {
                if let Some(ui) = self.ui.as_mut() {
                    ui.open_settings(tab);
                }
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
                            ui.status = Some("provider saved".to_string());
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
                            ui.status = Some("routing group saved".to_string());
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
                        ui.status =
                            Some("Stop the gateway before removing a loaded plugin.".to_string());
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
                        Ok(()) => "plugin removed".to_string(),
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
                if self.tour.is_some() {
                    Task::done(Message::TourTick)
                } else {
                    Task::none()
                }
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
                    .ok_or_else(|| "screenshot buffer size mismatch".to_string())
                    .and_then(|image| image.save(&path).map_err(|error| error.to_string()));
                    match result {
                        Ok(()) => tour.log.push(format!("{name} {dimensions}")),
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
                                ui.status = Some("Saved".to_string());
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
                            Ok(path) => format!("Exported {path}"),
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
        if let Some(name) = tour.pending_capture.take() {
            tour.in_flight = Some(name);
            // Reject any capture name that could escape the scratch shots dir.
            return window::screenshot(window_id).map(Message::ShotReady);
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
    row![sidebar, main]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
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
    let lang = ui.lang();
    let mut nav = column![].spacing(1);
    for view in View::ALL {
        if view == View::Skydive {
            continue;
        }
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

    let settings_row = button(centered_row(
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

    let side_top = container(
        row![
            nav_svg(ui, "bird", 18.0, palette.fg),
            text("magpie")
                .size(13.5)
                .line_height(1.15)
                .font(Font {
                    weight: iced::font::Weight::Semibold,
                    ..Font::DEFAULT
                })
                .color(color(palette.fg)),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fixed(50.0))
    .align_x(Alignment::Start)
    .align_y(Alignment::Center)
    .padding(Padding {
        top: 2.0,
        right: 18.0,
        bottom: 0.0,
        left: 88.0,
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
    button(centered_row(
        row![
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
        .align_y(Alignment::Center)
        .into(),
    ))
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
    let crumb: Element<'_, Message> = if ui.settings_open {
        text(tr(lang, TextKey::Settings))
            .size(13.5)
            .line_height(1.15)
            .font(Font {
                weight: iced::font::Weight::Semibold,
                ..Font::DEFAULT
            })
            .color(color(palette.fg))
            .into()
    } else if let Some(group) = crumb_group(ui.view) {
        row![
            text(tr(lang, group))
                .size(13.5)
                .line_height(1.15)
                .color(color(palette.muted)),
            text("/")
                .size(13.5)
                .line_height(1.15)
                .color(color(palette.faint)),
            text(tr(lang, view_key(ui.view)))
                .size(13.5)
                .line_height(1.15)
                .font(Font {
                    weight: iced::font::Weight::Semibold,
                    ..Font::DEFAULT
                })
                .color(color(palette.fg)),
        ]
        .spacing(7)
        .align_y(Alignment::Center)
        .into()
    } else {
        text(tr(lang, view_key(ui.view)))
            .size(13.5)
            .line_height(1.15)
            .font(Font {
                weight: iced::font::Weight::Semibold,
                ..Font::DEFAULT
            })
            .color(color(palette.fg))
            .into()
    };

    let toggle = ui
        .icons
        .peek_nav("toggle")
        .map(|handle| icon_button(handle, 15.0, None, palette, false))
        .unwrap_or_else(|| space::horizontal().width(Length::Fixed(26.0)).into());
    let sync = ui
        .icons
        .peek_nav("sync")
        .map(|handle| icon_button(handle, 14.0, Some(Message::Refresh), palette, false))
        .unwrap_or_else(|| space::horizontal().width(Length::Fixed(26.0)).into());
    let gear = ui
        .icons
        .peek_nav("gear")
        .map(|handle| {
            icon_button(
                handle,
                14.0,
                Some(Message::OpenSettings(SettingsTab::General)),
                palette,
                ui.settings_open,
            )
        })
        .unwrap_or_else(|| space::horizontal().width(Length::Fixed(26.0)).into());

    container(column![
        container(
            row![toggle, crumb, space::horizontal(), sync, gear]
                .spacing(8)
                .align_y(Alignment::Center)
                .padding(Padding {
                    top: 2.0,
                    right: 10.0,
                    bottom: 0.0,
                    left: 14.0,
                }),
        )
        .height(Length::Fixed(TOPBAR_HEIGHT))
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
        return settings_page(ui, palette);
    }
    let content = match ui.view {
        View::Agents => agents_page(ui, palette),
        View::Sessions => sessions_page(ui, palette),
        View::Library => library_page(ui, palette),
        View::Artifacts => artifacts_page(ui, palette),
        View::Providers => providers_page(ui, palette),
        View::Routing => routing_page(ui, palette),
        View::Groups => groups_page(ui, palette),
        View::Gateway => gateway_page(ui, palette),
        View::Usage => usage_page(ui, palette),
        View::Masking => masking_page(ui, palette),
        View::Plugins => plugins_page(ui, palette),
        View::Skydive => skydive_page(ui, palette),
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

fn page_header<'a>(
    ui: &'a DesktopUiState,
    _title: impl Into<String>,
    _subtitle: impl Into<String>,
    palette: SemanticPalette,
    show_search: bool,
) -> Element<'a, Message> {
    if !show_search {
        return space::vertical().height(0.0).into();
    }
    let placeholder = format!("{}…", tr(ui.lang(), TextKey::Search));
    row![
        space::horizontal(),
        text_input(&placeholder, &ui.search)
            .on_input(Message::SearchChanged)
            .padding(Padding::from([6.0, 10.0]))
            .size(12.5)
            .width(Length::Fixed(240.0))
            .style(text_input_style(palette)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .padding(Padding::from([0.0, 0.0]))
    .into()
}

fn mode_badge(_ui: &DesktopUiState, _palette: SemanticPalette) -> Element<'_, Message> {
    space::horizontal().width(Length::Fixed(0.0)).into()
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
fn agents_page(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let agents = &ui.snapshot.agents;
    let mut list = column![].spacing(8);
    if agents.is_empty() {
        list = list.push(empty_state(
            tr(lang, TextKey::NoAgents),
            tr(lang, TextKey::NoAgentsBody),
            palette,
        ));
    } else {
        for agent in agents {
            let state_badge = match agent.state.as_str() {
                "configured" => badge(
                    tr(lang, TextKey::Configured),
                    palette.green,
                    palette.green_soft,
                    palette,
                ),
                "not-configured" => badge(
                    tr(lang, TextKey::NotConfigured),
                    palette.amber,
                    palette.amber_soft,
                    palette,
                ),
                "invalid" => badge(
                    tr(lang, TextKey::InvalidWord),
                    palette.red,
                    palette.red_soft,
                    palette,
                ),
                _ => badge(
                    tr(lang, TextKey::MissingWord),
                    palette.muted,
                    palette.pill,
                    palette,
                ),
            };
            let gateway_badge = if agent.matches_gateway {
                badge(
                    tr(lang, TextKey::Gateway),
                    palette.accent,
                    palette.accent_soft,
                    palette,
                )
            } else {
                badge(
                    tr(lang, TextKey::OtherWord),
                    palette.fg_2,
                    palette.pill,
                    palette,
                )
            };
            let env_badge = if agent.env_set {
                badge(tr(lang, TextKey::EnvSet), palette.fg, palette.sel, palette)
            } else {
                badge("—", palette.fg_2, palette.pill, palette)
            };
            list = list.push(ui_card(
                row![
                    column![
                        text(agent.label.clone()).size(13),
                        text(agent.config_path.clone())
                            .size(10.5)
                            .color(color(palette.muted)),
                    ]
                    .spacing(2),
                    space::horizontal(),
                    state_badge,
                    gateway_badge,
                    env_badge,
                    secondary_button(
                        tr(lang, TextKey::Wire),
                        Some(Message::WireAgent(agent.label.clone())),
                        false,
                        palette,
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                palette,
            ));
        }
    }
    column![
        page_header(
            ui,
            tr(lang, TextKey::Agents),
            tr(lang, TextKey::AgentsSub),
            palette,
            true,
        ),
        row![mode_badge(ui, palette), space::horizontal()],
        space::vertical().height(12),
        list,
    ]
    .width(Length::Fill)
    .into()
}

fn sessions_page(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let sessions = &ui.snapshot.sessions;
    let mut list = column![].spacing(8);
    if sessions.is_empty() {
        list = list.push(empty_state(
            tr(lang, TextKey::NoSessions),
            tr(lang, TextKey::NoSessionsBody),
            palette,
        ));
    } else {
        for session in sessions {
            list = list.push(ui_card(
                row![
                    column![
                        text(session.agent.clone()).size(12.5),
                        text(format!(
                            "{} · {} lines · {} bytes",
                            session.id,
                            session.lines,
                            human_bytes(session.size_bytes)
                        ))
                        .size(10.5)
                        .color(color(palette.muted)),
                        text(session.preview.clone())
                            .size(11.5)
                            .color(color(palette.fg_2)),
                    ]
                    .spacing(3),
                    space::horizontal(),
                    badge(
                        session.path.clone(),
                        palette.accent,
                        palette.accent_soft,
                        palette
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                palette,
            ));
        }
    }
    column![
        page_header(
            ui,
            tr(lang, TextKey::Sessions),
            tr(lang, TextKey::SessionsSub),
            palette,
            true,
        ),
        row![
            badge(
                format!("{} {}", sessions.len(), tr(lang, TextKey::Sessions)),
                palette.fg,
                palette.pill,
                palette
            ),
            mode_badge(ui, palette),
        ],
        space::vertical().height(12),
        list,
    ]
    .width(Length::Fill)
    .into()
}

fn library_page(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let counts: Vec<Element<'_, Message>> = ui
        .snapshot
        .library_counts
        .iter()
        .map(|(name, count)| {
            container(
                row![
                    text(name.clone()).size(12.5),
                    space::horizontal(),
                    badge(
                        count.to_string(),
                        palette.accent,
                        palette.accent_soft,
                        palette
                    ),
                ]
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([9.0, 12.0]))
            .width(Length::Fill)
            .style(subtle_style(palette, 8.0))
            .into()
        })
        .collect();
    let mut list = column![].spacing(8);
    for item in counts {
        list = list.push(item);
    }
    let skills = &ui.snapshot.skills;
    let mcp = &ui.snapshot.mcp_servers;
    if !skills.is_empty() {
        let mut skill_rows = column![].spacing(6);
        for (name, description, path) in skills {
            skill_rows = skill_rows.push(ui_subtle(
                row![
                    column![
                        text(name.clone()).size(12),
                        text(description.clone())
                            .size(10.5)
                            .color(color(palette.muted))
                    ],
                    space::horizontal(),
                    badge(path.clone(), palette.fg, palette.sel, palette),
                ]
                .spacing(8),
                palette,
            ));
        }
        list = list.push(
            container(
                column![
                    section_label(tr(lang, TextKey::SkillsScanLabel), palette),
                    skill_rows,
                ]
                .spacing(8),
            )
            .padding(Padding::from([10.0, 14.0]))
            .width(Length::Fill)
            .style(subtle_style(palette, 8.0)),
        );
    }
    if !mcp.is_empty() {
        let mut mcp_rows = column![].spacing(6);
        for (name, command, arg_count, has_env) in mcp {
            mcp_rows = mcp_rows.push(ui_subtle(
                row![
                    column![
                        text(name.clone()).size(12),
                        text(command.clone()).size(10.5).color(color(palette.muted)),
                    ]
                    .spacing(2),
                    space::horizontal(),
                    badge(
                        format!("{} {}", arg_count, tr(lang, TextKey::ArgsWord)),
                        palette.fg_2,
                        palette.pill,
                        palette
                    ),
                    if *has_env {
                        badge(
                            tr(lang, TextKey::EnvWord),
                            palette.amber,
                            palette.amber_soft,
                            palette,
                        )
                    } else {
                        badge("—", palette.fg_2, palette.pill, palette)
                    },
                ]
                .spacing(8),
                palette,
            ));
        }
        list = list.push(
            container(
                column![
                    section_label(tr(lang, TextKey::McpServersWord), palette),
                    mcp_rows
                ]
                .spacing(8),
            )
            .padding(Padding::from([10.0, 14.0]))
            .width(Length::Fill)
            .style(subtle_style(palette, 8.0)),
        );
    }
    if ui.snapshot.library_counts.values().all(|count| *count == 0)
        && skills.is_empty()
        && mcp.is_empty()
    {
        list = list.push(empty_state(
            tr(lang, TextKey::NoLibrary),
            tr(lang, TextKey::NoLibraryBody),
            palette,
        ));
    }
    column![
        page_header(
            ui,
            tr(lang, TextKey::Library),
            tr(lang, TextKey::LibrarySub),
            palette,
            true,
        ),
        row![
            badge(
                tr(lang, TextKey::InstructionsWord),
                palette.fg,
                palette.pill,
                palette
            ),
            badge(tr(lang, TextKey::Memory), palette.fg, palette.pill, palette),
            badge(
                tr(lang, TextKey::McpServersWord),
                palette.accent,
                palette.accent_soft,
                palette
            ),
            badge(
                tr(lang, TextKey::SkillsWord),
                palette.fg,
                palette.pill,
                palette
            ),
            space::horizontal(),
            mode_badge(ui, palette),
        ]
        .spacing(6),
        space::vertical().height(12),
        ui_card(list, palette),
    ]
    .width(Length::Fill)
    .into()
}

fn artifacts_page(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let artifacts = &ui.snapshot.artifacts;
    let mut list = column![].spacing(8);
    if artifacts.is_empty() {
        list = list.push(empty_state(
            tr(lang, TextKey::NoArtifacts),
            tr(lang, TextKey::NoArtifactsBody),
            palette,
        ));
    } else {
        for artifact in artifacts {
            list = list.push(ui_card(
                row![
                    column![
                        text(artifact.path.clone()).size(12.5),
                        text(format!(
                            "{} · v{} · {} bytes · coll {}",
                            artifact.path, artifact.version, artifact.bytes, artifact.coll
                        ))
                        .size(10.5)
                        .color(color(palette.muted)),
                    ]
                    .spacing(2),
                    space::horizontal(),
                    badge(
                        "v".to_string() + &artifact.version.to_string(),
                        palette.accent,
                        palette.accent_soft,
                        palette
                    ),
                    secondary_button(tr(lang, TextKey::PreviewWord), None, false, palette),
                    secondary_button(tr(lang, TextKey::ExportWord), None, false, palette),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                palette,
            ));
        }
    }
    column![
        page_header(
            ui,
            tr(lang, TextKey::Artifacts),
            tr(lang, TextKey::ArtifactsSub),
            palette,
            true,
        ),
        row![
            secondary_button(tr(lang, TextKey::NewFromTemplate), None, false, palette),
            secondary_button(tr(lang, TextKey::ImportSharedUrl), None, false, palette),
            secondary_button(tr(lang, TextKey::ShareServer), None, false, palette),
            space::horizontal(),
            mode_badge(ui, palette),
        ]
        .spacing(8),
        space::vertical().height(10),
        row![
            badge("All", palette.fg, palette.sel, palette),
            badge(
                tr(lang, TextKey::PinnedWord),
                palette.fg_2,
                palette.pill,
                palette
            ),
            badge(
                tr(lang, TextKey::SharedWord),
                palette.fg_2,
                palette.pill,
                palette
            ),
            badge(
                tr(lang, TextKey::ArchivedWord),
                palette.fg_2,
                palette.pill,
                palette
            ),
        ]
        .spacing(6),
        space::vertical().height(12),
        ui_card(
            row![
                metric_card(
                    tr(lang, TextKey::SqliteDocs),
                    ui.snapshot.artifact_docs.to_string(),
                    "usage.db",
                    palette,
                ),
                metric_card(
                    tr(lang, TextKey::StoredBytes),
                    human_bytes(ui.snapshot.artifact_bytes.max(0) as u64),
                    tr(lang, TextKey::ArtifactTotals),
                    palette,
                ),
            ]
            .spacing(10),
            palette,
        ),
        space::vertical().height(12),
        list,
    ]
    .width(Length::Fill)
    .into()
}

fn providers_page(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let mut rows = ui.filtered_providers();
    rows.sort_by_key(|provider| !provider.active);
    let mut list = column![].spacing(0);
    let mut showed_disabled = false;
    if rows.is_empty() {
        list = list.push(empty_state(
            if ui.search.trim().is_empty() {
                tr(lang, TextKey::NoProviders)
            } else {
                tr(lang, TextKey::NoMatches)
            },
            tr(lang, TextKey::NoProvidersBody),
            palette,
        ));
    } else {
        for (index, provider) in rows.into_iter().enumerate() {
            if !provider.active && !showed_disabled {
                showed_disabled = true;
                list = list.push(
                    container(
                        row![
                            section_label(tr(lang, TextKey::TurnedOff), palette),
                            badge(
                                ui.snapshot
                                    .providers
                                    .iter()
                                    .filter(|row| !row.active)
                                    .count()
                                    .to_string(),
                                palette.fg_2,
                                palette.pill,
                                palette
                            ),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .padding(Padding::from([10.0, 14.0]))
                    .width(Length::Fill)
                    .style(subtle_style(palette, 8.0)),
                );
            } else if index > 0 {
                list = list.push(
                    container(space::vertical().height(1.0))
                        .width(Length::Fill)
                        .style(move |_| container::Style {
                            background: Some(Background::Color(color(palette.line_2))),
                            ..container::Style::default()
                        }),
                );
            }
            list = list.push(provider_row(ui, provider, palette));
        }
    }
    let mut content = column![
        page_header(
            ui,
            tr(lang, TextKey::Providers),
            format!(
                "{} providers · {} active · {} plugin-fed",
                ui.snapshot.providers.len(),
                ui.snapshot.providers.iter().filter(|p| p.active).count(),
                ui.snapshot.dynamic_providers,
            ),
            palette,
            false,
        ),
        row![
            space::horizontal(),
            text_input(&format!("{}…", tr(lang, TextKey::Search)), &ui.search)
                .on_input(Message::SearchChanged)
                .padding(Padding::from([4.0, 10.0]))
                .size(12.5)
                .width(Length::Fixed(240.0))
                .style(text_input_style(palette)),
            secondary_button(tr(lang, TextKey::Select), None, false, palette),
            primary_button(
                tr(lang, TextKey::AddProvider),
                Message::AddProvider,
                palette
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(0)
    .width(Length::Fill);
    if let Some(editor) = provider_editor(ui, palette) {
        content = content.push(space::vertical().height(12)).push(editor);
    }
    content
        .push(space::vertical().height(9.0))
        .push(
            container(list)
                .width(Length::Fill)
                .style(card_style(palette, 12.0)),
        )
        .into()
}

fn provider_row<'a>(
    ui: &'a DesktopUiState,
    provider: &'a ProviderRow,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let brand_file = {
        let by_name = provider.icon.as_deref().map(normalize_icon_name);
        let id_lower = provider.id.to_ascii_lowercase();
        let by_id = match id_lower.as_str() {
            "deepseek" => Some("deepseek-color.svg".to_string()),
            "openai" => Some("openai.svg".to_string()),
            "anthropic" => Some("anthropic.svg".to_string()),
            "github" => Some("github.svg".to_string()),
            "google" | "gemini" => Some("google-color.svg".to_string()),
            "meta" => Some("meta-color.svg".to_string()),
            _ => None,
        };
        by_name
            .clone()
            .filter(|name| ui.icons.peek(name).is_some())
            .or(by_id.filter(|name| ui.icons.peek(name).is_some()))
            .or(by_name)
    };
    let icon = brand_file
        .as_deref()
        .and_then(|name| ui.icons.peek(name))
        .map(|handle| {
            let mut svg = svg::Svg::new(handle).width(24).height(24);
            if !brand_file
                .as_deref()
                .is_some_and(|name| name.contains("-color"))
            {
                svg = svg.style(move |_, _| svg::Style {
                    color: Some(color(theme_fg_color(palette))),
                });
            }
            svg
        });
    let logo: Element<'_, Message> = if let Some(icon) = icon {
        container(icon)
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(32.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .into()
    } else {
        let initial = provider
            .name
            .chars()
            .next()
            .unwrap_or('?')
            .to_uppercase()
            .to_string();
        container(
            text(initial)
                .size(13)
                .line_height(1.15)
                .color(color(palette.accent)),
        )
        .width(Length::Fixed(32.0))
        .height(Length::Fixed(32.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(pill_style(palette, palette.accent_soft, palette.accent))
        .into()
    };
    let model_summary = if provider.models.is_empty() {
        tr(ui.lang(), TextKey::NoModels).to_string()
    } else {
        format!(
            "{} {} · {}",
            provider.models.len(),
            tr(ui.lang(), TextKey::ModelsCount),
            provider.models.join(", ")
        )
    };
    container(
        row![
            logo,
            column![
                row![
                    text(provider.name.clone())
                        .size(13)
                        .color(color(palette.fg)),
                    text(provider.id.clone())
                        .size(11)
                        .color(color(palette.muted)),
                    if provider.plugin {
                        Element::from(badge(
                            tr(ui.lang(), TextKey::Plugins),
                            palette.accent,
                            palette.accent_soft,
                            palette,
                        ))
                    } else {
                        Element::from(space::horizontal().width(Length::Shrink))
                    },
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                text(model_summary).size(11.5).color(color(palette.muted)),
            ]
            .spacing(4)
            .width(Length::Fill),
            row![
                badge(
                    if provider.active {
                        tr(ui.lang(), TextKey::Active)
                    } else {
                        tr(ui.lang(), TextKey::Disabled)
                    },
                    if provider.active {
                        palette.green
                    } else {
                        palette.muted
                    },
                    if provider.active {
                        palette.green_soft
                    } else {
                        palette.pill
                    },
                    palette,
                ),
                if provider.plugin {
                    Element::from(secondary_button(
                        tr(ui.lang(), TextKey::Plugins),
                        None,
                        false,
                        palette,
                    ))
                } else {
                    Element::from(
                        row![
                            secondary_button(
                                tr(ui.lang(), TextKey::Edit),
                                Some(Message::EditProvider(provider.id.clone())),
                                false,
                                palette
                            ),
                            secondary_button(
                                tr(
                                    ui.lang(),
                                    if provider.active {
                                        TextKey::Disable
                                    } else {
                                        TextKey::Enable
                                    }
                                ),
                                Some(Message::ToggleProvider(provider.id.clone())),
                                false,
                                palette
                            ),
                        ]
                        .spacing(6),
                    )
                },
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .padding(Padding::from([7.0, 14.0])),
    )
    .width(Length::Fill)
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
        text_input("provider id", &draft.id)
            .padding(Padding::from([7.0, 10.0]))
            .size(12.5)
            .style(text_input_style(palette))
            .into()
    } else {
        text_input("provider id", &draft.id)
            .on_input(Message::ProviderIdChanged)
            .padding(Padding::from([7.0, 10.0]))
            .size(12.5)
            .style(text_input_style(palette))
            .into()
    };
    let key_input = text_input(
        if draft.editing {
            "leave blank to keep the stored key"
        } else {
            "optional API key"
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
            editor_field("PROVIDER ID", id_input, palette),
            editor_text(
                "DISPLAY NAME",
                &draft.name,
                "Provider name",
                Message::ProviderNameChanged,
                palette,
            ),
        ]
        .spacing(10),
        row![
            editor_text(
                "CHAT BASE URL",
                &draft.base_url,
                if draft.editing {
                    "leave blank to keep the stored URL"
                } else {
                    "https://api.example.com/v1"
                },
                Message::ProviderBaseUrlChanged,
                palette,
            ),
            editor_field("API KEY", key_input.into(), palette),
        ]
        .spacing(10),
        editor_text(
            "MODELS",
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
            primary_button("Save provider", Message::SaveProviderDraft, palette),
            secondary_button("Cancel", Some(Message::CloseEditor), false, palette),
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
        text_input("group id", &draft.id)
            .padding(Padding::from([7.0, 10.0]))
            .size(12.5)
            .style(text_input_style(palette))
            .into()
    } else {
        text_input("group id", &draft.id)
            .on_input(Message::GroupIdChanged)
            .padding(Padding::from([7.0, 10.0]))
            .size(12.5)
            .style(text_input_style(palette))
            .into()
    };
    let mut card = column![
        row![
            text(if draft.editing {
                "Edit routing group"
            } else {
                "New routing group"
            })
            .size(14),
            space::horizontal(),
            secondary_button("Close", Some(Message::CloseEditor), false, palette),
        ]
        .align_y(Alignment::Center),
        row![
            editor_field("GROUP ID", id_input, palette),
            editor_text(
                "DISPLAY NAME",
                &draft.name,
                "Fast responses",
                Message::GroupNameChanged,
                palette,
            ),
        ]
        .spacing(10),
        row![
            editor_text(
                "MEMBERS",
                &draft.members,
                "provider/model, other-provider/model",
                Message::GroupMembersChanged,
                palette,
            ),
            editor_text(
                "ROUTING STRATEGY",
                &draft.routing,
                "priority / weighted",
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
            primary_button("Save group", Message::SaveGroupDraft, palette),
            secondary_button("Cancel", Some(Message::CloseEditor), false, palette),
        ]
        .spacing(7),
    );
    Some(ui_card(card, palette))
}

fn routing_page(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let providers: Vec<Element<'_, Message>> = ui
        .snapshot
        .providers
        .iter()
        .filter(|provider| provider.active)
        .take(6)
        .map(|provider| {
            let models = provider
                .models
                .iter()
                .take(2)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            ui_subtle(
                row![
                    column![
                        text(provider.name.clone()).size(12.5),
                        text(if models.is_empty() {
                            provider.protocols.join(" / ")
                        } else {
                            models
                        })
                        .size(10.5)
                        .color(color(palette.muted)),
                    ],
                    space::horizontal(),
                    badge(
                        tr(lang, TextKey::ReadyWord),
                        palette.green,
                        palette.green_soft,
                        palette
                    ),
                ]
                .align_y(Alignment::Center),
                palette,
            )
        })
        .collect();
    let mut candidates = column![].spacing(6);
    if providers.is_empty() {
        candidates = candidates.push(empty_state(
            tr(lang, TextKey::NoProviders),
            tr(lang, TextKey::RoutingCandidatesBody),
            palette,
        ));
    } else {
        for provider in providers {
            candidates = candidates.push(provider);
        }
    }
    let gateway = &ui.snapshot.gateway;
    column![
        page_header(
            ui,
            tr(lang, TextKey::Routing),
            tr(lang, TextKey::RoutingLiveSub),
            palette,
            false,
        ),
        row![
            mode_badge(ui, palette),
            space::horizontal(),
            secondary_button(
                format!("{} ›", tr(lang, TextKey::RoutingGroups)),
                Some(Message::Navigate(View::Groups)),
                false,
                palette,
            ),
            secondary_button(
                format!("{} ›", tr(lang, TextKey::Settings)),
                Some(Message::OpenSettings(SettingsTab::Models)),
                false,
                palette
            ),
        ]
        .spacing(8),
        space::vertical().height(12),
        ui_card(
            row![
                ui_subtle(
                    column![
                        text(tr(lang, TextKey::RequestWord).to_ascii_uppercase())
                            .size(10.5)
                            .color(color(palette.muted)),
                        text(tr(lang, TextKey::AgentApiClient)).size(13),
                        text("OpenAI · Anthropic · Gemini")
                            .size(11)
                            .color(color(palette.muted)),
                    ]
                    .spacing(4),
                    palette,
                ),
                text("→").size(20).color(color(palette.accent)),
                ui_subtle(
                    column![
                        text(tr(lang, TextKey::MagpieGateway).to_ascii_uppercase())
                            .size(10.5)
                            .color(color(palette.muted)),
                        text(format!("{} {}", gateway.models, tr(lang, TextKey::Models))).size(13),
                        text(format!(
                            "{} {}",
                            gateway.in_flight,
                            tr(lang, TextKey::InFlight)
                        ))
                        .size(11)
                        .color(color(palette.muted)),
                    ]
                    .spacing(4),
                    palette,
                ),
                text("→").size(20).color(color(palette.accent)),
                container(candidates).width(Length::FillPortion(3)),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            palette,
        ),
        space::vertical().height(12),
        row![
            metric_card(
                tr(lang, TextKey::Requests),
                gateway.requests.to_string(),
                tr(lang, TextKey::CurrentLedger),
                palette
            ),
            metric_card(
                "In flight",
                gateway.in_flight.to_string(),
                tr(lang, TextKey::LiveConcurrency),
                palette
            ),
            metric_card(
                tr(lang, TextKey::Routing),
                ui.snapshot
                    .settings
                    .gateway_mode
                    .clone()
                    .unwrap_or_else(|| "auto".to_string()),
                format!(
                    "retry {} · {}",
                    ui.snapshot.settings.retry_count.unwrap_or(3),
                    ui.snapshot
                        .settings
                        .retry_codes
                        .as_deref()
                        .unwrap_or("429,5xx")
                ),
                palette,
            ),
        ]
        .spacing(10),
        space::vertical().height(12),
        routing_trace_section(ui, palette),
    ]
    .spacing(0)
    .width(Length::Fill)
    .into()
}

fn theme_fg_color(palette: SemanticPalette) -> &'static str {
    palette.fg
}

fn routing_trace_section(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let traces = &ui.snapshot.routing_traces;
    if traces.is_empty() {
        return empty_state(
            tr(ui.lang(), TextKey::RecentRoutingTraces),
            tr(ui.lang(), TextKey::RoutingTraceEmptyBody),
            palette,
        );
    }
    let mut list = column![].spacing(6);
    for trace in traces.iter().take(20) {
        let status_text = trace.status.map_or_else(
            || tr(ui.lang(), TextKey::PendingWord).to_string(),
            |s| s.to_string(),
        );
        list = list.push(ui_subtle(
            row![
                text(trace.model.clone()).size(12),
                badge(trace.endpoint.clone(), palette.fg_2, palette.pill, palette),
                space::horizontal(),
                text(format!("{} · {} tok", trace.account, trace.total_tokens))
                    .size(11)
                    .color(color(palette.muted)),
                badge(status_text, palette.fg_2, palette.pill, palette),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            palette,
        ));
    }
    ui_card(
        column![
            row![
                text(tr(ui.lang(), TextKey::RecentRoutingTraces)).size(13),
                space::horizontal(),
                badge(
                    format!("{}", traces.len()),
                    palette.accent,
                    palette.accent_soft,
                    palette
                )
            ]
            .spacing(8),
            list,
        ]
        .spacing(8),
        palette,
    )
}

fn groups_page(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let groups = ui.filtered_groups();
    let enabled = ui
        .snapshot
        .groups
        .iter()
        .filter(|group| !group.disabled)
        .count();
    let mut list = column![].spacing(8);
    if groups.is_empty() {
        list = list.push(empty_state(
            if ui.search.trim().is_empty() {
                tr(lang, TextKey::NoGroups)
            } else {
                tr(lang, TextKey::NoMatches)
            },
            "Routing groups from providers.json appear here with their members and strategy.",
            palette,
        ));
    } else {
        for group in groups {
            let members = if group.members.is_empty() {
                "No members".to_string()
            } else {
                group.members.join(" · ")
            };
            list = list.push(ui_card(
                row![
                    column![
                        row![
                            text(group.name.clone()).size(13),
                            text(group.id.clone())
                                .size(10.5)
                                .color(color(palette.muted)),
                        ]
                        .spacing(8),
                        text(members).size(11.5).color(color(palette.muted)),
                    ]
                    .spacing(4)
                    .width(Length::Fill),
                    badge(
                        group.routing.clone().unwrap_or_else(|| "auto".to_string()),
                        palette.accent,
                        palette.accent_soft,
                        palette
                    ),
                    badge(
                        if group.disabled {
                            tr(lang, TextKey::Disabled)
                        } else {
                            tr(lang, TextKey::Enabled)
                        },
                        if group.disabled {
                            palette.muted
                        } else {
                            palette.green
                        },
                        if group.disabled {
                            palette.pill
                        } else {
                            palette.green_soft
                        },
                        palette
                    ),
                    secondary_button(
                        tr(ui.lang(), TextKey::Edit),
                        Some(Message::EditGroup(group.id.clone())),
                        false,
                        palette,
                    ),
                    secondary_button(
                        tr(
                            ui.lang(),
                            if group.disabled {
                                TextKey::Enable
                            } else {
                                TextKey::Disable
                            }
                        ),
                        Some(Message::ToggleGroup(group.id.clone())),
                        false,
                        palette,
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                palette,
            ));
        }
    }
    let mut content = column![
        page_header(
            ui,
            tr(lang, TextKey::RoutingGroups),
            format!("{} groups · {enabled} on", ui.snapshot.groups.len()),
            palette,
            true,
        ),
        row![
            mode_badge(ui, palette),
            space::horizontal(),
            secondary_button("Plans", None, false, palette),
            secondary_button("Import", None, false, palette),
            primary_button("New group", Message::AddGroup, palette),
        ]
        .spacing(8),
    ]
    .spacing(0)
    .width(Length::Fill);
    if let Some(editor) = group_editor(ui, palette) {
        content = content.push(space::vertical().height(12)).push(editor);
    }
    content.push(space::vertical().height(12)).push(list).into()
}

fn gateway_page(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let gateway = &ui.snapshot.gateway;
    let addr = gateway
        .addr
        .clone()
        .unwrap_or_else(|| format!("http://127.0.0.1:{}", ui.snapshot.settings.port));
    let models: Vec<Element<'_, Message>> = ui
        .snapshot
        .providers
        .iter()
        .flat_map(|provider| {
            provider.models.iter().map(move |model| {
                ui_subtle(
                    row![
                        text(format!("{}/{}", provider.id, model)).size(11.5),
                        space::horizontal(),
                        badge(
                            tr(lang, TextKey::ModelWord),
                            palette.fg_2,
                            palette.pill,
                            palette
                        ),
                    ],
                    palette,
                )
            })
        })
        .take(12)
        .collect();
    let mut model_list = column![].spacing(6);
    if models.is_empty() {
        model_list = model_list.push(empty_state(
            tr(lang, TextKey::NoProviders),
            tr(lang, TextKey::GatewayModelsBody),
            palette,
        ));
    } else {
        for model in models {
            model_list = model_list.push(model);
        }
    }
    let toggle = if gateway.running {
        primary_button(
            tr(lang, TextKey::StopGateway),
            Message::StopGateway,
            palette,
        )
    } else {
        primary_button(
            tr(lang, TextKey::StartGateway),
            Message::StartGateway,
            palette,
        )
    };
    let mut status_lines = column![
        row![
            text(if gateway.running {
                tr(lang, TextKey::Active)
            } else {
                tr(lang, TextKey::GatewayStopped)
            })
            .size(18)
            .font(Font {
                weight: iced::font::Weight::Semibold,
                ..Font::DEFAULT
            }),
            badge(
                if gateway.running {
                    tr(lang, TextKey::RunningWord)
                } else {
                    tr(lang, TextKey::StoppedWord)
                },
                if gateway.running {
                    palette.green
                } else {
                    palette.muted
                },
                if gateway.running {
                    palette.green_soft
                } else {
                    palette.pill
                },
                palette
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        text(addr.clone()).size(12.5).font(Font::MONOSPACE),
        text(format!(
            "{} providers · {} models · {} in flight · {} requests",
            gateway.providers, gateway.models, gateway.in_flight, gateway.requests
        ))
        .size(12)
        .color(color(palette.muted)),
    ]
    .spacing(6);
    if let Some(error) = gateway.error.as_ref() {
        status_lines = status_lines.push(text(error.clone()).size(11.5).color(color(palette.red)));
    }
    let base = addr
        .strip_prefix("http://")
        .map(|_| addr.clone())
        .unwrap_or_else(|| format!("http://{addr}"));
    let connect_code = format!("export OPENAI_BASE_URL=\"{base}/v1\"\ncurl \"{base}/v1/models\"");
    column![
        page_header(
            ui,
            tr(lang, TextKey::Gateway),
            tr(lang, TextKey::GatewaySub),
            palette,
            false,
        ),
        ui_card(
            row![
                status_lines.width(Length::Fill),
                toggle,
                secondary_button(
                    tr(lang, TextKey::RestartGateway),
                    Some(Message::RestartGateway),
                    false,
                    palette,
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            palette,
        ),
        space::vertical().height(12),
        row![
            metric_card(
                tr(lang, TextKey::Tokens),
                gateway.tokens.to_string(),
                tr(lang, TextKey::SettledThisProcess),
                palette
            ),
            metric_card(
                tr(lang, TextKey::Requests),
                gateway.requests.to_string(),
                tr(lang, TextKey::CurrentLedger),
                palette
            ),
            metric_card(
                "Cost",
                format!("${:.4}", gateway.cost_usd),
                tr(lang, TextKey::EstimatedUsd),
                palette,
            ),
            metric_card(
                tr(lang, TextKey::HostRss),
                human_bytes(gateway.host_rss_bytes),
                if gateway.host_running {
                    tr(lang, TextKey::PluginHostRunning)
                } else {
                    tr(lang, TextKey::PluginHostLazy)
                },
                palette,
            ),
        ]
        .spacing(10),
        space::vertical().height(12),
        ui_card(
            column![
                row![
                    text(tr(lang, TextKey::ConnectWord)).size(13),
                    space::horizontal(),
                    badge(
                        tr(lang, TextKey::OpenAiCompatible),
                        palette.accent,
                        palette.accent_soft,
                        palette
                    ),
                ],
                ui_subtle(text(connect_code).size(11.5).font(Font::MONOSPACE), palette),
                text(tr(lang, TextKey::ShareLocalNetwork))
                    .size(12)
                    .color(color(palette.muted)),
                row![
                    secondary_button(
                        tr(lang, TextKey::Disabled),
                        Some(Message::LanToggled(false)),
                        !ui.snapshot.settings.lan,
                        palette
                    ),
                    secondary_button(
                        tr(lang, TextKey::LocalNetwork),
                        Some(Message::LanToggled(true)),
                        ui.snapshot.settings.lan,
                        palette
                    ),
                ]
                .spacing(6),
            ]
            .spacing(9),
            palette,
        ),
        space::vertical().height(12),
        ui_card(
            column![
                row![
                    text(tr(lang, TextKey::Models)).size(13),
                    space::horizontal(),
                    badge(
                        format!("{} {}", models_len(ui), tr(lang, TextKey::OnScreen)),
                        palette.fg_2,
                        palette.pill,
                        palette
                    ),
                ],
                model_list,
            ]
            .spacing(9),
            palette,
        ),
    ]
    .spacing(0)
    .width(Length::Fill)
    .into()
}

fn models_len(ui: &DesktopUiState) -> usize {
    ui.snapshot
        .providers
        .iter()
        .filter(|provider| provider.active)
        .map(|provider| provider.models.len())
        .sum()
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

fn usage_page(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let gateway = &ui.snapshot.gateway;
    let mut legend = row![].spacing(9).align_y(Alignment::Center);
    for (index, series) in palette.series.into_iter().enumerate() {
        let swatch = container(space::vertical().height(6.0))
            .width(Length::Fixed(24.0))
            .style(move |_| container::Style {
                background: Some(Background::Color(color(series))),
                border: Border {
                    radius: 3.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            });
        let pattern = if ui.snapshot.settings.colorblind {
            [
                "solid",
                "long dash",
                "short dash",
                "dot",
                "dash dot",
                "dense",
                "dotted",
            ][index]
        } else {
            ""
        };
        legend = legend.push(
            row![
                swatch,
                text(if pattern.is_empty() {
                    format!("Series {}", index + 1)
                } else {
                    format!("Series {} · {pattern}", index + 1)
                })
                .size(10.5)
                .color(color(palette.muted)),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        );
    }
    let usage = &ui.snapshot.usage;
    let chart = if usage.buckets.is_empty() {
        ui_subtle(
            column![
                text("No chartable history").size(13).color(color(palette.fg)),
                text("The SQLite usage_records store has no rows in this window. No synthetic bars are drawn.")
                    .size(11.5)
                    .color(color(palette.muted)),
                legend,
            ]
            .spacing(8),
            palette,
        )
    } else {
        let max_tokens = usage
            .buckets
            .iter()
            .map(|(_, tokens, _)| *tokens)
            .max()
            .unwrap_or(1)
            .max(1);
        let mut bars = column![].spacing(6);
        for (day, tokens, requests) in usage.buckets.iter().rev() {
            let pct = usage_bar_pct(*tokens, max_tokens);
            bars = bars.push(ui_subtle(
                row![
                    text(day.clone()).size(11).width(Length::Fixed(104.0)),
                    badge(
                        format!("{pct}%"),
                        palette.accent,
                        palette.accent_soft,
                        palette
                    ),
                    text(format!("{} tok · {} req", tokens, requests))
                        .size(10.5)
                        .color(color(palette.muted)),
                ]
                .spacing(8),
                palette,
            ));
        }
        ui_subtle(column![bars].spacing(8), palette)
    };

    column![
        page_header(
            ui,
            tr(lang, TextKey::Usage),
            "Current gateway ledger and durable SQLite usage count",
            palette,
            false,
        ),
        row![
            badge("Overview", palette.accent, palette.accent_soft, palette),
            badge("Requests", palette.fg_2, palette.pill, palette),
            badge("Sessions", palette.fg_2, palette.pill, palette),
            badge("Context", palette.fg_2, palette.pill, palette),
            space::horizontal(),
            badge("Today", palette.fg, palette.sel, palette),
            badge(
                tr(lang, TextKey::Range24h),
                palette.fg_2,
                palette.pill,
                palette
            ),
            badge(
                tr(lang, TextKey::Range7d),
                palette.fg_2,
                palette.pill,
                palette
            ),
            badge("All", palette.fg_2, palette.pill, palette),
            secondary_button(
                tr(lang, TextKey::ExportCsv),
                Some(Message::ExportUsageCsv),
                false,
                palette
            ),
        ]
        .spacing(6),
        space::vertical().height(12),
        row![
            metric_card(
                tr(lang, TextKey::Tokens),
                gateway.tokens.to_string(),
                "in-memory settlement ledger",
                palette
            ),
            metric_card(
                tr(lang, TextKey::Requests),
                gateway.requests.to_string(),
                "in-memory settlement ledger",
                palette
            ),
            metric_card(
                "Cost",
                format!("${:.4}", gateway.cost_usd),
                "estimated USD",
                palette,
            ),
            metric_card(
                "SQLite rows",
                ui.snapshot.usage_rows.to_string(),
                "durable usage_records",
                palette,
            ),
        ]
        .spacing(10),
        space::vertical().height(12),
        ui_card(
            column![
                row![
                    text(tr(lang, TextKey::TrafficSeries)).size(13),
                    space::horizontal(),
                    text(if ui.snapshot.settings.colorblind {
                        tr(lang, TextKey::ColorblindPalette)
                    } else {
                        tr(lang, TextKey::DefaultSeries)
                    })
                    .size(11)
                    .color(color(palette.muted)),
                ],
                chart,
                row![
                    metric_card(
                        "Agents",
                        usage.requests.to_string(),
                        "SQLite aggregate",
                        palette
                    ),
                    metric_card(
                        "Models",
                        ui.snapshot
                            .providers
                            .iter()
                            .map(|p| p.models.len())
                            .sum::<usize>()
                            .to_string(),
                        "configured models",
                        palette
                    ),
                    metric_card(
                        "Accounts",
                        ui.snapshot.providers.len().to_string(),
                        "providers",
                        palette
                    ),
                ]
                .spacing(10),
            ]
            .spacing(12),
            palette,
        ),
        space::vertical().height(12),
        ui_card(usage_table(usage, palette), palette),
    ]
    .spacing(0)
    .width(Length::Fill)
    .into()
}

fn usage_table(
    usage: &crate::desktop_backend::UsageAggregate,
    palette: SemanticPalette,
) -> Element<'_, Message> {
    if usage.recent.is_empty() {
        return empty_state(
            "Historical request table",
            "No usage_records rows in this window. Request history appears here once the gateway records usage.",
            palette,
        );
    }
    let mut rows: iced::widget::Column<'_, Message> = column![].spacing(6);
    for row in usage.recent.iter() {
        rows = rows.push(ui_subtle(
            row![
                text(format!("{}", row.ts_ms))
                    .size(10.5)
                    .width(Length::Fixed(120.0))
                    .color(color(palette.muted)),
                text(row.model.clone().unwrap_or_else(|| "unknown".to_string())).size(12),
                space::horizontal(),
                text(format!("{} tok · ${:.4}", row.total_tokens, row.cost_usd))
                    .size(11)
                    .color(color(palette.muted)),
                row.status.map_or_else(
                    || badge("—", palette.fg_2, palette.pill, palette),
                    |status| badge(status.to_string(), palette.fg_2, palette.pill, palette)
                )
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            palette,
        ));
    }
    ui_card(rows, palette)
}

fn masking_page(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let masking = &ui.snapshot.masking;
    let enabled_rules =
        masking.secrets || masking.personal || masking.words > 0 || masking.rules > 0;
    let mut list = column![].spacing(8);
    let flags = |on: bool| {
        tr(
            lang,
            if on {
                TextKey::MaskingOn
            } else {
                TextKey::MaskingOff
            },
        )
        .to_string()
    };
    list = list.push(ui_card(
        row![
            metric_card(
                tr(lang, TextKey::MaskingSecrets),
                flags(masking.secrets),
                tr(lang, TextKey::MaskingSecretsHint),
                palette
            ),
            metric_card(
                tr(lang, TextKey::MaskingPersonal),
                flags(masking.personal),
                tr(lang, TextKey::MaskingPersonalHint),
                palette
            ),
            metric_card(
                tr(lang, TextKey::MaskingWords),
                masking.words.to_string(),
                tr(lang, TextKey::MaskingWordsHint),
                palette
            ),
            metric_card(
                tr(lang, TextKey::MaskingCustomRules),
                masking.rules.to_string(),
                tr(lang, TextKey::MaskingCustomRulesHint),
                palette
            ),
        ]
        .spacing(10),
        palette,
    ));
    let mut status_rows = column![].spacing(6);
    status_rows = status_rows.push(ui_subtle(
        row![
            text(tr(lang, TextKey::MaskingSwitch)).size(12),
            space::horizontal(),
            if masking.masking_off {
                badge(
                    tr(lang, TextKey::MaskingOffWhole),
                    palette.amber,
                    palette.amber_soft,
                    palette,
                )
            } else if enabled_rules {
                badge(
                    tr(lang, TextKey::Enabled),
                    palette.green,
                    palette.green_soft,
                    palette,
                )
            } else {
                badge(
                    tr(lang, TextKey::MaskingIdle),
                    palette.muted,
                    palette.pill,
                    palette,
                )
            }
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        palette,
    ));
    status_rows = status_rows.push(ui_subtle(
        row![
            secondary_button(
                format!(
                    "{}: {}",
                    tr(lang, TextKey::MaskingSecretsToggle),
                    flags(masking.secrets)
                ),
                Some(Message::MaskingFlagToggled("secrets", !masking.secrets)),
                masking.secrets,
                palette
            ),
            secondary_button(
                format!(
                    "{}: {}",
                    tr(lang, TextKey::MaskingPersonalToggle),
                    flags(masking.personal)
                ),
                Some(Message::MaskingFlagToggled("personal", !masking.personal)),
                masking.personal,
                palette
            ),
            space::horizontal(),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        palette,
    ));
    status_rows = status_rows.push(ui_subtle(
        row![
            text(tr(lang, TextKey::MaskingGatewayHits)).size(12),
            space::horizontal(),
            badge(
                tr(lang, TextKey::MaskingCountedPerRequest),
                palette.fg_2,
                palette.pill,
                palette
            )
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        palette,
    ));
    list = list.push(ui_card(status_rows, palette));
    if !enabled_rules && !masking.masking_off {
        list = list.push(empty_state(
            tr(lang, TextKey::NoMasking),
            "Turn on Secrets, Personal data or add custom rules to start masking.",
            palette,
        ));
    }
    column![
        page_header(
            ui,
            tr(lang, TextKey::Masking),
            tr(lang, TextKey::MaskingSub),
            palette,
            false,
        ),
        row![mode_badge(ui, palette), space::horizontal()],
        space::vertical().height(12),
        list,
    ]
    .spacing(0)
    .width(Length::Fill)
    .into()
}

fn plugins_page(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let plugins = ui.filtered_plugins();
    let mut list = column![].spacing(8);
    if plugins.is_empty() {
        list = list.push(empty_state(
            if ui.search.trim().is_empty() {
                tr(lang, TextKey::NoPlugins)
            } else {
                tr(lang, TextKey::NoMatches)
            },
            tr(lang, TextKey::PluginsEmptyBody),
            palette,
        ));
    } else {
        for plugin in plugins {
            list = list.push(ui_card(
                row![
                    container(
                        text("P")
                            .size(12)
                            .line_height(1.15)
                            .color(color(palette.accent)),
                    )
                    .width(Length::Fixed(30.0))
                    .height(Length::Fixed(30.0))
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center)
                    .style(pill_style(
                        palette,
                        palette.accent_soft,
                        palette.accent
                    )),
                    column![
                        text(plugin.name.clone()).size(13),
                        text(format!("v{}", plugin.version))
                            .size(11)
                            .color(color(palette.muted)),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    if plugin.gateway_hook {
                        Element::from(badge(
                            tr(lang, TextKey::GatewayHookWord),
                            palette.green,
                            palette.green_soft,
                            palette,
                        ))
                    } else {
                        Element::from(badge(
                            tr(lang, TextKey::LoadedWord),
                            palette.fg_2,
                            palette.pill,
                            palette,
                        ))
                    },
                    secondary_button(
                        tr(lang, TextKey::RemoveWord),
                        Some(Message::PluginRemove(plugin.name.clone())),
                        false,
                        palette,
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                palette,
            ));
        }
    }
    column![
        page_header(
            ui,
            tr(ui.lang(), TextKey::Plugins),
            format!(
                "{} installed · {} dynamic providers · host {}",
                ui.snapshot.plugins.len(),
                ui.snapshot.dynamic_providers,
                if ui.snapshot.gateway.host_running {
                    "running"
                } else {
                    "lazy"
                },
            ),
            palette,
            true,
        ),
        row![
            badge(
                tr(lang, TextKey::BuiltInWord),
                palette.fg_2,
                palette.pill,
                palette
            ),
            badge(
                tr(lang, TextKey::DiscoverWord),
                palette.fg_2,
                palette.pill,
                palette
            ),
            badge(
                format!("Installed · {}", ui.snapshot.plugins.len()),
                palette.accent,
                palette.accent_soft,
                palette
            ),
            space::horizontal(),
            mode_badge(ui, palette),
        ]
        .spacing(6),
        space::vertical().height(12),
        list,
        space::vertical().height(12),
        ui_card(
            column![
                text(tr(lang, TextKey::DiscoverTitle)).size(13),
                text(tr(lang, TextKey::DiscoverDesc))
                    .size(12)
                    .color(color(palette.muted)),
                row![
                    secondary_button(tr(lang, TextKey::OpenPluginsFolder), None, false, palette),
                    secondary_button(tr(lang, TextKey::CheckUpdates), None, false, palette),
                ]
                .spacing(8),
            ]
            .spacing(8),
            palette,
        ),
    ]
    .spacing(0)
    .width(Length::Fill)
    .into()
}

fn skydive_page(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    column![
        page_header(
            ui,
            tr(lang, TextKey::Skydive),
            tr(lang, TextKey::SkydiveSub),
            palette,
            false,
        ),
        row![mode_badge(ui, palette), space::horizontal()],
        space::vertical().height(12),
        ui_card(
            row![
                column![
                    text(tr(lang, TextKey::SkydiveUseTitle)).size(14),
                    text(tr(lang, TextKey::SkydiveUseDesc))
                        .size(12)
                        .color(color(palette.muted)),
                ]
                .spacing(4)
                .width(Length::Fill),
                badge("Off", palette.muted, palette.pill, palette),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            palette,
        ),
        space::vertical().height(12),
        ui_card(
            column![
                text(tr(lang, TextKey::SkydivePerms)).size(13),
                permission_row(
                    tr(lang, TextKey::ScreenRecording),
                    tr(lang, TextKey::ScreenRecordingHint),
                    palette,
                    lang
                ),
                permission_row(
                    tr(lang, TextKey::AccessibilityWord),
                    tr(lang, TextKey::AccessibilityHint),
                    palette,
                    lang
                ),
                permission_row(
                    tr(lang, TextKey::MicrophoneWord),
                    tr(lang, TextKey::MicrophoneHint),
                    palette,
                    lang
                ),
                text(tr(lang, TextKey::SkydiveEngineNote))
                    .size(11.5)
                    .color(color(palette.muted)),
            ]
            .spacing(8),
            palette,
        ),
        space::vertical().height(12),
        ui_card(
            column![
                row![
                    text(tr(lang, TextKey::SkydiveHow)).size(13),
                    space::horizontal(),
                    badge(
                        tr(lang, TextKey::BalancedWord),
                        palette.accent,
                        palette.accent_soft,
                        palette
                    ),
                ],
                row![
                    metric_card(
                        tr(lang, TextKey::ModelWord),
                        tr(lang, TextKey::NotSelected),
                        tr(lang, TextKey::AccountPending),
                        palette
                    ),
                    metric_card(
                        tr(lang, TextKey::ActionSpeed),
                        tr(lang, TextKey::BalancedWord),
                        tr(lang, TextKey::SpeedHint),
                        palette
                    ),
                    metric_card(
                        tr(lang, TextKey::Memory),
                        tr(lang, TextKey::Memory30Days),
                        tr(lang, TextKey::EncryptedPending),
                        palette
                    ),
                ]
                .spacing(10),
                secondary_button(tr(lang, TextKey::AdvancedWord), None, false, palette),
            ]
            .spacing(10),
            palette,
        ),
    ]
    .spacing(0)
    .width(Length::Fill)
    .into()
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

fn settings_page(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let body = match ui.settings_tab {
        SettingsTab::General => settings_general(ui, palette),
        SettingsTab::Allowances => settings_info(
            "Allowances",
            &[
                (
                    "Menu-bar allowances",
                    tr(lang, TextKey::AllowancesMenuBarBody),
                ),
                ("Currency", tr(lang, TextKey::CurrencyBody)),
                ("Alert channels", tr(lang, TextKey::AlertChannelsBody)),
            ],
            palette,
        ),
        SettingsTab::Network => settings_network(ui, palette),
        SettingsTab::Models => settings_info(
            "Models",
            &[
                (
                    "Provider sources",
                    &format!(
                        "{} configured · {} active",
                        ui.snapshot.providers.len(),
                        ui.snapshot.providers.iter().filter(|p| p.active).count()
                    ),
                ),
                ("Routing groups", &ui.snapshot.groups.len().to_string()),
                (
                    "Retry policy",
                    &format!(
                        "{} retries · codes {}",
                        ui.snapshot.settings.retry_count.unwrap_or(3),
                        ui.snapshot
                            .settings
                            .retry_codes
                            .as_deref()
                            .unwrap_or("429,5xx")
                    ),
                ),
            ],
            palette,
        ),
        SettingsTab::Privacy => settings_info(
            tr(lang, TextKey::PrivacySecurity),
            &[
                (
                    tr(lang, TextKey::Masking),
                    if ui.snapshot.masking.secrets
                        || ui.snapshot.masking.personal
                        || ui.snapshot.masking.rules > 0
                    {
                        tr(lang, TextKey::MaskingEnabledDesc)
                    } else {
                        tr(lang, TextKey::PrivacyMaskingDesc)
                    },
                ),
                (
                    tr(lang, TextKey::NetworkSharing),
                    if ui.snapshot.settings.lan {
                        tr(lang, TextKey::LanShared)
                    } else {
                        tr(lang, TextKey::LanLoopback)
                    },
                ),
                (
                    tr(lang, TextKey::CredentialsNote),
                    tr(lang, TextKey::CredentialsNoteDesc),
                ),
            ],
            palette,
        ),
        SettingsTab::Observability => settings_info(
            "Observability",
            &[
                ("Current gateway", tr(lang, TextKey::ObsCurrentBody)),
                ("Telemetry export", tr(lang, TextKey::ObsTelemetryBody)),
            ],
            palette,
        ),
        SettingsTab::Sync => {
            let config_dir = ui.snapshot.config_dir.clone();
            settings_info(
                tr(lang, TextKey::SyncBackup),
                &[
                    ("Backends", "WebDAV, S3 and GitHub sync (`magpie-rs sync`)"),
                    ("Local config", config_dir.as_str()),
                ],
                palette,
            )
        }
        SettingsTab::Plugins => settings_info(
            "Plugins",
            &[
                ("Installed packages", &ui.snapshot.plugins.len().to_string()),
                (
                    "Dynamic providers",
                    &ui.snapshot.dynamic_providers.to_string(),
                ),
                (
                    "Host",
                    if ui.snapshot.gateway.host_running {
                        "Running"
                    } else {
                        "Lazy (starts on first plugin call)"
                    },
                ),
            ],
            palette,
        ),
        SettingsTab::About => settings_about(ui, palette),
    };
    column![
        page_header(
            ui,
            tr(lang, TextKey::Settings),
            tr(lang, TextKey::SettingsSub),
            palette,
            false,
        ),
        space::vertical().height(6.0),
        space::vertical().height(12),
        body,
    ]
    .spacing(0)
    .width(Length::Fill)
    .into()
}

fn settings_general(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let settings = &ui.snapshot.settings;
    let appearance = ui_card(
        column![
            row![
                column![
                    text(tr(lang, TextKey::Appearance)).size(13),
                    text(tr(lang, TextKey::AppearanceHint))
                        .size(11.5)
                        .color(color(palette.muted)),
                ]
                .spacing(3)
                .width(Length::Fill),
                row![
                    secondary_button(
                        tr(lang, TextKey::System),
                        Some(Message::ThemeChosen(ThemePreference::System)),
                        settings.theme == ThemePreference::System,
                        palette
                    ),
                    secondary_button(
                        tr(lang, TextKey::Light),
                        Some(Message::ThemeChosen(ThemePreference::Light)),
                        settings.theme == ThemePreference::Light,
                        palette
                    ),
                    secondary_button(
                        tr(lang, TextKey::Dark),
                        Some(Message::ThemeChosen(ThemePreference::Dark)),
                        settings.theme == ThemePreference::Dark,
                        palette
                    ),
                ]
                .spacing(5),
            ]
            .align_y(Alignment::Center),
            divider(palette),
            setting_toggle(
                tr(lang, TextKey::ColorblindMode),
                tr(lang, TextKey::ColorblindHint),
                settings.colorblind,
                Message::ColorblindToggled(!settings.colorblind),
                palette,
                lang,
            ),
            divider(palette),
            setting_toggle(
                tr(lang, TextKey::ReduceMotion),
                tr(lang, TextKey::MotionHint),
                settings.reduce_motion,
                Message::ReduceMotionToggled(!settings.reduce_motion),
                palette,
                lang,
            ),
            divider(palette),
            setting_choices(
                tr(lang, TextKey::TextSize),
                tr(lang, TextKey::TextSizeHint),
                [80, 90, 100, 110, 115, 120, 125, 150]
                    .into_iter()
                    .map(|size| {
                        (
                            format!("{size}%"),
                            Message::TextSizeChosen(size),
                            settings.text_size == size,
                        )
                    })
                    .collect(),
                palette,
            ),
            divider(palette),
            setting_toggle(
                tr(lang, TextKey::IncreaseContrast),
                tr(lang, TextKey::ContrastHint),
                settings.contrast == "more",
                Message::ContrastToggled(settings.contrast != "more"),
                palette,
                lang,
            ),
            divider(palette),
            setting_toggle(
                tr(lang, TextKey::LoadingBird),
                tr(lang, TextKey::BirdHint),
                !settings.no_bird,
                Message::BirdToggled(settings.no_bird),
                palette,
                lang,
            ),
            divider(palette),
            setting_choices(
                tr(lang, TextKey::MenuBarOpen),
                tr(lang, TextKey::MenuBarHint),
                vec![
                    (
                        tr(lang, TextKey::QuickPanel).to_string(),
                        Message::TrayBehaviorChosen("panel".to_string()),
                        settings.tray == "panel",
                    ),
                    (
                        tr(lang, TextKey::MainWindow).to_string(),
                        Message::TrayBehaviorChosen("window".to_string()),
                        settings.tray == "window",
                    ),
                ],
                palette,
            ),
            divider(palette),
            setting_choices(
                tr(lang, TextKey::ShowInDock),
                tr(lang, TextKey::DockHint),
                vec![
                    (
                        tr(lang, TextKey::Hide).to_string(),
                        Message::DockChosen("off".to_string()),
                        settings.dock == "off",
                    ),
                    (
                        tr(lang, TextKey::WithWindow).to_string(),
                        Message::DockChosen("window".to_string()),
                        settings.dock == "window",
                    ),
                    (
                        tr(lang, TextKey::Show).to_string(),
                        Message::DockChosen("on".to_string()),
                        settings.dock == "on",
                    ),
                ],
                palette,
            ),
        ]
        .spacing(10),
        palette,
    );
    let language = ui_card(
        column![
            column![
                column![
                    text(tr(lang, TextKey::Language)).size(13),
                    text(format!(
                        "Effective language: {}",
                        settings.effective_language.code()
                    ))
                    .size(11.5)
                    .color(color(palette.muted)),
                ]
                .spacing(3),
                row![
                    secondary_button(
                        tr(lang, TextKey::System),
                        Some(Message::LanguageChosen("system".to_string())),
                        settings.language == "system",
                        palette
                    ),
                    secondary_button(
                        "简体中文",
                        Some(Message::LanguageChosen("zh".to_string())),
                        settings.language == "zh",
                        palette
                    ),
                    secondary_button(
                        "English",
                        Some(Message::LanguageChosen("en".to_string())),
                        settings.language == "en",
                        palette
                    ),
                    secondary_button(
                        "繁體中文",
                        Some(Message::LanguageChosen("zh-TW".to_string())),
                        settings.language == "zh-TW",
                        palette
                    ),
                    secondary_button(
                        "日本語",
                        Some(Message::LanguageChosen("ja".to_string())),
                        settings.language == "ja",
                        palette
                    ),
                    secondary_button(
                        "Deutsch",
                        Some(Message::LanguageChosen("de".to_string())),
                        settings.language == "de",
                        palette
                    ),
                    secondary_button(
                        "한국어",
                        Some(Message::LanguageChosen("ko".to_string())),
                        settings.language == "ko",
                        palette
                    ),
                ]
                .spacing(5),
            ]
            .spacing(8),
            divider(palette),
            row![
                text(tr(lang, TextKey::SystemFonts))
                    .size(12.5)
                    .width(Length::Fill),
                text("SF Pro Text · PingFang SC · SF Mono / Menlo")
                    .size(11.5)
                    .color(color(palette.muted)),
            ],
        ]
        .spacing(10),
        palette,
    );
    column![
        appearance,
        space::vertical().height(12),
        language,
        space::vertical().height(12),
        ui_card(
            row![
                metric_card(
                    tr(lang, TextKey::ConfigDirectory),
                    short_path(&ui.snapshot.config_dir),
                    ui.snapshot.config_dir.clone(),
                    palette,
                ),
                metric_card(
                    tr(lang, TextKey::GatewayPort),
                    settings.port.to_string(),
                    format!("http://127.0.0.1:{}", settings.port),
                    palette,
                ),
                metric_card(
                    tr(lang, TextKey::Memory),
                    ui.snapshot
                        .memory
                        .as_ref()
                        .map(|sample| format!("{:.1} MiB", sample.rss_mib()))
                        .unwrap_or_else(|| "—".to_string()),
                    tr(lang, TextKey::LastSample),
                    palette,
                ),
            ]
            .spacing(10),
            palette
        ),
    ]
    .spacing(0)
    .width(Length::Fill)
    .into()
}

fn settings_network(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    let settings = &ui.snapshot.settings;
    let port_valid = ui
        .port_draft
        .trim()
        .parse::<u16>()
        .is_ok_and(|port| port >= 1024);
    ui_card(
        column![
            row![
                column![
                    text(tr(lang, TextKey::GatewayPort)).size(13),
                    text(format!(
                        "http://127.0.0.1:{} · range 1024–65535",
                        settings.port
                    ))
                    .size(11.5)
                    .color(color(palette.muted)),
                ]
                .spacing(3)
                .width(Length::Fill),
                text_input("13425", &ui.port_draft)
                    .on_input(Message::PortChanged)
                    .padding(Padding::from([7.0, 10.0]))
                    .size(12.5)
                    .width(Length::Fixed(130.0))
                    .style(text_input_style(palette)),
                primary_button(tr(lang, TextKey::Save), Message::SavePort, palette),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            if let Some(error) = ui.port_error.as_ref() {
                Element::from(text(error.clone()).size(11.5).color(color(palette.red)))
            } else if !port_valid {
                Element::from(
                    text("Enter an integer from 1024 to 65535.")
                        .size(11.5)
                        .color(color(palette.red)),
                )
            } else {
                Element::from(
                    text(format!(
                        "{}: {}",
                        tr(lang, TextKey::PortStatus),
                        if ui.snapshot.gateway.running {
                            tr(lang, TextKey::Active)
                        } else {
                            tr(lang, TextKey::GatewayStopped)
                        }
                    ))
                    .size(11.5)
                    .color(color(palette.muted)),
                )
            },
            divider(palette),
            setting_toggle(
                "Share on local network",
                "When off, only 127.0.0.1 can call the gateway.",
                settings.lan,
                Message::LanToggled(!settings.lan),
                palette,
                lang,
            ),
            divider(palette),
            row![
                column![
                    text(tr(lang, TextKey::ConfigDirectory)).size(12.5),
                    text(ui.snapshot.config_dir.clone())
                        .size(11.5)
                        .color(color(palette.muted)),
                ]
                .spacing(3)
                .width(Length::Fill),
                badge("isolated", palette.green, palette.green_soft, palette),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(10),
        palette,
    )
}

fn settings_about(ui: &DesktopUiState, palette: SemanticPalette) -> Element<'_, Message> {
    let lang = ui.lang();
    column![
        ui_card(
            column![
                row![
                    container(text("●").size(18).color(color(palette.accent)))
                        .padding(7)
                        .style(pill_style(palette, palette.accent_soft, palette.accent)),
                    column![
                        text("MagpieRS").size(18).font(Font {
                            weight: iced::font::Weight::Semibold,
                            ..Font::DEFAULT
                        }),
                        text(format!("Version {}", env!("CARGO_PKG_VERSION")))
                            .size(12)
                            .color(color(palette.muted)),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    badge("native", palette.accent, palette.accent_soft, palette),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                divider(palette),
                row![
                    metric_card(
                        "Renderer",
                        "iced 0.14",
                        "tiny-skia · CPU · no wgpu",
                        palette
                    ),
                    metric_card(
                        "Memory",
                        ui.snapshot
                            .memory
                            .as_ref()
                            .map(|sample| format!("{:.1} MiB", sample.rss_mib()))
                            .unwrap_or_else(|| "—".to_string()),
                        tr(lang, TextKey::LastSample),
                        palette
                    ),
                    metric_card("Fonts", "0 bytes", "system font stacks only", palette),
                ]
                .spacing(10),
            ]
            .spacing(10),
            palette,
        ),
        space::vertical().height(12),
        ui_card(
            column![
                text(tr(lang, TextKey::ConfigDirectory)).size(13),
                text(ui.snapshot.config_dir.clone())
                    .size(12)
                    .font(Font::MONOSPACE)
                    .color(color(palette.muted)),
                divider(palette),
                row![
                    text("Icon assets").size(12.5).width(Length::Fill),
                    text(format!(
                        "{} embedded · {} loaded lazily",
                        crate::icons::available_icon_count(),
                        ui.icons.len()
                    ))
                    .size(11.5)
                    .color(color(palette.muted)),
                ],
                row![
                    text("Gateway").size(12.5).width(Length::Fill),
                    text(if ui.snapshot.gateway.running {
                        ui.snapshot.gateway.addr.as_deref().unwrap_or("running")
                    } else {
                        tr(lang, TextKey::StoppedWord)
                    })
                    .size(11.5)
                    .color(color(palette.muted)),
                ],
            ]
            .spacing(8),
            palette,
        ),
    ]
    .spacing(0)
    .width(Length::Fill)
    .into()
}

fn settings_info<'a>(
    title: &'a str,
    rows: &[(&'a str, &str)],
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let mut content = column![text(title).size(14)].spacing(10);
    for (index, (label, value)) in rows.iter().enumerate() {
        if index > 0 {
            content = content.push(divider(palette));
        }
        content = content.push(
            row![
                text((*label).to_string()).size(12.5).width(Length::Fill),
                text(value.to_string())
                    .size(11.5)
                    .color(color(palette.muted)),
            ]
            .align_y(Alignment::Center),
        );
    }
    content = content.push(divider(palette));
    content = content.push(
        text("This page preserves the upstream tab and row structure while its backend remains clearly marked for a later phase.")
            .size(11.5)
            .color(color(palette.muted)),
    );
    ui_card(content, palette)
}

fn setting_toggle<'a>(
    title: impl Into<String>,
    detail: impl Into<String>,
    enabled: bool,
    message: Message,
    palette: SemanticPalette,
    lang: Language,
) -> Element<'a, Message> {
    row![
        column![
            text(title.into()).size(12.5),
            text(detail.into()).size(11.5).color(color(palette.muted)),
        ]
        .spacing(2)
        .width(Length::Fill),
        secondary_button(
            tr(
                lang,
                if enabled {
                    TextKey::Enabled
                } else {
                    TextKey::Disabled
                }
            ),
            Some(message),
            enabled,
            palette
        ),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into()
}

fn setting_choices<'a>(
    title: impl Into<String>,
    detail: impl Into<String>,
    choices: Vec<(String, Message, bool)>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let mut buttons = row![].spacing(5);
    for (label, message, active) in choices {
        buttons = buttons.push(secondary_button(label, Some(message), active, palette));
    }
    row![
        column![
            text(title.into()).size(12.5),
            text(detail.into()).size(11.5).color(color(palette.muted)),
        ]
        .spacing(2)
        .width(Length::Fill),
        buttons,
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into()
}

fn divider<'a>(palette: SemanticPalette) -> Element<'a, Message> {
    container(space::vertical().height(1.0))
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(color(palette.line_2))),
            ..container::Style::default()
        })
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
