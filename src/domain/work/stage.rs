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
    /// It is over and went wrong, and the work is further on all the same.
    Failed,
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

/// How a stage ended, as far as somebody has seen it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StageResult {
    Passed,
    Failed,
    #[default]
    Unknown,
}

impl From<StageResult> for StageState {
    fn from(result: StageResult) -> Self {
        match result {
            StageResult::Passed => Self::Done,
            StageResult::Failed => Self::Failed,
            StageResult::Unknown => Self::Unsure,
        }
    }
}

/// What a [`WorkView`] doesn't know.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StageFacts {
    /// Of the last tests.
    pub tests: StageResult,
    /// `None` without its pull request.
    pub pr: Option<StagePr>,
}

/// The pull request of a work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StagePr {
    /// Whether it is clean. The user can send it before that, and it can change later.
    pub clean: StageResult,
    pub needs: PrNeeds,
}

/// What the pull request needs before it is merged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrNeeds {
    Others,
    /// Such as an answer to a colleague.
    You,
    YourMerge,
    /// It is merged or closed already.
    Nothing,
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
            | Step::Try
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
            let state = match stage.cmp(&here) {
                Ordering::Less => self.behind(stage, facts),
                Ordering::Equal => state,
                Ordering::Greater => StageState::NotYet,
            };
            (stage, state)
        }))
    }

    /// How a stage ended that the work has left.
    fn behind(&self, stage: WorkStage, facts: StageFacts) -> StageState {
        match (stage, facts.pr) {
            (WorkStage::Test, _) => facts.tests.into(),
            (WorkStage::Checks, Some(pr)) => pr.clean.into(),
            // The engine saw it clean before the work came here.
            (WorkStage::Checks, None) if self.phase != Phase::Clean => StageState::Unsure,
            _ => StageState::Done,
        }
    }

    /// Where the work is.
    fn here(&self, facts: StageFacts) -> Option<(WorkStage, StageState)> {
        let needs = facts.pr.map_or(PrNeeds::Others, |pr| pr.needs);
        let (stage, state) = match self.phase {
            // The engine hasn't noticed it yet.
            _ if needs == PrNeeds::Nothing => return None,
            Phase::Queued => (WorkStage::Plan, StageState::Waits),
            Phase::Doing(step) => (WorkStage::of(step)?, StageState::AtWork),
            Phase::Checking => (WorkStage::Checks, StageState::Waits),
            Phase::Clean => (WorkStage::You, StageState::NeedsYou),
            Phase::WithTeam if needs == PrNeeds::YourMerge => {
                (WorkStage::Merge, StageState::NeedsYou)
            }
            Phase::WithTeam if needs == PrNeeds::You => (WorkStage::Team, StageState::NeedsYou),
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
    use StageState::{AtWork, Done, Failed, NeedsYou, NotYet, Unsure, Waits};

    use super::*;
    use crate::domain::fixtures::work;
    use crate::domain::work::Hold;

    const TESTED: StageFacts = StageFacts {
        tests: StageResult::Passed,
        pr: Some(StagePr {
            clean: StageResult::Passed,
            needs: PrNeeds::Others,
        }),
    };

    fn with_pr(clean: StageResult, needs: PrNeeds) -> StageFacts {
        StageFacts {
            pr: Some(StagePr { clean, needs }),
            ..TESTED
        }
    }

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
    fn what_is_known_to_have_failed_says_so() {
        let failed = StageFacts {
            tests: StageResult::Failed,
            ..with_pr(StageResult::Failed, PrNeeds::Others)
        };
        // It was clean once, and isn't any more.
        for phase in [Phase::Clean, Phase::WithTeam] {
            let work = work("PAY-1", phase, 1);
            assert_eq!(states(&work, failed)[2..4], [Failed, Failed], "{phase:?}");
        }
        let unknown = with_pr(StageResult::Unknown, PrNeeds::Others);
        let clean = work("PAY-1", Phase::Clean, 1);
        assert_eq!(states(&clean, unknown)[3], Unsure);
    }

    #[test]
    fn with_the_team_it_goes_by_what_the_pull_request_needs() {
        let with_team = work("PAY-1", Phase::WithTeam, 1);
        for (needs, expected) in [
            (PrNeeds::Others, [Waits, NotYet]),
            (PrNeeds::You, [NeedsYou, NotYet]),
            (PrNeeds::YourMerge, [Done, NeedsYou]),
        ] {
            let facts = with_pr(StageResult::Passed, needs);
            assert_eq!(states(&with_team, facts)[5..], expected, "{needs:?}");
        }
        // It is merged or closed.
        let over = with_pr(StageResult::Passed, PrNeeds::Nothing);
        assert_eq!(with_team.way(over), None);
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
