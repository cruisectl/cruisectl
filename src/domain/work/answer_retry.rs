//! What was wrong with an answer that was refused for its form, and what the user says about it.

use serde::{Deserialize, Serialize};

use super::turn::Turn;
use super::user::start_afresh;
use super::{Next, Phase, Step, StepEnd, StepRecord, Work};

/// It goes to each next try of the step, until one has an answer in the right form. It is no
/// order for the code, so it never counts as open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerRetry {
    pub step: Step,
    /// Whether the last step failed for this. After any other failure, what the user says next
    /// is about something else.
    pub is_refused: bool,
    /// What was wrong with the last answer. It can hold a name that comes from the agent.
    #[serde(default)]
    pub reason: Option<String>,
    /// The words of the user, the oldest first.
    pub guidance: Vec<String>,
}

impl Work {
    /// With what the end of this step says about its answer.
    pub(super) fn with_answer(self, record: &StepRecord, end: &StepEnd) -> Self {
        // Somebody looks at the folder between two tries of an agent.
        if record.step == Step::ReadFolder {
            return self;
        }
        let reason = match end {
            StepEnd::WrongForm { why, .. } if !record.is_stopped => Some(why.clone()),
            _ => None,
        };
        let is_refused = reason.is_some();
        let is_settled = matches!(end, StepEnd::Done(_) | StepEnd::GaveUp(_));
        let old = self.answer_retry.clone();
        let answer_retry = match old {
            Some(old) if old.step == record.step && is_settled => None,
            Some(old) if old.step == record.step || !is_refused => {
                let reason = reason.or(old.reason);
                Some(AnswerRetry {
                    is_refused,
                    reason,
                    ..old
                })
            }
            _ => is_refused.then(|| AnswerRetry {
                step: record.step,
                is_refused,
                reason,
                guidance: Vec::new(),
            }),
        };
        Self {
            answer_retry,
            ..self
        }
    }

    /// The step whose next try hears what the user says now.
    pub(super) fn refused_step(&self) -> Option<Step> {
        let retry = self
            .answer_retry
            .as_ref()
            .filter(|retry| retry.is_refused)?;
        let is_next = self.step.is_none() && self.phase == Phase::Doing(retry.step);
        is_next.then_some(retry.step)
    }
}

impl Turn<'_> {
    /// Tries the step once more, with these words about its answer.
    pub(super) fn guide(self, work: Work, step: Step, text: String) -> Next {
        let mut work = start_afresh(work);
        if let Some(retry) = &mut work.answer_retry {
            retry.guidance.push(text);
        }
        self.go_to(work, step)
    }
}
