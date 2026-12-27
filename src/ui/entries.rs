//! Everything the user can do, in one list: with a key, a command or both.

use super::actions::{ACTIONS, Action};
use super::command::{COMMANDS, Command, ReadyCmd};
use super::{Cmd, ScreenId};
use crate::domain::BoardKind;

/// What the key for sprints does on a board that has only a backlog.
pub const BOARD_OR_BACKLOG: &str = "Board or backlog";

/// Something the user can do on this board.
pub struct Entry {
    pub cmd: Cmd,
    pub command: Option<&'static Command>,
    pub action: Option<&'static Action>,
    board: BoardKind,
}

impl Entry {
    /// What its key does.
    pub fn key_text(&self) -> Option<&'static str> {
        let action = self.action?;
        Some(match self.cmd {
            Cmd::ToggleSprint if !self.board.has_sprints() => BOARD_OR_BACKLOG,
            _ => action.description,
        })
    }

    /// What its command does.
    pub fn command_text(&self) -> Option<&'static str> {
        let command = self.command?;
        Some(match self.cmd {
            Cmd::Show(ScreenId::Backlog) if self.board == BoardKind::Columns => {
                "Open the list of stories"
            }
            _ => command.description,
        })
    }
}

/// The commands, and then what has only a key. Leaves out what the board
/// doesn't have.
pub fn entries(board: BoardKind) -> Vec<Entry> {
    let commands = COMMANDS.iter().map(|command| Entry {
        cmd: command.cmd,
        command: Some(command),
        action: ACTIONS.iter().find(|action| action.cmd == command.cmd),
        board,
    });
    let has_command = |cmd| COMMANDS.iter().any(|command| command.cmd == cmd);
    let actions = ACTIONS.iter().filter(|action| !has_command(action.cmd));
    let actions = actions.map(|action| Entry {
        cmd: action.cmd,
        command: None,
        action: Some(action),
        board,
    });
    let all = commands.chain(actions);
    all.filter(|entry| is_on(entry.cmd, board)).collect()
}

fn is_on(cmd: Cmd, board: BoardKind) -> bool {
    match cmd {
        Cmd::ToggleSprint => board.has_backlog(),
        Cmd::Sprints | Cmd::Sprint(_) | Cmd::ToSprint | Cmd::Ready(ReadyCmd::Sprint) => {
            board.has_sprints()
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests;
