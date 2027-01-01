//! Pull requests and their reviews.

use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::copilot_review::can_hide_approvals;
use super::{
    Check, Cleanliness, FilePlace, Flaw, Gap, MergeBlock, MergeState, Person, PrIssues, RemarkId,
    RemarkKind, Repeat, ResolvedThread, Sha, StoryKey, ThreadId,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PrId {
    /// With its owner, such as `shop/pay`.
    pub repo: String,
    pub number: u32,
}

impl fmt::Display for PrId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}#{}", self.repo, self.number)
    }
}

impl PrId {
    /// From the way it is written here, such as `shop/pay#7`.
    pub fn read(text: &str) -> Option<Self> {
        let (repo, number) = text.rsplit_once('#')?;
        Some(Self {
            repo: repo.into(),
            number: number.parse().ok()?,
        })
    }
}

/// What the lists and marks need. The changes and the texts of the remarks can
/// be long, so they are a [`Subject`](super::Subject) of their own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pr {
    pub id: PrId,
    /// Its page on GitHub.
    pub url: String,
    /// The engine decides which one it is.
    pub story: Option<StoryKey>,
    /// Why it belongs to `story`.
    pub link: Link,
    /// Other stories that it names.
    pub also: Vec<StoryKey>,
    /// Only the engine needs them, and it takes them out before it shows the pull request.
    #[serde(default, skip_serializing_if = "PrIssues::is_unasked")]
    pub issues: PrIssues,
    pub title: String,
    pub branch: String,
    /// The newest commit. All that is said about checks and merging is about
    /// this one.
    pub head: Sha,
    /// The branch that it goes into.
    pub base: String,
    pub author: Person,
    pub draft: bool,
    pub state: PrState,
    pub reviewers: Vec<Review>,
    /// Older attempts may be among them; see [`newest`](super::newest).
    pub checks: Vec<Check>,
    pub clean: Cleanliness,
    /// Whether GitHub would merge it, which says nothing about `clean`.
    pub merge: MergeState,
    /// `None` if nobody has read them.
    pub remarks: Option<Vec<RemarkHead>>,
    /// How many threads nobody has resolved. This is known before `remarks`, and
    /// `None` if not even that was read.
    pub open_threads: Option<u32>,
    /// The threads that are resolved on GitHub, as far as they were read.
    #[serde(default)]
    pub resolved: Vec<ResolvedThread>,
    /// Which remarks of an AI say what it has said before. Only the engine needs them, and
    /// it takes them out before it shows the pull request.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repeats: Vec<Repeat>,
    /// Whether GitHub named a conflict of this commit before it began to look again, as it
    /// does after each push to the branch that it goes into.
    #[serde(default)]
    pub had_conflict: bool,
    pub updated: Timestamp,
}

impl Pr {
    pub fn is_open(&self) -> bool {
        self.state == PrState::Open
    }

    pub fn is_merged(&self) -> bool {
        matches!(self.state, PrState::Merged(_))
    }

    /// Whether all was read that says whether it is clean.
    pub fn is_read_whole(&self) -> bool {
        self.remarks.is_some() && self.clean.is_read_whole()
    }

    /// Whether it can't go into its target as it is. The checks and GitHub's word on
    /// merging can be read at different times, and one of them is enough.
    pub fn has_conflict(&self) -> bool {
        let is_blocked = matches!(&self.merge, MergeState::Blocked { by, .. } if by.contains(&MergeBlock::Conflict));
        let is_remembered = self.had_conflict && self.awaits_word_on_conflicts();
        is_blocked || is_remembered || self.clean.flaws().contains(&Flaw::Conflict)
    }

    /// The same with a conflict that `old` had, for as long as GitHub looks again. Only a
    /// push to one of the two branches can end it, and one to its own is a new commit.
    #[must_use]
    pub fn remembering_conflict(self, old: Option<&Self>) -> Self {
        let is_same = |old: &Self| old.head == self.head && old.base == self.base;
        let had_conflict = old.is_some_and(|old| is_same(old) && old.has_conflict());
        Self {
            had_conflict: had_conflict && self.is_open(),
            ..self
        }
    }

    fn awaits_word_on_conflicts(&self) -> bool {
        self.clean.gaps().contains(&Gap::MergeStatePending)
    }

    /// Whether an AI has approved it and no person has. Then nobody has looked at it who can
    /// answer for it. It isn't said if there can be a person among those that nobody has read.
    pub fn has_only_ai_approvals(&self) -> bool {
        if self.clean.gaps().iter().any(can_hide_approvals) {
            return false;
        }
        let given = self.reviewers.iter();
        let mut given = given.filter(|review| review.verdict == Verdict::Approved);
        given.next().is_some_and(|first| first.ai.is_some()) && given.all(|it| it.ai.is_some())
    }

    /// How many threads are open that nobody has read, so that it is unknown who
    /// waits there. `None` if there are none, or if that is unknown too.
    pub fn unread_threads(&self) -> Option<u32> {
        let unread = self.open_threads.filter(|_| self.remarks.is_none());
        unread.filter(|count| *count > 0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrState {
    Open,
    Merged(Timestamp),
    /// Without a merge.
    Closed(Timestamp),
}

impl PrState {
    /// When it was merged or closed.
    pub fn ended(self) -> Option<Timestamp> {
        match self {
            Self::Open => None,
            Self::Merged(at) | Self::Closed(at) => Some(at),
        }
    }
}

/// Why a pull request belongs to its story, the surest reason first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Link {
    /// The user said so, also if it is that there is no story.
    Manual,
    /// An agent has opened it for this story, and it doesn't name the story itself.
    Own,
    /// GitHub says that it closes this issue.
    Closes,
    Branch,
    Title,
    /// The number of the issue is in its branch, where it can also mean something else.
    Number,
    /// Only the text names the story.
    Guess,
    /// It names no story, but GitHub didn't tell all issues that it closes.
    Unread,
    None,
}

impl Link {
    /// Whether nobody has to look before something is done with the story.
    pub fn is_sure(self) -> bool {
        matches!(
            self,
            Self::Manual | Self::Own | Self::Closes | Self::Branch | Self::Title
        )
    }
}

/// A comment, a remark about a line or the text of a review, without its text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemarkHead {
    pub id: RemarkId,
    pub author: Person,
    pub from_ai: bool,
    /// Whether GitHub calls its author a bot. A person can have the name of one, and an older
    /// copy doesn't tell.
    #[serde(default)]
    pub is_bot: bool,
    pub kind: RemarkKind,
    /// When it was written, which can be long before others could see it.
    pub at: Timestamp,
    /// When others could see it for the first time. `None` if nobody knows. Only whoever
    /// reads GitHub needs it, so it is neither saved nor sent.
    #[serde(skip)]
    pub sent: Option<Timestamp>,
    /// `None` if it is about the whole pull request.
    pub place: Option<FilePlace>,
    /// Whether it still waits for an answer.
    pub open: bool,
    /// When its text was changed the last time, `None` if it never was.
    #[serde(default)]
    pub edited: Option<Timestamp>,
    /// See [`Remark::edited_by`](super::Remark::edited_by).
    #[serde(default)]
    pub edited_by: Option<Person>,
    /// Only of a remark about lines.
    #[serde(default)]
    pub thread: Option<ThreadHead>,
}

impl RemarkHead {
    /// When others could see it for the first time, as far as anybody knows.
    pub fn shown_at(&self) -> Timestamp {
        self.sent.unwrap_or(self.at)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadHead {
    pub id: ThreadId,
    pub is_resolved: bool,
    /// See [`Thread::unread`](super::Thread::unread).
    #[serde(default)]
    pub unread: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    pub person: Person,
    /// Whether `person` is a team, of which anybody can answer.
    pub is_team: bool,
    pub verdict: Verdict,
    /// When the review was asked for or given. `None` if GitHub didn't tell.
    pub asked: Option<Timestamp>,
    /// What was reviewed. `None` before the review, or if it is unknown.
    pub commit: Option<Sha>,
    /// Only of an AI.
    pub ai: Option<AiReview>,
}

impl Review {
    /// The name, with a mark if it is a team.
    pub fn name(&self) -> String {
        let mark = if self.is_team { " (team)" } else { "" };
        format!("{}{mark}", self.person.name)
    }
}

/// What shows whether an AI really reviewed: one that could not looks like one
/// that had nothing to say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiReview {
    /// In the words of GitHub, such as `balanced`.
    pub effort: Option<String>,
    pub first_line: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    /// Nothing was said yet.
    Waiting,
    Approved,
    ChangesRequested,
    /// Neither yes nor no.
    Commented,
    /// Somebody made the review count no more.
    Dismissed,
}
