//! MagicMerlin TUI module
//!
//! A full-screen terminal UI built with crossterm + ratatui, featuring:
//! - Multi-tab dashboard (Agents, Sessions, Cron, Logs, Gateway)
//! - Live gateway data via HTTP RPC
//! - Brain: local LLM integration for natural-language reasoning
//! - Heartbeat: periodic background checks (email, calendar, mentions, weather)
//! - Async event loop with concurrent background tasks

pub mod app;
pub mod brain;
pub mod events;
pub mod heartbeat;
pub mod ui;

use crate::App;
use anyhow::Result;

/// Entry point for the TUI. Called from `Command::Tui` in main.rs.
pub async fn run_tui(app: &App) -> Result<()> {
    let mut tui_app = app::TuiApp::new(app).await?;
    tui_app.run().await
}
