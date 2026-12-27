//! How each criterion of a story will be checked, agreed on before an agent builds it.
//!
//! The criteria come from the story and never from an agent. An agent only names one by its
//! number and says how to check it, so it can't drop, join or reword any. An answer that
//! leaves one out counts as none.
//!
//! The agent that plans proposes a check for each criterion. The one that reviews may object
//! to each of them once, and the first one answers once. The user decides about what they
//! still don't agree on. What the user says counts more than both, and nobody asks about it
//! again.

mod answers;
#[cfg(test)]
mod tests;
mod way;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use super::proof::CriterionId;
use super::review::Said;
pub use answers::{
    Answers, NoAnswer, checks_shape, objections_shape, read_checks, read_objections, read_replies,
    replies_shape,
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
    /// The reviewer hasn't read it.
    Proposed(Way),
    /// The reviewer objects, and the agent that plans hasn't answered.
    Objected { way: Way, objection: Said },
    /// The agent that plans keeps its check.
    Disputed {
        way: Way,
        objection: Said,
        /// Why it does. `None` if it gave no answer.
        reason: Option<Said>,
    },
    Settled {
        way: Way,
        /// Why the reviewer didn't want the check before this one. It has not read this one.
        instead: Option<Said>,
    },
    /// The user wants it this way.
    ByUser(Way),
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
        gone.retain(|point| matches!(point.state, State::ByUser(_)));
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
    pub fn with(self, answers: &Answers) -> Self {
        let answers = answers.0.iter();
        let answers: BTreeMap<_, _> = answers.map(|answer| (&answer.criterion, answer)).collect();
        self.each(|point| match answers.get(&point.id()) {
            Some(answer) if answer.was == point.state => answer.now.clone(),
            _ => point.state,
        })
    }

    /// Leaves the objections to the user that the agent that plans gives no answer to.
    pub fn without_replies(self) -> Self {
        self.each(|point| match point.state {
            State::Objected { way, objection } => State::Disputed {
                way,
                objection,
                reason: None,
            },
            state => state,
        })
    }

    /// The check that the user wants, whatever the agents say. `None` if the story doesn't have
    /// this criterion any more.
    pub fn decided(mut self, criterion: &CriterionId, way: Way) -> Option<Self> {
        let mut points = self.points.iter_mut();
        let point = points.find(|point| point.id() == *criterion)?;
        point.state = State::ByUser(way);
        Some(self)
    }

    fn each(self, state: impl Fn(Point) -> State) -> Self {
        let points = self.points.into_iter().map(|point| Point {
            criterion: point.criterion.clone(),
            state: state(point),
        });
        Self {
            points: points.collect(),
            ..self
        }
    }
}

impl Point {
    pub fn id(&self) -> CriterionId {
        CriterionId::of(&self.criterion)
    }

    pub fn criterion(&self) -> &str {
        &self.criterion
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// `None` if nobody has proposed any.
    pub fn way(&self) -> Option<&Way> {
        match &self.state {
            State::Open => None,
            State::Proposed(way)
            | State::Objected { way, .. }
            | State::Disputed { way, .. }
            | State::Settled { way, .. }
            | State::ByUser(way) => Some(way),
        }
    }

    pub fn left(&self) -> Left {
        match self.state {
            State::Open => Left::Check,
            State::Proposed(_) => Left::Reading,
            State::Objected { .. } => Left::Reply,
            State::Disputed { .. } => Left::Decision,
            State::Settled { .. } | State::ByUser(_) => Left::Nothing,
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
