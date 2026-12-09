//! Event handling for the MagicMerlin TUI.
//!
//! Key presses are translated into TuiApp state mutations here.

use crate::tui::app::{Tab, TuiApp};
use crossterm::event::KeyCode;

impl TuiApp<'_> {
    /// Handle a key press. Returns `Err(anyhow!("quit"))` when the user
    /// presses `q` to signal the main loop should exit.
    pub fn handle_key(&mut self, code: KeyCode) -> anyhow::Result<()> {
        match code {
            KeyCode::Char('q') => return Err(anyhow::anyhow!("quit")),
            KeyCode::Tab => {
                self.state.tab = self.state.tab.next();
                self.state.selected = 0;
                self.refresh_items_for_tab();
            }
            KeyCode::BackTab => {
                self.state.tab = self.state.tab.prev();
                self.state.selected = 0;
                self.refresh_items_for_tab();
            }
            KeyCode::Char('j') | KeyCode::Down => {
                let len = self.state.items.len();
                if len > 0 {
                    self.state.selected = self.state.selected.saturating_add(1).min(len - 1);
                }
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.state.selected = self.state.selected.saturating_sub(1);
            }
            KeyCode::Char('?') => {
                self.show_help = !self.show_help;
            }
            KeyCode::Char('r') => {
                // Manual refresh is handled asynchronously in run_loop.
            }
            KeyCode::Char(':') => {
                self.state.tab = Tab::Brain;
            }
            KeyCode::Char(c) => {
                if self.state.tab == Tab::Brain {
                    self.input.push(c);
                }
            }
            KeyCode::Backspace => {
                if self.state.tab == Tab::Brain {
                    self.input.pop();
                }
            }
            KeyCode::Enter => {
                // Brain Enter processing is handled in run_loop (async).
            }
            KeyCode::Esc => {
                self.input.clear();
            }
            _ => {}
        }
        Ok(())
    }
}
