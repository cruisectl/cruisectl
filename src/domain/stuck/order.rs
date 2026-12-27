//! Which reason is the most important one.

use jiff::Timestamp;

use super::{StuckBy, StuckReason, StuckTurn};
use crate::domain::{MergeBlock, Need, RunState};

/// Of two that weigh the same, the older one comes first. One without a time comes last.
pub(super) fn sort(reasons: &mut [StuckReason]) {
    reasons.sort_by_cached_key(|reason| {
        let since = reason.since.unwrap_or(Timestamp::MAX);
        let why = &reason.why;
        let (turn, pr) = (turn(&reason.turn), reason.pr.clone());
        (turn, weight(why), need(why), since, pr, why.short())
    });
}

fn turn(turn: &StuckTurn) -> u8 {
    match turn {
        StuckTurn::You => 0,
        StuckTurn::Person(_) | StuckTurn::Somebody => 1,
        StuckTurn::Agent(_) => 2,
        StuckTurn::Nobody => 3,
    }
}

/// What makes the others pointless comes first, then what is to repair, then what is to answer,
/// then what is a formality.
fn weight(why: &StuckBy) -> u8 {
    match why {
        StuckBy::Agent { .. } => 0,
        StuckBy::ClosedUnmerged | StuckBy::NoMoveRight(_) => 1,
        StuckBy::Merge(block) => of_block(block),
        // Whatever passes may only pass because of it.
        StuckBy::Weakened(_) => 2,
        StuckBy::Check { state, need, .. } => match state {
            Some(state) if state.has_failed() && *need == Need::Optional => 12,
            Some(state) if state.has_failed() => 3,
            Some(RunState::WaitingForApproval | RunState::ActionRequired) => 4,
            _ => 5,
        },
        StuckBy::ChangesWanted(_) | StuckBy::ReviewOf(_) | StuckBy::AiReviewOf(_) => 6,
        StuckBy::Comments { .. } | StuckBy::UnreadThreads(_) => 7,
        StuckBy::AiComments(_) => 11,
    }
}

fn of_block(block: &MergeBlock) -> u8 {
    match block {
        MergeBlock::NoRight => 1,
        MergeBlock::Conflict => 2,
        MergeBlock::CheckFailed(_) => 3,
        MergeBlock::CheckNeedsApproval(_) => 4,
        MergeBlock::CheckMissing(_) | MergeBlock::CheckStale(_) | MergeBlock::CheckRunning(_) => 5,
        MergeBlock::ChangesRequested => 6,
        MergeBlock::OpenThreads(_) => 7,
        MergeBlock::Behind | MergeBlock::NotSigned => 8,
        MergeBlock::Draft => 9,
        MergeBlock::ReviewMissing
        | MergeBlock::CodeOwnerMissing
        | MergeBlock::LastPushNotApproved
        | MergeBlock::UnknownReason
        | MergeBlock::InQueue => 10,
    }
}

/// A merge may need a check of which nobody knows that.
fn need(why: &StuckBy) -> u8 {
    match why {
        StuckBy::Check { need, .. } => match need {
            Need::Required => 0,
            Need::Unknown => 1,
            Need::Optional => 2,
        },
        _ => 0,
    }
}
