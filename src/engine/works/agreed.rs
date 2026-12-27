//! The checks for the criteria of a story, which the agent that plans names before anybody
//! builds. They are a note of their own, saved together with the end of the plan.
//!
//! Without a note, nobody was asked for any: the story is small, or an older version of
//! cruisectl has planned it. One that is there but can't be read is something else, since it
//! can hold what the user has decided. So nothing writes over it.

use std::cmp::Ordering;

use serde_json::{Value, json};

use super::outside::{Failure, Reading};
use super::plan::{self, Checks};
use super::words::{Briefing, Words, no_answer, unread};
use crate::domain::agreed::{Agreed, Left, read_checks, unanswered};
use crate::domain::work::{Step, StepRecord, WorkId};
use crate::store::{Loaded, Note, NoteKind, SavedWork};

/// There is only one for each work.
const ID: &str = "agreed-checks";
const VERSION: u32 = 1;
/// A story with fewer criteria is small enough to see without a list when it is done.
const FEWEST: usize = 2;
/// How often an agent is asked for checks. The plan counts without them then, whatever was wrong
/// with them.
const TRIES: u8 = 2;

const CRITERIA: &str = "- `criteria`: the criteria of the story that need a check, each with its \
    `number`.\n";

enum Kept {
    Nothing,
    List(Agreed),
    Unread,
}

impl Kept {
    fn of(notes: &Loaded<Note>) -> Self {
        let Some(note) = notes.items.iter().find(|note| note.id == ID) else {
            return Self::Nothing;
        };
        let list = (note.version == VERSION).then(|| serde_json::from_value(note.json.clone()));
        match list {
            Some(Ok(list)) => Self::List(list),
            _ => Self::Unread,
        }
    }

    /// `None` if nobody knows what is in it.
    fn list(self) -> Option<Agreed> {
        match self {
            Self::Nothing => Some(Agreed::default()),
            Self::List(list) => Some(list),
            Self::Unread => None,
        }
    }
}

impl Words {
    /// Asks the agent that plans for the checks that are missing. The list is the one that its
    /// answer has to be read with, and `None` if nothing is missing.
    pub(super) async fn add_criteria(
        &self,
        briefing: &mut Briefing,
        saved: &SavedWork,
        record: &StepRecord,
        criteria: &[String],
    ) -> Result<(Checks, Option<Agreed>), Failure> {
        let nothing = (Checks::NotAsked, None);
        if record.step != Step::Plan {
            return Ok(nothing);
        }
        let Some(list) = self.kept_checks(saved.work.id).await?.list() else {
            return Ok(nothing);
        };
        let list = list.for_story(criteria);
        if list.points().len() < FEWEST || list.left() != Left::Check {
            return Ok(nothing);
        }
        let checks = match record.attempt.cmp(&TRIES) {
            Ordering::Less => Checks::Whole,
            Ordering::Equal => Checks::Any,
            // The answers can have been without an end because of them. The list still says
            // that they are missing.
            Ordering::Greater => return Ok((Checks::NotAsked, Some(list))),
        };
        let open = list.waiting_for(Left::Check).into_iter();
        let open =
            open.map(|(number, point)| json!({ "number": number, "text": point.criterion() }));
        briefing.explain("criteria", open.collect(), CRITERIA);
        Ok((checks, Some(list)))
    }

    /// `asked` is the list from [`Words::add_criteria`].
    pub(super) async fn read_plan(
        &self,
        work: WorkId,
        attempt: u8,
        asked: Option<&Agreed>,
        answer: &Value,
    ) -> Reading {
        let (text, asked) = match (plan::read(answer), asked) {
            (Reading::Plan { text, .. }, Some(asked)) => (text, asked),
            (reading, _) => return reading,
        };
        let answers = match read_checks(&answer["checks"], asked) {
            Ok(answers) => answers,
            Err(why) if attempt < TRIES => return no_answer(&why.to_string()),
            Err(_) => unanswered(asked, Left::Check),
        };
        // What the user has decided while the agent was at work stays. That isn't so for what
        // they decide from here until the step is saved: this list would replace it. Whoever
        // lets them decide has to put both together where the step is saved.
        let newest = match self.kept_checks(work).await {
            Ok(kept) => kept.list(),
            Err(failure) => return Reading::Failed(failure),
        };
        let criteria = asked.points().iter();
        let criteria: Vec<String> = criteria.map(|point| point.criterion().into()).collect();
        let newest = newest.map(|list| list.for_story(&criteria).with(&answers));
        Reading::Plan {
            text,
            checks: newest.as_ref().map(note),
        }
    }

    async fn kept_checks(&self, work: WorkId) -> Result<Kept, Failure> {
        let notes = self.book.notes(NoteKind::Proof, work).await;
        Ok(Kept::of(&notes.map_err(|error| unread(&error))?))
    }
}

fn note(list: &Agreed) -> Note {
    Note {
        id: ID.into(),
        version: VERSION,
        json: json!(list),
    }
}
