//! Heartbeat — periodic background checks for the MagicMerlin TUI.
//!
//! Runs on a timer and checks:
//! - Email: urgent unread messages
//! - Calendar: upcoming events in the next 24–48h
//! - Mentions: social/Telegram notifications
//! - Weather: relevant if the user might go out
//!
//! Results are persisted to `~/.magicmerlin/heartbeat-state.json` and
//! surfaced as notifications in the TUI.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::time::{interval, Duration};

/// Persisted heartbeat state.
#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct HeartbeatState {
    pub last_checks: HashMap<String, u64>,
    pub notifications: Vec<HeartbeatNotification>,
}

/// A single heartbeat notification.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HeartbeatNotification {
    pub id: String,
    pub kind: String,   // email | calendar | mentions | weather | system
    pub message: String,
    pub timestamp: u64,
    pub read: bool,
}

/// The Heartbeat: runs periodic checks in the background.
pub struct Heartbeat {
    state: HeartbeatState,
    state_path: PathBuf,
    tx: tokio::sync::mpsc::UnboundedSender<HeartbeatNotification>,
}

impl Heartbeat {
    /// Create a new Heartbeat. Loads persisted state if available.
    pub fn new(tx: tokio::sync::mpsc::UnboundedSender<HeartbeatNotification>) -> Result<Self> {
        let state_path = default_state_path();
        if let Some(parent) = state_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let state = if let Ok(raw) = std::fs::read_to_string(&state_path) {
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            HeartbeatState::default()
        };

        Ok(Self {
            state,
            state_path,
            tx,
        })
    }

    /// Run the heartbeat loop. This blocks forever; call it in a tokio task.
    pub async fn run(mut self) -> Result<()> {
        let mut ticker = interval(Duration::from_secs(1800)); // 30 minutes

        // Run an immediate check on startup.
        let _ = self.check_all().await;

        loop {
            ticker.tick().await;
            let _ = self.check_all().await;
        }
    }

    /// Perform all checks once. Errors are swallowed so one failed check
    /// doesn't stop the heartbeat.
    async fn check_all(&mut self) -> Result<()> {
        let now = now_secs();

        // Email check
        if self.should_check("email", now) {
            if let Ok(notifs) = self.check_email().await {
                for n in notifs {
                    self.push_notification(n);
                }
            }
            self.state.last_checks.insert("email".to_string(), now);
        }

        // Calendar check
        if self.should_check("calendar", now) {
            if let Ok(notifs) = self.check_calendar().await {
                for n in notifs {
                    self.push_notification(n);
                }
            }
            self.state.last_checks.insert("calendar".to_string(), now);
        }

        // Mentions check
        if self.should_check("mentions", now) {
            if let Ok(notifs) = self.check_mentions().await {
                for n in notifs {
                    self.push_notification(n);
                }
            }
            self.state.last_checks.insert("mentions".to_string(), now);
        }

        // Weather check
        if self.should_check("weather", now) {
            if let Ok(notifs) = self.check_weather().await {
                for n in notifs {
                    self.push_notification(n);
                }
            }
            self.state.last_checks.insert("weather".to_string(), now);
        }

        let _ = self.persist();
        Ok(())
    }

    /// Returns true if enough time has passed since the last check of `kind`.
    fn should_check(&self, kind: &str, now: u64) -> bool {
        let interval_secs = match kind {
            "email" => 300,      // 5 minutes
            "calendar" => 900,   // 15 minutes
            "mentions" => 600,   // 10 minutes
            "weather" => 3600,   // 1 hour
            _ => 300,
        };
        self.state
            .last_checks
            .get(kind)
            .is_none_or(|&last| now.saturating_sub(last) >= interval_secs)
    }

    /// Check for urgent unread email. Placeholder — integrate with IMAP
    /// or the gateway's email provider when credentials are configured.
    async fn check_email(&self) -> Result<Vec<HeartbeatNotification>> {
        // TODO: integrate with actual email provider (IMAP, Gmail API, etc.)
        // For now, return empty — no fake data.
        Ok(vec![])
    }

    /// Check for upcoming calendar events in the next 24–48h.
    async fn check_calendar(&self) -> Result<Vec<HeartbeatNotification>> {
        // TODO: integrate with calendar provider (CalDAV, Google Calendar, etc.)
        Ok(vec![])
    }

    /// Check for social/Telegram mentions.
    async fn check_mentions(&self) -> Result<Vec<HeartbeatNotification>> {
        // TODO: integrate with Telegram Bot API or gateway mentions endpoint
        Ok(vec![])
    }

    /// Check weather for the user's location.
    async fn check_weather(&self) -> Result<Vec<HeartbeatNotification>> {
        // TODO: integrate with weather API (Open-Meteo, WeatherAPI, etc.)
        Ok(vec![])
    }

    /// Push a new notification and forward it to the TUI via the channel.
    fn push_notification(&mut self, notif: HeartbeatNotification) {
        let id = notif.id.clone();
        let _ = self.tx.send(notif.clone());
        self.state.notifications.push(notif);
        // Keep only the most recent 100 notifications.
        if self.state.notifications.len() > 100 {
            self.state.notifications.drain(0..self.state.notifications.len() - 100);
        }
        let _ = id; // suppress unused warning if notifications vec is the only use
    }

    /// Persist state to disk.
    fn persist(&self) -> Result<()> {
        let json = serde_json::to_vec_pretty(&self.state)?;
        std::fs::write(&self.state_path, json)?;
        Ok(())
    }

    /// Get all unread notifications.
    pub fn unread_notifications(&self) -> Vec<&HeartbeatNotification> {
        self.state
            .notifications
            .iter()
            .filter(|n| !n.read)
            .collect()
    }

    /// Mark a notification as read by ID.
    pub fn mark_read(&mut self, id: &str) {
        if let Some(n) = self.state.notifications.iter_mut().find(|n| n.id == id) {
            n.read = true;
        }
    }

    /// Get the current state (for display in the TUI).
    pub fn state(&self) -> &HeartbeatState {
        &self.state
    }
}

/// Default path for heartbeat state persistence.
fn default_state_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".magicmerlin").join("heartbeat-state.json")
}

/// Current time in seconds since UNIX epoch.
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_check_returns_true_when_never_checked() {
        let state = HeartbeatState::default();
        let hb = Heartbeat {
            state,
            state_path: PathBuf::from("/tmp/test"),
            tx: tokio::sync::mpsc::unbounded_channel().0,
        };
        assert!(hb.should_check("email", 1000));
    }

    #[test]
    fn should_check_returns_false_within_interval() {
        let mut state = HeartbeatState::default();
        state.last_checks.insert("email".to_string(), 1000);
        let hb = Heartbeat {
            state,
            state_path: PathBuf::from("/tmp/test"),
            tx: tokio::sync::mpsc::unbounded_channel().0,
        };
        assert!(!hb.should_check("email", 1100)); // 100s < 300s interval
    }

    #[test]
    fn should_check_returns_true_after_interval() {
        let mut state = HeartbeatState::default();
        state.last_checks.insert("email".to_string(), 1000);
        let hb = Heartbeat {
            state,
            state_path: PathBuf::from("/tmp/test"),
            tx: tokio::sync::mpsc::unbounded_channel().0,
        };
        assert!(hb.should_check("email", 1350)); // 350s >= 300s interval
    }
}
