//! Hours that the user has entered in the report. They live as long as the window. What Jira
//! has by now comes from there, and each hour counts once.

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use uuid::Uuid;

use crate::domain::report::{Day, Hours, HoursSource, Missing, Report, Span, StoryLine, Unread};
use crate::domain::{PostInput, StoryKey, work_time};
use crate::ui::text::clean;

/// So long, the search of Jira can lack what it has just got.
const SEARCH_IS_LATE: SignedDuration = SignedDuration::from_mins(2);

#[derive(Clone, Debug)]
pub struct EnteredHours {
    pub id: Uuid,
    pub story: StoryLine,
    pub day: Date,
    pub minutes: u32,
    /// As it was typed, for the next time that its form opens.
    pub input: PostInput,
    pub state: EnteredState,
    /// Whether a file has them.
    is_saved: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnteredState {
    /// Only this window knows them.
    Here,
    /// They were sent, and nobody knows what became of them. `others` is how many entries
    /// that look the same Jira had before.
    Sent {
        post: Uuid,
        others: usize,
    },
    Logged {
        at: Timestamp,
        others: usize,
    },
}

impl EnteredHours {
    pub fn new(story: StoryLine, day: Date, minutes: u32, input: PostInput) -> Self {
        Self {
            id: Uuid::new_v4(),
            story,
            day,
            minutes,
            input,
            state: EnteredState::Here,
            is_saved: false,
        }
    }

    /// Such as `2h on PAY-142`.
    pub fn name(&self) -> String {
        format!(
            "{} on {}",
            work_time(self.minutes),
            clean(&self.story.key.0)
        )
    }

    fn hours(&self) -> Hours {
        Hours {
            story: self.story.key.clone(),
            day: Day::On(self.day),
            minutes: self.minutes,
            source: match self.state {
                EnteredState::Logged { .. } => HoursSource::Jira,
                EnteredState::Here | EnteredState::Sent { .. } => HoursSource::Typed,
            },
        }
    }

    /// How many entries that look the same Jira has in this report. The time of the day
    /// doesn't count, since the engine can have another time zone.
    fn others_in(&self, report: &Report, zone: &TimeZone) -> usize {
        let is_same = |hours: &&Hours| {
            hours.source == HoursSource::Jira
                && hours.story == self.story.key
                && hours.minutes == self.minutes
                && hours.day.date(zone) == self.day
        };
        report.facts.hours.iter().filter(is_same).count()
    }

    /// Whether the report lacks them. It was asked for at this time.
    fn is_missing_in(&self, report: &Report, asked: Timestamp, zone: &TimeZone) -> bool {
        match self.state {
            EnteredState::Here => true,
            EnteredState::Sent { others, .. } => self.others_in(report, zone) <= others,
            EnteredState::Logged { at, others } => {
                asked <= at + SEARCH_IS_LATE && self.others_in(report, zone) <= others
            }
        }
    }
}

/// All of them.
#[derive(Debug, Default)]
pub struct HoursByHand {
    entries: Vec<EnteredHours>,
    /// Another number after each change.
    pub(super) version: u64,
}

impl HoursByHand {
    /// Adds them, or puts them in the place of others.
    pub fn put(&mut self, entry: EnteredHours, instead_of: Option<Uuid>) {
        self.version += 1;
        let old = self.entries.iter_mut();
        match old.into_iter().find(|old| Some(old.id) == instead_of) {
            Some(old) => *old = entry,
            None => self.entries.push(entry),
        }
    }

    pub fn take_out(&mut self, id: Uuid) {
        self.version += 1;
        self.entries.retain(|entry| entry.id != id);
    }

    /// Jira has what this draft was about.
    pub fn note_logged(&mut self, post: Uuid, now: Timestamp) {
        self.version += 1;
        for entry in &mut self.entries {
            if let EnteredState::Sent { post: sent, others } = entry.state
                && sent == post
            {
                entry.state = EnteredState::Logged { at: now, others };
            }
        }
    }

    pub fn note_saved(&mut self, ids: &[Uuid]) {
        for entry in &mut self.entries {
            entry.is_saved |= ids.contains(&entry.id);
        }
    }

    /// Whether there was something that is nowhere else.
    pub fn forget(&mut self) -> bool {
        let is_lost = !self.unsaved().is_empty();
        self.version += 1;
        self.entries.clear();
        is_lost
    }

    /// The stories with hours that only this window has, each once.
    pub fn unsaved(&self) -> Vec<&StoryKey> {
        let mut keys = Vec::new();
        for entry in &self.entries {
            let is_in_jira = matches!(entry.state, EnteredState::Logged { .. });
            let key = &entry.story.key;
            if !is_in_jira && !entry.is_saved && !keys.contains(&key) {
                keys.push(key);
            }
        }
        keys
    }

    /// Those that a page with these days has.
    pub fn on(&self, span: Span) -> Vec<Uuid> {
        let is_on = |entry: &&EnteredHours| match span {
            Span::Whole { first, last } => first <= entry.day && entry.day <= last,
            Span::Day(day) => entry.day == day,
        };
        self.entries.iter().filter(is_on).map(|x| x.id).collect()
    }

    /// The ones in this row, of which several can look the same.
    pub fn find(&self, row: &Hours) -> Option<&EnteredHours> {
        let is_typed = row.source == HoursSource::Typed;
        let mut entries = self.entries.iter();
        entries.find(|entry| is_typed && entry.hours() == *row)
    }

    /// How often Jira has the same in this report already.
    pub fn others(entry: &EnteredHours, report: Option<&Report>, zone: &TimeZone) -> usize {
        report.map_or(0, |report| entry.others_in(report, zone))
    }

    /// The report with what it lacks. It was asked for at this time.
    pub(super) fn add_to(&self, report: &Report, asked: Timestamp, zone: &TimeZone) -> Report {
        let mut whole = report.clone();
        let facts = &mut whole.facts;
        for entry in &self.entries {
            if !entry.is_missing_in(report, asked, zone) {
                continue;
            }
            facts.hours.push(entry.hours());
            let key = &entry.story.key;
            if facts.stories.iter().all(|story| story.key != *key) {
                facts.stories.push(entry.story.clone());
            }
            if let EnteredState::Sent { .. } = entry.state {
                facts.unread.push(Unread {
                    what: Missing::Hours,
                    place: None,
                    why: format!(
                        "It's unclear whether Jira has {}. Here it counts as not logged.",
                        entry.name()
                    ),
                });
            }
        }
        whole
    }
}
