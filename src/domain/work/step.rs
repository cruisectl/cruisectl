//! The steps of a work and how they end.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Answer, ChecksLeft, LeftOut, LostFile, Open, Refusal, WeakId};
use crate::domain::{PrId, ReadyAnswer, Sha};

/// Does one thing. Its end is saved before the next one starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Step {
    Folder,
    /// Copies the files that the settings name into the folder and runs their setup there,
    /// before any agent starts.
    Prepare,
    /// Finds out whether the story is ready to be built, before anybody plans it.
    Readiness,
    Plan,
    /// The agent that reviews reads how each criterion will be checked, before anybody builds.
    Agree,
    /// The agent that plans answers its objections.
    Reply,
    Build,
    Test,
    Commit,
    /// Looks for weakened checks, always before a push.
    Inspect,
    Push,
    /// Opens the draft pull request.
    Open,
    AskCopilot,
    Review,
    /// An agent starts the app and tries it, once nothing else is left to do.
    Try,
    /// Writes our part of the text of the pull request.
    Describe,
    /// Changes the title of the pull request after a check has refused it.
    Retitle,
    /// Starts a workflow run again that has got this far. A higher attempt of
    /// the run shows that it was done.
    Rerun {
        run: u64,
        attempt: u32,
    },
    Fix,
    MergeMain,
    /// Finds out which files the folder has after a step was cut short. It
    /// comes before anything else, whatever the next step is.
    ReadFolder,
}

impl Step {
    /// Whether an agent does it, so that it needs one of the slots.
    pub fn needs_agent(self) -> bool {
        matches!(
            self,
            Self::Readiness
                | Self::Plan
                | Self::Agree
                | Self::Reply
                | Self::Build
                | Self::Review
                | Self::Try
                | Self::Fix
        )
    }

    /// Whether an agent does it that only judges what others write. It gets a conversation
    /// of its own, so that neither of them can talk the other into something.
    pub fn is_apart(self) -> bool {
        matches!(
            self,
            Self::Readiness | Self::Agree | Self::Review | Self::Try
        )
    }

    /// Whether the agent does it that the settings name for reviews, which can be another
    /// program than the one that writes.
    pub fn is_by_reviewer(self) -> bool {
        matches!(self, Self::Agree | Self::Review | Self::Try)
    }

    /// Whether agents only settle in it how the criteria will be checked.
    pub(super) fn settles_checks(self) -> bool {
        matches!(self, Self::Agree | Self::Reply)
    }

    /// Whether files can be others afterwards. The agents of the other steps may
    /// only read.
    pub fn changes_files(self) -> bool {
        matches!(
            self,
            Self::Folder | Self::Prepare | Self::Build | Self::Test | Self::Fix | Self::MergeMain
        )
    }

    /// Whether it is done with the login of the user at GitHub. A push is not: Git has its
    /// own. It only waits for the one that the work began with.
    pub fn needs_login(self) -> bool {
        matches!(
            self,
            Self::Open | Self::AskCopilot | Self::Describe | Self::Retitle | Self::Rerun { .. }
        )
    }

    /// Whether others see it and it must not happen twice. Such a step always
    /// looks first, even at its first try.
    pub fn looks_first(self) -> bool {
        matches!(
            self,
            Self::Push | Self::Open | Self::AskCopilot | Self::Rerun { .. }
        )
    }
}

/// How a step ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepEnd {
    Done(Yield),
    Failed {
        why: String,
        /// Whether another try may help.
        again: bool,
    },
    /// The agent came to its end, but its answer didn't have the form that it was asked for.
    WrongForm {
        why: String,
        /// Whether another try may help.
        again: bool,
    },
    /// It reached a limit that we set for one step.
    Limit(LimitKind),
    /// The provider's limit. `None` if it doesn't say when it ends.
    UsageLimit {
        until: Option<Timestamp>,
    },
    /// GitHub gave no answer that the agent needs, so it didn't begin. That is no failed try.
    Unreachable,
    /// The command for the user to log in with.
    Login(String),
    /// The automatic follow-up could not resume the previous conversation.
    ConversationLost,
    /// The agent says that a person has to look, in its words. They are only
    /// shown; nothing may depend on them.
    GaveUp(String),
    /// Nothing moved for too long.
    Stalled,
    /// We stopped it. What it had done by then is unknown.
    Stopped,
}

impl StepEnd {
    /// Why it failed. An answer in the wrong form is a failure too.
    pub fn failure(&self) -> Option<&str> {
        match self {
            Self::Failed { why, .. } | Self::WrongForm { why, .. } => Some(why),
            _ => None,
        }
    }

    /// The same, to add something to it or to hide something in it.
    pub fn failure_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::Failed { why, .. } | Self::WrongForm { why, .. } => Some(why),
            _ => None,
        }
    }
}

/// What a finished step gives, as Git, our tests or GitHub show it. A step that
/// gives something else than expected hasn't proven that it is done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Yield {
    /// There is nothing to tell. For the step of an agent it is never enough:
    /// that a program ended says nothing about its work.
    Nothing,
    /// The text is as it should be, or as a person wants it. The user should know this
    /// about it, but doesn't have to do anything.
    Noted(String),
    /// The description stays as it was, because a person has changed our part of it, or because
    /// nobody may replace it any more. With what the user should know about that.
    NotDescribed(Option<String>),
    /// GitHub has our request for a review by Copilot, or may have it.
    CopilotAsked,
    /// GitHub took no request for a review by Copilot. The work goes on without it.
    CopilotRefused {
        why: String,
        refusal: Refusal,
    },
    Folder {
        base: Sha,
        /// The files of that commit.
        tree: Tree,
    },
    Prepared {
        /// The files after the setup, which only leaves some that Git ignores.
        tree: Tree,
        /// As in [`Yield::Files`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_know: Option<String>,
    },
    /// The files that the folder has now.
    Read(Tree),
    /// Whether the story is ready, and what to ask if it isn't.
    Judged(ReadyAnswer),
    /// Why nobody could tell whether the story is ready, and another try wouldn't help.
    NotJudged(String),
    /// The text of the plan.
    Plan(String),
    /// The same, and the checks for the criteria aren't settled yet.
    PlanWithChecks(String),
    /// What is left to do about these checks.
    Checks(ChecksLeft),
    /// Nothing in the repo is worth tidying up, and why the agent thinks so.
    NothingToTidy(String),
    /// The commit is larger than tidying up may be.
    TooMuchTidied,
    /// The commit does what tidying up never may, and what that is.
    NoTidyUp(String),
    /// Nobody began to plan, because the story isn't the one any more that was checked.
    Outdated,
    /// The files after an agent has come to its end, and what it says about the
    /// points that it was told about.
    Files {
        tree: Tree,
        answers: Vec<Answer>,
        /// The points that it was not told about after all, for example since they were
        /// settled meanwhile. They stay open, and nobody expects a change for them.
        #[serde(default)]
        not_told: Vec<Open>,
        /// What the user should know about it, but doesn't have to do anything about. For
        /// people only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_know: Option<String>,
    },
    /// These points are all that is left, and they are about the title or the description of
    /// the pull request. No change of the files helps there, and an agent has already tried to
    /// find other words, or can't.
    OnlyWords {
        /// The files that the folder has.
        tree: Tree,
        points: Vec<Open>,
        /// What the agent says about them, if one was asked.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        says: Option<String>,
    },
    /// An agent has written the description of the pull request anew, or says why the reviewer
    /// is wrong about it. It may only read the files.
    Reworded {
        /// The files that the folder has.
        tree: Tree,
        answers: Vec<Answer>,
        /// Whether there are new words. GitHub doesn't have them yet.
        has_words: bool,
    },
    Tested {
        /// The files as the tests have left them.
        tree: Tree,
        /// Also `true` if there is no test command.
        passed: bool,
    },
    /// The newest commit, or `None` if the branch and its files are still as
    /// they were at the last commit that we know.
    Commit(Option<Sha>),
    /// A merge of the main branch is committed, and lacks this of it.
    CommitWithout {
        commit: Sha,
        left_out: Vec<LeftOut>,
    },
    /// There is no commit yet, since the merge of the main branch lacks something of it in
    /// these files.
    Lacks {
        files: Vec<LostFile>,
        /// The commit of the main branch.
        main: Sha,
    },
    /// The weakened checks that nobody has accepted.
    Inspected(Vec<WeakId>),
    Pushed(Sha),
    Opened(PrId),
    /// The review has an answer that we could use. Its findings come with the
    /// facts.
    Reviewed,
    /// The same for a trial of the app.
    Tried,
    /// The settings don't say any more how to start the app.
    NothingToTry,
    MergedMain(Merged),
}

/// How a merge of the main branch went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Merged {
    /// The branch had everything already.
    Nothing,
    Done {
        commit: Sha,
        tree: Tree,
    },
    /// The merge stays half done for the agent.
    Conflict {
        /// The files in conflict.
        files: Vec<String>,
        /// All files, with the marks of the conflict in them.
        tree: Tree,
    },
}

/// Git's ID of the content of a folder. The same files have the same ID.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Tree(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LimitKind {
    Time,
    Turns,
    Price,
}

/// What agents have used up: of one step alone, or of a work in all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spent {
    #[serde(default)]
    pub seconds: u64,
    /// `None` if the program doesn't say.
    pub turns: Option<u64>,
    /// All that went through the model, also what came from a cache.
    pub tokens: Option<u64>,
    /// How many of them came from a cache, which costs far less. `None` if nobody knows that
    /// for all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached: Option<u64>,
    /// In millionths of a dollar, as the program estimates it.
    pub micro_dollars: Option<u64>,
    /// `false` if a part of it has no known price, so that it cost more.
    #[serde(default)]
    pub is_price_complete: bool,
    /// How many tokens the parts without a known price took. `None` for one step alone, and for
    /// a sum from an older version. See [`Self::unpriced`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unpriced: Option<u64>,
}

/// Nothing, which costs nothing.
impl Default for Spent {
    fn default() -> Self {
        Self {
            seconds: 0,
            turns: None,
            tokens: None,
            cached: None,
            micro_dollars: None,
            is_price_complete: true,
            unpriced: None,
        }
    }
}

impl Spent {
    /// Of a step of an agent in which none began. No agent that did has exactly this: it
    /// takes time.
    pub const NO_AGENT: Self = Self {
        seconds: 0,
        turns: None,
        tokens: None,
        cached: None,
        micro_dollars: Some(0),
        is_price_complete: true,
        unpriced: None,
    };

    /// Both together. If one is unknown, the known one counts, so the sum may
    /// be too low.
    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        let add = |a: Option<u64>, b: Option<u64>| match (a, b) {
            (Some(a), Some(b)) => Some(a.saturating_add(b)),
            (a, b) => a.or(b),
        };
        Self {
            seconds: self.seconds.saturating_add(other.seconds),
            turns: add(self.turns, other.turns),
            tokens: add(self.tokens, other.tokens),
            cached: match (self.tokens, other.tokens) {
                (_, None) => self.cached,
                (None, _) => other.cached,
                (Some(_), Some(_)) => {
                    let both = self.cached.zip(other.cached);
                    both.map(|(one, other)| one.saturating_add(other))
                }
            },
            micro_dollars: add(self.micro_dollars, other.micro_dollars),
            is_price_complete: self.is_price_complete && other.is_price_complete,
            unpriced: Some(self.unpriced().saturating_add(other.unpriced())),
        }
    }

    /// The tokens of the parts whose price nobody knows. No limit in dollars holds these. In a
    /// sum from an older version, any part can be one of them, so all count.
    pub fn unpriced(self) -> u64 {
        let of_all = || (!self.is_price_complete).then_some(self.tokens).flatten();
        self.unpriced.or_else(of_all).unwrap_or(0)
    }
}

/// What is known about the price of a conversation before a run, in millionths
/// of a dollar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PriceBefore {
    /// The run began the conversation.
    New,
    /// The next run surely counts on from this total.
    Known(u64),
    /// Also after the user went on with the conversation by hand: what that
    /// cost doesn't belong to the work, but the next total has it.
    Unknown,
}

/// A step that has begun, saved before anything happens.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a fact of its own, and any of them go together"
)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepRecord {
    /// Another try has another ID.
    pub id: Uuid,
    pub step: Step,
    /// 0 while we only look whether it is done already.
    #[serde(default = "first")]
    pub attempt: u8,
    #[serde(default)]
    pub before: Before,
    #[serde(default)]
    pub began: Timestamp,
    /// The work has moved on. What the step did still counts, but not where it
    /// would have led.
    #[serde(default)]
    pub is_left: bool,
    /// We stopped it, so that it isn't a failed try if it did nothing.
    #[serde(default)]
    pub is_stopped: bool,
    /// What it used up is counted, although nobody knows yet how it ended.
    #[serde(default)]
    pub is_counted: bool,
    /// Its program has ended, although nobody knows yet how. Until then, an
    /// agent keeps its slot.
    #[serde(default)]
    pub is_gone: bool,
    /// Its program ended, or the engine did, before anybody heard how it went. A pause that comes
    /// later doesn't change that.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_lost: bool,
    /// What was said when it failed, until a look shows whether it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

fn first() -> u8 {
    1
}

/// How things were before a step, to find out after a crash what it did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Before {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub automatic_continuation: bool,
    /// The newest commit of the branch. For a review it is the pushed one, which
    /// is what it has to read.
    pub head: Option<Sha>,
    pub tree: Option<Tree>,
    pub conversation: Option<Conversation>,
    /// The open points that the agent is told about.
    pub told: Vec<Open>,
}

/// A conversation with an agent. We choose its ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    pub id: Uuid,
    /// Whether it is known to exist, so that an agent can go on with it. If
    /// not, it has to be begun.
    #[serde(default)]
    pub is_started: bool,
}
