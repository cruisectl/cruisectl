//! Whether an end of the engine would interrupt something right now, beside the sessions and
//! the works that everybody sees.

use super::Engine;
use super::state::State;

/// Something that the engine does and that nothing else in its state shows. It counts as
/// long as this is there, however it ends.
pub(in crate::engine) struct AtWork(Engine);

impl Engine {
    pub(in crate::engine) fn begin_work(&self) -> AtWork {
        self.change(|state| state.at_work += 1);
        AtWork(self.clone())
    }
}

impl Drop for AtWork {
    fn drop(&mut self) {
        self.0.change(|state| state.at_work -= 1);
    }
}

impl State {
    /// Whoever asked for it. What waits for the user doesn't count, or it could go on for
    /// days.
    pub fn is_at_work(&self) -> bool {
        self.at_work > 0
            || self.new_stories.is_at_work()
            || self.edits.open.iter().any(|entry| entry.is_sending)
            || self.posts.open.iter().any(|entry| entry.is_sending)
            || !self.pending().is_empty()
            || self.deeds.is_at_work()
    }
}
