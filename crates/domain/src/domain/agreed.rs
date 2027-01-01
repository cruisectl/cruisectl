//! How each criterion of a story will be checked, agreed on before an agent builds it.
//!
//! The criteria come from the story and never from an agent. An agent only names one by its
//! number and says how to check it, so it can't drop, join or reword any. If an answer leaves
//! one out, the others still count, and the user hears of the one that is missing. Only an
//! answer to the words of the user has to be whole, since nobody reads those checks again.
//!
//! The agent that plans proposes a check for each criterion. The one that reviews may object
//! to each of them once, and the first one answers once: it keeps its check, and the user
//! decides, or it gives another one. That one goes on without a question, but it isn't agreed,
//! since the reviewer only reads it with the finished change. What the user says counts more
//! than both, and nobody asks about it again. If they say it in words, the agent that plans
//! makes a check of them.

mod answers;
#[cfg(test)]
mod tests;
mod way;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use super::proof::{CheckBy, CriterionId, Fit, SeenCheck, Target};
use super::review::Said;
pub use answers::{
    Answers, NoAnswer, NotWhole, accepted, checks_shape, objections_shape, read_checks,
    read_objections, read_repeated_checks, read_replies, replies_shape, told, unanswered,
};
pub use way::{NoWay, Way};

/// One point for each criterion of the story, in its order. Two criteria with the same text
/// are one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[must_use]
pub struct Agreed {
    points: Vec<Point>,
    /// What the user has decided about criteria that the story doesn't have now. It counts
    /// again if they come back.
    gone: Vec<Point>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    /// The words of the story.
    criterion: String,
    state: State,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    /// Nobody has said how to check it.
    Open,
    /// No agent could say it, so the user decides.
    NotProposed,
    /// The reviewer hasn't read it.
    Proposed(Way),
    /// The reviewer objects, and the agent that plans hasn't answered.
    Objected { way: Way, objection: Said },
    /// Nobody has read the check, so the user decides.
    NotRead(Way),
    /// The agent that plans keeps its check, so the user decides.
    Disputed {
        way: Way,
        objection: Said,
        /// Why it does. `None` if it gave no answer.
        reason: Option<Said>,
    },
    /// The agent that plans gave this check instead of another one after an objection. The
    /// reviewer hasn't read it before the build, so it is not agreed. Say so where you show or
    /// use it.
    Changed {
        way: Way,
        /// What the reviewer had against the check before.
        objection: Said,
        reason: Option<Said>,
    },
    /// The reviewer has nothing against it.
    Settled(Way),
    /// The user wants it this way.
    ByUser(Way),
    /// The user has gone on without a check, so nobody asks again.
    Without,
    /// The user has said in their own words what they want, and the agent that plans has to put
    /// that into a check. This is what there was before.
    Told {
        way: Option<Way>,
        objection: Option<Said>,
    },
    /// What the agent that plans has made of the words of the user. The reviewer doesn't get
    /// it before the build, since it doesn't know these words, and nobody asks the user about it
    /// again.
    AsTold(Way),
}

/// What has to happen next, the first one first. The user comes last, and so gets a single
/// question about all that is left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Left {
    /// The agent that plans proposes a check.
    Check,
    /// The reviewer reads it.
    Reading,
    /// The agent that plans answers an objection.
    Reply,
    /// The user decides.
    Decision,
    Nothing,
}

impl Agreed {
    pub fn of(criteria: &[String]) -> Self {
        Self::default().for_story(criteria)
    }

    /// The list for the criteria that the story has now. Those that are new or have another
    /// text are open, and the others stay as they are. Don't call it if nobody could read the
    /// criteria.
    pub fn for_story(self, criteria: &[String]) -> Self {
        let known = self.points.into_iter().chain(self.gone);
        let mut known: BTreeMap<CriterionId, Point> =
            known.map(|point| (point.id(), point)).collect();
        let mut seen = BTreeSet::new();
        let mut points = Vec::new();
        for criterion in criteria {
            let id = CriterionId::of(criterion);
            let state = known.remove(&id).map_or(State::Open, |point| point.state);
            if seen.insert(id) {
                let criterion = criterion.clone();
                points.push(Point { criterion, state });
            }
        }
        let mut gone: Vec<Point> = known.into_values().collect();
        gone.retain(|point| {
            matches!(
                point.state,
                State::ByUser(_) | State::AsTold(_) | State::Without
            )
        });
        Self { points, gone }
    }

    pub fn points(&self) -> &[Point] {
        &self.points
    }

    pub fn left(&self) -> Left {
        let left = self.points.iter().map(Point::left);
        left.min().unwrap_or(Left::Nothing)
    }

    /// The points that this is left for, each with its number in the list, from 1. An answer
    /// has to name exactly these.
    pub fn waiting_for(&self, left: Left) -> Vec<(u64, &Point)> {
        let points = (1..).zip(&self.points);
        points.filter(|(_, point)| point.left() == left).collect()
    }

    /// Takes in what an agent has answered. A point that has changed since the agent was asked
    /// stays as it is.
    pub fn with(mut self, answers: &Answers) -> Self {
        let answers = answers.0.iter();
        let answers: BTreeMap<_, _> = answers.map(|answer| (&answer.criterion, answer)).collect();
        for point in &mut self.points {
            let answer = answers.get(&point.id());
            if let Some(answer) = answer.filter(|answer| answer.was == point.state) {
                point.state = answer.now.clone();
            }
        }
        self
    }

    /// The check that the user wants, whatever the agents say. `None` if the story doesn't have
    /// this criterion any more.
    pub fn decided(mut self, criterion: &CriterionId, way: Way) -> Option<Self> {
        let mut points = self.points.iter_mut();
        let point = points.find(|point| point.id() == *criterion)?;
        point.state = State::ByUser(way);
        Some(self)
    }
}

impl Point {
    pub fn id(&self) -> CriterionId {
        CriterionId::of(&self.criterion)
    }

    /// As the story has it, because the ID comes from it. Clean it before you show it.
    pub fn criterion(&self) -> &str {
        &self.criterion
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// `None` if there is none that counts.
    pub fn way(&self) -> Option<&Way> {
        match &self.state {
            State::Open | State::NotProposed | State::Without | State::Told { .. } => None,
            State::Proposed(way)
            | State::NotRead(way)
            | State::Objected { way, .. }
            | State::Disputed { way, .. }
            | State::Changed { way, .. }
            | State::Settled(way)
            | State::ByUser(way)
            | State::AsTold(way) => Some(way),
        }
    }

    /// The check, if nobody has to say anything about it any more.
    pub fn settled(&self) -> Option<&Way> {
        self.way().filter(|_| self.left() == Left::Nothing)
    }

    /// The check as it stands beside the proof. The first of these targets is the shown one. The
    /// others show the criterion too, so it is enough if one of them is the planned one. `told` is
    /// the check that the reviewer got, who names the targets.
    pub fn beside(&self, targets: &[&Target], told: Option<&Way>) -> SeenCheck {
        let (way, by) = match &self.state {
            State::Settled(way) => (way, CheckBy::Agents),
            State::ByUser(way) => (way, CheckBy::User),
            State::AsTold(way) => (way, CheckBy::AfterAnswer),
            State::Changed { way, .. } => (way, CheckBy::AfterObjection),
            State::Without => return SeenCheck::Without,
            State::Open => return SeenCheck::Missing,
            State::NotProposed
            | State::Proposed(_)
            | State::Objected { .. }
            | State::NotRead(_)
            | State::Disputed { .. }
            | State::Told { .. } => return SeenCheck::Open,
        };
        let is_told = told.is_some_and(|told| told.is_same(way));
        let fit = |target| {
            if is_told {
                way.fit(target)
            } else {
                Fit::NotCompared
            }
        };
        let mut fits = targets.iter().map(|target| fit(target));
        SeenCheck::Planned {
            way: way.seen(),
            by,
            fit: if fits.clone().any(|fit| fit == Fit::Fits) {
                Some(Fit::Fits)
            } else {
                fits.next()
            },
        }
    }

    pub fn left(&self) -> Left {
        match self.state {
            State::Open | State::Told { .. } => Left::Check,
            State::Proposed(_) => Left::Reading,
            State::Objected { .. } => Left::Reply,
            State::NotProposed | State::NotRead(_) | State::Disputed { .. } => Left::Decision,
            State::Changed { .. }
            | State::Settled(_)
            | State::ByUser(_)
            | State::Without
            | State::AsTold(_) => Left::Nothing,
        }
    }
}

/// Leaves out the criterion, because a story can be confidential.
impl fmt::Debug for Point {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Point")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}
