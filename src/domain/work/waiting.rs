//! Waits that end by themselves, and when they have lasted too long.
//!
//! Only what somebody saw counts as waiting. Time that passes while the
//! computer sleeps never becomes a question.

use jiff::{SignedDuration, Timestamp};

use super::rules::{
    FACTS_EVERY, LONGEST_GAP, LONGEST_QUICK_LOOKS, LONGEST_USAGE_LIMIT, TIME_BETWEEN_QUICK_LOOKS,
    WaitKind,
};
use super::turn::Turn;
use super::{Need, Next, Order, Phase, Step, Waited, Waiting, Why, Work};

impl Work {
    /// How long after the last [`Facts`](super::Facts) it needs new ones, whatever it waits for.
    pub fn time_between_facts(&self, now: Timestamp) -> SignedDuration {
        let lasted = now.duration_since(self.since);
        let is_new = lasted >= SignedDuration::ZERO && lasted < LONGEST_QUICK_LOOKS;
        // Some services report only after all other checks have ended. Until then, the work was
        // called ready too early.
        if self.phase == Phase::Clean && is_new {
            TIME_BETWEEN_QUICK_LOOKS
        } else {
            FACTS_EVERY
        }
    }
}

impl Turn<'_> {
    /// Asks for a new look where one is due. Time alone never asks the user.
    pub(super) fn time(self, work: Work) -> Next {
        if work.hold.is_some() {
            return match work.step.clone() {
                // The user waits for the end of the program that may still be there.
                Some(record) if work.may_be_in_folder() => Self::look(work, record),
                _ => Next::rest(work),
            };
        }
        match (work.phase, work.wait) {
            (_, Some(wait)) => self.waited(work, wait),
            // The engine ended between two steps, and nothing else would lead away.
            (Phase::Doing(_) | Phase::Checking, None) if work.step.is_none() => self.proceed(work),
            _ => Next::rest(work),
        }
    }

    fn waited(self, work: Work, wait: Waiting) -> Next {
        match (wait.why, work.step.clone()) {
            // It is over, or the clock was set back and nobody knows when it
            // will be. Another try tells.
            (Why::UsageLimit, _) if !self.is_ahead(wait.until) => self.wait_for_slot(work),
            (Why::Slot | Why::UsageLimit, _) => Next::rest(work),
            (_, Some(record)) => Self::look(work, record),
            // The step looks itself, once it has a place again.
            (Why::Unreachable, None) if matches!(work.phase, Phase::Doing(_)) => {
                if !self.is_look_due(&work, wait) {
                    Next::rest(work)
                } else if work.phase == Phase::Doing(Step::AskCopilot) {
                    self.go_to(work, Step::AskCopilot)
                } else {
                    self.wait_for_slot(work)
                }
            }
            (_, None) if self.is_look_due(&work, wait) => Next {
                work,
                order: Some(Order::ReadFacts),
            },
            _ => Next::rest(work),
        }
    }

    /// Whether this is later, but not so late that it can't be true.
    fn is_ahead(self, until: Option<Timestamp>) -> bool {
        until.is_some_and(|until| {
            until > self.now && until.duration_since(self.now) <= LONGEST_USAGE_LIMIT
        })
    }

    fn is_look_due(self, work: &Work, wait: Waiting) -> bool {
        let looks = work.waited.iter().map(|waited| waited.looked);
        let last = looks.fold(wait.since, Timestamp::max);
        let gap = self.now.duration_since(last);
        let lasted = self.now.duration_since(wait.since);
        gap >= wait.why.time_between_looks(lasted) || gap < SignedDuration::ZERO
    }

    /// Waits for this, unless the work is held: then nobody looks before the user lets it go on.
    pub(super) fn wait(self, work: Work, why: Why) -> Work {
        if work.hold.is_some() {
            return work;
        }
        self.with_wait(work, why)
    }

    /// The same, held or not.
    pub(super) fn with_wait(self, work: Work, why: Why) -> Work {
        let same = work.wait.filter(|old| old.why == why);
        let since = same.map_or(self.now, |old| old.since.min(self.now));
        let until = None;
        Work {
            wait: Some(Waiting { why, since, until }),
            ..work
        }
    }

    /// Waits on after a look that showed this, or asks if it was so for too
    /// long.
    pub(super) fn wait_on(self, work: Work, why: Why) -> Next {
        if work.hold.is_some() {
            return Next::rest(work);
        }
        let Some(kind) = why.kind() else {
            return Next::rest(self.wait(work, why));
        };
        let old = work.waited.iter().find(|old| old.why.kind() == Some(kind));
        let seconds = old.map_or(0, |old| {
            old.seconds.saturating_add(self.seconds_since(old.looked))
        });
        let new = Waited {
            why,
            seconds,
            looked: self.now,
        };
        let others = forget(work.waited.clone(), kind);
        let work = Work {
            waited: others.into_iter().chain([new]).collect(),
            ..work
        };
        if seconds >= kind.patience().as_secs().unsigned_abs() {
            let need = match (why, work.phase) {
                // Only this one says what the user can do about it.
                (Why::StepUnclear, Phase::Doing(step @ Step::AskCopilot)) => {
                    Need::StepUnclear(step)
                }
                _ => Need::WaitedTooLong(why),
            };
            self.ask(work, need)
        } else {
            Next::rest(self.wait(work, why))
        }
    }

    /// Nothing if nobody can have looked in the meantime.
    fn seconds_since(self, last: Timestamp) -> u64 {
        let gap = self.now.duration_since(last);
        let is_awake = gap > SignedDuration::ZERO && gap <= LONGEST_GAP;
        if is_awake {
            gap.as_secs().unsigned_abs()
        } else {
            0
        }
    }

    /// Waits for the end of a usage limit, or asks if nobody knows it.
    pub(super) fn wait_for_usage(self, work: Work, until: Option<Timestamp>) -> Next {
        let is_sensible = |until: &Timestamp| until.duration_since(self.now) <= LONGEST_USAGE_LIMIT;
        match until.filter(is_sensible) {
            None => self.ask(work, Need::UsageLimit),
            until => Next::rest(Work {
                wait: Some(Waiting {
                    why: Why::UsageLimit,
                    since: self.now,
                    until,
                }),
                ..work
            }),
        }
    }
}

/// Without the waits of this kind, because they are over.
pub(super) fn forget(waited: Vec<Waited>, kind: WaitKind) -> Vec<Waited> {
    let is_other = |old: &Waited| old.why.kind() != Some(kind);
    waited.into_iter().filter(is_other).collect()
}
