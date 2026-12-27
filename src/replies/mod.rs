//! Prepares an answer to each comment of a colleague that waits for the author of a pull
//! request: a draft reply, or what to change. Nothing here saves, sends or reads a clock.
//!
//! 1. Read what was said right before, and give it to [`replies_question`]. Without a
//!    question, no comment waits that an AI could answer. Give its job to
//!    [`ai::run`](crate::ai::run).
//! 2. Give a checked answer to [`read_replies`], with the [`Asked`] of the same question.
//! 3. Before a proposal is used, ask [`Proposal::fits`]. Somebody may have written since.
//!
//! The AI gets only what is on GitHub already, so a draft can't tell anything else.

mod answer;
mod job;
mod material;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

use crate::ai::Job;
use crate::domain::{Person, SeenRemark, Talk, Thread, ThreadId};

pub use answer::{BadReplies, read_replies};
pub use job::replies_question;

/// What an AI gets to answer the comments.
#[derive(Clone, Copy, Debug)]
pub struct ToAnswer<'a> {
    pub title: &'a str,
    pub text: &'a str,
    /// Who opened the pull request, and answers.
    pub author: &'a Person,
    /// With [`Talk::with_open`], since only a comment that still waits gets an answer.
    pub talk: &'a Talk,
}

pub struct Question {
    pub job: Job,
    pub asked: Asked,
}

/// What an answer is about. The talk goes on while the AI thinks, so nothing of this can be
/// found out later.
#[derive(Clone, Debug)]
pub struct Asked {
    /// The AI calls the first one 1.
    threads: Vec<AskedThread>,
    gaps: Vec<ReplyGap>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct AskedThread {
    id: ThreadId,
    /// All remarks, as they were.
    remarks: Vec<AskedRemark>,
    is_resolved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct AskedRemark {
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
    asked: AskedThread,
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
    /// Other comments below the pull request are missing, since nobody waits there. This one
    /// can go on from them.
    OtherComments,
    /// A remark was cut.
    LongRemark,
    /// Some of the lines that it is about are missing.
    Lines,
    /// None of these lines was sent, since they look like a key or a login.
    PrivateLines,
}

impl Proposal {
    pub fn thread(&self) -> &ThreadId {
        &self.asked.id
    }

    /// Whether the thread is still as the AI got it, and the same remarks wait in it. It has
    /// to come from [`Talk::with_open`], since an answer can also stand below the pull
    /// request. This doesn't know whether the pull request has other commits by now, and so
    /// other lines.
    pub fn fits(&self, thread: &Thread) -> bool {
        thread.unread == 0 && self.asked == AskedThread::new(thread)
    }
}

impl AskedThread {
    fn new(thread: &Thread) -> Self {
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
