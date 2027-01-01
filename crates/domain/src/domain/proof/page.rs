//! The proofs of a work as somebody sees them who looks at it. They are only read then,
//! and never part of a snapshot.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::{CriterionId, ProofState, SeenCheck, Target};
use crate::domain::Sha;

/// All of its texts are safe to show.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofPage {
    /// One for each criterion that the story has now, in its order. `None` if nobody knows
    /// which ones it has.
    pub criteria: Option<Vec<SeenProof>>,
    /// The newest commit, which the proofs have to be about.
    pub commit: Option<Sha>,
    /// What is missing here, in whole sentences. Without this, it would look as if there
    /// had been nothing.
    pub unread: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenProof {
    pub criterion: CriterionId,
    /// The criterion itself.
    pub text: String,
    pub target: Option<Target>,
    pub state: ProofState,
    /// How the reviewer explains its answer.
    pub words: Option<String>,
    /// Why nobody can tell more, in whole sentences.
    pub doubt: Option<String>,
    pub disputes: Vec<SeenDispute>,
    /// What was planned before the build. `None` if nobody was asked for checks, and also if
    /// nobody can read them, which the page says then.
    pub check: Option<SeenCheck>,
    /// `None` if there is nothing to look at.
    pub opens: Option<Opens>,
}

/// Something that a reviewer had against a criterion.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenDispute {
    pub words: String,
    /// Whether nobody has to do anything about it any more.
    pub is_settled: bool,
    /// Who settled it, or how far they are, in whole sentences.
    pub how: String,
    /// The reason of whoever rejected it, in their words.
    pub reason: Option<String>,
}

/// What to look at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Opens {
    /// The file with the test or the change, as the reviewed commit has it.
    File,
    /// The log of the job.
    Log {
        repo: String,
        run: u64,
        job: u64,
        /// Its page on GitHub.
        url: Option<String>,
    },
}

/// A file of a reviewed commit. Its texts are safe to show, with spaces for tabs.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofFile {
    pub path: String,
    pub commit: Sha,
    /// The line with the proof, by its number in the file. `None` if nobody knows it.
    pub line: Option<u32>,
    /// How many lines come before these.
    pub before: u32,
    pub lines: Vec<String>,
    /// How many come after them.
    pub after: u32,
}

impl SeenProof {
    pub fn holds(&self) -> bool {
        self.state.holds()
    }

    pub fn is_disputed(&self) -> bool {
        self.disputes.iter().any(|dispute| !dispute.is_settled)
    }

    /// Whether the user has to look even if the proof holds.
    pub fn needs_look(&self) -> bool {
        self.is_disputed() || self.check.as_ref().is_some_and(SeenCheck::needs_look)
    }

    /// What needs a look comes first: what isn't met or failed, then what has no proof, then what
    /// somebody still disputes or what isn't as planned.
    pub fn rank(&self) -> u8 {
        match self.state.rank() {
            2 if !self.needs_look() => 3,
            rank => rank,
        }
    }
}

/// Its texts must not get into a log.
impl fmt::Debug for SeenProof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SeenProof")
            .field("criterion", &self.criterion)
            .field("target", &self.target)
            .field("state", &self.state)
            .field("disputes", &self.disputes)
            .field("check", &self.check)
            .field("opens", &self.opens)
            .finish_non_exhaustive()
    }
}

/// Leaves out the words, because they come from agents.
impl fmt::Debug for SeenDispute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SeenDispute")
            .field("is_settled", &self.is_settled)
            .finish_non_exhaustive()
    }
}

/// Leaves out the path and the lines, because they come from an agent.
impl fmt::Debug for ProofFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProofFile")
            .field("commit", &self.commit)
            .field("line", &self.line)
            .field("lines", &self.lines.len())
            .finish_non_exhaustive()
    }
}
