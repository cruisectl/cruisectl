//! A work whose pull request goes to the team at this moment.
//!
//! The user has read what is on GitHub and said yes to exactly that. So nothing begins
//! until GitHub has answered, or people could get a commit that nobody has seen. A step
//! that runs may come to its end, and what follows from it waits.

use super::next::after;
use super::turn::Turn;
use super::{Event, Hold, Next, Wish, Work};

impl Turn<'_> {
    /// Changes nothing while a push runs: nobody can stop it, and nobody knows yet what
    /// GitHub has afterwards.
    pub(super) fn stand_still(work: Work) -> Next {
        let is_possible = work.pr.is_some() && !work.is_pushing();
        let is_sending = work.is_sending || is_possible;
        Next::rest(Work { is_sending, ..work })
    }

    pub(super) fn while_sending(self, work: Work, event: &Event) -> Next {
        match event {
            // These begin nothing.
            Event::User(
                Wish::Pause
                | Wish::TakeOver
                | Wish::Drop
                | Wish::Sent(_)
                | Wish::NotSent
                | Wish::MaybeSent,
            ) => after(work, event, self),
            Event::User(_) | Event::Start | Event::PartBegan { .. } | Event::PartEnded { .. } => {
                Next::rest(work)
            }
            _ if work.hold.is_some() => after(work, event, self),
            _ => {
                let hold = Some(Hold::Paused);
                let next = after(Work { hold, ..work }, event, self);
                // A question that comes up stays.
                let hold = next.work.hold.filter(|hold| *hold != Hold::Paused);
                let work = Work { hold, ..next.work };
                Next { work, ..next }
            }
        }
    }

    /// The team surely doesn't have it, so all goes on where it was.
    pub(super) fn not_sent(self, work: Work) -> Next {
        let is_sending = false;
        self.go_on_after(Work { is_sending, ..work })
    }

    pub(super) fn maybe_sent(self, work: Work) -> Next {
        self.go_on_after(as_if_sent(work))
    }

    fn go_on_after(self, work: Work) -> Next {
        match work.step.clone() {
            _ if work.hold.is_some() || work.wait.is_some() => Next::rest(work),
            // Its end may have come meanwhile without telling what it did.
            Some(record) => Self::look(work, record),
            None => self.proceed(work),
        }
    }
}

/// Nobody knows what GitHub did, and people may read it. So no push comes without the
/// user's word, until GitHub says that it's still a draft.
pub(super) fn as_if_sent(work: Work) -> Work {
    if !work.is_sending {
        return work;
    }
    Work {
        is_sending: false,
        is_ready: true,
        is_finishing: false,
        ..work
    }
}
