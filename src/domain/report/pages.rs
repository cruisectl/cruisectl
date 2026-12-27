//! A report as pages: one for the whole period and one for each day.

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::{AgentTime, Day, Hours, Item, Report, StoryLine, Unread, Who};
use crate::domain::StoryKey;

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
    /// The whole period, and then each day in it, the newest one first. A day without
    /// anything has a page too.
    pub fn pages(&self, zone: &TimeZone) -> Vec<Page> {
        let days = self.period.days(zone);
        let whole = days.first().zip(days.last());
        let whole = whole.map(|(&first, &last)| Span::Whole { first, last });
        let spans = whole
            .into_iter()
            .chain(days.into_iter().rev().map(Span::Day));
        spans.map(|span| self.page(span, zone)).collect()
    }

    fn page(&self, span: Span, zone: &TimeZone) -> Page {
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
        Page {
            span,
            stories,
            unread: facts.unread.clone(),
        }
    }
}
