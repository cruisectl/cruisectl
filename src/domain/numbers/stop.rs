//! Why a work stopped, as a kind that can be counted.

use serde::{Deserialize, Serialize};

use crate::domain::work::{Hold, Need, Why};

/// The names are saved, so none of them may change.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
pub enum StopKind {
    StoryNotReady,
    /// Nobody could tell whether the story is ready.
    StoryNotChecked,
    /// The agents don't agree how to check the criteria.
    ChecksNotAgreed,
    /// An agent failed at that, so nobody knows whether they agree.
    ChecksNotSettled,
    GaveUp,
    NothingBuilt,
    NoProgress,
    RoundsUsed,
    TestsRed,
    ChecksNotGreen,
    /// Nobody could prove that the pull request is clean.
    NotProven,
    /// Something that isn't a check never came, such as an answer of GitHub or Jira.
    WaitedTooLong,
    /// Nobody could tell what a step had done, or whether there is a conflict.
    Unclear,
    WeakenedChecks,
    Disputed,
    /// An agent did nothing about a note of the user.
    NotesRefused,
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
    #[default]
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
                Need::NotReady(_) => Self::StoryNotReady,
                Need::NotChecked(_) => Self::StoryNotChecked,
                Need::ChecksOpen(_) => Self::ChecksNotAgreed,
                Need::ChecksNotSettled { .. } => Self::ChecksNotSettled,
                Need::StepFailed { .. } | Need::NoTidyUp(_) => Self::StepFailed,
                Need::Stalled(_) => Self::Stalled,
                Need::UsageLimit
                | Need::PriceUnknown {
                    is_limited: true, ..
                } => Self::UsageLimit,
                Need::PriceUnknown { .. } => Self::PriceUnknown,
                Need::StepLimit { .. } | Need::WorkLimit(_) | Need::TokensUsed { .. } => {
                    Self::Limit
                }
                Need::Login(_) | Need::ReviewerLogin(_) => Self::LoginMissing,
                Need::GaveUp(_) => Self::GaveUp,
                Need::TestsRed => Self::TestsRed,
                Need::NoChange => Self::NothingBuilt,
                Need::RoundsUsed(_) | Need::MergesUsed | Need::ReviewsUsed | Need::TrialsUsed => {
                    Self::RoundsUsed
                }
                Need::NoProgress { .. } => Self::NoProgress,
                Need::RerunsUsed { .. } | Need::CheckNeedsYou(_) | Need::CheckElsewhere { .. } => {
                    Self::ChecksNotGreen
                }
                Need::Unproven(_) => Self::NotProven,
                Need::WaitedTooLong(why) => Self::of_wait(*why),
                Need::ConflictUnclear | Need::StepUnclear(_) => Self::Unclear,
                Need::Disputed(_) | Need::LinesLost { .. } => Self::Disputed,
                Need::NotesRefused(_) => Self::NotesRefused,
                Need::NotFinished { .. } | Need::NotCleanWithTeam(_) => Self::OpenWithTeam,
                Need::ForeignCommit
                | Need::PrClosed(_)
                | Need::PartDropped { .. }
                | Need::PartGone { .. } => Self::ChangedOutside,
                Need::NotReadable(_) | Need::ChecksUnread => Self::NotReadable,
            },
        }
    }

    fn of_wait(why: Why) -> Self {
        match why {
            Why::ChecksRunning | Why::ChecksStarting | Why::ChecksDown => Self::ChecksNotGreen,
            Why::UsageLimit => Self::UsageLimit,
            Why::StepUnclear => Self::Unclear,
            Why::Slot
            | Why::AiReview
            | Why::CopilotReview
            | Why::OwnReview
            | Why::Answers
            | Why::Unreachable
            | Why::Conflicts
            | Why::Jira
            | Why::OwnData
            | Why::OtherHead
            | Why::Part { .. } => Self::WaitedTooLong,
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
