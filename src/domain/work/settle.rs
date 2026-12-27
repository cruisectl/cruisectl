//! What the user has to read before they settle what a work can't go on without: checks
//! that an agent has weakened, or a finding about which two agents disagree.

use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{Open, WeakId};
use crate::domain::review::{AiFinding, Described, LeftOut};
use crate::domain::weakened::WeakChange;

/// All of its texts are safe to show.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToSettle {
    /// Since when the work asks this. An answer to another question changes nothing.
    pub since: Timestamp,
    pub what: Unsettled,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unsettled {
    /// All that the question names, in its order.
    Weakened(Vec<AskedChange>),
    Disputed(Dispute),
    /// What the reviewer says about the title and the description, which no agent can change.
    WrongWords(Dispute),
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedChange {
    pub id: WeakId,
    /// `None` if nobody knows any more what it was.
    pub change: Option<WeakChange>,
}

/// What the newest review and the writer say.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dispute {
    /// The program that reviewed, or `None` if nobody knows.
    pub by: Option<String>,
    /// All that the question names, in its order.
    pub points: Vec<AskedPoint>,
    /// `None` if the reviewer didn't get the description, or nobody knows.
    pub description: Option<Described>,
    /// What the reviewer has looked at.
    pub checked: Vec<String>,
    /// What it said besides that was only counted.
    pub left_out: LeftOut,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedPoint {
    pub point: Open,
    /// `None` if it can't be read any more.
    pub finding: Option<AiFinding>,
    /// What the story asks for and doesn't get because of it, in the words that the reviewer
    /// was given. `None` if nobody knows them.
    pub criterion: Option<String>,
    /// Why the writer has rejected it, as far as it's known.
    pub reason: Option<String>,
    /// The user has decided about it, but nobody can read any more what.
    pub is_answer_lost: bool,
    pub answers: PersonsAnswers,
}

/// What people have written below the comment of an AI, and below those in which it has said
/// the same.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonsAnswers {
    /// The oldest first.
    pub shown: Vec<PersonsAnswer>,
    /// Those that have no room.
    pub more: usize,
    /// The ones among them that aren't from people who may only read the repo.
    pub more_with_say: usize,
    /// How many newer ones nobody has read, since a thread is too long. AIs can have written
    /// them too.
    pub unread: usize,
}

/// What a person has written below the comment of an AI.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonsAnswer {
    pub name: String,
    pub who: Answerer,
    pub text: String,
}

/// Who a person is for the repo of a pull request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answerer {
    /// The one whose login the work acts with.
    User,
    /// May change the repo.
    Writer,
    /// May only read it. In a public repo that is everybody.
    Reader,
    /// GitHub doesn't tell.
    Unknown,
}

/// Its texts must not get into a log.
impl fmt::Debug for ToSettle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (what, count) = match &self.what {
            Unsettled::Weakened(changes) => ("weakened", changes.len()),
            Unsettled::Disputed(dispute) => ("disputed", dispute.points.len()),
            Unsettled::WrongWords(dispute) => ("wrong_words", dispute.points.len()),
        };
        f.debug_struct("ToSettle")
            .field("since", &self.since)
            .field(what, &count)
            .finish_non_exhaustive()
    }
}
