//! No notifications for now.

use super::{App, Effect, Engine};
use crate::domain::Snapshot;
use crate::protocol::ToEngine;
use crate::ui::command::Cmd;
use crate::ui::hits::Target;

const NOT_MUTED: &str = "Notifications aren't muted any more.";

impl App {
    /// Mutes notifications, or ends that.
    pub(super) fn mute(&mut self) -> Vec<Effect> {
        let Some(snapshot) = &self.snapshot else {
            return Vec::new();
        };
        let is_muted = !snapshot.is_muted();
        self.set_muted(is_muted)
    }

    /// What was clicked can be older than the data, so it never turns around what is so now.
    pub(super) fn unmute(&mut self) -> Vec<Effect> {
        self.set_muted(false)
    }

    fn set_muted(&mut self, is_muted: bool) -> Vec<Effect> {
        if self.front.engine == Engine::Connected {
            if is_muted {
                let text = self.muted_text();
                self.front.messages.inform_with(&text, Some(Target::Unmute));
            } else {
                self.front.messages.inform(NOT_MUTED);
            }
        }
        self.dispatch(vec![Effect::Send(ToEngine::Mute(is_muted))])
    }

    fn muted_text(&self) -> String {
        let how = match self.keys_for(Cmd::Mute) {
            Some(key) => format!("press {key}"),
            None => "type :mute".into(),
        };
        format!("Notifications are muted until you {how} again.")
    }

    /// Another window can end it or begin it again. Only a change counts, because the engine
    /// may not have heard yet of what was done here.
    pub(super) fn follow_muting(&mut self, was_muted: Option<bool>) {
        let is_muted = self.snapshot.as_ref().map(Snapshot::is_muted);
        match (was_muted, is_muted) {
            (Some(true), Some(false)) => {
                let text = self.muted_text();
                self.front.messages.take_back(&text);
            }
            (Some(false), Some(true)) => self.front.messages.take_back(NOT_MUTED),
            _ => {}
        }
    }
}
