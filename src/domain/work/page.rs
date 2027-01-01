//! All that is known about one work. It is only read while somebody looks at it, since it
//! can be long, and it is never part of a snapshot.

use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{OutOfMemory, SeenTrial, Spent, Step, ToSettle};
use crate::domain::review::{AiFinding, Described, LeftOut};

/// All of its texts are safe to show.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkPage {
    /// The title of the story as an agent has read it last.
    pub title: Option<String>,
    /// When we saw last that somebody had changed the story since an agent read it.
    pub story_changed: Option<Timestamp>,
    /// The newest steps, the oldest of them first.
    pub steps: Vec<PastStep>,
    /// How many steps came before these.
    pub earlier: usize,
    /// What the user told the agent when they handed the story over.
    pub words: Option<String>,
    /// If it asks for more than a yes to go on.
    pub to_settle: Option<ToSettle>,
    /// `None` if none of our own reviewers has looked at it yet.
    pub review: Option<SeenReview>,
    pub plan: Option<SeenPlan>,
    /// The last setup of its work folder.
    pub setup: Option<SeenTests>,
    pub tests: Option<SeenTests>,
    /// The last trial of the app.
    pub trial: Option<SeenTrial>,
    /// The newest notes on lines that the user has sent, the oldest of them first.
    pub notes: Vec<SeenNote>,
    /// How many notes came before these.
    pub earlier_notes: usize,
    /// Its work folder, if it is there.
    pub folder: Option<String>,
    /// Nobody could look for that folder.
    pub is_folder_unread: bool,
    /// What is missing here, in whole sentences. Without this, it would look as if there
    /// had been nothing.
    pub unread: Vec<String>,
}

/// Its texts must not get into a log.
impl fmt::Debug for WorkPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkPage")
            .field("steps", &self.steps.len())
            .finish_non_exhaustive()
    }
}

/// The newest review by an agent that cruisectl has started, with what became of it since.
/// Comments of others aren't in here, also if this agent was asked about them.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenReview {
    /// The program that reviewed. `None` if nobody knows.
    pub by: Option<String>,
    /// The short name of the commit that it has read. `None` if the review can't be read.
    pub commit: Option<String>,
    /// cruisectl has pushed another commit by now. It may not know those of others.
    pub is_old: bool,
    /// All that was ever found, also what is settled.
    pub findings: Vec<SeenFinding>,
    /// `None` if it didn't get the description, or if nobody knows.
    pub description: Option<Described>,
    /// What it said besides that was only counted.
    pub left_out: LeftOut,
    /// A part of it, or of what became of it, can't be read any more.
    pub has_lost_parts: bool,
}

/// Its texts must not get into a log.
impl fmt::Debug for SeenReview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SeenReview")
            .field("findings", &self.findings.len())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenFinding {
    pub finding: AiFinding,
    /// The words of the criterion that isn't met because of it, as far as they are known.
    pub criterion: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastStep {
    pub id: Uuid,
    pub step: Step,
    pub began: Timestamp,
    /// `None` if it was no agent that had to settle something.
    pub tried: Option<Tried>,
    /// `None` as long as nobody knows of an end.
    pub end: Option<PastEnd>,
}

/// What became of a note of the user.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenNote {
    /// Such as `src/pay.rs:3`.
    pub place: String,
    pub text: String,
    pub end: NoteEnd,
}

/// The texts are what the agent says, and `None` if it says nothing.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoteEnd {
    /// The agent hasn't come to its end with it yet.
    Open,
    /// The agent did nothing about it, and the user has to decide.
    Refused(Option<String>),
    /// The same, and the user has left it.
    Left(Option<String>),
    /// Only a claim of the agent.
    Changed {
        words: Option<String>,
        /// The short name of the commit. `None` if there is none yet.
        commit: Option<String>,
    },
    /// Nobody did anything about it, and nobody will.
    Dropped,
}

/// Without the words of the user and of the agent.
impl fmt::Debug for SeenNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SeenNote").finish_non_exhaustive()
    }
}

impl fmt::Debug for NoteEnd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Open => "Open",
            Self::Refused(_) => "Refused",
            Self::Left(_) => "Left",
            Self::Changed { .. } => "Changed",
            Self::Dropped => "Dropped",
        })
    }
}

/// What an agent had to settle in a step, and what it says about that.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tried {
    /// Each in a few words of ours.
    pub about: Vec<String>,
    /// How many of the comments and findings among them it calls fixed. Only a claim, like the
    /// next one. Nobody asks it about the checks.
    pub fixed: usize,
    pub rejected: usize,
}

/// It can have words of the user.
impl fmt::Debug for Tried {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tried")
            .field("about", &self.about.len())
            .field("fixed", &self.fixed)
            .field("rejected", &self.rejected)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastEnd {
    pub at: Timestamp,
    pub how: HowEnded,
    /// `None` if nobody knows.
    pub spent: Option<Spent>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HowEnded {
    Done,
    /// It did what it should and found something that is in the way, or that the user should
    /// know.
    Found(String),
    Failed(String),
    /// The work was over before anybody could tell.
    Unknown,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenPlan {
    pub text: String,
    pub at: Timestamp,
    /// The story has changed since.
    pub is_old: bool,
}

/// Stands in [`SeenTests::blocked`] if a program may have missed one, as a short sentence
/// without a full stop. Nobody knows for sure: without IPv6, a server at `::1` fails with the
/// same words.
pub const CLOSED_SOCKETS: &str = "If it was about a Unix socket: the sandbox has none here, see \
    \"Unix sockets\" in the docs of cruisectl";

/// The same for a server at `localhost`, which the sandbox of macOS can't tell from others.
pub const CLOSED_LOCALHOST: &str = "If it was about a server on localhost: the sandbox of macOS \
    closes it, see \"Servers on your Mac\" in the docs of cruisectl";

/// The last run of our own tests, or of a setup.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenTests {
    /// `None` if the settings name no command, so nobody has tested anything.
    pub command: Option<String>,
    /// It was the setup, and the tests didn't run after it.
    pub is_setup: bool,
    pub how: TestsEnd,
    /// The end of what they wrote.
    pub output: String,
    /// The row of `output` where they begin to say what failed, from 0. `None` if they failed
    /// without a clear word, or if they passed.
    pub failed_at: Option<usize>,
    /// What the sandbox kept from them.
    pub blocked: Vec<String>,
    /// Nothing limited their memory.
    pub is_memory_open: bool,
    pub at: Timestamp,
}

/// What they wrote must not get into a log.
impl fmt::Debug for SeenTests {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SeenTests")
            .field("how", &self.how)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestsEnd {
    NotRun,
    Passed,
    Code(i32),
    Signal,
    TimeUp,
    /// It says nothing about the code.
    OutOfMemory(OutOfMemory),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_log_has_what_a_run_wrote() {
        let run = SeenTests {
            command: Some("npm ci # a secret".into()),
            is_setup: true,
            how: TestsEnd::Code(1),
            output: "a secret".into(),
            failed_at: None,
            blocked: vec!["a secret".into()],
            is_memory_open: false,
            at: Timestamp::UNIX_EPOCH,
        };
        let text = format!("{run:?}");
        assert!(
            text.contains("Code(1)") && !text.contains("secret"),
            "{text}"
        );
    }
}
