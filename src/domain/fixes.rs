//! Fixes that agents made for comments of colleagues, as this computer keeps them. Nobody else
//! has them, and each was paid for.

use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::replies::{AskedThread, ReplyGap};
use super::work::{SeenTests, Spent, StepEnd, Tree, WorkId};
use super::{PrId, Sha, ThreadId};

const CUT_OFF: &str = "cruisectl ended while the agent worked on it";

/// One comment, and what came of the last try to fix it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptFix {
    /// Its folder has the same ID.
    pub id: WorkId,
    pub pr: PrId,
    /// That of the pull request.
    pub branch: String,
    /// The commit that the comment was read at.
    pub head: Sha,
    pub thread: ThreadId,
    /// The ID of who was logged in to GitHub. Nobody else sees it.
    pub whose: String,
    /// The program, by its name.
    pub by: String,
    pub since: Timestamp,
    pub state: FixState,
    /// Also if there is no fix. `None` if no agent has run.
    pub spent: Option<Spent>,
    /// What the user should know about the setup, in whole sentences.
    pub to_know: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FixState {
    Making,
    Made(Box<MadeFix>),
    /// The agent says why there is none.
    Cannot(String),
    /// No file is different from the pull request.
    Unchanged,
    /// Never `Done`.
    Ended(StepEnd),
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeFix {
    pub commit: Sha,
    pub tree: Tree,
    /// The fix is only for the thread as it was then.
    pub asked: AskedThread,
    /// What the agent didn't get. The user has to see it beside the fix.
    pub gaps: Vec<ReplyGap>,
    /// `None` as long as nobody knows, also if a restart cut them off.
    pub tests: Option<SeenTests>,
}

impl KeptFix {
    /// Whether its folder has to stay.
    pub fn needs_folder(&self) -> bool {
        matches!(self.state, FixState::Making | FixState::Made(_))
    }

    /// Whether it is for this comment. Two at once would be paid twice.
    pub fn is_for(&self, pr: &PrId, thread: &ThreadId) -> bool {
        self.pr == *pr && self.thread == *thread
    }

    /// At the start of the engine no agent runs, so one that was at work has come to nothing.
    /// Returns whether that is so.
    pub fn cut_off(&mut self) -> bool {
        let was_cut_off = self.state == FixState::Making;
        if was_cut_off {
            self.state = FixState::Ended(StepEnd::Failed {
                why: CUT_OFF.into(),
                again: true,
            });
        }
        was_cut_off
    }
}

/// Without the words of the agent.
impl fmt::Debug for KeptFix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeptFix")
            .field("id", &self.id)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for FixState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Making => "Making",
            Self::Made(_) => "Made",
            Self::Cannot(_) => "Cannot",
            Self::Unchanged => "Unchanged",
            Self::Ended(_) => "Ended",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::samples::{made_fix, pr_id};

    fn with(state: FixState) -> KeptFix {
        KeptFix {
            state,
            ..made_fix()
        }
    }

    #[test]
    fn only_a_fix_and_one_in_the_making_need_their_folder() {
        assert!(made_fix().needs_folder());
        assert!(with(FixState::Making).needs_folder());
        let ended = FixState::Ended(StepEnd::Stopped);
        for state in [FixState::Cannot("No.".into()), FixState::Unchanged, ended] {
            assert!(!with(state).needs_folder());
        }
    }

    #[test]
    fn a_restart_cuts_off_only_an_agent_at_work() {
        let mut made = made_fix();
        assert!(!made.cut_off());
        assert_eq!(made, made_fix());

        let mut making = with(FixState::Making);
        assert!(making.cut_off());
        assert!(!making.needs_folder());
        let FixState::Ended(StepEnd::Failed { again, .. }) = making.state else {
            panic!("{making:?}");
        };
        assert!(again, "the user can ask for it once more");
    }

    #[test]
    fn a_fix_is_for_one_comment_of_one_pull_request() {
        let fix = made_fix();
        assert!(fix.is_for(&pr_id(), &fix.thread));
        let other = PrId {
            number: 99,
            ..pr_id()
        };
        assert!(!fix.is_for(&other, &fix.thread));
        assert!(!fix.is_for(&pr_id(), &ThreadId("other".into())));
    }

    #[test]
    fn a_log_never_has_the_words_of_an_agent() {
        let fix = with(FixState::Cannot("secret words".into()));
        assert!(!format!("{fix:?}").contains("secret"));
    }
}
