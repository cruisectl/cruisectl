//! The check whether a story is ready, which comes before anybody plans it.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::text::limit;
use super::{Event, Hold, Need, OrderId, Step, Wish, Work};
use crate::domain::{Readiness, ReadyAnswer};

/// The question that an answer of the check leads to, if there is one.
pub(super) fn question(answer: &ReadyAnswer) -> Option<Need> {
    match answer.readiness {
        Readiness::Ready => None,
        Readiness::Unknown => Some(Need::NotChecked("the agent couldn't tell".into())),
        Readiness::Unclear(_) | Readiness::TooBig(_) => Some(Need::NotReady(answer.clone())),
    }
}

/// The question after a step that came to nothing. The work can go on without some of them, so
/// these have questions of their own, which say so.
pub(super) fn without_check(step: Step, need: Need) -> Need {
    if step != Step::Readiness && !step.settles_checks() {
        return need;
    }
    let why = match need {
        Need::StepFailed { why, .. } | Need::GaveUp(why) => why,
        Need::PriceUnknown {
            why,
            is_limited: false,
            ..
        } => format!("{why}, and nobody knows what that cost"),
        Need::Stalled(_) => "the agent kept stalling".into(),
        Need::StepLimit { kind, .. } => format!("the agent reached its {} limit", limit(kind)),
        other => return other,
    };
    if step.settles_checks() {
        Need::ChecksNotSettled { step, why }
    } else {
        Need::NotChecked(why)
    }
}

/// Whether the user is asked if the story is ready. Unless they want another check, this one
/// is over.
pub(super) fn is_asked(work: &Work) -> bool {
    question_of(work).is_some()
}

fn question_of(work: &Work) -> Option<&Need> {
    match &work.hold {
        Some(Hold::Needs(need @ (Need::NotReady(_) | Need::NotChecked(_)))) => Some(need),
        _ => None,
    }
}

/// What the user said when they were asked whether the story is ready.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckWord {
    /// What they were asked.
    pub question: Need,
    /// Their answer for the agent. Without one, they said to go on anyway.
    pub answer: Option<OrderId>,
    pub at: Timestamp,
}

impl CheckWord {
    /// `None` if the user wasn't asked, or if this doesn't answer it. `after` is the work
    /// that came of it.
    pub fn of(before: &Work, event: &Event, after: &Work, at: Timestamp) -> Option<Self> {
        let question = question_of(before)?.clone();
        let answer = match event {
            Event::User(Wish::Go) => None,
            // What they say about a refused answer is no order, and answers nothing.
            Event::User(Wish::SendBack(_)) if before.next_order != after.next_order => {
                Some(before.next_order)
            }
            _ => return None,
        };
        (!is_asked(after)).then_some(Self {
            question,
            answer,
            at,
        })
    }
}
