//! Prepares an answer to each comment of a colleague that waits for the author of a pull
//! request: a draft reply, or what to change. Nothing here saves, sends or reads a clock.
//!
//! 1. Read what was said right before, and give the job from [`replies_job`] to
//!    [`ai::run`](crate::ai::run). Without a job, no comment waits that an AI could answer.
//! 2. Give a checked answer to [`read_replies`], with exactly the same pull request.
//! 3. Before a proposal is used, ask [`Proposal::fits`]. Somebody may have written since.
//!
//! The AI gets only what is on GitHub already, so a draft can't tell anything else.

mod answer;
mod job;
mod material;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

use crate::domain::{Person, Remark, SeenRemark, Talk, Thread, ThreadId};

pub use answer::{BadReplies, read_replies};
pub use job::replies_job;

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
    pub thread: ThreadId,
    pub what: Proposed,
    /// All remarks of the thread as they were.
    seen: Vec<SeenRemark>,
    was_resolved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Proposed {
    /// A draft for the user, in Markdown. It calls nobody.
    Reply(String),
    /// What to change in the code. There is no draft, since it would claim a change that
    /// isn't there.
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
    /// Some between the first remark and the newest ones are missing.
    OlderRemarks,
    /// A remark was cut.
    LongRemark,
    /// Some of the lines that it is about are missing.
    Lines,
    /// None of these lines was sent, since they look like a key or a login.
    PrivateLines,
}

impl Proposal {
    /// Whether the thread is still as the AI got it.
    pub fn fits(&self, thread: &Thread) -> bool {
        self.thread == thread.id
            && self.was_resolved == thread.is_resolved
            && thread.unread == 0
            && thread
                .remarks
                .iter()
                .map(Remark::as_seen)
                .eq(self.seen.iter().cloned())
    }
}
