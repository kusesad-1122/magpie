//! Terminal UI for MagpieRS (Phase 4).
//!
//! Recreates the upstream Bubble Tea screens and key bindings with `ratatui`
//! and `crossterm`: status overview, providers, routing groups, usage and
//! gateway logs. Every rendered string passes through [`termsafe`].

pub mod app;
pub mod render;
pub mod run;
pub mod termsafe;

pub use app::{
    GroupItem, LogLine, ProviderItem, Screen, TuiAction, TuiData, TuiState, UsageBucket,
    UsageSummary, persist_provider_toggle,
};
pub use render::{buffer_text, draw};
pub use run::{TuiError, load_data, run, usage_summary_from_db};
pub use termsafe::{sanitize, sanitize_line};
