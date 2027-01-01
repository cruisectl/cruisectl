//! Since when a question is on the screen.

use std::cell::Cell;

use jiff::{SignedDuration, Timestamp};

/// Until then, a key was meant for what the screen showed before.
pub(super) const TOO_SOON: SignedDuration = SignedDuration::from_millis(400);
/// Nothing waits longer than this between the terminal and here. A time from
/// before that means that the clock was set back.
const LONGEST_WAIT: SignedDuration = SignedDuration::from_secs(10);
/// A key that is held down comes again within this time. Some keyboards wait much longer
/// before the first repeat than between the others.
pub(super) const FIRST_REPEAT: SignedDuration = SignedDuration::from_secs(1);

#[derive(Debug, Default)]
pub(super) struct Shown {
    since: Cell<Option<Timestamp>>,
    /// Whether it came after a key that means something here too.
    is_after_key: bool,
    /// Until then, that key may still be held down.
    rests_until: Cell<Option<Timestamp>>,
}

impl Shown {
    /// For what comes after a key that means something there too. The user may still hold it
    /// down.
    pub fn after_key() -> Self {
        Self {
            is_after_key: true,
            ..Self::default()
        }
    }

    pub fn note(&self, now: Timestamp) {
        if self.was_drawn() {
            return;
        }
        self.since.set(Some(now));
        self.rests_until
            .set(self.is_after_key.then(|| now + FIRST_REPEAT));
    }

    /// Something else was on the screen, or this was in another place.
    pub fn forget(&self) {
        self.since.take();
    }

    /// Waits again from this key on, because it was still meant for something else.
    pub fn wait_again(&self, now: Timestamp) {
        if self.since.get().is_some_and(|since| since < now) {
            self.since.set(Some(now));
        }
    }

    /// The user pressed a key before it counts. One that is held down never counts that way.
    pub fn on_early_key(&self, now: Timestamp) {
        if self.takes_answers(now) {
            return;
        }
        if self.is_resting(now) {
            let until = self.rests_until.get().max(Some(now + TOO_SOON));
            self.rests_until.set(until);
        } else {
            self.wait_again(now);
        }
    }

    fn is_resting(&self, now: Timestamp) -> bool {
        let rest = self.rests_until.get().map(|end| end.duration_since(now));
        // More than that is left only if the clock was set back.
        rest.is_some_and(|rest| rest.is_positive() && rest <= FIRST_REPEAT)
    }

    pub fn was_drawn(&self) -> bool {
        self.since.get().is_some()
    }

    /// Whether a key can be an answer to it.
    pub fn takes_answers(&self, now: Timestamp) -> bool {
        let is_there = self.since.get().is_some_and(|since| {
            !was_before(now, since)
                && !(SignedDuration::ZERO..TOO_SOON).contains(&now.duration_since(since))
        });
        is_there && !self.is_resting(now)
    }
}

/// Whether something happened before the frame, but is handled only now.
pub(super) fn was_before(now: Timestamp, frame: Timestamp) -> bool {
    let early = frame.duration_since(now);
    early.is_positive() && early <= LONGEST_WAIT
}
