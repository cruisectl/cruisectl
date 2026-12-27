//! No notifications for now.

use super::{App, Effect, Engine};
use crate::protocol::ToEngine;
use crate::ui::command::Cmd;
use crate::ui::hits::Target;

impl App {
    /// Mutes notifications, or ends that.
    pub(super) fn mute(&mut self) -> Vec<Effect> {
        let Some(snapshot) = &self.snapshot else {
            return Vec::new();
        };
        let is_muted = !snapshot.is_muted;
        if self.engine == Engine::Connected {
            let how = match self.keys_for(Cmd::Mute) {
                Some(key) => format!("press {key}"),
                None => "type :mute".into(),
            };
            let (text, offer) = if is_muted {
                let text = format!("Notifications are muted until you {how} again.");
                (text, Some(Target::Cmd(Cmd::Mute)))
            } else {
                ("Notifications aren't muted any more.".into(), None)
            };
            self.messages.inform_with(&text, offer);
        }
        self.dispatch(vec![Effect::Send(ToEngine::Mute(is_muted))])
    }
}
