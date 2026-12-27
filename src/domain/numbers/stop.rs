//! Why a work stopped, as a kind that can be counted.

use serde::{Deserialize, Serialize};

use crate::domain::work::{Hold, Need};

/// The names are saved, so none of them may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum StopKind {
    StoryNotReady,
    GaveUp,
    NothingBuilt,
    NoProgress,
    RoundsUsed,
    TestsRed,
    ChecksNotGreen,
    WeakenedChecks,
    Disputed,
    Limit,
    UsageLimit,
    PriceUnknown,
    LoginMissing,
    StepFailed,
    Stalled,
    /// Somebody changed the branch or the pull request at the same time.
    ChangedOutside,
    /// People can read the pull request already, and something is still open.
    OpenWithTeam,
    NotReadable,
    /// The settings want a yes before each push.
    AsksToPush,
    Paused,
    TakenOver,
    /// One that this version doesn't know.
    Other,
}

impl StopKind {
    pub fn of(hold: &Hold) -> Self {
        match hold {
            Hold::Paused => Self::Paused,
            Hold::TakenOver => Self::TakenOver,
            Hold::AskPush => Self::AsksToPush,
            Hold::Weakened(_) => Self::WeakenedChecks,
            Hold::Needs(need) => match need {
                Need::NotReady(_) | Need::NotChecked(_) => Self::StoryNotReady,
                Need::StepFailed { .. } | Need::StepUnclear(_) => Self::StepFailed,
                Need::Stalled(_) => Self::Stalled,
                Need::PriceUnknown { .. } => Self::PriceUnknown,
                Need::StepLimit { .. } | Need::WorkLimit(_) => Self::Limit,
                Need::UsageLimit => Self::UsageLimit,
                Need::Login(_) | Need::ReviewerLogin(_) => Self::LoginMissing,
                Need::GaveUp(_) => Self::GaveUp,
                Need::TestsRed => Self::TestsRed,
                Need::NoChange => Self::NothingBuilt,
                Need::RoundsUsed(_) | Need::MergesUsed | Need::ReviewsUsed => Self::RoundsUsed,
                Need::NoProgress { .. } => Self::NoProgress,
                Need::RerunsUsed { .. }
                | Need::CheckNeedsYou(_)
                | Need::Unproven(_)
                | Need::WaitedTooLong(_) => Self::ChecksNotGreen,
                Need::Disputed(_) => Self::Disputed,
                Need::NotFinished { .. } | Need::NotCleanWithTeam(_) => Self::OpenWithTeam,
                Need::ForeignCommit | Need::PrClosed(_) | Need::ConflictUnclear => {
                    Self::ChangedOutside
                }
                Need::NotReadable(_) => Self::NotReadable,
            },
        }
    }

    /// Whether the loop could not go on without the user.
    pub fn is_trouble(self) -> bool {
        !self.is_by_user() && !matches!(self, Self::AsksToPush | Self::Other)
    }

    /// Whether the user has stopped it.
    pub fn is_by_user(self) -> bool {
        matches!(self, Self::Paused | Self::TakenOver)
    }
}
