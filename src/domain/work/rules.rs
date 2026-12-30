//! The limits of the loop.

use jiff::SignedDuration;

use super::Why;

/// Fixes by an agent after a push, before the user is asked.
pub const ROUNDS: u8 = 3;
/// The check whether a story is ready may use one part in so many of the time and the money
/// of the work. It only reads, and the plan and the code need the rest.
pub const CHECK_SHARE: u64 = 4;
/// Tries of one step before the user is asked.
pub const TRIES: u8 = 3;
/// Failed runs of our own tests in a row before the user is asked.
pub const RED_TESTS: u8 = 3;
/// How often we start a cancelled run again.
pub const RERUNS: u8 = 2;
/// Merges of the main branch before the user is asked.
pub const MERGES: u8 = 5;
/// How often an agent is told what its solution of a conflict lacks of the main branch before
/// the user is asked.
pub(super) const LOST_TRIES: u8 = 2;

/// For so long after a push it is normal that a check hasn't started.
pub(super) const TIME_TO_START: SignedDuration = SignedDuration::from_mins(10);
/// GitHub stops a job after 6 hours at the latest.
pub(super) const LONGEST_CHECK: SignedDuration = SignedDuration::from_hours(6);
/// Reviews by our own reviewer before the user is asked.
pub const REVIEWS: u8 = 8;
/// Trials of the app before the user is asked. Each one costs more than a review.
pub const TRIALS: u8 = 3;
/// While a work waits, it needs to hear from GitHub at least this often.
pub const FACTS_EVERY: SignedDuration = SignedDuration::from_mins(10);

/// While a work waits for GitHub, a new look is due after this time.
pub(super) const TIME_BETWEEN_LOOKS: SignedDuration = SignedDuration::from_mins(5);
/// The same where the answer usually is there in a moment. Time passes in steps of a minute, and
/// the look itself takes a part of that, so a whole minute would mean every second step.
pub(super) const TIME_BETWEEN_QUICK_LOOKS: SignedDuration = SignedDuration::from_secs(30);
/// Each look takes several requests. What lasts longer than this isn't over in a moment, and a
/// check that starts even later is rare.
pub(super) const LONGEST_QUICK_LOOKS: SignedDuration = SignedDuration::from_mins(10);
/// A longer time without a look doesn't count as waiting: the computer slept or
/// cruisectl didn't run.
pub(super) const LONGEST_GAP: SignedDuration = SignedDuration::from_mins(3 * 10);
/// A step takes about an hour at most. If nobody knows how long it took, no more
/// than this counts, or a night without cruisectl would use up the work's time.
pub(super) const LONGEST_STEP: SignedDuration = SignedDuration::from_mins(60);
/// How long an outage may last before the user is asked.
pub(super) const LONGEST_OUTAGE: SignedDuration = SignedDuration::from_mins(60);
/// The usual limits last a week at most. A later time is a mistake, or the clock
/// was set back.
pub(super) const LONGEST_USAGE_LIMIT: SignedDuration = SignedDuration::from_hours(8 * 24);

/// What the user set for the works of a repo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoopRules {
    pub ask_before_push: bool,
    /// Whether Copilot reviews too.
    pub copilot: bool,
    /// How long one step of an agent may take.
    pub step_seconds: u64,
    /// How long all steps of a work may take together.
    pub seconds: u64,
    /// What a work may cost, in millionths of a dollar.
    pub micro_dollars: u64,
    /// How many tokens the parts of a work without a known price may take.
    pub tokens: u64,
}

impl Default for LoopRules {
    fn default() -> Self {
        Self {
            ask_before_push: false,
            copilot: false,
            step_seconds: 60 * 60,
            seconds: 4 * 60 * 60,
            micro_dollars: 20_000_000,
            tokens: 30_000_000,
        }
    }
}

/// For all works on this computer together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoopLimits {
    pub agents: usize,
    /// No new work starts while so many wait for the team.
    pub waiting_prs: usize,
}

impl Default for LoopLimits {
    fn default() -> Self {
        Self {
            agents: 2,
            waiting_prs: 2,
        }
    }
}

/// Waits that are measured together. An outage that changes its face is still
/// one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WaitKind {
    Checks,
    Outage,
    Step,
}

impl WaitKind {
    /// How long to wait before the user is asked.
    pub(super) fn patience(self) -> SignedDuration {
        match self {
            Self::Checks => LONGEST_CHECK,
            Self::Outage | Self::Step => LONGEST_OUTAGE,
        }
    }
}

impl Why {
    /// How long after a look the next one is due, if it has `lasted` so long.
    pub(super) fn time_between_looks(self, lasted: SignedDuration) -> SignedDuration {
        match self {
            Self::ChecksStarting | Self::Conflicts if lasted < LONGEST_QUICK_LOOKS => {
                TIME_BETWEEN_QUICK_LOOKS
            }
            _ => TIME_BETWEEN_LOOKS,
        }
    }

    /// `None` if somebody else says when it ends.
    pub(super) fn kind(self) -> Option<WaitKind> {
        match self {
            Self::Slot | Self::UsageLimit | Self::Part { .. } => None,
            Self::ChecksRunning => Some(WaitKind::Checks),
            Self::StepUnclear => Some(WaitKind::Step),
            Self::ChecksStarting
            | Self::ChecksDown
            | Self::AiReview
            | Self::CopilotReview
            | Self::OwnReview
            | Self::Answers
            | Self::Unreachable
            | Self::Conflicts
            | Self::Jira
            | Self::OwnData
            | Self::OtherHead => Some(WaitKind::Outage),
        }
    }
}
