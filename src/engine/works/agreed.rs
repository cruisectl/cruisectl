//! The checks for the criteria of a story, which the agent that plans names before anybody
//! builds. They are a note of their own, saved together with the end of the plan.
//!
//! Without a note, nobody was asked for any: the story is small, or an older version of
//! cruisectl has planned it. One that is there but can't be read is something else, since it
//! can hold what the user has decided. So nothing writes over it.

use serde_json::{Value, json};

use super::outside::{Failure, Reading};
use super::plan;
use super::words::{Briefing, Words, no_answer, unread};
use crate::domain::agreed::{Agreed, Left, read_checks, unanswered};
use crate::domain::work::{Step, WorkId};
use crate::store::{Loaded, Note, NoteKind};

/// There is only one for each work.
const ID: &str = "agreed-checks";
const VERSION: u32 = 1;
/// A story with fewer criteria is small enough to see without a list when it is done.
const FEWEST: usize = 2;
/// How often an agent may answer. The plan counts without its checks then.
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
    /// answer has to be read with, and `None` if there is nothing to ask.
    pub(super) async fn add_criteria(
        &self,
        briefing: &mut Briefing,
        work: WorkId,
        step: Step,
        criteria: &[String],
    ) -> Result<Option<Agreed>, Failure> {
        if step != Step::Plan {
            return Ok(None);
        }
        let Some(list) = self.kept_checks(work).await?.list() else {
            return Ok(None);
        };
        let list = list.for_story(criteria);
        if list.points().len() < FEWEST || list.left() != Left::Check {
            return Ok(None);
        }
        let open = list.waiting_for(Left::Check).into_iter();
        let open =
            open.map(|(number, point)| json!({ "number": number, "text": point.criterion() }));
        briefing.explain("criteria", open.collect(), CRITERIA);
        Ok(Some(list))
    }

    /// `asked` is the list that the agent got, if it was asked for checks.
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
        // The user can have decided something while the agent was at work.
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
