//! Downloads and uploads, grouped by user. Actions on a user's row apply
//! to all of that user's transfers.

use crossterm::event::{KeyCode, KeyEvent};
use slsk_core::api::{Command, Direction, Transfer, TransferId, TransferState};
use slsk_core::state::AppState;

use crate::app::{Action, Context};
use crate::screens::list::move_selection;

pub const KEYS: &[(&str, &str)] = &[
    ("Tab", "Switch between downloads and uploads"),
    ("p", "Pause or resume"),
    ("r", "Retry a failed transfer"),
    ("x", "Remove from the list"),
    ("c", "Clear finished transfers"),
    ("o", "Open the containing folder"),
    ("b / m", "Browse / message the user"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferRow {
    User {
        username: String,
        transfers: Vec<TransferId>,
    },
    Transfer(TransferId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransfersScreen {
    pub direction: Direction,
    pub selected: usize,
    pub offset: usize,
}

impl Default for TransfersScreen {
    fn default() -> Self {
        Self {
            direction: Direction::Download,
            selected: 0,
            offset: 0,
        }
    }
}

/// Users in the order their first transfer was added; transfers in the
/// order they were added.
#[must_use]
pub fn rows(state: &AppState, direction: Direction) -> Vec<TransferRow> {
    let mut groups: Vec<(String, Vec<TransferId>)> = Vec::new();
    for transfer in state
        .transfers
        .values()
        .filter(|t| t.direction == direction)
    {
        match groups
            .iter_mut()
            .find(|(name, _)| *name == transfer.username)
        {
            Some((_, ids)) => ids.push(transfer.id),
            None => groups.push((transfer.username.clone(), vec![transfer.id])),
        }
    }
    let mut rows = Vec::new();
    for (username, transfers) in groups {
        let ids = transfers.clone();
        rows.push(TransferRow::User {
            username,
            transfers,
        });
        rows.extend(ids.into_iter().map(TransferRow::Transfer));
    }
    rows
}

impl TransfersScreen {
    pub fn handle_key(&mut self, key: KeyEvent, cx: &mut Context) {
        if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
            self.direction = match self.direction {
                Direction::Download => Direction::Upload,
                Direction::Upload => Direction::Download,
            };
            self.selected = 0;
            return;
        }
        if key.code == KeyCode::Char('c') {
            cx.send(Command::ClearFinishedTransfers);
            return;
        }
        let rows = rows(cx.state, self.direction);
        if move_selection(&mut self.selected, rows.len(), key.code) {
            return;
        }
        let Some(row) = rows.get(self.selected) else {
            return;
        };
        let (username, ids) = match row {
            TransferRow::User {
                username,
                transfers,
            } => (username.clone(), transfers.clone()),
            TransferRow::Transfer(id) => (cx.state.transfers[id].username.clone(), vec![*id]),
        };
        let selected: Vec<&Transfer> = ids.iter().map(|id| &cx.state.transfers[id]).collect();
        let commands = match key.code {
            KeyCode::Char('p' | ' ') => pause_or_resume(&selected),
            KeyCode::Char('r') => selected
                .iter()
                .filter(|t| matches!(t.state, TransferState::Failed { .. }))
                .map(|t| Command::RetryTransfer(t.id))
                .collect(),
            KeyCode::Char('x') | KeyCode::Delete => selected
                .iter()
                .map(|t| Command::RemoveTransfer(t.id))
                .collect(),
            KeyCode::Char('o') => {
                if let Some(folder) = selected.first().and_then(|t| t.local_path.parent()) {
                    cx.act(Action::OpenFolder(folder.to_path_buf()));
                }
                Vec::new()
            }
            KeyCode::Char('b') => {
                cx.act(Action::Browse(username));
                Vec::new()
            }
            KeyCode::Char('m') => {
                cx.act(Action::OpenPrivateChat(username));
                Vec::new()
            }
            _ => Vec::new(),
        };
        for command in commands {
            cx.send(command);
        }
    }
}

/// Pauses whatever is still going; if everything is already paused,
/// resumes it instead.
fn pause_or_resume(transfers: &[&Transfer]) -> Vec<Command> {
    let running: Vec<Command> = transfers
        .iter()
        .filter(|t| !t.state.is_finished() && t.state != TransferState::Paused)
        .map(|t| Command::PauseTransfer(t.id))
        .collect();
    if !running.is_empty() {
        return running;
    }
    transfers
        .iter()
        .filter(|t| t.state == TransferState::Paused)
        .map(|t| Command::ResumeTransfer(t.id))
        .collect()
}
