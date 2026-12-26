//! Terminal event loop. The only place crossterm touches the real terminal;
//! tests drive [`crate::render::draw`] with `TestBackend` instead.

use std::io::{self, IsTerminal};
use std::path::Path;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use magpie_storage::Database;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use crate::app::{
    TuiAction, TuiData, TuiState, UsageBucket, UsageSummary, persist_provider_toggle,
};
use crate::render::draw;

/// TUI error.
#[derive(Debug, thiserror::Error)]
pub enum TuiError {
    /// Terminal I/O failure.
    #[error("terminal io error: {0}")]
    Io(#[from] io::Error),
    /// Standard input is not a terminal.
    #[error("tui requires an interactive terminal (stdin is not a TTY)")]
    NotATty,
}

/// Load a data snapshot from an isolated configuration directory, including
/// SQLite usage aggregates when the database exists.
pub fn load_data(config_dir: &Path, addr: &str, running: bool) -> TuiData {
    let mut data = TuiState::load_from_config_dir(config_dir, addr, running);
    for name in ["usage.db", "magpie.db"] {
        let path = config_dir.join(name);
        if path.exists()
            && let Ok(database) = Database::open(&path)
        {
            let summary = usage_summary_from_db(&database);
            if summary.requests > 0 {
                data.usage = summary;
                break;
            }
        }
    }
    data.rss_mib = sample_rss_mib();
    data.logs = load_log_lines(config_dir);
    data
}

/// Aggregate `usage_records` into totals and per-day buckets.
pub fn usage_summary_from_db(database: &Database) -> UsageSummary {
    let mut summary = UsageSummary::default();
    let conn = database.conn();
    if let Ok(mut statement) = conn.prepare(
        "SELECT COALESCE(COUNT(*),0), COALESCE(SUM(total_tokens),0),
                COALESCE(SUM(prompt_tokens),0), COALESCE(SUM(completion_tokens),0),
                COALESCE(SUM(cost_usd),0)
         FROM usage_records",
    ) && let Ok(mut rows) = statement.query([])
        && let Ok(Some(row)) = rows.next()
    {
        summary.requests = row.get::<_, i64>(0).unwrap_or(0).max(0) as u64;
        summary.tokens = row.get::<_, i64>(1).unwrap_or(0).max(0) as u64;
        summary.prompt_tokens = row.get::<_, i64>(2).unwrap_or(0).max(0) as u64;
        summary.completion_tokens = row.get::<_, i64>(3).unwrap_or(0).max(0) as u64;
        summary.cost_usd = row.get::<_, f64>(4).unwrap_or(0.0);
    }
    if let Ok(mut statement) = conn.prepare(
        "SELECT date(ts_ms / 1000, 'unixepoch') AS day, COALESCE(SUM(total_tokens),0) AS tokens,
                COUNT(*) AS requests
         FROM usage_records GROUP BY day ORDER BY day",
    ) && let Ok(mut rows) = statement.query([])
    {
        while let Ok(Some(row)) = rows.next() {
            summary.buckets.push(UsageBucket {
                label: row
                    .get::<_, Option<String>>(0)
                    .unwrap_or_default()
                    .unwrap_or_else(|| "unknown".to_string()),
                tokens: row.get::<_, i64>(1).unwrap_or(0).max(0) as u64,
                requests: row.get::<_, i64>(2).unwrap_or(0).max(0) as u64,
            });
        }
    }
    summary
}

fn load_log_lines(config_dir: &Path) -> Vec<crate::app::LogLine> {
    let path = config_dir.join("gateway-events.log");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .rev()
        .take(200)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|line| crate::app::LogLine {
            ts: line.get(..8).unwrap_or("").to_string(),
            level: "INFO".to_string(),
            message: line.to_string(),
        })
        .collect()
}

fn sample_rss_mib() -> Option<f64> {
    let output = std::process::Command::new("/bin/ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let kib: f64 = text.trim().parse().ok()?;
    Some(kib / 1024.0)
}

/// Run the interactive TUI until `q`. Returns [`TuiError::NotATty`] without
/// touching terminal state when stdin is not a TTY.
pub fn run(config_dir: &Path, addr: &str, running: bool) -> Result<(), TuiError> {
    if !io::stdin().is_terminal() {
        return Err(TuiError::NotATty);
    }
    let data = load_data(config_dir, addr, running);
    let mut state = TuiState::new(data).with_config_dir(config_dir);
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    if let Err(error) = execute!(stdout, EnterAlternateScreen) {
        let _ = disable_raw_mode();
        return Err(TuiError::Io(error));
    }
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    let outcome = event_loop(&mut terminal, &mut state, config_dir, addr, running);
    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    let _ = terminal.show_cursor();
    outcome
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    state: &mut TuiState,
    config_dir: &Path,
    addr: &str,
    running: bool,
) -> Result<(), TuiError> {
    let mut stdin = io::stdin();
    loop {
        terminal.draw(|frame| draw(frame, state))?;
        // In raw mode normal keys arrive as single bytes on stdin. Reading
        // stdin directly avoids crossterm's /dev/tty event source, which does
        // not receive keys when stdin/stdout are attached to a PTY on macOS.
        let mut byte = [0u8; 1];
        match io::Read::read(&mut stdin, &mut byte) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(TuiError::Io(error)),
        }
        let key = match byte[0] {
            b'q' => KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE),
            b'\t' => KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
            b'\r' | b'\n' => KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            0x1b => {
                let mut seq = [0u8; 2];
                if io::Read::read(&mut stdin, &mut seq).unwrap_or(0) == 2 && seq[0] == b'[' {
                    KeyEvent::new(
                        match seq[1] {
                            b'A' => KeyCode::Up,
                            b'B' => KeyCode::Down,
                            b'C' => KeyCode::Right,
                            b'D' => KeyCode::Left,
                            b'Z' => KeyCode::BackTab,
                            _ => KeyCode::Esc,
                        },
                        KeyModifiers::NONE,
                    )
                } else {
                    KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)
                }
            }
            0x7f | 0x08 => KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
            0x03 => KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
            0x0b => KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE),
            b => KeyEvent {
                code: KeyCode::Char(b as char),
                modifiers: KeyModifiers::NONE,
                kind: KeyEventKind::Press,
                state: KeyEventState::NONE,
            },
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match state.handle_key(key) {
            TuiAction::None => {}
            TuiAction::Quit => break,
            TuiAction::Reload => {
                let data = load_data(config_dir, addr, running);
                state.refresh(data);
                state.status = Some("refreshed".to_string());
            }
            TuiAction::SaveProviders { index } => {
                if let Some(provider) = state.data.providers.get(index).cloned()
                    && let Err(error) =
                        persist_provider_toggle(config_dir, &provider.id, provider.active)
                {
                    state.status = Some(format!(
                        "save failed: {}",
                        crate::termsafe::sanitize_line(&error)
                    ));
                }
            }
        }
    }
    Ok(())
}
