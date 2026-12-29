//! How far a work is on its way from the plan to the merge.

use std::cmp::Ordering;

use super::{Phase, Step, WorkView};

/// GitHub's checks and the second agent take turns, so both are one stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum WorkStage {
    Plan,
    Build,
    Test,
    Checks,
    You,
    Team,
    Merge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageState {
    Done,
    /// It is over, but nobody can say that it went well.
    Unsure,
    AtWork,
    /// The work is here, and waits for others or for its turn.
    Waits,
    NeedsYou,
    NotYet,
}

impl StageState {
    /// Whether the work is at this stage.
    pub fn is_here(self) -> bool {
        matches!(self, Self::AtWork | Self::Waits | Self::NeedsYou)
    }
}

/// What a [`WorkView`] doesn't know.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StageFacts {
    /// Whether the last tests are known to have passed.
    pub tests_passed: bool,
    /// Whether the pull request is clean. The user can send it before that.
    pub is_clean: bool,
    /// Whether the user can merge the pull request now.
    pub can_merge: bool,
}

impl WorkStage {
    pub const ALL: [Self; 7] = [
        Self::Plan,
        Self::Build,
        Self::Test,
        Self::Checks,
        Self::You,
        Self::Team,
        Self::Merge,
    ];

    /// `None` if the step belongs to none of them.
    fn of(step: Step) -> Option<Self> {
        Some(match step {
            Step::Folder
            | Step::Prepare
            | Step::Readiness
            | Step::Plan
            | Step::Agree
            | Step::Reply => Self::Plan,
            Step::Build | Step::Fix | Step::MergeMain => Self::Build,
            Step::Test => Self::Test,
            Step::Commit
            | Step::Inspect
            | Step::Push
            | Step::Open
            | Step::AskCopilot
            | Step::Review
            | Step::Describe
            | Step::Retitle
            | Step::Rerun { .. } => Self::Checks,
            Step::ReadFolder => return None,
        })
    }
}

impl WorkView {
    /// All stages in their order. `None` if it is over, or if nobody can say where it is.
    pub fn way(&self, facts: StageFacts) -> Option<[(WorkStage, StageState); 7]> {
        let (here, state) = self.here(facts)?;
        Some(WorkStage::ALL.map(|stage| {
            let is_sure = match stage {
                WorkStage::Test => facts.tests_passed,
                WorkStage::Checks => facts.is_clean || self.phase == Phase::Clean,
                _ => true,
            };
            let state = match stage.cmp(&here) {
                Ordering::Less if is_sure => StageState::Done,
                Ordering::Less => StageState::Unsure,
                Ordering::Equal => state,
                Ordering::Greater => StageState::NotYet,
            };
            (stage, state)
        }))
    }

    /// Where the work is.
    fn here(&self, facts: StageFacts) -> Option<(WorkStage, StageState)> {
        let (stage, state) = match self.phase {
            Phase::Queued => (WorkStage::Plan, StageState::Waits),
            Phase::Doing(step) => (WorkStage::of(step)?, StageState::AtWork),
            Phase::Checking => (WorkStage::Checks, StageState::Waits),
            Phase::Clean => (WorkStage::You, StageState::NeedsYou),
            Phase::WithTeam if facts.can_merge => (WorkStage::Merge, StageState::NeedsYou),
            Phase::WithTeam => (WorkStage::Team, StageState::Waits),
            Phase::Merged | Phase::Dropped => return None,
        };
        let is_stuck = self.hold.is_some() || self.trouble.is_some();
        let state = match state {
            StageState::AtWork | StageState::Waits if is_stuck => StageState::NeedsYou,
            StageState::AtWork if self.wait.is_some() => StageState::Waits,
            state => state,
        };
        Some((stage, state))
    }
}

#[cfg(test)]
mod tests {
    use StageState::{AtWork, Done, NeedsYou, NotYet, Unsure, Waits};

    use super::*;
    use crate::domain::fixtures::work;
    use crate::domain::work::Hold;

    const TESTED: StageFacts = StageFacts {
        tests_passed: true,
        is_clean: true,
        can_merge: false,
    };

    fn states(work: &WorkView, facts: StageFacts) -> [StageState; 7] {
        let way = work.way(facts).expect("it is somewhere");
        way.map(|(_, state)| state)
    }

    #[test]
    fn what_is_behind_the_work_is_done_and_what_is_ahead_is_not() {
        for (phase, expected) in [
            (
                Phase::Queued,
                [Waits, NotYet, NotYet, NotYet, NotYet, NotYet, NotYet],
            ),
            (
                Phase::Doing(Step::Agree),
                [AtWork, NotYet, NotYet, NotYet, NotYet, NotYet, NotYet],
            ),
            (
                Phase::Doing(Step::Test),
                [Done, Done, AtWork, NotYet, NotYet, NotYet, NotYet],
            ),
            (
                Phase::Checking,
                [Done, Done, Done, Waits, NotYet, NotYet, NotYet],
            ),
            (
                Phase::Clean,
                [Done, Done, Done, Done, NeedsYou, NotYet, NotYet],
            ),
            (
                Phase::WithTeam,
                [Done, Done, Done, Done, Done, Waits, NotYet],
            ),
        ] {
            assert_eq!(
                states(&work("PAY-1", phase, 1), TESTED),
                expected,
                "{phase:?}"
            );
        }
    }

    /// The tests and the checks were about the code before the fix.
    #[test]
    fn a_fix_goes_back_to_the_build() {
        let fix = WorkView {
            round: 2,
            ..work("PAY-1", Phase::Doing(Step::Fix), 1)
        };
        let expected = [Done, AtWork, NotYet, NotYet, NotYet, NotYet, NotYet];
        assert_eq!(states(&fix, TESTED), expected);
    }

    #[test]
    fn what_nobody_saw_pass_is_not_called_done() {
        let unknown = StageFacts::default();
        for (phase, checks) in [
            (Phase::Checking, Waits),
            (Phase::Clean, Done),
            // The user has sent it although something was open.
            (Phase::WithTeam, Unsure),
        ] {
            let work = work("PAY-1", phase, 1);
            assert_eq!(states(&work, unknown)[2..4], [Unsure, checks], "{phase:?}");
        }
        let before = work("PAY-1", Phase::Doing(Step::Build), 1);
        assert_eq!(states(&before, unknown)[2], NotYet);
    }

    #[test]
    fn a_work_that_stands_still_needs_the_user_where_it_is() {
        let paused = WorkView {
            hold: Some(Hold::Paused),
            ..work("PAY-1", Phase::Doing(Step::Build), 1)
        };
        let stuck = WorkView {
            trouble: Some("Why".into()),
            ..work("PAY-1", Phase::Checking, 1)
        };
        assert_eq!(states(&paused, TESTED)[1], NeedsYou);
        assert_eq!(states(&stuck, TESTED)[3], NeedsYou);
    }

    #[test]
    fn once_it_can_be_merged_the_team_is_done() {
        let facts = StageFacts {
            can_merge: true,
            ..TESTED
        };
        let with_team = work("PAY-1", Phase::WithTeam, 1);
        assert_eq!(states(&with_team, facts)[5..], [Done, NeedsYou]);
    }

    #[test]
    fn without_a_place_there_is_no_way() {
        for phase in [
            Phase::Doing(Step::ReadFolder),
            Phase::Merged,
            Phase::Dropped,
        ] {
            assert_eq!(work("PAY-1", phase, 1).way(TESTED), None, "{phase:?}");
        }
    }
}
