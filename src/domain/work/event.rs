//! What can happen to a work, and what it orders.

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{
    FindingId, LeftOver, LostFile, LostSeal, Noted, Open, PartEnd, Picked, PrState, Spent, StepEnd,
    StepRecord, Tree, TrialFacts, WeakId, Why, Work, WorkId, Yield,
};
use crate::domain::agreed::Way;
use crate::domain::numbers::Corrected;
use crate::domain::proof::CriterionId;
use crate::domain::{Check, CopilotReview, Evidence, PrId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The work may begin, or it has got an agent.
    Start,
    Ended {
        /// The ID of the step, so that an old one can't end a new one.
        step: Uuid,
        end: StepEnd,
        spent: Spent,
    },
    /// The answer to [`Order::LookUp`]. It may also answer [`Order::Do`], if
    /// something was in the way.
    Found {
        step: Uuid,
        found: Found,
        /// What the step used up, if a log or the program tells. Without it the
        /// time since the step began counts, and its price is unknown.
        spent: Option<Spent>,
    },
    /// What GitHub and our reviewer say now.
    Facts(Box<Facts>),
    User(Wish),
    /// A part of this work, which was split, is a work of its own now.
    PartBegan {
        number: u8,
        work: WorkId,
    },
    /// A part of this work, which was split, is over.
    PartEnded {
        number: u8,
        end: PartEnd,
    },
    /// Some time has passed. Once a minute is enough. It leads to a new look and never to a
    /// question, unless the engine ended between two steps and the next one asks it.
    Time,
}

/// The folder as the user gives it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GivenBack {
    /// The files that it has now.
    pub files: Tree,
    /// The files of its newest commit. The user may have made it, and changed more since.
    pub commit: Tree,
}

/// What really happened to a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Done(Yield),
    /// It didn't happen or isn't finished, and nothing of it runs any more.
    NotDone,
    /// Nobody can tell now, for example because GitHub doesn't answer.
    Unclear,
    /// Nobody could look, for this reason. With `again`, another look may work.
    Failed {
        why: String,
        again: bool,
    },
    /// The branch on GitHub has a commit that we don't know.
    ForeignCommit,
    /// The branch has a pull request that somebody closed or merged.
    ClosedPr(PrId),
    /// It was no push yet, and somebody has marked the pull request as ready for review
    /// since the last facts.
    ReadyPr,
}

/// All that is known about the pull request of a work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub evidence: Evidence,
    /// The open findings of our reviewer that matter. `None` if there is no
    /// review of this commit.
    pub findings: Option<Vec<FindingId>>,
    /// What the agent has rejected and the reviewer still holds up. Only the user can
    /// settle it.
    pub disputes: Vec<Open>,
    /// What the agent has rejected and no reviewer has judged since.
    pub unjudged: Vec<Open>,
    /// Our review of this commit isn't enough: the agent has rejected something since that
    /// no reviewer has seen, or it found more than we keep.
    pub wants_review: bool,
    /// What trying the app has shown. `None` if the settings don't say how to start it, so
    /// that nobody tries it.
    pub trial: Option<TrialFacts>,
    /// What became of the newest review by Copilot.
    pub copilot: CopilotReview,
    /// The weakened checks that nobody has accepted.
    pub weakened: Vec<WeakId>,
    pub errors: Vec<FirstError>,
    /// What the pull request is called now.
    pub title: String,
    /// Whether the title is still ours and there is another one to try.
    pub can_retitle: bool,
    /// Why nobody can tell yet whether there is another title, if a check refuses this one.
    pub title_waits: Option<Why>,
    /// The criteria that the story has now. `None` if nobody knows them.
    pub criteria: Option<Vec<CriterionId>>,
    pub since_push: SignedDuration,
    pub pr: PrState,
    /// What people have done since cruisectl called it clean, only for the figures.
    pub corrected: Corrected,
}

/// The first error in the log of a failed check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirstError {
    pub check: String,
    /// Two workflows can have checks with the same name.
    pub run: Option<u64>,
    pub job: Option<u64>,
    pub text: String,
}

impl FirstError {
    pub fn of(check: &Check, text: String) -> Self {
        Self {
            check: check.name.clone(),
            run: check.run,
            job: check.job,
            text,
        }
    }

    pub fn is_of(&self, check: &Check) -> bool {
        self.run == check.run && self.job == check.job
    }
}

/// What the user knew of a work when they sent it to the team. Anything else is news for
/// them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    pub left: Option<LeftOver>,
    /// What stood in the way of "clean".
    pub points: Vec<Open>,
}

/// What the user wants from a work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wish {
    Pause,
    /// Go on, whatever the question was. It is also the yes to a push. It does nothing if
    /// the question needs more than a yes.
    Go,
    /// The same for a failed push or a failed step on GitHub, but from now on as another login.
    GoAs {
        /// The ID of the person who is logged in.
        me: String,
        /// [`Work::since`] as the user saw it, since this must not answer a question that
        /// came later.
        seen: Timestamp,
    },
    /// Look again whether the story is ready. An agent may have to do that.
    CheckAgain,
    /// Check this criterion of the story in this way, whatever the agents say.
    SetCheck {
        criterion: CriterionId,
        way: Way,
        /// Those that the story has now.
        criteria: Vec<String>,
    },
    TakeOver,
    /// The user is done in the folder, and nothing runs there any more.
    HandBack(GivenBack),
    /// The user gave a reason for these weakened checks.
    Accept(Vec<WeakId>),
    /// The agent has to undo the weakened checks.
    Undo,
    /// What the user says about something that the agent has rejected, or that our reviewer
    /// has found.
    Decide {
        point: Open,
        /// It has to be fixed, whatever the agent says. Otherwise nobody has to do anything
        /// about it.
        is_wanted: bool,
    },
    /// These findings of our reviewer are good enough as they are, see
    /// [`Hold::findings_to_leave`].
    LeaveRest(Vec<Open>),
    /// What the user says about a file that lacks something of the main branch.
    DecideLoss {
        file: LostFile,
        /// It may stay as they saw it. `None` if the agent has to put back what is missing.
        agreed: Option<LostSeal>,
    },
    /// Ask Copilot, or ask it once more. The user knows that this can cost money.
    AskCopilot,
    /// This work does without Copilot from now on.
    WithoutCopilot,
    /// The agent has to do this too.
    SendBack(String),
    /// The same with notes on single lines. Then the text can be blank.
    SendNotes {
        text: String,
        notes: Vec<Noted>,
    },
    /// The agent has to look into this comment. While one is at work, the next one gets it.
    Pick(Picked),
    /// The pull request is about to go to the team, with what is on GitHub now. Nothing
    /// begins before one of the next three.
    StandStill,
    /// The user has sent the pull request to the team.
    Sent(Told),
    /// It surely didn't get there.
    NotSent,
    /// GitHub gave no answer, or none that is clear.
    MaybeSent,
    /// It becomes so many pull requests, itself the last of them. Until the others are over,
    /// it waits.
    Split(u8),
    Drop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Do(StepRecord),
    /// Finds out what the step did, and changes nothing.
    LookUp(StepRecord),
    /// Reads what GitHub and our reviewer say now. The answer is
    /// [`Event::Facts`].
    ReadFacts,
    /// Ends the step that runs.
    Stop,
}

/// The work has to be saved before the order is carried out.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct Next {
    pub work: Work,
    pub order: Option<Order>,
}

impl Next {
    /// Nothing to do but to save the work.
    pub(super) fn rest(work: Work) -> Self {
        Self { work, order: None }
    }
}
