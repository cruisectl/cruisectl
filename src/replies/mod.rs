//! Prepares an answer to each comment of a colleague that waits for the author of a pull
//! request: a draft reply, or what to change. If an agent makes that change, it is told here
//! what to do, and the reply is written after it. Nothing here saves, sends or reads a clock.
//!
//! 1. Read what was said right before, and give it to [`replies_question`]. [`NoQuestion`]
//!    says why there is nothing to ask. Give the job of a question to
//!    [`ai::run`](crate::ai::run).
//! 2. Give a checked answer to [`read_replies`], with the [`Asked`] of the same question.
//! 3. Before a proposal is used, ask [`Proposal::fits`](crate::domain::replies::Proposal::fits). Somebody may have written since.
//!
//! For these drafts, the AI gets only what is on GitHub already, so they can't tell anything
//! else.
//!
//! For a change:
//! 1. Give an agent the [`fix_order`] for one thread, in a folder with the files of the pull
//!    request, and its answer to [`read_fix`].
//! 2. Ask an AI the [`fixed_question`] for the reply, and give the answer to [`read_fixed`]. It
//!    gets the lines of the fix, which are only on this computer so far. So the reply can tell
//!    what is in them, and has to wait until the user has taken the fix over.

mod answer;
mod fix;
mod fixed;
mod job;
mod material;

#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod samples;
#[cfg(test)]
mod tests;

use crate::ai::Job;
use crate::domain::replies::{AskedThread, Replies, ReplyGap};
use crate::domain::{Person, Talk};

pub use answer::{BadReplies, read_replies};
pub use fix::{BadFix, FixOrder, FixSaid, ToFix, fix_order, read_fix};
pub use fixed::{
    AskedFixed, FixedQuestion, FixedReply, NoFixedQuestion, OfFix, fixed_question, read_fixed,
};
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

/// Why there is nothing to ask, so that nobody pays for nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoQuestion {
    NobodyWaits,
    /// Somebody may wait in what we couldn't read.
    Unread,
}

/// What an answer is about. The talk goes on while the AI thinks, so nothing of this can be
/// found out later.
#[derive(Clone, Debug)]
pub struct Asked {
    /// The AI calls the first one 1.
    threads: Vec<AskedThread>,
    gaps: Vec<ReplyGap>,
}

impl Asked {
    /// Lets `replies` stand for this question. It has to have the same data as the one that
    /// they answer. The AI doesn't get the IDs and times, so these can be others by now, and
    /// [`Proposal::fits`](crate::domain::replies::Proposal::fits) compares them.
    pub fn renew(&self, replies: &mut Replies) {
        for (proposal, asked) in replies.proposals.iter_mut().zip(&self.threads) {
            proposal.asked = asked.clone();
        }
        replies.gaps.clone_from(&self.gaps);
    }
}
