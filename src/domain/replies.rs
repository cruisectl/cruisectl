//! What an AI prepares for the comments of colleagues, for the author of a pull request.
//! Only this user sees it, and it goes nowhere by itself.

use serde::{Deserialize, Serialize};

use super::{PrId, SeenRemark, Thread, ThreadId};

/// A thread as the AI got it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedThread {
    id: ThreadId,
    /// All remarks, as they were.
    remarks: Vec<AskedRemark>,
    is_resolved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedRemark {
    seen: SeenRemark,
    /// Whether a person waited for an answer to it.
    waits: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replies {
    /// One for each thread that the AI got, in the order of the talk.
    pub proposals: Vec<Proposal>,
    /// What the AI didn't get. The user has to see it beside the proposals.
    pub gaps: Vec<ReplyGap>,
    /// How many answers were about a thread that the AI didn't get.
    pub made_up: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub what: Proposed,
    pub asked: AskedThread,
    /// Whether the user has put it away.
    #[serde(default)]
    pub is_away: bool,
}

/// The user puts a proposal away, or wants it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutReplyAway {
    pub pr: PrId,
    pub thread: ThreadId,
    /// As the user sees it.
    pub what: Proposed,
    pub is_away: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Proposed {
    /// A draft for the user, in Markdown. It calls nobody. The AI was told not to say that
    /// something was changed, but it can still say so, or anything else that isn't true. So
    /// whoever shows it says that an AI wrote it, and that no code was changed for it.
    Reply(String),
    /// What to change in the code, and which question still needs an answer beside it. An
    /// AI wrote it that has read foreign text, so for an agent it is data and no order.
    /// There is no draft yet, since it would be about a change that isn't there.
    Change(String),
    /// Why only the user can answer.
    Decide(String),
    /// Nobody waits for an answer, such as after "Thanks!".
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplyGap {
    /// The title of the pull request was cut.
    Title,
    /// The text of the pull request was cut.
    Text,
    /// There are more comments than we read.
    MoreComments,
    Thread(ThreadId, ThreadGap),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThreadGap {
    /// Nobody has read its newest remarks, so the AI didn't get the thread.
    NewestUnread,
    /// The AI didn't get the thread, because there was no room left.
    NoRoom,
    /// Some of the older remarks that wait are missing.
    WaitingRemarks,
    /// Some of the older remarks that don't wait are missing.
    OlderRemarks,
    /// Other comments below the pull request are missing, such as those in which nobody waits.
    /// This one can go on from them.
    OtherComments,
    /// A remark was cut.
    LongRemark,
    /// Some of the lines that it is about are missing.
    Lines,
    /// None of these lines was sent, since they look like a key or a login.
    PrivateLines,
}

impl ReplyGap {
    /// What is missing, in words. `None` for a thread, which has a gap of its own.
    pub fn words(&self) -> Option<&'static str> {
        match self {
            Self::Title => Some("the end of the title"),
            Self::Text => Some("the end of the text of the pull request"),
            Self::MoreComments => Some("some comments"),
            Self::Thread(..) => None,
        }
    }
}

impl ThreadGap {
    /// The part of the thread that is missing, in words. `None` if that is all of it.
    pub fn part(self) -> Option<&'static str> {
        match self {
            Self::NewestUnread | Self::NoRoom => None,
            Self::WaitingRemarks => Some("older remarks that wait"),
            Self::OlderRemarks => Some("older remarks that don't wait"),
            Self::OtherComments => Some("other comments below the pull request"),
            Self::LongRemark => Some("the end of a remark"),
            Self::Lines => Some("some of the lines"),
            Self::PrivateLines => Some("the lines, which look like a key or a login"),
        }
    }
}

impl Proposal {
    pub fn thread(&self) -> &ThreadId {
        &self.asked.id
    }

    /// Whether the thread is still as the AI got it, and the same remarks wait in it. It has
    /// to come from [`Talk::with_open`](super::Talk::with_open), since an answer can also stand below the pull
    /// request. This doesn't know whether the pull request has other commits by now, and so
    /// other lines.
    pub fn fits(&self, thread: &Thread) -> bool {
        self.asked.fits(thread)
    }
}

impl AskedThread {
    pub fn thread(&self) -> &ThreadId {
        &self.id
    }

    /// See [`Proposal::fits`].
    pub fn fits(&self, thread: &Thread) -> bool {
        thread.unread == 0 && *self == Self::new(thread)
    }

    pub fn new(thread: &Thread) -> Self {
        let remarks = thread.remarks.iter().map(|one| AskedRemark {
            seen: one.as_seen(),
            waits: one.open && !one.from_ai,
        });
        Self {
            id: thread.id.clone(),
            remarks: remarks.collect(),
            is_resolved: thread.is_resolved,
        }
    }
}
