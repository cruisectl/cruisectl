//! What a work waits for, and what it asks the user.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{LeftWithout, LimitKind, LostFile, Noted, Picked, Step};
use crate::domain::agreed::Agreed;
use crate::domain::weakened::WeakId;
use crate::domain::{Gap, PrId, ReadyAnswer, RemarkId, Sha};

/// A finding of our own reviewer, or of an agent that has tried the app.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FindingId(pub String);

/// Before the ID of what a trial has found. The one of a review is only a hash.
const OF_TRIAL: &str = "trial/";

impl FindingId {
    pub(in crate::domain) fn of_trial(hash: &str) -> Self {
        Self(format!("{OF_TRIAL}{hash}"))
    }

    /// Whether the app has shown it, so that only another trial can tell what became of it.
    pub fn is_of_trial(&self) -> bool {
        self.0.starts_with(OF_TRIAL)
    }
}

/// An order of the user. The work counts them, and no number comes twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct OrderId(pub u64);

/// Why a work does nothing until the user acts. Only a merge ends one of these
/// by itself, or a pull request that the team closed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hold {
    Paused,
    /// The user works in the folder. The loop doesn't touch it.
    TakenOver,
    AskPush,
    /// These need a reason from the user, or have to be undone.
    Weakened(Vec<WeakId>),
    Needs(Need),
}

impl Hold {
    /// Whether it asks about a push or a step on GitHub, so that another login there can help.
    pub fn takes_other_login(&self) -> bool {
        matches!(self, Self::Needs(Need::StepFailed { step, .. })
            if step.needs_login() || *step == Step::Push)
    }

    /// What it names that stands in the way of "clean". The orders of the user aren't
    /// among them.
    pub fn points(&self) -> Vec<Open> {
        let open = match self {
            Self::Weakened(ids) => return ids.iter().cloned().map(Open::Weakened).collect(),
            Self::Needs(Need::CheckElsewhere { name, more, .. }) => {
                let check = |name: &String| Open::Check {
                    name: name.clone(),
                    run: None,
                    job: None,
                };
                return [name].into_iter().chain(more).map(check).collect();
            }
            Self::Needs(
                Need::RoundsUsed(open)
                | Need::Disputed(open)
                | Need::NotCleanWithTeam(open)
                | Need::NoProgress { open, .. }
                | Need::NotFinished { points: open, .. },
            ) => open,
            _ => return Vec::new(),
        };
        let is_point = |open: &&Open| open.order().is_none();
        open.iter().filter(is_point).cloned().collect()
    }

    /// What our reviewer, or the agent that tried the app, has found, if the user can say that
    /// all of it is good enough. That is once more rounds only came to more findings, or to
    /// nothing.
    pub fn findings_to_leave(&self) -> Vec<Open> {
        let is_finding = |open: &&Open| matches!(open, Open::Finding(_));
        match self {
            // What else is open is asked again after that.
            Self::Needs(Need::RoundsUsed(open)) => {
                open.iter().filter(is_finding).cloned().collect()
            }
            // Going on settles all of it, so nothing else may be named there.
            Self::Needs(Need::NoProgress { open, .. })
                if open.iter().all(|open| is_finding(&open)) =>
            {
                open.clone()
            }
            _ => Vec::new(),
        }
    }
}

/// A question to the user. The words for it are in `text.rs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Need {
    /// The story isn't ready for an agent.
    NotReady(ReadyAnswer),
    /// Why nobody could tell whether the story is ready.
    NotChecked(String),
    /// The agents don't agree how to check the criteria of the story, or couldn't say it. This
    /// is the list as the user has to see it.
    ChecksOpen(Agreed),
    /// One of the steps that settle how to check them came to nothing, for this reason. If the
    /// user goes on, they get the list with what is open.
    ChecksNotSettled {
        step: Step,
        why: String,
    },
    /// This version can't read how they will be checked.
    ChecksUnread,
    StepFailed {
        step: Step,
        #[serde(default)]
        why: String,
    },
    Stalled(Step),
    /// An agent broke off and nobody knows what it cost, so the price limit can't count it.
    PriceUnknown {
        step: Step,
        why: String,
        /// It reached a usage limit, so another try at once would only do the same.
        is_limited: bool,
    },
    /// One step reached its limit.
    StepLimit {
        step: Step,
        kind: LimitKind,
    },
    /// The provider's limit is reached, and nobody knows for how long.
    UsageLimit,
    /// The command to log in with.
    Login(String),
    /// The same for the agent that reviews, which can be another program.
    ReviewerLogin(String),
    /// What the agent says.
    GaveUp(String),
    /// The change is more than tidying up, and why. The user has had a say in it, so they decide.
    NoTidyUp(String),
    /// The step gave something that doesn't belong to it.
    StepUnclear(Step),
    /// Our own tests failed too often in a row.
    TestsRed,
    /// The agent built nothing.
    NoChange,
    /// The whole work reached its limit.
    WorkLimit(LimitKind),
    /// Too many tokens went through models whose price nobody tells.
    TokensUsed {
        /// So many in the whole work.
        used: u64,
        limit: u64,
    },
    RoundsUsed(Vec<Open>),
    NoProgress {
        sign: Standstill,
        /// The points that the agent was told about. If the user goes on, those
        /// of them that are orders are dropped.
        #[serde(default)]
        open: Vec<Open>,
    },
    /// The run was cancelled again after we started it as often as we may.
    RerunsUsed {
        run: u64,
    },
    /// The main branch was merged as often as we may, and conflicts again.
    MergesUsed,
    /// Our reviewer read as many commits as it may without the user.
    ReviewsUsed,
    /// The app was tried as often as it may without the user.
    TrialsUsed,
    /// The agent has rejected these, and our reviewer still holds them up. The user decides
    /// about each.
    Disputed(Vec<Open>),
    /// The agent did nothing about these notes of the user, who decides about each.
    NotesRefused(Vec<Open>),
    /// People can read the pull request now, but there is still something to do
    /// for it. The user can have it finished or leave it out.
    NotFinished {
        #[serde(default)]
        left: LeftOver,
        /// The other points that are open, such as a failed check.
        #[serde(default)]
        points: Vec<Open>,
    },
    /// The branch on GitHub has a commit that we don't know.
    ForeignCommit,
    PrClosed(PrId),
    /// The merge of the main branch lacks something of it, and the agent has had its say.
    LinesLost {
        files: Vec<LeftWithout>,
        /// The commit of the main branch. Whoever ends the merge by hand needs exactly this one,
        /// or all that has come to the main branch since would be lost.
        main: Sha,
    },
    /// GitHub sees a conflict, Git sees nothing to merge.
    ConflictUnclear,
    /// A check that no agent can help with.
    CheckNeedsYou(String),
    /// A check failed that isn't a run of GitHub Actions. There is no log of it, so an agent
    /// could only guess why.
    CheckElsewhere {
        name: String,
        /// Where it says more.
        page: Option<String>,
        /// The names of the others that failed like it.
        more: Vec<String>,
    },
    /// Nobody can prove that it is clean.
    Unproven(Vec<Gap>),
    /// The team has the pull request, and these came up since.
    NotCleanWithTeam(Vec<Open>),
    WaitedTooLong(Why),
    /// This part of the work, which was split, was dropped or its pull request was closed.
    PartDropped {
        number: u8,
        of: u8,
    },
    /// The same if the work of the part isn't there any more, so nobody knows how it ended.
    PartGone {
        number: u8,
        of: u8,
    },
    /// The parts of the saved work that this version can't read.
    NotReadable(Vec<String>),
}

/// What the user wanted or made and GitHub doesn't have.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LeftOver {
    /// Orders of the user that nobody has carried out.
    pub orders: Vec<Open>,
    /// Orders that an agent has carried out, but only in the folder.
    pub done: Vec<Open>,
    /// A commit that is only here.
    pub commit: Option<Sha>,
    pub change: Change,
    /// There may be more, since a part of the saved work couldn't be read.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_incomplete: bool,
}

/// Whether the folder has something that isn't committed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    #[default]
    No,
    Yes,
    /// A step was cut short, and nobody has looked at the folder since.
    Unread,
    /// The user still had the folder when the work ended.
    Theirs,
}

/// How we see that a fix got nowhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Standstill {
    NothingChanged,
    /// The files are as they were before.
    OldTree,
    /// Nobody has seen or remembers all files that the folder had since the
    /// last push, so it may have had these.
    MaybeOldTree,
    /// The same check failed with the same first error.
    SameFailure,
    /// The agent undid a weakened check, and the files are as they were before.
    Undone,
}

/// Something that is left to do before the pull request can be clean.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Open {
    Check {
        name: String,
        run: Option<u64>,
        job: Option<u64>,
    },
    Remark(RemarkId),
    Finding(FindingId),
    /// The files in conflict; empty if only GitHub has seen it.
    Conflict(Vec<String>),
    /// The solution of the conflict lacks something of the main branch here.
    Lost(LostFile),
    /// What the user wants, in their words.
    Wish {
        id: OrderId,
        text: String,
    },
    /// The user wants this weakened check to be undone.
    Undo {
        id: OrderId,
        check: WeakId,
    },
    /// Somebody weakened it after the last push.
    Weakened(WeakId),
    /// The user wants the agent to look into this comment of a person.
    Picked {
        id: OrderId,
        comment: Picked,
    },
    /// What the user wants to be changed at some lines.
    Noted {
        id: OrderId,
        note: Noted,
    },
}

impl Open {
    /// The ID if it is an order of the user. GitHub shows when anything else is
    /// settled.
    pub fn order(&self) -> Option<OrderId> {
        match self {
            Self::Wish { id, .. }
            | Self::Undo { id, .. }
            | Self::Picked { id, .. }
            | Self::Noted { id, .. } => Some(*id),
            _ => None,
        }
    }

    /// Whether the app has shown it, and not a look at the code.
    pub fn is_of_trial(&self) -> bool {
        matches!(self, Self::Finding(id) if id.is_of_trial())
    }

    /// Whether an agent can say of it that nothing has to be done. A check, a conflict or the
    /// word of the user is there whatever it says.
    pub(super) fn can_be_rejected(&self) -> bool {
        matches!(self, Self::Remark(_) | Self::Finding(_) | Self::Lost(_))
    }
}

/// What an agent says about a point that it was told about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub point: Open,
    pub how: Settled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Settled {
    /// Only a claim. The files, the tests and the next review show whether it
    /// is true.
    Fixed,
    /// The same for a note of the user, with what the agent says that it has changed.
    Changed(String),
    /// The reason. Only the comments of an AI and the notes of the user can be rejected, and
    /// that something of the main branch is missing.
    Rejected(String),
}

/// A comment of an AI that the agent rejected, or something of the main branch that it has
/// left out on purpose. It isn't open any more, but the user sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rejection {
    pub point: Open,
    pub reason: String,
}

/// A wait that ends by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    pub why: Why,
    #[serde(default)]
    pub since: Timestamp,
    /// When it ends, if somebody said so.
    pub until: Option<Timestamp>,
}

/// How long something has been waited for, as far as somebody looked. Time in
/// which the computer slept doesn't count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waited {
    pub why: Why,
    #[serde(default)]
    pub seconds: u64,
    /// When somebody looked last.
    #[serde(default)]
    pub looked: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    /// Other works have all the agents.
    Slot,
    UsageLimit,
    ChecksRunning,
    /// The push, or the last change of the pull request, is so new that checks may still start.
    ChecksStarting,
    /// No check started, or GitHub couldn't start it.
    ChecksDown,
    AiReview,
    CopilotReview,
    /// The findings of our reviewer for this commit are missing.
    OwnReview,
    /// The agent has rejected comments, and its reasons aren't there yet.
    Answers,
    /// GitHub doesn't answer, or not completely.
    Unreachable,
    /// Nobody has told the type of the story, which a new title needs.
    Jira,
    /// Something of our own can't be read, such as the settings.
    OwnData,
    /// GitHub hasn't worked out yet whether there are conflicts.
    Conflicts,
    /// GitHub shows another commit than the one that we pushed.
    OtherHead,
    /// Nobody can tell yet how a step ended.
    StepUnclear,
    /// The work was split, and this part comes first.
    Part {
        number: u8,
        of: u8,
    },
}
