//! What the user sees of a work, and what they can want of it.

use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::part::{is_waiting, waits_for_work};
use super::{
    CopilotView, Hold, LeftOver, LostFile, LostSeal, MessageIs, Need, Noted, Open, OutOfMemory,
    OwnWords, Part, PartOf, Phase, Picked, Running, Spent, Step, Waiting, WeakId, WorkId,
};
use crate::domain::agreed::Way;
use crate::domain::noticed::NoticedPutAway;
use crate::domain::proof::CriterionId;
use crate::domain::{JiraAccount, PrId, Preparing, Reviewer, SetupAnswer, StoryKey};

/// A work as the engine shows it. Its texts come from stories, agents and GitHub.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkView {
    pub id: WorkId,
    /// Whose story it is. Another site can have a story with the same key.
    pub account: Option<JiraAccount>,
    /// The ID of the login on GitHub that it acts for. `None` if that is lost.
    pub me: Option<String>,
    pub story: StoryKey,
    /// Such as `shop/pay`.
    pub repo: String,
    pub branch: String,
    /// The program that the user chose, as it is called in a terminal.
    pub agent: Option<String>,
    pub phase: Phase,
    /// The step that runs or is being looked up. While the user has the work, also one whose
    /// program may still be in the work folder.
    pub step: Option<Step>,
    /// How far that is, as far as anybody knows. It changes all the time, so there is a message
    /// of its own for it.
    pub running: Option<Running>,
    pub hold: Option<Hold>,
    pub wait: Option<Waiting>,
    /// Since when the phase or the hold is as it is.
    pub since: Timestamp,
    pub round: u8,
    pub pr: Option<PrId>,
    /// How far Copilot's review is, if the settings ask for one.
    pub copilot: Option<CopilotView>,
    pub spent: Spent,
    /// Its place among those that wait to begin. The first one has 0.
    pub place: Option<usize>,
    /// Why it does nothing although it could.
    pub trouble: Option<String>,
    pub last_run: Option<RunNotes>,
    /// Whether anything was done for it, so that it can have a branch and a work folder.
    pub has_begun: bool,
    /// If it asks the user to correct the title or the description on GitHub, the findings
    /// about them. Each can also be left for a reason.
    pub wrong_words: Vec<Open>,
    /// Whether the user has had something put back while they are still asked about other
    /// files. An agent starts with that once all are decided.
    pub puts_back: bool,
    /// What GitHub doesn't have of it. It is left behind if the work ends now.
    pub left: Option<LeftOver>,
    /// While the user has the work: the files in which we have left the marks of a conflict
    /// with the main branch. Git itself knows of no merge there.
    pub conflict: Vec<String>,
    /// If it is a part of a work that was split.
    pub part: Option<PartOf>,
    /// If it was split, all parts but itself.
    pub parts: Vec<Part>,
    /// Whether the user has stopped the step that is still open while its program ran. Otherwise
    /// nobody knows why it has no end.
    pub was_stopped: bool,
    pub message_is: MessageIs,
}

/// Its texts must not get into a log.
impl fmt::Debug for WorkView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkView")
            .field("id", &self.id)
            .field("phase", &self.phase)
            .finish_non_exhaustive()
    }
}

impl WorkView {
    /// Takes what is known of its step from this list. Whatever isn't there doesn't run. The
    /// list can already have the next step, or still the last one.
    pub fn take_running(&mut self, running: &[(WorkId, Running)]) {
        let mut its = running.iter().filter(|(id, _)| *id == self.id);
        let its = its.find(|(_, running)| Some(running.step) == self.step);
        self.running = its.map(|(_, running)| *running);
    }

    /// Whether it goes on by itself, now or once something else has come to its end.
    pub fn is_under_way(&self) -> bool {
        self.goes_on_later() && self.trouble.is_none()
    }

    /// Whether the engine does something for it right now, or is about to. A step can
    /// still run while the work is held.
    pub fn is_working(&self) -> bool {
        let is_between = matches!(self.phase, Phase::Doing(_)) && self.is_under_way();
        self.step.is_some() || is_between && self.wait.is_none()
    }

    /// The same after the next start of the engine, which tries again what failed.
    pub fn goes_on_later(&self) -> bool {
        matches!(self.phase, Phase::Doing(_) | Phase::Checking) && self.hold.is_none()
    }

    /// Whether nothing happens until the user acts.
    pub fn needs_user(&self) -> bool {
        let is_stuck = self.hold.is_some() || self.trouble.is_some();
        (is_stuck || self.phase == Phase::Clean) && !self.phase.is_over()
    }

    /// Whether the user can let it go on. Weakened checks and what the agents can't settle
    /// need more than that, and what the user has taken over has to be handed back.
    pub fn can_go_on(&self) -> bool {
        let needs_more = |hold: &Hold| {
            use Hold::{Needs, TakenOver, Weakened};
            let is_list = |need: &Need| matches!(need, Need::Disputed(_) | Need::NotesRefused(_));
            matches!(hold, TakenOver | Weakened(_)) || matches!(hold, Needs(need) if is_list(need))
        };
        let is_question = |hold: &Hold| !needs_more(hold);
        !self.phase.is_over() && self.hold.as_ref().is_some_and(is_question)
    }

    /// Whether the user can judge something so that it goes on: weakened checks, what the
    /// agents can't settle, what a merge lacks, or what is wrong in the title or the description.
    pub fn asks_to_settle(&self) -> bool {
        let is_asking = match &self.hold {
            Some(
                Hold::Weakened(_)
                | Hold::Needs(Need::Disputed(_) | Need::NotesRefused(_) | Need::LinesLost { .. }),
            ) => true,
            Some(_) => !self.wrong_words.is_empty(),
            None => false,
        };
        is_asking && !self.phase.is_over()
    }

    /// Whether the user can say that all that our agents have found is good enough.
    /// Findings about the title or the description have a page of their own.
    pub fn can_leave_rest(&self) -> bool {
        let has_some = |hold: &Hold| !hold.findings_to_leave().is_empty();
        let is_asking = self.hold.as_ref().is_some_and(has_some);
        is_asking && self.wrong_words.is_empty() && !self.phase.is_over()
    }

    /// Whether the agent has something to do once the user has decided about all notes that it
    /// has refused.
    pub fn has_orders_after_notes(&self) -> bool {
        let Some(Hold::Needs(Need::NotesRefused(asked))) = &self.hold else {
            return false;
        };
        let left = self.left.as_ref();
        left.is_some_and(|left| left.orders.iter().any(|order| !asked.contains(order)))
    }

    /// Whether it asks about a check of its story, or of how its criteria will be checked, and
    /// that can be done once more.
    pub fn can_check_again(&self) -> bool {
        let is_about_check = |hold: &Hold| {
            matches!(
                hold,
                Hold::Needs(
                    Need::NotReady(_) | Need::NotChecked(_) | Need::ChecksNotSettled { .. }
                )
            )
        };
        !self.phase.is_over() && self.hold.as_ref().is_some_and(is_about_check)
    }

    /// Whether it asks about something that another login on GitHub can help with.
    pub fn takes_other_login(&self) -> bool {
        !self.phase.is_over() && self.hold.as_ref().is_some_and(Hold::takes_other_login)
    }

    /// Whether nothing is left to do before its pull request goes to the team.
    pub fn is_done(&self) -> bool {
        self.phase == Phase::Clean && self.hold.is_none() && self.left.is_none()
    }

    /// Whether it was split and waits for the other parts, so that nothing can begin.
    pub fn is_split(&self) -> bool {
        !self.phase.is_over() && is_waiting(&self.parts)
    }

    /// Whether it was split, and that work is a part whose end it still has to hear.
    pub fn waits_for(&self, other: &Self) -> bool {
        !self.phase.is_over() && waits_for_work(&self.parts, self.id, other.id, other.part)
    }

    /// Whether it takes an order from the user. While an agent is at work, it doesn't.
    pub fn can_be_told(&self) -> bool {
        let rests = matches!(self.phase, Phase::Checking | Phase::Clean | Phase::WithTeam);
        let may = self.hold.is_some() || rests;
        let is_free = self.hold != Some(Hold::TakenOver) && !self.is_split();
        may && is_free && !self.phase.is_over()
    }

    /// Whether its agent can get a comment on its pull request, if it has one, now or after
    /// the step that runs.
    pub fn takes_comments(&self) -> bool {
        !self.is_split() && !self.phase.is_over() && self.hold != Some(Hold::TakenOver)
    }

    /// Whether it goes on by itself and could wait until the user lets it.
    pub fn can_pause(&self) -> bool {
        let goes_on = matches!(
            self.phase,
            Phase::Queued | Phase::Doing(_) | Phase::Checking
        );
        goes_on && self.hold.is_none()
    }

    /// Whether it has a work folder in which the user can go on by hand.
    pub fn can_be_taken_over(&self) -> bool {
        let has_none = matches!(self.phase, Phase::Queued | Phase::Doing(Step::Folder));
        let has_one = !has_none && !self.is_split();
        has_one && !self.phase.is_over() && self.hold != Some(Hold::TakenOver)
    }

    /// Whether the user has its work folder.
    pub fn can_be_handed_back(&self) -> bool {
        !self.phase.is_over() && self.hold == Some(Hold::TakenOver)
    }

    /// Whether it begins by itself as soon as there is a place for it.
    pub fn waits_to_begin(&self) -> bool {
        self.phase == Phase::Queued && self.hold.is_none()
    }
}

/// What to show about the last run of an agent. All of it is safe to show.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunNotes {
    pub step: Uuid,
    #[serde(default)]
    pub words: String,
    /// What it wanted to do and wasn't allowed to.
    #[serde(default)]
    pub refused: Vec<String>,
    /// What it couldn't reach.
    #[serde(default)]
    pub blocked: Vec<String>,
    /// The names of the user's proxies that it didn't use.
    #[serde(default)]
    pub left_out: Vec<String>,
    #[serde(default)]
    pub about_login: Option<String>,
    /// Nothing limited its memory.
    #[serde(default)]
    pub is_memory_open: bool,
    /// A program that it started was ended for that. The agent may have gone on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out_of_memory: Option<OutOfMemory>,
}

/// Without the texts of the agent.
impl fmt::Debug for RunNotes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RunNotes")
            .field("step", &self.step)
            .finish_non_exhaustive()
    }
}

/// Something about works that the user asks the engine for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkRequest {
    /// Hands a story over to an agent.
    Start(Box<HandOver>),
    /// Changes the place of a work among those that wait to begin.
    Move { work: WorkId, place: usize },
    Tell {
        work: WorkId,
        /// [`WorkView::since`] as the user saw it. An answer must not count for a question
        /// that came later.
        seen: Timestamp,
        what: UserWish,
    },
    /// Deletes what agents noticed outside of their stories. It belongs to no work any more.
    PutAway(NoticedPutAway),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandOver {
    pub story: StoryKey,
    /// Whose story the user saw. If another account counts by now, nothing begins.
    pub account: Option<JiraAccount>,
    /// The ID of the GitHub login that they saw. The work acts for nobody else.
    pub me: Option<String>,
    /// Such as `shop/pay`.
    pub repo: String,
    /// The program, or `None` for the one from the settings.
    pub agent: Option<String>,
    /// As the user saw them. If one of them isn't so any more, nothing begins.
    pub model: Option<String>,
    pub branch: String,
    pub reviewer: Reviewer,
    /// What they told the agent, if they did.
    pub words: Option<OwnWords>,
    /// Whether Copilot reviews too, which can cost money.
    pub asks_copilot: bool,
    /// Whether the agents agree first on how to check each criterion. What the settings say
    /// was only where the form began.
    pub plans_checks: bool,
    /// Whether they were told that only models on this computer get the code.
    pub only_here: bool,
    /// What happens in the work folder before an agent starts, as they saw it, with the setup
    /// that they say yes to.
    pub prepare: Preparing,
    /// What they say to a setup that the repo suggests.
    pub setup: Option<SetupAnswer>,
    /// What the settings open to others, as they saw it.
    pub opened: Option<String>,
}

/// What the user wants from a work. The engine adds what only it can know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UserWish {
    Pause,
    Go,
    /// The same, but on GitHub it acts for the login with this ID from now on.
    GoAs(String),
    /// Look again whether the story is ready.
    CheckAgain,
    /// Check this criterion in this way, whatever the agents say. It counts at any time.
    SetCheck {
        criterion: CriterionId,
        way: Way,
    },
    TakeOver,
    /// The engine looks which files the folder has now.
    HandBack,
    /// These weakened checks are fine, for this reason.
    Accept {
        checks: Vec<WeakId>,
        reason: String,
    },
    /// About something that the agent has rejected, or that our reviewer has found. A note of
    /// the user needs no reason to be left.
    Decide {
        point: Box<Open>,
        /// Why it stays as it is, or `None` to have it fixed.
        leave: Option<String>,
    },
    /// All that our reviewer has found, and that the question names, stays as it is for this
    /// reason.
    LeaveRest(String),
    /// About a file that lacks something of the main branch.
    DecideLoss {
        file: LostFile,
        /// The merge is right with the file as it was shown, or `None` to have it put back.
        agreed: Option<LostSeal>,
    },
    Undo,
    /// Has Copilot asked for a review, once more if it was asked before. That can cost money.
    AskCopilot,
    /// The work goes on without Copilot from now on.
    WithoutCopilot,
    SendBack(String),
    /// The same with notes on single lines, which nobody else gets. Then the text can be blank.
    SendNotes {
        text: String,
        notes: Vec<Noted>,
    },
    /// The agent should look into this comment of a person on the pull request.
    Pick(Picked),
    Drop,
    /// Takes a work that is over off the lists. The steps that it took stay saved.
    Forget {
        /// [`WorkView::left`] as the user saw it. Nobody tells them of anything else that
        /// is left behind.
        left: Option<LeftOver>,
    },
}

impl UserWish {
    /// Whether it says what to do about something that the user has read, if the work has
    /// this hold now.
    pub fn is_answer(&self, hold: Option<&Hold>) -> bool {
        match self {
            // It is about the comment, but it answers a question too.
            Self::Pick(_) => hold.is_some(),
            Self::Go
            | Self::CheckAgain
            | Self::GoAs(_)
            | Self::Accept { .. }
            | Self::Decide { .. }
            | Self::LeaveRest(_)
            | Self::DecideLoss { .. }
            | Self::Undo
            | Self::AskCopilot
            | Self::SendBack(_)
            | Self::SendNotes { .. }
            | Self::Forget { .. } => true,
            Self::Pause
            | Self::SetCheck { .. }
            | Self::WithoutCopilot
            | Self::TakeOver
            | Self::HandBack
            | Self::Drop => false,
        }
    }
}
