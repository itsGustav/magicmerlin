//! TuiApp — main application state for the MagicMerlin TUI.
//!
//! Combines Tab/TuiState navigation, Brain (LLM), Heartbeat (periodic checks),
//! gateway data fetching, chat input, and notifications into a single
//! async event loop.

use crate::App;
use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::ExecutableCommand;
use std::io;
use std::time::Duration;
use tokio::sync::mpsc;

use super::brain::Brain;
use super::heartbeat::{Heartbeat, HeartbeatNotification};

/// Available tabs in the TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Agents,
    Sessions,
    Cron,
    Logs,
    Gateway,
    Brain,
    Heartbeat,
}

impl Tab {
    pub const ALL: [Tab; 7] = [
        Tab::Agents,
        Tab::Sessions,
        Tab::Cron,
        Tab::Logs,
        Tab::Gateway,
        Tab::Brain,
        Tab::Heartbeat,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Agents => " Agents ",
            Tab::Sessions => " Sessions ",
            Tab::Cron => " Cron ",
            Tab::Logs => " Logs ",
            Tab::Gateway => " Gateway ",
            Tab::Brain => " Brain ",
            Tab::Heartbeat => " Heartbeat ",
        }
    }

    pub fn next(self) -> Self {
        let idx = self as usize;
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let idx = self as usize;
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Per-tab display state.
#[derive(Debug, Default)]
pub struct TuiState {
    pub tab: Tab,
    pub selected: usize,
    pub items: Vec<String>,
}

/// A chat message exchanged with the Brain.
#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub kind: ChatKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatKind {
    User,
    Brain,
    System,
}

/// Cached gateway data fetched in the background.
#[derive(Debug, Default, Clone)]
pub struct GatewayData {
    pub health: Option<String>,
    pub status: Option<String>,
    pub agents: Vec<String>,
    pub sessions: Vec<String>,
    pub cron: Vec<String>,
    pub logs: Vec<String>,
    pub online: bool,
}

/// Main TUI application.
pub struct TuiApp<'a> {
    pub(crate) app: &'a App,
    pub(crate) state: TuiState,
    pub(crate) gateway_data: GatewayData,
    pub(crate) brain: Brain,
    pub(crate) heartbeat_rx: mpsc::UnboundedReceiver<HeartbeatNotification>,
    pub(crate) messages: Vec<ChatMessage>,
    pub(crate) input: String,
    pub(crate) notifications: Vec<HeartbeatNotification>,
    pub(crate) show_help: bool,
}

impl<'a> TuiApp<'a> {
    /// Create a new TuiApp, initializing gateway data and spawning the
    /// heartbeat background task.
    pub async fn new(app: &'a App) -> Result<Self> {
        let (tx, rx) = mpsc::unbounded_channel();

        let heartbeat = Heartbeat::new(tx)?;

        // Spawn the heartbeat background loop so periodic checks actually run.
        tokio::spawn(heartbeat.run());

        // Fetch initial gateway data.
        let gateway_data = Self::fetch_gateway_data(app).await.unwrap_or_default();

        Ok(Self {
            app,
            state: TuiState {
                tab: Tab::Agents,
                selected: 0,
                items: Vec::new(),
            },
            gateway_data,
            brain: Brain::new(),
            heartbeat_rx: rx,
            messages: Vec::new(),
            input: String::new(),
            notifications: Vec::new(),
            show_help: false,
        })
    }

    /// Run the main TUI event loop.
    pub async fn run(&mut self) -> Result<()> {
        let mut stdout = io::stdout();
        crossterm::terminal::enable_raw_mode()?;
        stdout.execute(crossterm::terminal::EnterAlternateScreen)?;
        let backend = ratatui::backend::CrosstermBackend::new(stdout);
        let mut terminal = ratatui::Terminal::new(backend)?;

        let result = self.run_loop(&mut terminal).await;

        // Always restore terminal state on exit.
        let _ = crossterm::terminal::disable_raw_mode();
        let _ = terminal.backend_mut().execute(crossterm::terminal::LeaveAlternateScreen);
        let _ = terminal.show_cursor();

        result
    }

    async fn run_loop(
        &mut self,
        terminal: &mut ratatui::Terminal<ratatui::backend::CrosstermBackend<io::Stdout>>,
    ) -> Result<()> {
        // Gateway refresh ticker (every 10 seconds).
        let mut gateway_ticker =
            tokio::time::interval(Duration::from_secs(10));
        gateway_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            // Draw the UI (defined in ui.rs).
            terminal.draw(|f| crate::tui::ui::draw(self, f))?;

            // Poll for input with a short timeout so we can also process
            // background tasks between frames.
            if !event::poll(Duration::from_millis(100))? {
                // No input — process background tasks.
                self.process_heartbeat_messages();
                self.refresh_gateway_data(&mut gateway_ticker).await;
                continue;
            }

            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    self.handle_key(key.code)?;

                    // Brain Enter: send the input buffer to the LLM.
                    if self.state.tab == Tab::Brain && key.code == KeyCode::Enter {
                        if !self.input.trim().is_empty() {
                            let text = self.input.trim().to_string();
                            self.input.clear();
                            self.messages.push(ChatMessage {
                                kind: ChatKind::User,
                                text: text.clone(),
                            });

                            let context = self.gateway_context();
                            match self.brain.think(&text, &context).await {
                                Ok(reply) => {
                                    self.messages.push(ChatMessage {
                                        kind: ChatKind::Brain,
                                        text: reply,
                                    });
                                }
                                Err(e) => {
                                    self.messages.push(ChatMessage {
                                        kind: ChatKind::System,
                                        text: format!("Brain error: {e}"),
                                    });
                                }
                            }
                        }
                        self.refresh_items_for_tab();
                    }
                }
                _ => {}
            }

            self.process_heartbeat_messages();
        }
    }

    /// Process any pending heartbeat notifications from the channel.
    fn process_heartbeat_messages(&mut self) {
        while let Ok(notif) = self.heartbeat_rx.try_recv() {
            self.notifications.push(notif);
            // Keep only recent notifications.
            if self.notifications.len() > 50 {
                self.notifications.drain(0..self.notifications.len() - 50);
            }
        }
    }

    /// Refresh gateway data if the ticker has fired.
    async fn refresh_gateway_data(
        &mut self,
        ticker: &mut tokio::time::Interval,
    ) {
        ticker.tick().await;
        match Self::fetch_gateway_data(self.app).await {
            Ok(data) => {
                self.gateway_data = data;
                self.refresh_items_for_tab();
            }
            Err(e) => {
                self.gateway_data.online = false;
                self.messages.push(ChatMessage {
                    kind: ChatKind::System,
                    text: format!("Gateway refresh failed: {e}"),
                });
            }
        }
    }

    /// Refresh the `items` list based on the current tab and cached data.
    pub(crate) fn refresh_items_for_tab(&mut self) {
        self.state.items = match self.state.tab {
            Tab::Agents => self.gateway_data.agents.clone(),
            Tab::Sessions => self.gateway_data.sessions.clone(),
            Tab::Cron => self.gateway_data.cron.clone(),
            Tab::Logs => self.gateway_data.logs.clone(),
            Tab::Gateway => {
                let mut items = Vec::new();
                if let Some(h) = &self.gateway_data.health {
                    items.push(format!("Health: {h}"));
                }
                if let Some(s) = &self.gateway_data.status {
                    items.push(format!("Status: {s}"));
                }
                items.push(format!("Online: {}", self.gateway_data.online));
                items
            }
            Tab::Brain => {
                let items = vec![
                    "Type a message and press Enter to ask the Brain.".to_string(),
                    "Use : to switch to Brain tab.".to_string(),
                ];
                items
            }
            Tab::Heartbeat => {
                let mut items = Vec::new();
                for n in &self.notifications {
                    let prefix = if n.read { "  " } else { "• " };
                    items.push(format!("{prefix}[{}] {}", n.kind, n.message));
                }
                if items.is_empty() {
                    items.push(
                        "No notifications. Heartbeat runs every 30 minutes.".to_string(),
                    );
                }
                items
            }
        };
        // Clamp selected index.
        if self.state.selected >= self.state.items.len() && !self.state.items.is_empty() {
            self.state.selected = self.state.items.len() - 1;
        }
    }

    /// Build a context string from current gateway data for the Brain.
    fn gateway_context(&self) -> String {
        let mut parts = Vec::new();
        parts.push(format!("Gateway online: {}", self.gateway_data.online));
        if let Some(h) = &self.gateway_data.health {
            parts.push(format!("Health: {h}"));
        }
        if let Some(s) = &self.gateway_data.status {
            parts.push(format!("Status: {s}"));
        }
        parts.push(format!("Agents: {}", self.gateway_data.agents.len()));
        parts.push(format!("Sessions: {}", self.gateway_data.sessions.len()));
        parts.push(format!("Cron jobs: {}", self.gateway_data.cron.len()));
        parts.push(format!("Logs: {}", self.gateway_data.logs.len()));
        parts.join("\n")
    }

    /// Fetch live data from the MagicMerlin gateway via HTTP RPC.
    async fn fetch_gateway_data(app: &App) -> Result<GatewayData> {
        let mut data = GatewayData::default();

        // Try health check.
        match app.call_gateway("health", serde_json::Value::Null).await {
            Ok(v) => {
                data.health = Some(v.to_string());
                data.online = true;
            }
            Err(_) => {
                data.online = false;
            }
        }

        // Try status.
        if let Ok(v) = app.call_gateway("status", serde_json::Value::Null).await {
            data.status = Some(v.to_string());
        }

        // Try listing agents, sessions, cron, logs.
        // These method names follow the gateway's RPC convention; if they
        // don't exist, we gracefully degrade.
        if let Ok(v) = app.call_gateway("agents.list", serde_json::Value::Null).await {
            if let Some(arr) = v.as_array() {
                data.agents = arr.iter().map(|v| v.to_string()).collect();
            }
        }
        if let Ok(v) = app.call_gateway("sessions.list", serde_json::Value::Null).await {
            if let Some(arr) = v.as_array() {
                data.sessions = arr.iter().map(|v| v.to_string()).collect();
            }
        }
        if let Ok(v) = app.call_gateway("cron.list", serde_json::Value::Null).await {
            if let Some(arr) = v.as_array() {
                data.cron = arr.iter().map(|v| v.to_string()).collect();
            }
        }
        if let Ok(v) = app.call_gateway("logs.list", serde_json::Value::Null).await {
            if let Some(arr) = v.as_array() {
                data.logs = arr.iter().map(|v| v.to_string()).collect();
            }
        }

        Ok(data)
    }
}
