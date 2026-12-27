//! What was done in some days, by the user and by agents.
//!
//! Each source gives its [`Facts`]. A [`Report`] has them together, and everything once.
//! Hours come only from logged time or from what the user has entered: nothing here
//! works them out from anything else.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use thiserror::Error;

mod csv;
mod item;
mod markdown;
mod merge;
mod pages;
#[cfg(test)]
mod tests;
mod words;

pub use csv::csv;
pub use item::{
    AgentTime, Day, Done, Hours, HoursSource, Item, Place, Source, StoryLine, Unread, Who,
};
pub use markdown::markdown;
pub use pages::{Page, Span, StoryPart};

/// A quarter of a year.
const MOST_DAYS: i64 = 92;
/// The day may be longer on which clocks go back.
const LONGEST: SignedDuration = SignedDuration::from_hours(24 * MOST_DAYS + 1);

/// The time that a report is about. It is never empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Ends")]
pub struct Period {
    from: Timestamp,
    until: Timestamp,
}

/// A period as it is saved and sent, before anybody has checked it.
#[derive(Deserialize)]
struct Ends {
    from: Timestamp,
    until: Timestamp,
}

impl TryFrom<Ends> for Period {
    type Error = PeriodProblem;

    fn try_from(ends: Ends) -> Result<Self, PeriodProblem> {
        Self::between(ends.from, ends.until)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum PeriodProblem {
    #[error("The last day has to be the first one or come after it.")]
    Backwards,
    #[error("A report can cover {MOST_DAYS} days at most. Choose fewer days.")]
    TooLong,
    #[error("This date is too far away. Choose another one.")]
    TooFar,
}

impl Period {
    /// `until` is the first moment that doesn't belong to it.
    pub fn between(from: Timestamp, until: Timestamp) -> Result<Self, PeriodProblem> {
        if until <= from {
            return Err(PeriodProblem::Backwards);
        }
        if until.duration_since(from) > LONGEST {
            return Err(PeriodProblem::TooLong);
        }
        Ok(Self { from, until })
    }

    /// From the start of the first day to the end of the last one.
    pub fn of_days(first: Date, last: Date, zone: &TimeZone) -> Result<Self, PeriodProblem> {
        let start = |day: Date| {
            let start = zone.to_timestamp(day.at(0, 0, 0, 0));
            start.map_err(|_| PeriodProblem::TooFar)
        };
        if last < first {
            return Err(PeriodProblem::Backwards);
        }
        let next = last.tomorrow().map_err(|_| PeriodProblem::TooFar)?;
        Self::between(start(first)?, start(next)?)
    }

    pub fn starts(&self) -> Timestamp {
        self.from
    }

    /// The first moment that doesn't belong to it.
    pub fn ends(&self) -> Timestamp {
        self.until
    }

    pub fn contains(&self, at: Timestamp) -> bool {
        self.from <= at && at < self.until
    }

    /// All of its days, in their order. The first and the last one can be there in part.
    fn days(&self, zone: &TimeZone) -> Vec<Date> {
        let day = |at: Timestamp| zone.to_datetime(at).date();
        let last = day(self.until - SignedDuration::from_nanos(1));
        let days = day(self.from).series(jiff::Span::new().days(1));
        days.take_while(|day| *day <= last).collect()
    }
}

/// What one source knows. Whatever it could not read has to be in `unread`: a report can't
/// notice by itself that something is missing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    pub stories: Vec<StoryLine>,
    pub items: Vec<Item>,
    pub hours: Vec<Hours>,
    pub agent_time: Vec<AgentTime>,
    pub unread: Vec<Unread>,
}

/// Everything that was done in a period, once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub period: Period,
    pub facts: Facts,
}

/// How much of it others get to see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    All,
    /// Without agents, commit IDs, names of repos and links to them.
    ForClient,
}
