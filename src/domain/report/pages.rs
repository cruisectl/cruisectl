//! A report as pages: one for the whole period and one for each day.

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::{AgentTime, Day, Detail, Hours, Item, Missing, Report, StoryLine, Unread, Who};
use crate::domain::StoryKey;

const OTHER_ZONE: &str = "The engine has another time zone than this window, so the first and the \
    last day can lack some hours.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    Whole { first: Date, last: Date },
    Day(Date),
}

/// What was done in this span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub span: Span,
    /// Only stories with something, and at the end what belongs to none.
    pub stories: Vec<StoryPart>,
    /// What is missing in the report. Nobody knows on which days.
    pub unread: Vec<Unread>,
    /// Whether the first day of it had come when the report was made.
    pub has_come: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoryPart {
    pub story: Option<StoryLine>,
    /// What the user did, also together with an agent.
    pub mine: Vec<Item>,
    /// What agents did by themselves.
    pub agents: Vec<Item>,
    pub hours: Vec<Hours>,
    pub agent_time: Vec<AgentTime>,
}

impl Page {
    pub fn minutes(&self) -> u32 {
        sum(self.stories.iter().map(StoryPart::minutes))
    }

    /// What to say if there is no story in it.
    pub fn nothing(&self, detail: Detail) -> &'static str {
        match self.span {
            Span::Day(_) if !self.has_come => "This day hadn't come yet when the report was made.",
            Span::Whole { .. } if !self.has_come => {
                "These days hadn't come yet when the report was made."
            }
            _ if self.gaps(detail).is_empty() => "Nothing was found.",
            _ => "Nothing was found in what could be read.",
        }
    }
}

impl StoryPart {
    pub fn minutes(&self) -> u32 {
        sum(self.hours.iter().map(|hours| hours.minutes))
    }
}

pub(super) fn sum(minutes: impl Iterator<Item = u32>) -> u32 {
    minutes.fold(0, u32::saturating_add)
}

impl Span {
    /// What has no day belongs to the whole.
    fn has(self, day: Option<Date>) -> bool {
        match self {
            Self::Whole { first, last } => day.is_none_or(|day| first <= day && day <= last),
            Self::Day(own) => day == Some(own),
        }
    }
}

impl Item {
    pub fn day(&self, zone: &TimeZone) -> Option<Date> {
        self.at.map(|at| day_of(at, zone))
    }
}

impl Day {
    pub fn date(self, zone: &TimeZone) -> Date {
        match self {
            Self::At(at) => day_of(at, zone),
            Self::On(date) => date,
        }
    }
}

pub(super) fn day_of(at: Timestamp, zone: &TimeZone) -> Date {
    zone.to_datetime(at).date()
}

impl Report {
    pub fn has_day(&self, day: Date, zone: &TimeZone) -> bool {
        self.period.days(zone).contains(&day)
    }

    /// Whether all logged time in it could be read.
    pub fn has_all_hours(&self) -> bool {
        let lacks_some = |unread: &Unread| match unread.what {
            Missing::Hours => true,
            // Those of one repo have their hours all the same.
            Missing::Stories => unread.place.is_none(),
            _ => false,
        };
        !self.facts.unread.iter().any(lacks_some)
    }

    /// The whole period, and then each day in it, the newest one first. A day without
    /// anything has a page too. `made` is the day on which the sources were read.
    pub fn pages(&self, zone: &TimeZone, made: Date) -> Vec<Page> {
        let days = self.period.days(zone);
        let whole = days.first().zip(days.last());
        let whole = whole.map(|(&first, &last)| Span::Whole { first, last });
        let spans = whole
            .into_iter()
            .chain(days.into_iter().rev().map(Span::Day));
        spans.map(|span| self.page(span, zone, made)).collect()
    }

    fn page(&self, span: Span, zone: &TimeZone, made: Date) -> Page {
        let facts = &self.facts;
        let mut parts: BTreeMap<Option<&StoryKey>, StoryPart> = BTreeMap::new();
        for item in facts.items.iter().filter(|item| span.has(item.day(zone))) {
            let part = parts.entry(item.story.as_ref()).or_default();
            let list = match item.who {
                Who::Me | Who::With(_) => &mut part.mine,
                Who::Agent(_) => &mut part.agents,
            };
            list.push(item.clone());
        }
        for hours in &facts.hours {
            if span.has(Some(hours.day.date(zone))) {
                let part = parts.entry(Some(&hours.story)).or_default();
                part.hours.push(hours.clone());
            }
        }
        for time in &facts.agent_time {
            if span.has(Some(day_of(time.at, zone))) {
                let part = parts.entry(Some(&time.story)).or_default();
                part.agent_time.push(time.clone());
            }
        }

        let without_story = parts.remove(&None);
        let mut stories = Vec::new();
        for story in &facts.stories {
            stories.extend(parts.remove(&Some(&story.key)).map(|part| StoryPart {
                story: Some(story.clone()),
                ..part
            }));
        }
        // Stories that no source describes.
        stories.extend(parts.into_iter().map(|(key, part)| StoryPart {
            story: key.map(|key| StoryLine {
                key: key.clone(),
                title: None,
                link: None,
            }),
            ..part
        }));
        stories.extend(without_story);
        let (Span::Whole { first, .. } | Span::Day(first)) = span;
        let other_zone = (!self.period.is_whole(zone)).then(|| Unread {
            what: Missing::Something,
            place: None,
            why: OTHER_ZONE.into(),
        });
        Page {
            span,
            stories,
            unread: facts.unread.iter().cloned().chain(other_zone).collect(),
            has_come: first <= made,
        }
    }
}
