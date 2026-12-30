//! Stories that an AI program writes for the user.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::replies::PutReplyAway;
use super::report::PageToTell;
use super::rule::RuleSuggestion;
use super::{PrId, ProposedPart, PutAway, Sha, SplitChange, StoryKey};

/// The most stories that one request may make.
pub const MOST_AI_STORIES: usize = 5;
/// The most stories that can be checked at once. More would be a whole backlog, which
/// nobody wants to pay for by accident.
pub const MOST_CHECKS: usize = 50;
/// In characters.
pub const LONGEST_NOTE: usize = 4_000;

/// Which program gets the texts, and where it sends them. The user agrees to
/// exactly this: with another address, it's another one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiTarget {
    /// What the program is called in a terminal, such as `claude`.
    pub program: String,
    /// The service behind it, for a program that has no usual one.
    pub provider: Option<String>,
    /// Services that the user's own settings name, with their addresses.
    pub services: Vec<String>,
    /// The hashes of the texts that seem to show a secret. A yes is only about these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<String>,
}

/// What a story should be about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiNote {
    /// The ID of its draft. The window chooses it, so that the same note never
    /// becomes two drafts, however often it is sent.
    pub id: Uuid,
    pub text: String,
    /// The epic that the user chose for it.
    pub epic: Option<StoryKey>,
}

/// What the UI wants from an AI program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AiRequest {
    /// Saves a draft for each note, writes the stories and creates them, or leaves
    /// them as drafts, as the settings say. `is_other_way` does the other one of
    /// the two.
    Write {
        notes: Vec<AiNote>,
        is_other_way: bool,
        /// What the user has just said yes to. Only drafts that wait for this
        /// answer are written then.
        agreed: Option<AiTarget>,
    },
    /// Looks for stories that are missing, in this epic or in the whole backlog.
    Suggest {
        /// For [`AiRequest::Stop`].
        id: Uuid,
        epic: Option<StoryKey>,
        agreed: Option<AiTarget>,
    },
    /// Finds out whether an agent can start on this story. Only a text that nobody has
    /// checked yet goes to an AI.
    Check {
        /// For [`AiRequest::Stop`].
        id: Uuid,
        story: StoryKey,
        agreed: Option<AiTarget>,
    },
    /// Reads several stories and tells how many checks they would take.
    CountChecks {
        /// For [`AiRequest::Stop`].
        id: Uuid,
        of: ManyStories,
    },
    /// Checks them one after the other. The user has agreed that each may cost a check.
    CheckMany {
        /// For [`AiRequest::Stop`].
        id: Uuid,
        stories: Vec<StoryKey>,
        agreed: AiTarget,
    },
    /// Ends every check that the user has asked for, also in another window.
    StopChecks,
    /// Rewrites this story. The change waits on this computer until the user has seen it
    /// and says yes.
    Improve {
        /// For [`AiRequest::Stop`].
        id: Uuid,
        story: StoryKey,
        /// What should be different. Without it, the story should only become clearer.
        note: Option<String>,
        agreed: Option<AiTarget>,
    },
    /// Tells a reviewer what to look at in a pull request. The answer is only for this user,
    /// see [`Subject::Hints`](super::Subject::Hints).
    Hints {
        /// For [`AiRequest::Stop`].
        id: Uuid,
        pr: PrId,
        /// The commit that the user sees. Nothing is sent about another one.
        head: Sha,
        agreed: Option<AiTarget>,
    },
    /// Prepares an answer to each comment of a colleague that waits in a pull request of the
    /// user. The answers are only for them, see
    /// [`Subject::Replies`](super::Subject::Replies).
    Replies {
        /// For [`AiRequest::Stop`].
        id: Uuid,
        pr: PrId,
        agreed: Option<AiTarget>,
    },
    /// Proposes how the changes of a pull request could become several ones. Only the user sees
    /// it, see [`Subject::Split`](super::Subject::Split).
    Split {
        /// For [`AiRequest::Stop`].
        id: Uuid,
        pr: PrId,
        /// The commit that the user sees. With another one, nothing is sent.
        head: Sha,
        agreed: Option<AiTarget>,
        /// The parts that the user has changed and gives up for a new proposal. If they have
        /// changed others, those stay.
        gives_up: Option<Vec<ProposedPart>>,
    },
    /// Turns a page of the report into sentences. It has all that the program gets.
    Report {
        /// For [`AiRequest::Stop`].
        id: Uuid,
        page: Box<PageToTell>,
        agreed: Option<AiTarget>,
    },
    /// Says in plain words what these finished stories have made better, for the slides of a
    /// demo. The engine reads the stories anew.
    Slides {
        /// For [`AiRequest::Stop`].
        id: Uuid,
        /// That of the sprint.
        goal: Option<String>,
        stories: Vec<StoryKey>,
        agreed: Option<AiTarget>,
    },
    /// Puts a hint of [`AiRequest::Hints`] away, or brings it back. No AI hears of it.
    PutAway(Box<PutAway>),
    /// Looks for rules that would make comments of reviews in this repo unnecessary. The
    /// answer is only for this user, see [`Subject::Rules`](super::Subject::Rules).
    Rules {
        /// For [`AiRequest::Stop`].
        id: Uuid,
        repo: String,
        agreed: Option<AiTarget>,
    },
    /// Never suggests this for the repo again. The newest answer has to have it.
    DeclineRule {
        repo: String,
        rule: Box<RuleSuggestion>,
    },
    /// Takes back [`AiRequest::DeclineRule`].
    TakeBackRule {
        repo: String,
        rule: Box<RuleSuggestion>,
    },
    /// The same for an answer of [`AiRequest::Replies`].
    PutReplyAway(Box<PutReplyAway>),
    /// Keeps the parts of a proposed split as the user has changed them. No AI hears of it.
    ChangeSplit(Box<SplitChange>),
    /// Never suggests this title again.
    Reject { title: String },
    /// Takes back [`AiRequest::Reject`].
    Restore { title: String },
    /// Stops the AI that writes this draft, or that looks for stories, checks one,
    /// improves one, looks at a pull request or a repo, tells a report or writes slides under
    /// this ID. The note stays.
    Stop { id: Uuid },
    /// Deletes a story that was made from this draft, if nobody changed it.
    TakeBack { id: Uuid, confirmed: bool },
}

/// Those of them that nobody has started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ManyStories {
    Selected(Vec<StoryKey>),
    /// By its ID.
    Sprint(u64),
}

/// How far the checks of several stories are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecksUnderWay {
    pub done: usize,
    pub all: usize,
}

/// What an AI suggests, the most useful first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiIdeas {
    /// Where the stories belong if the user wants them.
    pub epic: Option<StoryKey>,
    pub ideas: Vec<AiIdea>,
    /// Whether a picked one goes to Jira as soon as it is written.
    pub creates: bool,
    /// What the user has to know about the comparison with other stories.
    pub remark: Option<String>,
}

/// A story that the backlog may lack. All texts are single lines by the AI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiIdea {
    pub title: String,
    pub benefit: String,
    /// What is missing today.
    pub gap: String,
    /// The closest story, by the word of the AI. It exists.
    pub nearest: Option<StoryKey>,
    /// A story with nearly the same title, which cruisectl has found.
    pub similar: Option<String>,
    /// What only the team can answer.
    pub questions: Vec<String>,
}

/// A story that an AI wrote and that Jira has now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiStory {
    /// That of its draft, for [`AiRequest::TakeBack`].
    pub id: Uuid,
    pub key: StoryKey,
}

/// What became of a request to write.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiResult {
    pub made: Vec<AiStory>,
    /// For the user.
    pub text: String,
    /// Whether everything went as asked.
    pub is_ok: bool,
    /// The notes that are no drafts, so only the window has them.
    pub unsaved: Vec<Uuid>,
}
