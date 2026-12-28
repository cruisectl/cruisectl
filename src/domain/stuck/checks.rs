//! The checks that didn't pass, or not yet.

use super::prs::gaps_of_merge;
use super::{About, StuckBy, StuckPlace, StuckReason, StuckTurn};
use crate::domain::{CountedCheck, Flaw, Gap, MergeBlock, MergeState, Need, Pr, RunState};

/// A check that the state of a pull request names. Its state can be older or newer than what
/// is known about the check itself, so both count.
struct NamedCheck<'a> {
    name: &'a str,
    /// `None` if it hasn't started.
    state: Option<RunState>,
    need: Need,
    /// Only the same run can clear it. `None` if the snapshot doesn't have that run.
    run: Option<u64>,
}

impl About<'_> {
    pub(super) fn of_checks(&self, pr: &Pr) -> Vec<StuckReason> {
        let known = self.runs.newest_checks(pr).into_iter();
        let open = known.filter(|check| is_open(check.state));
        let mut reasons: Vec<_> = open.map(|check| self.of_check(pr, check)).collect();
        for named in self.named_checks(pr) {
            if !reasons.iter().any(|reason| is_about(reason, &named)) {
                reasons.push(StuckReason {
                    why: StuckBy::Check {
                        name: named.name.into(),
                        workflow: None,
                        state: named.state,
                        need: named.need,
                        waits_for: Vec::new(),
                    },
                    turn: self.turn_of_check(pr, named.state),
                    since: None,
                    pr: Some(pr.id.clone()),
                    opens: named
                        .run
                        .map_or(StuckPlace::Checks, |run| StuckPlace::Run { run, job: None }),
                });
            }
        }
        reasons
    }

    fn of_check(&self, pr: &Pr, check: CountedCheck) -> StuckReason {
        let mut runs = self.snapshot.runs.iter();
        let run = runs.find(|run| Some(run.id) == check.run);
        let waits_for = run.and_then(|run| run.waits_for.clone());
        StuckReason {
            turn: self.turn_of_check(pr, Some(check.state)),
            since: check.at,
            pr: Some(pr.id.clone()),
            opens: match (check.run, check.url) {
                (Some(run), _) => StuckPlace::Run {
                    run,
                    job: check.job,
                },
                (None, Some(url)) => StuckPlace::Web(url),
                (None, None) => StuckPlace::Checks,
            },
            why: StuckBy::Check {
                name: check.name,
                workflow: check.workflow,
                state: Some(check.state),
                need: check.need,
                waits_for: waits_for.unwrap_or_default(),
            },
        }
    }

    /// Those of a certain run come first, since they say more than the name alone.
    fn named_checks<'p>(&self, pr: &'p Pr) -> Vec<NamedCheck<'p>> {
        let blocks = match &pr.merge {
            MergeState::Blocked { by, .. } => &by[..],
            MergeState::Ready | MergeState::Unknown(_) => &[],
        };
        let of_blocks = blocks.iter().filter_map(of_block);
        let of_flaws = pr.clean.flaws().iter().filter_map(of_flaw);
        let gaps = gaps_of_merge(pr).iter().chain(pr.clean.gaps());
        let of_gaps = gaps.filter_map(of_gap);
        let mut all: Vec<_> = of_blocks.chain(of_flaws).chain(of_gaps).collect();
        for named in &mut all {
            named.run = named.run.filter(|run| self.has_run(*run));
        }
        all.sort_by_key(|named| named.run.is_none());
        all
    }

    fn has_run(&self, id: u64) -> bool {
        self.snapshot.runs.iter().any(|run| run.id == id)
    }

    fn turn_of_check(&self, pr: &Pr, state: Option<RunState>) -> StuckTurn {
        match state {
            Some(RunState::Queued | RunState::Running) => StuckTurn::Nobody,
            // As in "Needs you": nobody knows who else may say yes.
            Some(RunState::WaitingForApproval | RunState::ActionRequired) => StuckTurn::You,
            _ => self.turn_of_author(pr),
        }
    }
}

/// What nobody can judge is not a reason, but named as unread.
fn is_open(state: RunState) -> bool {
    match state {
        RunState::Queued
        | RunState::Running
        | RunState::Failed
        | RunState::WaitingForApproval
        | RunState::Cancelled
        | RunState::TimedOut
        | RunState::ActionRequired
        | RunState::StartupFailure
        | RunState::Stale => true,
        RunState::Passed | RunState::Skipped | RunState::Neutral | RunState::Other => false,
    }
}

fn is_about(reason: &StuckReason, named: &NamedCheck) -> bool {
    let is_its_run = |run: u64| match reason.opens {
        StuckPlace::Run { run: its, .. } => its == run,
        _ => false,
    };
    let StuckBy::Check {
        name,
        workflow,
        state,
        ..
    } = &reason.why
    else {
        return false;
    };
    // GitHub calls a run as its workflow. While one of its jobs stands the same, the run
    // says nothing new.
    let is_whole = || workflow.as_deref() == Some(named.name) && stand_alike(*state, named.state);
    (name == named.name || is_whole()) && named.run.is_none_or(is_its_run)
}

fn stand_alike(one: Option<RunState>, other: Option<RunState>) -> bool {
    let is_unfinished = |x| matches!(x, Some(RunState::Queued | RunState::Running));
    // GitHub says of a run only that it failed, whatever its job ended with.
    let has_failed =
        |x: Option<RunState>| x.is_some_and(|x| x.has_failed() || x == RunState::ActionRequired);
    let are_both = |is_so: &dyn Fn(Option<RunState>) -> bool| is_so(one) && is_so(other);
    one == other || are_both(&is_unfinished) || are_both(&has_failed)
}

fn of_block(block: &MergeBlock) -> Option<NamedCheck<'_>> {
    let (name, state) = match block {
        MergeBlock::CheckFailed(name) => (name, Some(RunState::Failed)),
        MergeBlock::CheckMissing(name) => (name, None),
        MergeBlock::CheckStale(name) => (name, Some(RunState::Stale)),
        MergeBlock::CheckNeedsApproval(name) => (name, Some(RunState::WaitingForApproval)),
        MergeBlock::CheckRunning(name) => (name, Some(RunState::Running)),
        _ => return None,
    };
    Some(NamedCheck {
        name,
        state,
        need: Need::Required,
        run: None,
    })
}

fn of_flaw(flaw: &Flaw) -> Option<NamedCheck<'_>> {
    let (name, state, run) = match flaw {
        Flaw::CheckFailed(name) => (name, RunState::Failed, None),
        Flaw::CheckCancelled(name) => (name, RunState::Cancelled, None),
        Flaw::FailedInRun { check, run, .. } => (check, RunState::Failed, Some(*run)),
        Flaw::Weakened(_) | Flaw::Conflict | Flaw::OpenAiRemark(_) => return None,
    };
    Some(NamedCheck {
        name,
        state: Some(state),
        need: Need::Unknown,
        run,
    })
}

fn of_gap(gap: &Gap) -> Option<NamedCheck<'_>> {
    let (name, state, run) = match gap {
        Gap::RequiredMissing(name) => (name, None, None),
        Gap::CheckStale(name) => (name, Some(RunState::Stale), None),
        Gap::ApprovalPending(name) => (name, Some(RunState::WaitingForApproval), None),
        Gap::StillRunning(name) => (name, Some(RunState::Running), None),
        Gap::CancelledThenSkipped { check, run } => (check, Some(RunState::Cancelled), Some(*run)),
        _ => return None,
    };
    let is_required = matches!(gap, Gap::RequiredMissing(_));
    Some(NamedCheck {
        name,
        state,
        need: if is_required {
            Need::Required
        } else {
            Need::Unknown
        },
        run,
    })
}
