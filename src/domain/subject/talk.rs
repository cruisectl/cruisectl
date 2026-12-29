//! What was said about a pull request.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::clean::clean;
use crate::domain::{
    AiRemark, Answered, FilePlace, Person, RemarkHead, RemarkId, RemarkKind, Row, ThreadHead,
    settles,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Talk {
    /// Oldest first.
    pub threads: Vec<Thread>,
    /// Whether the user began a review on GitHub and didn't send it. Until then,
    /// GitHub refuses other reviews and replies.
    pub has_pending_review: bool,
    /// Whether there is more than we read.
    pub is_cut: bool,
    /// Whether that is because GitHub refused it, not because it is too much.
    pub is_refused: bool,
    /// Why an agent has rejected these remarks, as others may read it. Without an entry, the
    /// reason stays with the user.
    #[serde(default)]
    pub for_others: Vec<(RemarkId, String)>,
}

impl Talk {
    /// Says which remarks still wait. What a colleague said waits for the author of the
    /// pull request until that one has said something later, or until the colleague
    /// has approved: `approvals` has who did so, and when.
    #[must_use]
    pub fn with_open(self, author: &Person, approvals: &[(Person, Timestamp)]) -> Self {
        let is_by_author = |remark: &Remark| remark.author.id == author.id;
        let is_answered = |thread: &Thread, remark: &Remark| {
            let is_later = |other: &Remark| is_by_author(other) && other.at > remark.shown_at();
            if thread.kind == ThreadKind::Lines {
                return thread.remarks.iter().any(is_later);
            }
            // Below the pull request, an answer doesn't say what it is about.
            let others = self.threads.iter().filter(|x| x.kind != ThreadKind::Lines);
            let has_approved =
                |(who, at): &(Person, Timestamp)| who.id == remark.author.id && *at >= remark.at;
            let mut others = others.flat_map(|thread| &thread.remarks);
            others.any(is_later) || approvals.iter().any(has_approved)
        };
        let is_open = |thread: &Thread, remark: &Remark| {
            let is_done = !remark.from_ai && (is_by_author(remark) || is_answered(thread, remark));
            !remark.is_settled() && !is_done
        };
        let with_open = |thread: &Thread| {
            let remarks = thread.remarks.iter().map(|remark| Remark {
                open: is_open(thread, remark),
                ..remark.clone()
            });
            Thread {
                remarks: remarks.collect(),
                ..thread.clone()
            }
        };
        Self {
            threads: self.threads.iter().map(with_open).collect(),
            ..self
        }
    }

    /// The same without the texts.
    pub fn heads(&self) -> Vec<RemarkHead> {
        let of_thread = |thread: &Thread| -> Vec<RemarkHead> {
            let head = |remark: &Remark| RemarkHead {
                id: remark.id.clone(),
                author: remark.author.clone(),
                from_ai: remark.from_ai,
                is_bot: remark.is_bot,
                kind: remark.kind,
                at: remark.at,
                sent: remark.sent,
                place: thread.place.clone(),
                open: remark.open,
                edited: remark.edited,
                edited_by: remark.edited_by.clone(),
                thread: (thread.kind == ThreadKind::Lines).then(|| ThreadHead {
                    id: thread.id.clone(),
                    is_resolved: thread.is_resolved,
                    unread: thread.unread,
                }),
            };
            thread.remarks.iter().map(head).collect()
        };
        self.threads.iter().flat_map(of_thread).collect()
    }

    /// What matters for "clean".
    pub fn ai_remarks(&self) -> Vec<AiRemark> {
        let remarks = self.threads.iter().flat_map(|thread| &thread.remarks);
        let of_ai = remarks.filter(|remark| remark.from_ai);
        let of_ai = of_ai.map(|remark| AiRemark {
            id: remark.id.clone(),
            kind: remark.kind,
            answer: remark.answer.clone(),
        });
        of_ai.collect()
    }
}

/// GitHub's ID of a thread. A comment that can't be answered in a thread has its
/// own ID here.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ThreadId(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub id: ThreadId,
    pub kind: ThreadKind,
    /// If it is outdated, the place that it had once.
    pub place: Option<FilePlace>,
    /// The end of the changes that it was about, as they were then.
    pub lines: Vec<Row>,
    /// The first and the last one of `lines` that it is about, by their numbers after
    /// the change. `None` if that is unknown, or if it is about removed lines or the
    /// whole file.
    pub about: Option<(u32, u32)>,
    pub is_resolved: bool,
    /// Whether the lines have changed since.
    pub is_outdated: bool,
    pub can: ThreadRights,
    /// Never empty, oldest first. A reply goes to the first one.
    pub remarks: Vec<Remark>,
    /// How many remarks there are that nobody has read, since it is too long. They are the
    /// newest ones.
    #[serde(default)]
    pub unread: usize,
}

/// What the login may do there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadRights {
    pub reply: bool,
    pub resolve: bool,
    /// Once it is resolved.
    pub reopen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThreadKind {
    Lines,
    /// A comment below the pull request.
    Conversation,
    /// The text of a review.
    Review,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "separate facts, and any of them go together"
)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remark {
    pub id: RemarkId,
    pub author: Person,
    pub from_ai: bool,
    /// Whether GitHub calls its author a bot. A person can have the name of one, and an older
    /// copy doesn't tell.
    #[serde(default)]
    pub is_bot: bool,
    pub kind: RemarkKind,
    /// When it was written.
    pub at: Timestamp,
    /// See [`RemarkHead::sent`].
    #[serde(skip)]
    pub sent: Option<Timestamp>,
    /// When its text was changed the last time, `None` if it never was.
    pub edited: Option<Timestamp>,
    /// Who has changed its text the last time, if that wasn't its author. Whoever may change
    /// the repo can do that. GitHub calls somebody `ghost` whom it doesn't name, and an older
    /// copy doesn't tell. Only the name of a bot ends with `[bot]`.
    #[serde(default)]
    pub edited_by: Option<Person>,
    /// As it was written, in Markdown, without hidden characters.
    pub text: String,
    /// The same with a name such as `<U+202E>` for each hidden character that can mislead, if
    /// there is any. In code, all of them have one. Only for the screen: neither an AI nor an
    /// answer on GitHub gets the names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named: Option<String>,
    /// Whether the text goes on.
    pub is_cut: bool,
    /// What the user said about it here, or that the thread is resolved.
    pub answer: Option<Answered>,
    /// Whether that answer is from an agent, and not from the user.
    #[serde(default)]
    pub by_agent: bool,
    /// Whether it still waits for somebody to do or say something.
    pub open: bool,
}

/// A remark with the text that the user saw. Changed since, it is one that nobody has
/// read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenRemark {
    pub id: RemarkId,
    /// See [`Remark::edited`].
    pub edited: Option<Timestamp>,
}

impl Remark {
    /// When others could see it for the first time, as far as anybody knows.
    pub fn shown_at(&self) -> Timestamp {
        self.sent.unwrap_or(self.at)
    }

    /// For a user who judges it, so that it can't read differently from what it is.
    pub fn to_judge(&self) -> &str {
        self.named.as_ref().unwrap_or(&self.text)
    }
}

impl Thread {
    /// What people have written below this remark, the oldest first.
    pub fn answers_of_people(&self, remark: &RemarkId) -> impl Iterator<Item = &Remark> {
        let below = self.remarks.iter().skip_while(move |one| one.id != *remark);
        below.skip(1).filter(|one| !one.from_ai)
    }

    /// Whether a colleague waits for the author of the pull request here. It has to come from
    /// [`Talk::with_open`].
    pub fn waits_for_author(&self) -> bool {
        self.remarks.iter().any(Remark::waits_for_author)
    }
}

impl Remark {
    /// Whether there is anything to read in it.
    pub fn has_words(&self) -> bool {
        !clean(&self.text).trim().is_empty()
    }

    /// Whether a person waits for an answer of the author to it. See [`Talk::with_open`].
    pub fn waits_for_author(&self) -> bool {
        self.open && !self.from_ai && !self.is_bot && self.has_words()
    }

    pub fn as_seen(&self) -> SeenRemark {
        SeenRemark {
            id: self.id.clone(),
            edited: self.edited,
        }
    }

    /// Whether nothing is left to do about it. An answer alone may not be enough.
    pub fn is_settled(&self) -> bool {
        self.answer.as_ref().is_some_and(|answer| {
            let is_seen = !self.from_ai && *answer == Answered::Seen;
            is_seen || settles(self.kind, answer)
        })
    }
}
