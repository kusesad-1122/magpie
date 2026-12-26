//! TUI state machine independent of the terminal backend so tests can drive
//! it deterministically.

use std::path::Path;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use magpie_core::{ProvidersConfig, load_providers, load_settings, save_providers};

use crate::termsafe::sanitize_line;

/// Top-level TUI screens mirroring the upstream terminal app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Screen {
    /// Overview and gateway status.
    Overview,
    /// Provider accounts and routing.
    Providers,
    /// Routing groups.
    Groups,
    /// Usage and quota statistics.
    Usage,
    /// Gateway logs and redacted events.
    Logs,
}

impl Screen {
    /// Every top-level screen in navigation order.
    pub const ALL: [Screen; 5] = [
        Screen::Overview,
        Screen::Providers,
        Screen::Groups,
        Screen::Usage,
        Screen::Logs,
    ];

    /// Display title of the screen.
    pub fn title(self) -> &'static str {
        match self {
            Screen::Overview => "Overview",
            Screen::Providers => "Providers",
            Screen::Groups => "Groups",
            Screen::Usage => "Usage",
            Screen::Logs => "Logs",
        }
    }

    fn index(self) -> usize {
        Screen::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }
}

/// One provider row shown in the Providers table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderItem {
    /// Provider id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Whether enabled in `providers.json`.
    pub active: bool,
    /// Number of configured models.
    pub models: usize,
    /// Wire protocol label.
    pub protocol: String,
}

/// One routing group row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupItem {
    /// Group id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Whether enabled.
    pub active: bool,
    /// Member provider ids.
    pub members: Vec<String>,
}

/// One usage bucket (usually one day) drawn as a bar in the Usage screen.
#[derive(Debug, Clone, PartialEq)]
pub struct UsageBucket {
    /// Bucket label (day or hour).
    pub label: String,
    /// Tokens in the bucket.
    pub tokens: u64,
    /// Requests in the bucket.
    pub requests: u64,
}

/// Aggregate usage figures.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsageSummary {
    /// Settled request count.
    pub requests: u64,
    /// Total tokens.
    pub tokens: u64,
    /// Prompt tokens.
    pub prompt_tokens: u64,
    /// Completion tokens.
    pub completion_tokens: u64,
    /// Cost in USD.
    pub cost_usd: f64,
    /// Per-day buckets, oldest first.
    pub buckets: Vec<UsageBucket>,
}

/// Log/event line with already-redacted text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    /// Timestamp label.
    pub ts: String,
    /// Level label (`INFO`, `WARN`, `ERROR`, `MASK`).
    pub level: String,
    /// Redacted message.
    pub message: String,
}

/// Everything the TUI renders. All fields are plain strings/numbers so no
/// secret ever enters the state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TuiData {
    /// Gateway listen address.
    pub addr: String,
    /// Whether the gateway is running.
    pub running: bool,
    /// Resident memory estimate in MiB.
    pub rss_mib: Option<f64>,
    /// Model count.
    pub model_count: usize,
    /// Configured providers.
    pub providers: Vec<ProviderItem>,
    /// Configured groups.
    pub groups: Vec<GroupItem>,
    /// Usage summary.
    pub usage: UsageSummary,
    /// Recent log lines (already redacted).
    pub logs: Vec<LogLine>,
}

/// Result of a key press that has side effects outside the UI loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TuiAction {
    /// Nothing external to do.
    None,
    /// Reload configuration from disk.
    Reload,
    /// Persist provider active toggle at `index`.
    SaveProviders {
        /// Index in `data.providers`.
        index: usize,
    },
    /// Quit the UI.
    Quit,
}

/// TUI state.
#[derive(Debug, Clone)]
pub struct TuiState {
    /// Current data snapshot.
    pub data: TuiData,
    /// Active screen.
    pub screen: Screen,
    /// Selected row index on the active screen.
    pub selected: usize,
    /// Search filter text.
    pub search: String,
    /// Whether `/` search input is active.
    pub search_mode: bool,
    /// Transient status message.
    pub status: Option<String>,
    /// Quit flag.
    pub should_quit: bool,
    /// Config directory used by `g` to persist toggles (optional in tests).
    pub config_dir: Option<std::path::PathBuf>,
}

impl TuiState {
    /// Create a state from data.
    pub fn new(data: TuiData) -> Self {
        Self {
            data,
            screen: Screen::Overview,
            selected: 0,
            search: String::new(),
            search_mode: false,
            status: None,
            should_quit: false,
            config_dir: None,
        }
    }

    /// Load provider/group/settings data from an isolated config directory.
    pub fn load_from_config_dir(dir: &Path, addr: &str, running: bool) -> TuiData {
        let mut data = TuiData {
            addr: addr.to_string(),
            running,
            ..TuiData::default()
        };
        if let Ok(settings) = load_settings(&dir.join("settings.json"))
            && let Some(port) = settings.port.and_then(|p| u16::try_from(p).ok())
            && addr.is_empty()
        {
            data.addr = format!("127.0.0.1:{port}");
        }
        if let Ok(config) = load_providers(&dir.join("providers.json")) {
            fill_providers(&mut data, &config);
        }
        data
    }

    /// Refresh data while keeping the cursor clamped.
    pub fn refresh(&mut self, data: TuiData) {
        self.data = data;
        self.clamp_selection();
    }

    /// Start with a config directory so provider toggles persist.
    pub fn with_config_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.config_dir = Some(dir.into());
        self
    }

    fn filtered_provider_indices(&self) -> Vec<usize> {
        let needle = self.search.to_lowercase();
        self.data
            .providers
            .iter()
            .enumerate()
            .filter(|(_, provider)| {
                needle.is_empty()
                    || provider.name.to_lowercase().contains(&needle)
                    || provider.id.to_lowercase().contains(&needle)
                    || provider.protocol.to_lowercase().contains(&needle)
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn filtered_group_indices(&self) -> Vec<usize> {
        let needle = self.search.to_lowercase();
        self.data
            .groups
            .iter()
            .enumerate()
            .filter(|(_, group)| {
                needle.is_empty()
                    || group.name.to_lowercase().contains(&needle)
                    || group.id.to_lowercase().contains(&needle)
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn filtered_log_indices(&self) -> Vec<usize> {
        let needle = self.search.to_lowercase();
        self.data
            .logs
            .iter()
            .enumerate()
            .filter(|(_, line)| {
                needle.is_empty()
                    || line.message.to_lowercase().contains(&needle)
                    || line.level.to_lowercase().contains(&needle)
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// Number of rows on the active screen after filtering.
    pub fn visible_len(&self) -> usize {
        match self.screen {
            Screen::Overview | Screen::Usage => 0,
            Screen::Providers => self.filtered_provider_indices().len(),
            Screen::Groups => self.filtered_group_indices().len(),
            Screen::Logs => self.filtered_log_indices().len(),
        }
    }

    /// Display lines of the active table screen after search filtering.
    pub fn visible_providers(&self) -> Vec<&ProviderItem> {
        self.filtered_provider_indices()
            .into_iter()
            .filter_map(|index| self.data.providers.get(index))
            .collect()
    }

    /// Visible groups after filtering.
    pub fn visible_groups(&self) -> Vec<&GroupItem> {
        self.filtered_group_indices()
            .into_iter()
            .filter_map(|index| self.data.groups.get(index))
            .collect()
    }

    /// Visible logs after filtering.
    pub fn visible_logs(&self) -> Vec<&LogLine> {
        self.filtered_log_indices()
            .into_iter()
            .filter_map(|index| self.data.logs.get(index))
            .collect()
    }

    fn clamp_selection(&mut self) {
        let len = self.visible_len();
        if len == 0 {
            self.selected = 0;
        } else if self.selected >= len {
            self.selected = len - 1;
        }
    }

    fn switch_screen(&mut self, delta: isize) {
        let count = Screen::ALL.len() as isize;
        let next = (self.screen.index() as isize + delta).rem_euclid(count) as usize;
        self.screen = Screen::ALL[next];
        self.selected = 0;
        self.search.clear();
        self.search_mode = false;
    }

    /// Handle a key press, returning any persistence/refresh action.
    pub fn handle_key(&mut self, key: KeyEvent) -> TuiAction {
        if self.search_mode {
            match key.code {
                KeyCode::Esc => {
                    self.search_mode = false;
                    self.clamp_selection();
                }
                KeyCode::Enter => {
                    self.search_mode = false;
                }
                KeyCode::Backspace => {
                    self.search.pop();
                    self.clamp_selection();
                }
                KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.search.push(ch);
                    self.clamp_selection();
                }
                _ => {}
            }
            return TuiAction::None;
        }
        match key.code {
            KeyCode::Char('q') => {
                self.should_quit = true;
                return TuiAction::Quit;
            }
            KeyCode::Tab => self.switch_screen(1),
            KeyCode::BackTab => self.switch_screen(-1),
            KeyCode::Right => self.switch_screen(1),
            KeyCode::Left => self.switch_screen(-1),
            KeyCode::Down | KeyCode::Char('j') => {
                let len = self.visible_len();
                if len > 0 {
                    self.selected = (self.selected + 1).min(len - 1);
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected = self.selected.saturating_sub(1);
            }
            KeyCode::Char('/') => {
                self.search_mode = true;
                self.search.clear();
                self.selected = 0;
            }
            KeyCode::Esc => {
                if !self.search.is_empty() {
                    self.search.clear();
                    self.selected = 0;
                }
            }
            KeyCode::Char('r') => return TuiAction::Reload,
            KeyCode::Char('g') => {
                return self.toggle_selected();
            }
            _ => {}
        }
        TuiAction::None
    }

    fn toggle_selected(&mut self) -> TuiAction {
        match self.screen {
            Screen::Providers => {
                let indices = self.filtered_provider_indices();
                let Some(&index) = indices.get(self.selected) else {
                    return TuiAction::None;
                };
                let Some(provider) = self.data.providers.get_mut(index) else {
                    return TuiAction::None;
                };
                provider.active = !provider.active;
                let label = sanitize_line(&provider.name);
                let state = if provider.active {
                    "enabled"
                } else {
                    "disabled"
                };
                self.status = Some(format!("{label}: {state}"));
                if self.config_dir.is_some() {
                    TuiAction::SaveProviders { index }
                } else {
                    TuiAction::None
                }
            }
            Screen::Groups => {
                let indices = self.filtered_group_indices();
                let Some(&index) = indices.get(self.selected) else {
                    return TuiAction::None;
                };
                let Some(group) = self.data.groups.get_mut(index) else {
                    return TuiAction::None;
                };
                group.active = !group.active;
                let state = if group.active { "enabled" } else { "disabled" };
                self.status = Some(format!("{}: {state}", sanitize_line(&group.name)));
                TuiAction::None
            }
            _ => TuiAction::None,
        }
    }
}

/// Persist a provider active toggle back to `providers.json` preserving all
/// unknown fields and secrets.
pub fn persist_provider_toggle(
    config_dir: &Path,
    provider_id: &str,
    active: bool,
) -> Result<(), String> {
    let path = config_dir.join("providers.json");
    let mut config = load_providers(&path).map_err(|error| error.to_string())?;
    let Some(provider) = config.providers.as_mut().and_then(|providers| {
        providers
            .iter_mut()
            .find(|p| p.id.as_deref() == Some(provider_id))
    }) else {
        return Err(format!("provider {provider_id} not found"));
    };
    provider.off = Some(!active);
    save_providers(&path, &config).map_err(|error| error.to_string())
}

fn fill_providers(data: &mut TuiData, config: &ProvidersConfig) {
    for provider in config.providers.iter().flatten() {
        let id = provider.id.clone().unwrap_or_default();
        let mut protocols = Vec::new();
        if provider.chat.is_some() {
            protocols.push("chat");
        }
        if provider.responses.is_some() {
            protocols.push("responses");
        }
        if provider.anthropic.is_some() {
            protocols.push("anthropic");
        }
        if provider.gemini.is_some() {
            protocols.push("gemini");
        }
        let name = provider
            .display_name
            .clone()
            .or_else(|| provider.name.clone())
            .or_else(|| provider.id.clone())
            .unwrap_or_else(|| "Unnamed provider".to_string());
        data.providers.push(ProviderItem {
            id,
            name,
            active: !provider.is_off() && !provider.hidden.unwrap_or(false),
            models: provider.model_ids().len(),
            protocol: if protocols.is_empty() {
                "unset".to_string()
            } else {
                protocols.join("+")
            },
        });
    }
    for group in config.groups.iter().flatten() {
        data.groups.push(GroupItem {
            id: group.id.clone().unwrap_or_default(),
            name: group
                .name
                .clone()
                .or_else(|| group.id.clone())
                .unwrap_or_else(|| "Unnamed group".to_string()),
            active: !group.disabled.unwrap_or(false) && !group.hidden.unwrap_or(false),
            members: group.members.clone().unwrap_or_default(),
        });
    }
    data.model_count = data
        .providers
        .iter()
        .filter(|provider| provider.active)
        .map(|provider| provider.models)
        .sum();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::termsafe::sanitize_line;
    use crossterm::event::KeyEventKind;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: crossterm::event::KeyEventState::NONE,
        }
    }

    fn sample() -> TuiData {
        TuiData {
            addr: "127.0.0.1:13425".to_string(),
            running: true,
            rss_mib: Some(12.5),
            model_count: 3,
            providers: vec![
                ProviderItem {
                    id: "p1".into(),
                    name: "Provider One".into(),
                    active: true,
                    models: 2,
                    protocol: "openai-chat".into(),
                },
                ProviderItem {
                    id: "p2".into(),
                    name: "Evil\u{1b}[31mProvider".into(),
                    active: false,
                    models: 1,
                    protocol: "anthropic-messages".into(),
                },
            ],
            groups: vec![GroupItem {
                id: "g1".into(),
                name: "Default".into(),
                active: true,
                members: vec!["p1".into()],
            }],
            usage: UsageSummary {
                requests: 4,
                tokens: 1000,
                prompt_tokens: 600,
                completion_tokens: 400,
                cost_usd: 0.12,
                buckets: vec![
                    UsageBucket {
                        label: "2026-12-24".into(),
                        tokens: 200,
                        requests: 1,
                    },
                    UsageBucket {
                        label: "2026-12-25".into(),
                        tokens: 800,
                        requests: 3,
                    },
                ],
            },
            logs: vec![LogLine {
                ts: "12:00:00".into(),
                level: "INFO".into(),
                message: "request ok 200".into(),
            }],
        }
    }

    #[test]
    fn tab_cycles_screens_and_arrows_move_selection() {
        let mut state = TuiState::new(sample());
        assert_eq!(state.screen, Screen::Overview);
        assert!(matches!(
            state.handle_key(key(KeyCode::Tab)),
            TuiAction::None
        ));
        assert_eq!(state.screen, Screen::Providers);
        state.handle_key(key(KeyCode::Down));
        assert_eq!(state.selected, 1);
        state.handle_key(key(KeyCode::Up));
        assert_eq!(state.selected, 0);
        state.handle_key(key(KeyCode::BackTab));
        assert_eq!(state.screen, Screen::Overview);
    }

    #[test]
    fn search_filters_providers_and_toggle_flips_active() {
        let mut state = TuiState::new(sample());
        state.screen = Screen::Providers;
        state.handle_key(key(KeyCode::Char('/')));
        assert!(state.search_mode);
        for ch in "evil".chars() {
            state.handle_key(key(KeyCode::Char(ch)));
        }
        state.handle_key(key(KeyCode::Enter));
        assert!(!state.search_mode);
        assert_eq!(state.visible_providers().len(), 1);
        assert_eq!(state.visible_providers()[0].id, "p2");
        state.handle_key(key(KeyCode::Char('g')));
        assert!(state.data.providers[1].active);
        assert_eq!(state.status.as_deref(), Some("EvilProvider: enabled"));
        state.handle_key(key(KeyCode::Char('q')));
        assert!(state.should_quit);
    }

    #[test]
    fn reload_and_toggle_actions_are_surfaceable() {
        let mut state = TuiState::new(sample());
        state.config_dir = Some(std::path::PathBuf::from("/tmp/does-not-exist"));
        state.handle_key(key(KeyCode::Char('r')));
        state.screen = Screen::Providers;
        assert_eq!(
            state.handle_key(key(KeyCode::Char('g'))),
            TuiAction::SaveProviders { index: 0 }
        );
        assert!(!state.data.providers[0].active);
    }

    #[test]
    fn logs_filter_and_term_sanitization_are_applied() {
        assert_eq!(sanitize_line("Evil\u{1b}[31mProvider"), "EvilProvider");
        let mut state = TuiState::new(sample());
        state.screen = Screen::Logs;
        state.search = "200".to_string();
        assert_eq!(state.visible_logs().len(), 1);
        state.search = "miss".to_string();
        assert_eq!(state.visible_logs().len(), 0);
    }
}
