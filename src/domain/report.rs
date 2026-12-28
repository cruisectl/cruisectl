//! What was done in some days, by the user and by agents.
//!
//! Each source gives its [`Facts`]. A [`Report`] has them together, and what was done
//! only once, even if several sources know of it.
//! Hours come only from logged time or from what the user has entered: nothing here
//! works them out from anything else.

use std::ops::Range;

use jiff::civil::Date;
use jiff::fmt::temporal::{DateTimeParser, DateTimePrinter};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use thiserror::Error;

mod csv;
mod item;
mod markdown;
mod merge;
mod pages;
mod pairs;
#[cfg(test)]
mod tests;
mod told;
mod words;

pub use csv::csv;
pub use item::{
    AgentTime, Day, Done, Hours, HoursSource, Item, Missing, Place, PrNames, Source, StoryLine, To,
    Unread, Who,
};
pub use markdown::markdown;
pub(in crate::domain) use markdown::only_text as plain_in_markdown;
pub use pages::{Page, Span, StoryPart};
pub use told::{PageToTell, StoryToTell, ToldPage, ToldSentence};
pub(super) use words::one_line;

/// A quarter of a year.
pub const MOST_DAYS: i64 = 92;
/// The day may be longer on which clocks go back.
const LONGEST: SignedDuration = SignedDuration::from_hours(24 * MOST_DAYS + 1);

/// How far our clock and that of a service can be apart for the same thing, with the way
/// to the service in between.
const NEAR: SignedDuration = SignedDuration::from_mins(2);

/// What somebody wants a report about.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReportOf {
    /// All days of this sprint, as they are in this time zone. If it is still open, they end
    /// today.
    Sprint(u64, Zone),
    Days(Period),
}

/// The time zone of a window. The engine can have another one, such as the one from before
/// a journey. `None` if it has no name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Zone(Option<String>);

impl Zone {
    pub fn of(zone: &TimeZone) -> Self {
        Self(DateTimePrinter::new().time_zone_to_string(zone).ok())
    }

    /// `None` if this computer doesn't know it.
    pub fn find(&self) -> Option<TimeZone> {
        let name = self.0.as_deref()?;
        DateTimeParser::new().parse_time_zone(name).ok()
    }
}

/// The time that a report is about. It has only whole days in the time zone of the user:
/// otherwise a page would lack a part of its day without a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    fn between(from: Timestamp, until: Timestamp) -> Result<Self, PeriodProblem> {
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

    /// All days that have something of this time, such as those of a sprint, which seldom
    /// starts at midnight. `ends` is the first moment that doesn't belong to it.
    pub fn around(
        starts: Timestamp,
        ends: Timestamp,
        zone: &TimeZone,
    ) -> Result<Self, PeriodProblem> {
        if ends <= starts {
            return Err(PeriodProblem::Backwards);
        }
        let day = |at: Timestamp| zone.to_datetime(at).date();
        let last = day(ends - SignedDuration::from_nanos(1));
        Self::of_days(day(starts), last, zone)
    }

    /// The same, but of a time that is too long only the last days. Then this is `true`.
    pub fn end_of(
        starts: Timestamp,
        ends: Timestamp,
        zone: &TimeZone,
    ) -> Result<(Self, bool), PeriodProblem> {
        match Self::around(starts, ends, zone) {
            Err(PeriodProblem::TooLong) => {
                let last = zone
                    .to_datetime(ends - SignedDuration::from_nanos(1))
                    .date();
                let first = last.checked_sub(jiff::Span::new().days(MOST_DAYS - 1));
                let first = first.map_err(|_| PeriodProblem::TooFar)?;
                Ok((Self::of_days(first, last, zone)?, true))
            }
            period => Ok((period?, false)),
        }
    }

    pub fn starts(&self) -> Timestamp {
        self.from
    }

    /// The first moment that doesn't belong to it.
    pub fn ends(&self) -> Timestamp {
        self.until
    }

    /// What each source has to read. It is a little more than the period, because one source
    /// can have something just before midnight that another one has just after it.
    pub fn to_read(&self) -> Range<Timestamp> {
        let start = self.from.checked_sub(NEAR).unwrap_or(Timestamp::MIN);
        let end = self.until.checked_add(NEAR).unwrap_or(Timestamp::MAX);
        start..end
    }

    pub fn contains(&self, at: Timestamp) -> bool {
        self.from <= at && at < self.until
    }

    /// Whether it begins and ends with a day of this time zone.
    fn is_whole(&self, zone: &TimeZone) -> bool {
        Self::around(self.from, self.until, zone) == Ok(*self)
    }

    /// All of its days, in their order.
    fn days(&self, zone: &TimeZone) -> Vec<Date> {
        let day = |at: Timestamp| zone.to_datetime(at).date();
        let last = day(self.until - SignedDuration::from_nanos(1));
        let days = day(self.from).series(jiff::Span::new().days(1));
        days.take_while(|day| *day <= last).collect()
    }
}

/// What one source knows about [`Period::to_read`]. Less isn't enough: the work of an agent
/// around midnight could become the user's, and count for two days.
///
/// Whatever a source could not read has to be in `unread`, since a report can't notice by
/// itself that something is missing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    pub stories: Vec<StoryLine>,
    pub items: Vec<Item>,
    /// What was undone, and the undoing itself, as our log has them. A report has neither,
    /// even if a service still tells of both.
    pub undone: Vec<Item>,
    /// Two that are equal both count, so a source must not give the same one twice.
    pub hours: Vec<Hours>,
    /// As for the hours.
    pub agent_time: Vec<AgentTime>,
    pub unread: Vec<Unread>,
    /// Only for the question who may read the report.
    pub names: Vec<PrNames>,
}

/// Everything that was done in a period.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub period: Period,
    pub facts: Facts,
}

/// How much of it others get to see.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Detail {
    All,
    /// Without agents, commit IDs, names of repos and links to them. It still tells what
    /// kind of thing could not be read.
    ForClient,
}
