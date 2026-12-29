//! New words for the description of the pull request of a work, if its title or its description
//! is all that is wrong. An agent writes them once for each commit. After that, the user is
//! asked.

use jiff::Timestamp;
use serde_json::Value;
use uuid::Uuid;

use super::deeds::no_job;
use super::findings::Findings;
use super::fix::{Given, Order};
use super::outside::{Built, Failure, NoJob};
use super::review::{Changes, changes_of, in_background, shown_texts};
use super::saying::Saying;
use super::sent::Kept;
use super::words::{Briefing, Words, unread};
use crate::domain::work::{FixOrder, Open, Settled, Spent, StepEnd, StepRecord, Work, Yield};
use crate::ports::PrTexts;
use crate::secrets::Hidden;
use crate::store::{Note, NoteKind, SavedWork, StepLine, StepPart, StepResult};

const TEXTS: &str = "- `pull_request`: the title and the description of your pull request, as \
    people read them now.\n";
const CHANGES: &str = "- `changes`: what your pull request changes since it has left the main \
    branch, file by file. The numbers in the lines with `@@` are those of the lines.\n";

/// What an agent gets to know that looks for other words.
pub(super) struct ForWords {
    texts: PrTexts,
    /// The whole change, if the agent can't remember what it did. It may only read files, so
    /// it can't ask Git.
    changes: Option<Changes>,
}

/// What the writer says about the description.
#[derive(Default)]
pub(super) struct NewWords {
    /// To keep, if it is something new. Also if it can't arrive now: it goes in once it can, and
    /// until then our part says that the text around it can be old.
    pub note: Option<Note>,
    /// Whether people would read another description with it.
    pub arrive: bool,
}

impl Words {
    /// What to tell the writer about these points. `None` if only the user can settle them.
    pub(super) async fn order_for_words(
        &self,
        work: &Work,
        record: &StepRecord,
        text: FixOrder,
        points: Vec<Open>,
        findings: &Findings,
    ) -> Result<Option<Order>, NoJob> {
        let (Some(pr), Some(head)) = (&work.pr, &record.before.head) else {
            return Ok(None);
        };
        let steps = self.book.steps(work.id).await;
        let steps = steps.map_err(|error| unread(&error))?.items;
        // What the user has decided since is new for the agent.
        let is_wanted_since = |then| findings.is_wanted_since(&text.asked, then);
        if text.asked.is_empty() || was_tried(&steps, record, is_wanted_since) {
            return Ok(None);
        }
        let texts = self.github.pr_texts(pr).await;
        let texts = texts.map_err(|error| no_job(&error))?;
        let kept = self.book.notes(NoteKind::Proof, work.id).await;
        let kept = Kept::of(&kept.map_err(|error| unread(&error))?);
        if !kept.is_ours(&texts.body) {
            return Ok(None);
        }
        let conversation = record.before.conversation.as_ref();
        let changes = if conversation.is_some_and(|its| its.is_started) {
            None
        } else {
            let files = self.folders.changed(&work.place(), head).await?.files;
            Some(in_background(move || changes_of(&files)).await?)
        };
        Ok(Some(Order {
            given: Given::of_words(text.asked.clone(), points),
            text,
            is_left_over: false,
            words: Some(ForWords { texts, changes }),
        }))
    }

    /// What this answer says about the description.
    pub(super) async fn new_words(
        &self,
        saved: &SavedWork,
        answer: &Value,
    ) -> Result<NewWords, Failure> {
        let proof = self.book.notes(NoteKind::Proof, saved.work.id).await;
        let old = Saying::of(&proof.map_err(|error| unread(&error))?);
        let Some(new) = Saying::read(answer).map(|new| new.with_older(&old)) else {
            return Ok(NewWords::default());
        };
        let has_other_sections = new.has_other_sections(&old);
        let arrive = new.has_new_summary(&old) || {
            let changes = self.changes_outside(saved, &new).await;
            changes.unwrap_or(has_other_sections)
        };
        Ok(NewWords {
            note: (arrive || has_other_sections).then(|| new.note()),
            arrive,
        })
    }
}

/// Whether another review can find something else after this answer. It costs money, so the same
/// words and no good reason aren't worth one.
pub(super) fn is_worth_a_review(points: &[Open], built: &Built, has_words: bool) -> bool {
    built.answers.iter().any(|one| {
        let is_worth_it = has_words || matches!(one.how, Settled::Rejected(_));
        is_worth_it && points.contains(&one.point)
    })
}

/// Whether an agent has already tried to find other words for the same commit. A try doesn't
/// count any more if the user has decided something since it began.
fn was_tried(
    steps: &[StepLine],
    now: &StepRecord,
    has_new_wish: impl Fn(Timestamp) -> bool,
) -> bool {
    let counts = |step: Uuid| {
        steps.iter().any(|line| {
            matches!(&line.part, StepPart::Began(record)
                if line.step == step
                    && record.before.head == now.before.head
                    && !has_new_wish(record.began))
        })
    };
    steps.iter().any(|line| {
        let StepPart::Ended { result, spent, .. } = &line.part else {
            return false;
        };
        let is_try = match result {
            StepResult::Said(StepEnd::Done(Yield::Reworded { .. })) => true,
            StepResult::Said(StepEnd::Done(Yield::OnlyWords { .. })) => {
                spent.as_deref() != Some(&Spent::NO_AGENT)
            }
            _ => false,
        };
        is_try && counts(line.step)
    })
}

impl Order {
    pub(super) fn add_to(&self, briefing: &mut Briefing, hidden: &Hidden) {
        briefing.add_order(&self.text);
        let Some(words) = &self.words else {
            return;
        };
        let texts = shown_texts(&words.texts, hidden, briefing);
        briefing.explain("pull_request", &texts, TEXTS);
        if let Some(changes) = &words.changes {
            briefing.explain_as_it_is("changes", changes.shown.clone().into(), CHANGES);
            briefing.left_out.extend(changes.left_out.iter().cloned());
        }
    }
}
