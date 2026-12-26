//! Deterministic ratatui rendering for the TUI.

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table, Tabs, Wrap};

use crate::app::{Screen, TuiState};
use crate::termsafe::{sanitize, sanitize_line};

/// Draw the full TUI into `frame`.
pub fn draw(frame: &mut Frame, state: &TuiState) {
    let area = frame.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(3),
            Constraint::Length(2),
        ])
        .split(area);

    render_tabs(frame, chunks[0], state);
    match state.screen {
        Screen::Overview => render_overview(frame, chunks[1], state),
        Screen::Providers => render_providers(frame, chunks[1], state),
        Screen::Groups => render_groups(frame, chunks[1], state),
        Screen::Usage => render_usage(frame, chunks[1], state),
        Screen::Logs => render_logs(frame, chunks[1], state),
    }
    render_footer(frame, chunks[2], state);
}

fn render_tabs(frame: &mut Frame, area: Rect, state: &TuiState) {
    let titles: Vec<Line> = Screen::ALL
        .iter()
        .map(|screen| Line::from(Span::raw(screen.title())))
        .collect();
    let selected = Screen::ALL
        .iter()
        .position(|screen| *screen == state.screen)
        .unwrap_or(0);
    let gateway = if state.data.running {
        format!(" ● online {}", sanitize_line(&state.data.addr))
    } else {
        format!(" ○ offline {}", sanitize_line(&state.data.addr))
    };
    let tabs = Tabs::new(titles)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" MagpieRS{gateway} ")),
        )
        .select(selected)
        .highlight_style(
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        );
    frame.render_widget(tabs, area);
}

fn render_overview(frame: &mut Frame, area: Rect, state: &TuiState) {
    let data = &state.data;
    let active_providers = data.providers.iter().filter(|p| p.active).count();
    let active_groups = data.groups.iter().filter(|g| g.active).count();
    let rss = data
        .rss_mib
        .map(|value| format!("{value:.1} MiB"))
        .unwrap_or_else(|| "n/a".to_string());
    let lines = vec![
        Line::from(vec![
            Span::styled("Gateway  ", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(sanitize_line(&data.addr)),
            Span::raw(if data.running {
                "  (running)"
            } else {
                "  (stopped)"
            }),
        ]),
        Line::from(format!("Models   {}", data.model_count)),
        Line::from(format!(
            "Providers {active_providers}/{} active",
            data.providers.len()
        )),
        Line::from(format!(
            "Groups   {active_groups}/{} active",
            data.groups.len()
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled("Requests ", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(data.usage.requests.to_string()),
        ]),
        Line::from(format!(
            "Tokens   {} (prompt {} / completion {})",
            data.usage.tokens, data.usage.prompt_tokens, data.usage.completion_tokens
        )),
        Line::from(format!("Cost     ${:.4}", data.usage.cost_usd)),
        Line::from(format!("RSS      {rss}")),
        Line::from(""),
        Line::from(Span::styled(
            "Tab/←→ switch screen · ↑↓ select · / search · g toggle · r refresh · q quit",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    let paragraph = Paragraph::new(lines)
        .block(Block::default().borders(Borders::ALL).title(" Overview "))
        .wrap(Wrap { trim: false });
    frame.render_widget(paragraph, area);
}

fn render_providers(frame: &mut Frame, area: Rect, state: &TuiState) {
    let rows: Vec<Row> = state
        .visible_providers()
        .into_iter()
        .map(|provider| {
            let state_label = if provider.active {
                "active"
            } else {
                "disabled"
            };
            Row::new(vec![
                Cell::from(sanitize_line(&provider.name)),
                Cell::from(sanitize_line(&provider.id)),
                Cell::from(provider.models.to_string()),
                Cell::from(sanitize_line(&provider.protocol)),
                Cell::from(state_label),
            ])
        })
        .collect();
    let header = Row::new(vec!["Name", "ID", "Models", "Protocol", "State"])
        .style(Style::default().add_modifier(Modifier::BOLD));
    let table = Table::new(
        rows,
        [
            Constraint::Percentage(30),
            Constraint::Percentage(20),
            Constraint::Length(7),
            Constraint::Length(22),
            Constraint::Length(9),
        ],
    )
    .header(header)
    .block(Block::default().borders(Borders::ALL).title(" Providers "))
    .row_highlight_style(Style::default().add_modifier(Modifier::REVERSED))
    .highlight_symbol("▶ ");
    render_table(frame, area, table, state, state.visible_len());
}

fn render_groups(frame: &mut Frame, area: Rect, state: &TuiState) {
    let rows: Vec<Row> = state
        .visible_groups()
        .into_iter()
        .map(|group| {
            let state_label = if group.active { "active" } else { "disabled" };
            Row::new(vec![
                Cell::from(sanitize_line(&group.name)),
                Cell::from(sanitize_line(&group.id)),
                Cell::from(sanitize_line(&group.members.join(", "))),
                Cell::from(state_label),
            ])
        })
        .collect();
    let header = Row::new(vec!["Name", "ID", "Members", "State"])
        .style(Style::default().add_modifier(Modifier::BOLD));
    let table = Table::new(
        rows,
        [
            Constraint::Percentage(28),
            Constraint::Percentage(18),
            Constraint::Percentage(42),
            Constraint::Length(10),
        ],
    )
    .header(header)
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Routing Groups "),
    )
    .row_highlight_style(Style::default().add_modifier(Modifier::REVERSED))
    .highlight_symbol("▶ ");
    render_table(frame, area, table, state, state.visible_len());
}

fn render_usage(frame: &mut Frame, area: Rect, state: &TuiState) {
    let usage = &state.data.usage;
    let mut lines = vec![
        Line::from(format!(
            "Requests {}  ·  Tokens {}  ·  Prompt {}  ·  Completion {}  ·  Cost ${:.4}",
            usage.requests,
            usage.tokens,
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.cost_usd
        )),
        Line::from(""),
    ];
    if usage.buckets.is_empty() {
        lines.push(Line::from("No usage recorded yet."));
    } else {
        let max = usage
            .buckets
            .iter()
            .map(|bucket| bucket.tokens)
            .max()
            .unwrap_or(0)
            .max(1);
        for bucket in &usage.buckets {
            let width = ((bucket.tokens as f64 / max as f64) * 24.0).round() as usize;
            let bar = "█".repeat(width.max(if bucket.tokens > 0 { 1 } else { 0 }));
            lines.push(Line::from(format!(
                "{}  {:>8} tok  {:>4} req  {}",
                sanitize_line(&bucket.label),
                bucket.tokens,
                bucket.requests,
                bar
            )));
        }
    }
    let paragraph = Paragraph::new(lines)
        .block(Block::default().borders(Borders::ALL).title(" Usage "))
        .wrap(Wrap { trim: false });
    frame.render_widget(paragraph, area);
}

fn render_logs(frame: &mut Frame, area: Rect, state: &TuiState) {
    let rows: Vec<Row> = state
        .visible_logs()
        .into_iter()
        .map(|line| {
            Row::new(vec![
                Cell::from(sanitize_line(&line.ts)),
                Cell::from(sanitize_line(&line.level)),
                Cell::from(sanitize_line(&line.message)),
            ])
        })
        .collect();
    let header = Row::new(vec!["Time", "Level", "Message"])
        .style(Style::default().add_modifier(Modifier::BOLD));
    let table = Table::new(
        rows,
        [
            Constraint::Length(8),
            Constraint::Length(6),
            Constraint::Percentage(80),
        ],
    )
    .header(header)
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Gateway Logs "),
    )
    .row_highlight_style(Style::default().add_modifier(Modifier::REVERSED))
    .highlight_symbol("▶ ");
    let len = state.visible_len();
    if len == 0 {
        let paragraph = Paragraph::new("No gateway events recorded yet.").block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Gateway Logs "),
        );
        frame.render_widget(paragraph, area);
        return;
    }
    render_table(frame, area, table, state, len);
}

fn render_table(frame: &mut Frame, area: Rect, table: Table<'_>, state: &TuiState, visible: usize) {
    if area.height < 5 || visible == 0 {
        let block = Block::default().borders(Borders::ALL).title(" Empty ");
        frame.render_widget(Paragraph::new("No matches.").block(block), area);
        return;
    }
    let height = area.height.saturating_sub(3) as usize;
    let rows = table_visible_rows(state.selected, visible, height.max(1));
    let mut table_state = ratatui::widgets::TableState::new()
        .with_offset(rows)
        .with_selected(Some(state.selected));
    frame.render_stateful_widget(table, area, &mut table_state);
}

fn table_visible_rows(selected: usize, total: usize, height: usize) -> usize {
    if total <= height || selected < height {
        0
    } else {
        selected + 1 - height
    }
}

fn render_footer(frame: &mut Frame, area: Rect, state: &TuiState) {
    let mut spans = Vec::new();
    if state.search_mode {
        spans.push(Span::styled("Search: ", Style::default().fg(Color::Yellow)));
        spans.push(Span::raw(format!("{}█", sanitize_line(&state.search))));
    } else if !state.search.is_empty() {
        spans.push(Span::styled(
            format!("Filter: {} ", sanitize_line(&state.search)),
            Style::default().fg(Color::Yellow),
        ));
    }
    if let Some(status) = &state.status {
        spans.push(Span::raw(format!("{} ", sanitize_line(status))));
    }
    spans.push(Span::styled(
        "  Tab/←→ screen  ↑↓ select  / search  g toggle  r refresh  q quit",
        Style::default().fg(Color::DarkGray),
    ));
    let paragraph = Paragraph::new(Line::from(spans));
    frame.render_widget(paragraph, area);
}

/// Plain-text dump of a rendered buffer; helper for tests and accessibility.
pub fn buffer_text(buffer: &ratatui::buffer::Buffer) -> String {
    let area = buffer.area;
    let mut out = String::new();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &buffer[(x, y)];
            let symbol = sanitize(cell.symbol());
            out.push_str(if symbol.is_empty() { " " } else { &symbol });
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{GroupItem, LogLine, ProviderItem, TuiData, UsageBucket, UsageSummary};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn sample() -> TuiData {
        TuiData {
            addr: "127.0.0.1:13425".into(),
            running: true,
            rss_mib: Some(12.3),
            model_count: 2,
            providers: vec![
                ProviderItem {
                    id: "p1".into(),
                    name: "Alpha".into(),
                    active: true,
                    models: 2,
                    protocol: "openai-chat".into(),
                },
                ProviderItem {
                    id: "p2".into(),
                    name: "Bad\u{1b}[31mInjected\nline".into(),
                    active: false,
                    models: 0,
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
                requests: 3,
                tokens: 900,
                prompt_tokens: 500,
                completion_tokens: 400,
                cost_usd: 0.5,
                buckets: vec![UsageBucket {
                    label: "2026-12-26".into(),
                    tokens: 900,
                    requests: 3,
                }],
            },
            logs: vec![LogLine {
                ts: "12:00:00".into(),
                level: "INFO".into(),
                message: "ok\u{1b}]8;;https://evil\u{7}done".into(),
            }],
        }
    }

    fn render(state: &TuiState) -> String {
        let backend = TestBackend::new(110, 26);
        let mut terminal = Terminal::new(backend).expect("terminal");
        terminal.draw(|frame| draw(frame, state)).expect("draw");
        buffer_text(terminal.backend().buffer())
    }

    #[test]
    fn renders_overview_with_metrics() {
        let state = TuiState::new(sample());
        let text = render(&state);
        assert!(text.contains("MagpieRS"));
        assert!(text.contains("127.0.0.1:13425"));
        assert!(text.contains("Requests 3"));
        assert!(text.contains("Tokens   900"));
        assert!(text.contains("$0.5000"));
        assert!(text.contains("12.3 MiB"));
        assert!(text.contains("Overview"));
    }

    #[test]
    fn providers_table_renders_sanitized_names() {
        let mut state = TuiState::new(sample());
        state.screen = Screen::Providers;
        let text = render(&state);
        assert!(text.contains("Alpha"));
        assert!(text.contains("BadInjected"));
        assert!(!text.contains('\u{1b}'));
        assert!(text.contains("active"));
        assert!(text.contains("disabled"));
    }

    #[test]
    fn groups_usage_and_logs_render() {
        let mut state = TuiState::new(sample());
        state.screen = Screen::Groups;
        let text = render(&state);
        assert!(text.contains("Default"));
        assert!(text.contains("Routing Groups"));

        state.screen = Screen::Usage;
        let text = render(&state);
        assert!(text.contains("2026-12-26"));
        assert!(text.contains('█'));
        assert!(text.contains("900"));

        state.screen = Screen::Logs;
        let text = render(&state);
        assert!(text.contains("okdone"));
        assert!(!text.contains("evil.example"));
    }

    #[test]
    fn empty_usage_and_search_footer_are_clean() {
        let mut data = sample();
        data.usage = UsageSummary::default();
        data.providers.clear();
        let mut state = TuiState::new(data);
        state.screen = Screen::Usage;
        let text = render(&state);
        assert!(text.contains("No usage recorded yet."));
        state.screen = Screen::Providers;
        let text = render(&state);
        assert!(text.contains("No matches."));
        state.search_mode = true;
        state.search = "abc".into();
        let text = render(&state);
        assert!(text.contains("Search: abc"));
    }
}
