//! Terminal UI for MagpieRS (Phase 4).
//!
//! Recreates the upstream Bubble Tea screens and key bindings with `ratatui`
//! and `crossterm`. Phase 0 pins the screen list only.

/// Top-level TUI screens mirroring the upstream Bubble Tea app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Screen {
    /// Overview and gateway status.
    Overview,
    /// Provider accounts and routing.
    Providers,
    /// Usage and quota statistics.
    Usage,
    /// Settings editor.
    Settings,
}

impl Screen {
    /// Every top-level screen in navigation order.
    pub const ALL: [Screen; 4] = [
        Screen::Overview,
        Screen::Providers,
        Screen::Usage,
        Screen::Settings,
    ];

    /// Display title of the screen.
    pub fn title(self) -> &'static str {
        match self {
            Screen::Overview => "Overview",
            Screen::Providers => "Providers",
            Screen::Usage => "Usage",
            Screen::Settings => "Settings",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_have_titles() {
        assert_eq!(Screen::ALL.len(), 4);
        for screen in Screen::ALL {
            assert!(!screen.title().is_empty());
        }
    }
}
