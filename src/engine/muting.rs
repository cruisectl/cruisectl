//! Whether the user wants no notifications for now.

use super::Engine;
use super::state::State;
use super::trouble::Source;
use crate::store::Store;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Mute {
    #[default]
    Off,
    On,
}

impl From<bool> for Mute {
    fn from(is_muted: bool) -> Self {
        if is_muted { Self::On } else { Self::Off }
    }
}

impl Engine {
    /// For all windows, until the user changes it again, also after a restart.
    pub fn mute(&self, is_muted: bool) {
        let mut state = self.lock();
        if state.stop.is_on || state.mute == is_muted.into() {
            return;
        }
        state.mute = is_muted.into();
        let save = move |store: &mut Store| store.save_muted(is_muted);
        let what = "whether notifications are muted";
        state.store.save(Source::SavedMute, what, save);
        self.publish(&mut state);
    }

    pub(super) fn is_muted(&self) -> bool {
        self.lock().mute == Mute::On
    }
}

impl State {
    pub fn load_muted(&mut self) {
        match self.store.is_muted() {
            Ok(is_muted) => self.mute = is_muted.into(),
            Err(error) => self.trouble.add(Source::SavedMute, [error.to_string()]),
        }
    }
}
