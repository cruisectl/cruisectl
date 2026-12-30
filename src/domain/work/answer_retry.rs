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

/// What a text of the user is for the agent that gets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageIs {
    /// It says what to change.
    Order,
    /// The last answer was refused, and this only tells the next try how to answer. A text with
    /// notes on lines is an order all the same.
    AboutAnswer,
}

impl Work {
    /// With what the end of this step says about its answer.
    pub(super) fn with_answer(self, record: &StepRecord, end: &StepEnd) -> Self {
        // Somebody looks at the folder between two tries of an agent.
        if record.step == Step::ReadFolder {
            return self;
        }
        let is_settled = matches!(end, StepEnd::Done(_) | StepEnd::GaveUp(_));
        let is_refused = matches!(end, StepEnd::WrongForm { .. }) && !record.is_stopped;
        let is_other = |old: &AnswerRetry| old.step != record.step;
        let old = self.answer_retries.into_iter();
        let old = old.filter(|old| !is_settled || is_other(old));
        let mut answer_retries: Vec<_> = old
            .map(|old| AnswerRetry {
                is_refused: is_refused && old.step == record.step,
                ..old
            })
            .collect();
        if is_refused && answer_retries.iter().all(is_other) {
            answer_retries.push(AnswerRetry {
                step: record.step,
                is_refused,
                guidance: Vec::new(),
            });
        }
        answer_retries.retain(|retry| retry.is_refused || !retry.guidance.is_empty());
        Self {
            answer_retries,
            ..self
        }
    }

    /// What the next message of the user is.
    pub fn message_is(&self) -> MessageIs {
        match self.refused_step() {
            Some(_) => MessageIs::AboutAnswer,
            None => MessageIs::Order,
        }
    }

    /// What is known of the refused answers of this step.
    pub fn answer_retry(&self, step: Step) -> Option<&AnswerRetry> {
        self.answer_retries.iter().find(|retry| retry.step == step)
    }

    /// The step whose next try hears what the user says now.
    pub(super) fn refused_step(&self) -> Option<Step> {
        let retry = self.answer_retries.iter().find(|retry| retry.is_refused)?;
        let is_next = self.step.is_none() && self.phase == Phase::Doing(retry.step);
        is_next.then_some(retry.step)
    }
}

impl Turn<'_> {
    /// Tries the step once more, with these words about its answer.
    pub(super) fn guide(self, work: Work, step: Step, text: String) -> Next {
        let (open, lost) = (work.open.clone(), work.counts.lost);
        let mut work = start_afresh(work);
        // It is still the same task.
        work.open = open;
        work.counts.lost = lost;
        let mut retries = work.answer_retries.iter_mut();
        if let Some(retry) = retries.find(|retry| retry.step == step) {
            retry.guidance.push(text);
        }
        self.go_to(work, step)
    }
}
