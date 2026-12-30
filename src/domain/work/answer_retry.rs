//! What the user says about an answer that was refused for its form.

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
        let is_refused = matches!(end, StepEnd::WrongForm { .. }) && !record.is_stopped;
        let is_settled = matches!(end, StepEnd::Done(_) | StepEnd::GaveUp(_));
        let old = self.answer_retry.clone();
        let answer_retry = match old {
            Some(old) if old.step == record.step && is_settled => None,
            Some(old) if old.step == record.step || !is_refused => {
                Some(AnswerRetry { is_refused, ..old })
            }
            _ => is_refused.then(|| AnswerRetry {
                step: record.step,
                is_refused,
                guidance: Vec::new(),
            }),
        };
        Self {
            answer_retry: answer_retry.filter(|new| new.is_refused || !new.guidance.is_empty()),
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
