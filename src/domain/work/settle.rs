//! What the user has to read before they settle what a work can't go on without: checks
//! that an agent has weakened, or a finding about which two agents disagree.

use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{AboutTrial, LostChange, LostFile, Open, RefusedNote, WeakId};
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
    /// What the reviewer says about the title and the description, and no agent could settle.
    WrongWords(Dispute),
    /// What the reviewer still sees after all rounds, or once they don't help any more. The user
    /// can leave all of it at once.
    Left(Dispute),
    /// All notes that the question names, in its order.
    Notes(Vec<RefusedNote>),
    /// All files that the question names, in its order.
    Lost(Vec<AskedLoss>),
}

/// A file that may lack something of the main branch.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedLoss {
    pub file: LostFile,
    pub now: LossNow,
    /// Why the agent has left it so, if it says so.
    pub reason: Option<String>,
}

/// What a look into the work folder finds about it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LossNow {
    Lacks(LostChange),
    /// It lacks nothing any more.
    Nothing,
    /// The user has agreed to it as it is now.
    Agreed,
    /// Nobody could look, for this reason.
    Unread(String),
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
    /// `None` if it isn't about the app, or if nobody can read what the trial has shown.
    pub trial: Option<PointTrial>,
    /// The user has decided about it, but nobody can read any more what.
    pub is_answer_lost: bool,
    pub answers: PersonsAnswers,
    pub echo: Echo,
}

/// How an agent has seen a finding in the app, for whoever has to say if it is one.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointTrial {
    /// The program that tried, or `None` if nobody knows.
    pub by: Option<String>,
    /// What to do to see it, one after the other.
    pub steps: Vec<String>,
    /// What the app showed.
    pub output: Option<String>,
    /// There is a picture of it, which the page of the work can open.
    pub has_picture: bool,
    /// What the agent says that it has tried.
    pub checked: Vec<String>,
    /// How far the trial can be trusted. `None` if nobody can read it.
    pub about: Option<AboutTrial>,
}

/// Why the comment of an AI can hold the words of somebody else. Everybody can get a bot to
/// answer in a public repo, so elsewhere only `editor` can be there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Echo {
    /// Its author, if that is a bot that the settings don't name, or a person that they name
    /// and who isn't known to be allowed to change the repo. Only a bot has `[bot]` at the end.
    pub bot: Option<String>,
    /// The first one whose words it can have read in its thread, or in another one where it has
    /// said the same, and who isn't known to be allowed to change the repo.
    pub stranger: Option<String>,
    /// Who has changed its text on GitHub, if that was neither its author nor the user.
    pub editor: Option<String>,
}

impl Echo {
    pub fn is_possible(&self) -> bool {
        self.bot.is_some() || self.stranger.is_some() || self.editor.is_some()
    }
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
    /// The user has written it. Their words are in there only as long as nobody else has
    /// changed it.
    #[serde(default)]
    pub is_yours: bool,
    /// Who has changed its text on GitHub, if that was neither its author nor the user.
    pub editor: Option<String>,
    /// Of its author and whoever has changed it, the one who has less of a say.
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

impl Answerer {
    /// The one of both who has less of a say. An agent hears nobody who isn't known to be
    /// allowed to change the repo, but the user is asked about those who may be.
    #[must_use]
    pub fn weaker(self, other: Self) -> Self {
        let rank = |who| match who {
            Self::User => 0,
            Self::Writer => 1,
            Self::Unknown => 2,
            Self::Reader => 3,
        };
        if rank(other) > rank(self) {
            other
        } else {
            self
        }
    }
}

/// Its texts must not get into a log.
impl fmt::Debug for ToSettle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (what, count) = match &self.what {
            Unsettled::Weakened(changes) => ("weakened", changes.len()),
            Unsettled::Disputed(dispute) => ("disputed", dispute.points.len()),
            Unsettled::Left(dispute) => ("left", dispute.points.len()),
            Unsettled::Notes(notes) => ("notes", notes.len()),
            Unsettled::WrongWords(dispute) => ("wrong_words", dispute.points.len()),
            Unsettled::Lost(losses) => ("lost", losses.len()),
        };
        f.debug_struct("ToSettle")
            .field("since", &self.since)
            .field(what, &count)
            .finish_non_exhaustive()
    }
}
