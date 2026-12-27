//! New words for the pull request of a work, if its title or its description is all that is
//! wrong. An agent writes them once for each commit. After that, the user is asked.

use serde_json::Value;
use uuid::Uuid;

use super::deeds::no_job;
use super::fix::{Given, Order};
use super::outside::{Built, Failure, NoJob};
use super::review::shown_texts;
use super::saying::Saying;
use super::words::{Briefing, Words, unread};
use crate::domain::work::{FixOrder, Open, Settled, StepEnd, StepRecord, Work, Yield};
use crate::store::{NoteKind, StepLine, StepPart, StepResult};

const TEXTS: &str = "- `pull_request`: the title and the description of your pull request, as \
    people read them now.\n";

impl Words {
    /// What to tell the writer about these points. `None` if only the user can settle them.
    pub(super) async fn order_for_words(
        &self,
        work: &Work,
        record: &StepRecord,
        text: FixOrder,
        points: Vec<Open>,
    ) -> Result<Option<Order>, NoJob> {
        let steps = self.book.steps(work.id).await;
        let steps = steps.map_err(|error| unread(&error))?;
        let pr = work.pr.as_ref();
        let pr = pr.filter(|_| !text.asked.is_empty() && !was_tried(&steps.items, record));
        let Some(pr) = pr else {
            return Ok(None);
        };
        let texts = self.github.pr_texts(pr).await;
        let texts = texts.map_err(|error| no_job(&error))?;
        Ok(Some(Order {
            given: Given::of_words(text.asked.clone(), points),
            text,
            is_left_over: false,
            texts: Some(texts),
        }))
    }

    /// Whether another review can find something else after this answer. It costs money, so
    /// the same words and no good reason aren't worth one.
    pub(super) async fn has_words(
        &self,
        work: &Work,
        points: &[Open],
        built: &Built,
        answer: &Value,
    ) -> Result<bool, Failure> {
        let proof = self.book.notes(NoteKind::Proof, work.id).await;
        let old = Saying::of(&proof.map_err(|error| unread(&error))?);
        let has_new = Saying::read(answer).is_some_and(|new| new.is_other_description(&old));
        let mut answers = built.answers.iter();
        Ok(answers.any(|one| {
            let is_worth_it = has_new || matches!(one.how, Settled::Rejected(_));
            is_worth_it && points.contains(&one.point)
        }))
    }
}

/// Whether an agent has already tried to find other words for the same commit.
fn was_tried(steps: &[StepLine], now: &StepRecord) -> bool {
    let is_same = |step: Uuid| {
        steps.iter().any(|line| {
            matches!(&line.part, StepPart::Began(record)
                if line.step == step && record.before.head == now.before.head)
        })
    };
    steps.iter().any(|line| {
        let is_try = matches!(
            &line.part,
            StepPart::Ended {
                result: StepResult::Said(StepEnd::Done(Yield::Reworded { .. })),
                ..
            }
        );
        is_try && is_same(line.step)
    })
}

impl Order {
    pub(super) fn add_to(&self, briefing: &mut Briefing) {
        briefing.add_order(&self.text);
        if let Some(texts) = &self.texts {
            let texts = shown_texts(texts, briefing);
            briefing.explain("pull_request", texts, TEXTS);
        }
    }
}
