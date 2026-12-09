//! UI rendering for the MagicMerlin TUI.
//!
//! Contains the `draw` method (split out of `app.rs` for separation of
//! concerns) and any future widget helpers.

use ratatui::{
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    widgets::{Block, Borders, List, ListItem, Paragraph, Tabs},
    Frame,
};

use crate::tui::app::Tab;

/// Draw the full UI frame.
pub fn draw(app: &crate::tui::app::TuiApp<'_>, f: &mut Frame) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // tabs bar
            Constraint::Min(0),    // main content
            Constraint::Length(3), // input/status bar
        ])
        .split(f.size());

    // --- Tabs bar ---
    let tab_titles: Vec<_> = Tab::ALL.iter().map(|t| t.title()).collect();
    f.render_widget(
        Tabs::new(tab_titles)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!(
                        "MagicMerlin TUI — {}",
                        app.app.config.gateway_ws_url
                    )),
            )
            .select(app.state.tab as usize),
        chunks[0],
    );

    // --- Main content ---
    let content_block = Block::default()
        .borders(Borders::ALL)
        .title(app.state.tab.title());

    let items: Vec<ListItem> = app
        .state
        .items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let style = if i == app.state.selected {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            ListItem::new(item.as_str()).style(style)
        })
        .collect();
    f.render_widget(List::new(items).block(content_block), chunks[1]);

    // --- Bottom bar: input + status ---
    let bottom_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(70), // input
            Constraint::Percentage(30), // status
        ])
        .split(chunks[2]);

    // Input line (only active on Brain tab)
    if app.state.tab == Tab::Brain {
        let input_text = format!("> {}", app.input);
        f.render_widget(
            Paragraph::new(input_text.as_str())
                .block(Block::default().borders(Borders::ALL).title(" Brain ")),
            bottom_chunks[0],
        );
    } else {
        let hint = if app.show_help {
            "q=quit  Tab=next tab  j/k=scroll  r=refresh  ?=help  :=brain"
        } else {
            "q=quit  Tab=next  j/k=scroll  r=refresh  ?=help  :=brain"
        };
        f.render_widget(
            Paragraph::new(hint)
                .block(Block::default().borders(Borders::ALL).title(" Help (?)"))
            ,
            bottom_chunks[0],
        );
    }

    // Status line: gateway online + notification count
    let unread = app
        .notifications
        .iter()
        .filter(|n| !n.read)
        .count();
    let status_text = format!(
        "Gateway: {}  |  Notifications: {}{}  |  Tab: {:?}",
        if app.gateway_data.online { "online" } else { "offline" },
        unread,
        if unread > 0 { " (unread)" } else { "" },
        app.state.tab
    );
    f.render_widget(
        Paragraph::new(status_text.as_str())
            .block(Block::default().borders(Borders::ALL).title(" Status ")),
        bottom_chunks[1],
    );
}
