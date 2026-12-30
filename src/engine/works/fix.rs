//! The step in which the agent that wrote the code does something about the open points of
//! its pull request.

use serde_json::{Value, json};

use super::build::{self, RULES, Undo};
use super::noticed;
use super::open_points::OnGitHub;
use super::outside::{Built, Failure, NoJob, Reading};
use super::people::Withheld;
use super::reword::{ForWords, is_worth_a_review};
use super::saying;
use super::words::{CANNOT, Words, cannot, no_answer, unread, wrong_form};
use crate::clean::clean;
use crate::domain::review::AiFinding;
use crate::domain::work::{
    Answer, FixOrder, LostInMerge, NO_ANSWERS, NotTold, Open, PointFacts, Settled, StepRecord,
    Work, answers_shape, fix_order, read_answers, words_order,
};
use crate::domain::{StoryDetails, in_quotes};
use crate::store::SavedWork;

/// If nothing is open but what the user wants, or tests that fail.
const TASK: &str = "Your change is in a pull request. Go on with it now: do what `orders`, `undo` \
    and `failed_tests` in `data` ask for, as far as they are there.";

/// If nothing is open, but the folder has changes that an earlier try can have left half done.
/// Nobody can tell them from those of the user for sure, and what is taken back is gone.
const LEFT_OVER: &str = "Your change is in a pull request, and by now nothing is open there that \
    you could do something about. But this folder has changes that aren't committed, and all \
    files here are going to be. The changes can be from an earlier try that never came to its \
    end, but also from the user. Compare the folder with the newest commit. Finish what the \
    story needs. Take a change back only if you are sure that it is from such a try, for \
    example since you remember making it. Leave every other change as it is and name it in \
    `cannot`, so that the user can decide. Say there too that it goes into the pull request unless \
    the user undoes it.";

/// If no agent can have made the changes. Short enough to be read as a whole in the question.
/// Only to "keep" them could also mean that they stay on this computer.
const NOT_OURS: &str = "the folder has changes no agent made. Undo them, or tell the agent to add \
    them to the pull request";

const ANSWERED: &str = "The agent changed something for a comment of an AI that you have \
    answered on GitHub. Look whether the change is still right:";

/// Whoever may not write can still be right, and only the user can tell.
const WITHHELD: &str = "These answers below comments of an AI didn't go to the agent, because \
    GitHub doesn't confirm that whoever wrote them may change this repo:";
/// More than these are only counted. In a public repo, everybody can write any number of them.
const MOST_WITHHELD: usize = 5;

/// What the writer was given. Its answer names the comments by their number.
#[derive(Clone)]
pub struct Given {
    asked: Vec<Open>,
    not_told: Vec<Open>,
    /// See [`OnGitHub::answered`]. Not of the comments that the user wants fixed.
    answered: Vec<(Open, [String; 2])>,
    withheld: Vec<Withheld>,
    /// The points about the title or the description, if nothing else is open. The agent may
    /// only read then.
    words: Vec<Open>,
}

impl Given {
    pub(super) fn of_words(asked: Vec<Open>, words: Vec<Open>) -> Self {
        Self {
            asked,
            not_told: Vec::new(),
            answered: Vec::new(),
            withheld: Vec::new(),
            words,
        }
    }

    pub(super) fn is_about_words(&self) -> bool {
        !self.words.is_empty()
    }
}

pub(super) struct Order {
    pub text: FixOrder,
    pub given: Given,
    /// It is only about files that a try before has left half done.
    pub is_left_over: bool,
    /// What an agent needs that only looks for other words. `None` if it does something else.
    pub words: Option<ForWords>,
}

impl Words {
    /// What to tell the writer. `known` was read for the points that the step was told of.
    pub(super) async fn order(
        &self,
        saved: &SavedWork,
        record: &StepRecord,
        story: &StoryDetails,
        known: &OnGitHub,
    ) -> Result<Order, NoJob> {
        let work = &saved.work;
        let told = &record.before.told;
        let findings = self.findings(work).await?;
        let head = work.pushed.as_ref().ok_or_else(|| Failure {
            why: "nobody knows which commit it is about".into(),
            again: false,
        })?;
        let lost = if told.iter().any(|point| matches!(point, Open::Lost(_))) {
            let agreed = &work.agreed_losses;
            self.folders.lost(&work.place(), agreed).await?
        } else {
            LostInMerge::default()
        };
        let (order, words) = {
            let facts = PointFacts {
                head,
                failures: &known.failures,
                pages: &known.pages,
                logs: &known.logs,
                talk: known.talk.as_ref(),
                review: findings.review(),
                trial: findings.trial(),
                wanted: findings.wanted(),
                // Its conversation can have been lost, and nobody tells it older orders again.
                is_all_told: work.is_as_ordered()
                    && !saved.beside.are_words_lost
                    && !findings.has_wishes(),
                criteria: &story.criteria,
                lost: &lost,
                hide: &|text| self.hidden.redact(text),
            };
            let now = known.now(told);
            (fix_order(&now, &facts), words_order(&now, &facts))
        };
        let missing: Vec<Open> = order
            .not_told
            .iter()
            .map(|(point, _)| point.clone())
            .collect();
        let mut not_told = known.not_told(told, &missing);
        // The other parts of the job tell these.
        not_told.retain(|point| point.order().is_none());

        let has_orders = told.iter().any(|point| point.order().is_some());
        let has_guidance = work
            .answer_retry
            .as_ref()
            .is_some_and(|retry| retry.step == record.step && !retry.guidance.is_empty());
        let has_task = !order.data.is_empty() || has_orders || work.counts.is_red || has_guidance;
        if !has_task {
            let tree = self.folders.tree(&work.place()).await?;
            // Only an agent that comes to its end can say that other files are finished.
            if work.files.committed.as_ref() == Some(&tree) {
                let is_about_words = |why| why == NotTold::Description;
                let points = order.not_told.into_iter();
                let points = points.filter(|(_, why)| is_about_words(*why));
                let points: Vec<Open> = points.map(|(point, _)| point).collect();
                if points.is_empty() {
                    return Err(NoJob::NothingToDo { tree, not_told });
                }
                let nothing = NoJob::OnlyWords {
                    tree,
                    points: points.clone(),
                };
                let order = self.order_for_words(work, record, words, points, &findings);
                let order = order.await?;
                return order.ok_or(nothing);
            }
            if !self.can_be_ours(work, record).await? {
                let why = NOT_OURS.into();
                return Err(Failure { why, again: false }.into());
            }
        }
        let is_wanted = |point: &Open| {
            let mut wanted = findings.wanted().iter();
            wanted.any(|id| *point == Open::Remark(id.clone()))
        };
        let mut answered = known.answered();
        answered.retain(|(point, _)| !is_wanted(point));
        let given = Given {
            asked: order.asked.clone(),
            not_told,
            answered,
            withheld: known.withheld.clone(),
            words: Vec::new(),
        };
        Ok(Order {
            text: order,
            given,
            is_left_over: !has_task,
            words: None,
        })
    }

    /// Whether an agent can have made the changes in the folder since the last push.
    async fn can_be_ours(&self, work: &Work, record: &StepRecord) -> Result<bool, Failure> {
        // Somebody looks at the folder between two steps, so these came after the last agent.
        if !work.files.is_uncommitted() {
            return Ok(false);
        }
        let steps = self.book.steps(work.id).await;
        let steps = steps.map_err(|error| unread(&error))?;
        Ok(build::has_begun(&steps.items, record.id))
    }

    /// What the writer says about the comments.
    pub(super) async fn read_fix(
        &self,
        saved: &SavedWork,
        given: Option<&Given>,
        answer: &Value,
    ) -> Reading {
        let work = &saved.work;
        let Some(given) = given else {
            return no_answer("nobody knows what the agent was asked");
        };
        if let Some(why) = cannot(answer) {
            return if given.is_about_words() {
                Reading::NoWords(given.words.clone(), Some(why), None)
            } else {
                Reading::GaveUp(why)
            };
        }
        if answer.get("cannot").is_none() {
            return wrong_form("the agent gave no answer");
        }
        let mut built = Built {
            not_told: given.not_told.clone(),
            ..Built::default()
        };
        if given.asked.is_empty() {
            return Reading::Built(built);
        }
        // The user can have decided something while the agent was busy.
        let known = match self.findings(work).await {
            Ok(known) => known,
            Err(failure) => return Reading::Failed(failure),
        };
        let findings: Vec<AiFinding> = known.all().cloned().collect();
        let read = match read_answers(answer, &given.asked, &findings) {
            Ok(read) => read,
            Err(why @ crate::domain::work::NoAnswers::Form) => return wrong_form(&why.to_string()),
            Err(why) => return no_answer(&why.to_string()),
        };
        let is_note = |answer: &Answer| matches!(answer.point, Open::Noted { .. });
        // What the user has noted and what came of it is only for them, so no reviewer hears
        // of it.
        let (of_notes, comments) = read.answers.into_iter().partition(is_note);
        built.answers = comments;
        let to_know = [
            self.changed_all_the_same(given, &built.answers),
            self.not_heard(given),
        ];
        let to_know: Vec<String> = to_know.into_iter().flatten().collect();
        built.to_know = (!to_know.is_empty()).then(|| to_know.join("\n\n"));
        let head = work.pushed.as_ref();
        let note = head.and_then(|head| known.claims_note(head, &given.asked, &built.answers));
        built.notes.extend(note);
        let new_words = if given.is_about_words() {
            match self.new_words(saved, answer).await {
                Ok(new) if is_worth_a_review(&given.words, &built, new.arrive) => Some(new.note),
                Ok(new) => {
                    let reasons = read.against_user.into_iter().map(|one| one.reason);
                    let reasons = reasons.collect::<Vec<_>>().join(" ");
                    let says = Some(reasons).filter(|reasons| !reasons.is_empty());
                    return Reading::NoWords(given.words.clone(), says, new.note);
                }
                Err(failure) => return Reading::Failed(failure),
            }
        } else {
            None
        };
        // They stay open, but the user can read why.
        let against = read.against_user.into_iter().map(|one| Answer {
            point: one.point,
            how: Settled::Rejected(one.reason),
        });
        built.answers.extend(against);
        built.answers.extend::<Vec<Answer>>(of_notes);
        match new_words {
            Some(new) => Reading::Reworded(built, new),
            None => Reading::Built(built),
        }
    }

    /// The newest answers that the writer hasn't got below the comments that it was asked about.
    fn not_heard(&self, given: &Given) -> Option<String> {
        let withheld = given.withheld.iter();
        let withheld = withheld.filter(|one| given.asked.contains(&one.point));
        let mut lines: Vec<String> = Vec::new();
        for one in withheld {
            let quote = |text: &String| in_quotes(&self.hidden.redact(text));
            let (comment, name) = (quote(&one.comment), quote(&one.name));
            let text = if clean(&one.text).trim().is_empty() {
                "something that can't be shown here".into()
            } else {
                quote(&one.text)
            };
            let line = format!("{comment}, answered by {name} with {text}");
            // Two comments that say the same have the same answers.
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
        let more = lines.len().saturating_sub(MOST_WITHHELD);
        let mut text = format!("{WITHHELD}\n{}", lines[more..].join("\n"));
        if more > 0 {
            text.extend(["\nand ", &more.to_string(), " more on GitHub"]);
        }
        (!lines.is_empty()).then_some(text)
    }

    /// Names the comments that the writer has changed something for although the user has
    /// answered them. Whether that answer speaks against it, nobody can tell for sure.
    fn changed_all_the_same(&self, given: &Given, answers: &[Answer]) -> Option<String> {
        let is_fixed = |point: &Open| {
            let mut fixed = answers.iter().filter(|one| one.how == Settled::Fixed);
            fixed.any(|one| one.point == *point)
        };
        let known = given.answered.iter().filter(|(point, _)| is_fixed(point));
        let lines = known.map(|(_, texts)| {
            let [comment, answer] = texts.each_ref().map(|text| {
                // A cut must not leave half of a secret.
                in_quotes(&self.hidden.redact(text))
            });
            format!("{comment}, answered with {answer}")
        });
        let lines: Vec<String> = lines.collect();
        (!lines.is_empty()).then(|| format!("{ANSWERED}\n{}", lines.join("\n")))
    }
}

pub(super) fn task(order: &Order, undo: &Undo, hides_key: bool) -> String {
    let undo = undo.words();
    let task = if order.is_left_over {
        format!("{LEFT_OVER}\n\n{NO_ANSWERS}")
    } else if order.text.task.is_empty() {
        format!("{TASK}\n\n{NO_ANSWERS}")
    } else {
        order.text.task.clone()
    };
    // Those are about changing files.
    let rules = if order.given.is_about_words() {
        String::new()
    } else {
        format!("{RULES}{}\n\n", saying::keyless(hides_key))
    };
    format!(
        "{task}\n\n{rules}{}{}\n\n{CANNOT}{undo}",
        saying::TASK,
        noticed::task()
    )
}

pub(super) fn shape() -> Value {
    noticed::with_part(json!({
        "type": "object",
        "properties": {
            "answers": answers_shape(),
            "pull_request": saying::shape(),
            "cannot": { "type": ["string", "null"] },
        },
        "required": ["answers", "pull_request", "cannot"],
        "additionalProperties": false,
    }))
}
