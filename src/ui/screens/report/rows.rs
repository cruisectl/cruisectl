//! The rows of a page: what could not be read, and then what was done for each story.

use std::collections::HashMap;

use jiff::tz::TimeZone;
use jiff::{Timestamp, civil::Date};
use ratatui::text::Span as Words;

use super::super::list::Entry;
use super::super::table::Group;
use crate::domain::report::{
    AgentTime, Day, Detail, Done, Hours, HoursSource, Item, Page, Place, Span, StoryPart, Who,
};
use crate::domain::{PrId, StoryKey, work_time};
use crate::ui::hits::{RowId, Spot};
use crate::ui::signs::LOOK;
use crate::ui::text::{clean, fit, width};
use crate::ui::theme::Theme;

/// Between the key of a story, its title and its time.
const GAP: usize = 2;

pub(super) struct Row {
    id: RowId,
    /// The time on the page of a day, and the day on the one of all days.
    when: String,
    text: String,
    /// The agent, if it wasn't the user alone.
    who: String,
    is_gap: bool,
    pub story: Option<StoryKey>,
    pub day: Option<Date>,
    /// If it is about time of work.
    pub hours: Option<Hours>,
    /// How many rows before this one have the same hours. A client reads the same in others
    /// too.
    pub nth_hours: usize,
    title: String,
    pub pr: Option<PrId>,
    pub link: Option<String>,
}

impl Entry for Row {
    type Id = RowId;

    fn id(&self) -> RowId {
        self.id.clone()
    }

    fn spot(&self) -> Spot {
        Spot::Done(self.id.clone())
    }

    fn texts(&self) -> Vec<&str> {
        let key = self.story.as_ref().map_or("", |key| &key.0);
        vec![&self.text, &self.who, key, &self.title]
    }
}

impl Row {
    pub fn cells(&self, theme: Theme) -> Vec<Words<'static>> {
        let when = if self.is_gap {
            Words::styled(LOOK, theme.warning())
        } else {
            Words::styled(self.when.clone(), theme.dim())
        };
        vec![
            when,
            Words::raw(self.text.clone()),
            Words::styled(self.who.clone(), theme.dim()),
        ]
    }

    fn new(when: String, text: String) -> Self {
        Self {
            // The other parts come once all rows are there.
            id: RowId {
                part: String::new(),
                offset: 0,
                text: String::new(),
            },
            when,
            text,
            who: String::new(),
            is_gap: false,
            story: None,
            day: None,
            hours: None,
            nth_hours: 0,
            title: String::new(),
            pr: None,
            link: None,
        }
    }
}

/// `room` is how many columns a heading has.
pub(super) fn groups(page: &Page, detail: Detail, zone: &TimeZone, room: usize) -> Vec<Group<Row>> {
    let gaps = page.gaps(detail).into_iter().map(|gap| Row {
        is_gap: true,
        ..Row::new(String::new(), gap)
    });
    let gaps: Vec<Row> = gaps.collect();
    let writer = Writer { page, detail, zone };
    let stories = page.stories.iter().filter(|part| !part.is_empty(detail));
    let mut groups: Vec<_> = stories.map(|part| writer.group(part, room)).collect();
    if !gaps.is_empty() {
        if groups.is_empty() {
            groups.push(Group {
                name: "What was done".into(),
                note: String::new(),
                entries: Vec::new(),
                empty: page.nothing(detail),
            });
        }
        let missing = Group {
            name: "Could not be read".into(),
            note: String::new(),
            entries: gaps,
            empty: "",
        };
        groups.insert(0, missing);
    }
    number(&mut groups);
    groups
}

/// The same thing can be there twice, and the cursor has to know which one it is on.
fn number(groups: &mut [Group<Row>]) {
    let mut seen: HashMap<(String, String), usize> = HashMap::new();
    let mut before: Vec<Hours> = Vec::new();
    for row in groups.iter_mut().flat_map(|group| &mut group.entries) {
        let part = row
            .story
            .as_ref()
            .map_or(String::new(), |key| key.0.clone());
        let text = format!("{} {} {}", row.when, row.text, row.who);
        let count = seen.entry((part.clone(), text.clone())).or_default();
        row.id = RowId {
            part,
            offset: *count,
            text,
        };
        *count += 1;
        if let Some(hours) = &row.hours {
            row.nth_hours = before.iter().filter(|other| *other == hours).count();
            before.push(hours.clone());
        }
    }
}

struct Writer<'a> {
    page: &'a Page,
    detail: Detail,
    zone: &'a TimeZone,
}

impl Writer<'_> {
    fn group(&self, part: &StoryPart, room: usize) -> Group<Row> {
        let story = part.story.as_ref();
        let title = story.and_then(|story| story.title.as_deref());
        let title = title.map_or(String::new(), clean);
        let (mine, agents) = part.lists(self.detail);
        let done = mine.into_iter().chain(agents).map(|item| self.item(item));
        let hours = part.hours.iter().map(|hours| self.hours(hours));
        let ran = part.running(self.detail).iter().map(|time| self.ran(time));
        let entries = done.chain(hours).chain(ran).map(|row| Row {
            story: story.map(|story| story.key.clone()),
            title: title.clone(),
            link: row
                .link
                .or_else(|| story.and_then(|story| story.link.clone())),
            ..row
        });
        let note = match part.minutes() {
            0 => String::new(),
            minutes => format!("{} of work", work_time(minutes)),
        };
        let name = match story {
            None => "Without a story".into(),
            Some(story) => {
                let key = clean(&story.key.0);
                let used = width(&key) + 2 * GAP + width(&note);
                let title = fit(&title, room.saturating_sub(used));
                format!("{key}{}{title}", " ".repeat(GAP)).trim_end().into()
            }
        };
        Group {
            name,
            note,
            entries: entries.collect(),
            empty: "",
        }
    }

    fn item(&self, item: &Item) -> Row {
        let (what, title) = item.deed(self.detail);
        let text = title.map_or(what.clone(), |title| format!("{what}: {title}"));
        let who = match (&item.who, self.detail) {
            (Who::Me, _) | (_, Detail::ForClient) => String::new(),
            (Who::Agent(agent), Detail::All) => clean(agent),
            (Who::With(agent), Detail::All) => format!("with {}", clean(agent)),
        };
        let link = match self.detail {
            Detail::All => item.link.clone(),
            Detail::ForClient => None,
        };
        Row {
            who,
            pr: pr_of(&item.done),
            link,
            day: item.day(self.zone),
            ..Row::new(self.when(item.at), text)
        }
    }

    fn hours(&self, hours: &Hours) -> Row {
        let time = work_time(hours.minutes);
        let text = match (hours.source, self.detail) {
            (_, Detail::ForClient) => format!("{time} of work"),
            (HoursSource::Jira, Detail::All) => format!("Logged {time}"),
            (HoursSource::Typed, Detail::All) => format!("{time} of work, not logged in Jira"),
            (HoursSource::Unclear, Detail::All) => {
                format!("{time} of work, unclear whether Jira has it")
            }
        };
        let when = match hours.day {
            Day::At(at) => self.when(Some(at)),
            Day::On(day) if self.is_for_all() => short(day),
            Day::On(_) => String::new(),
        };
        Row {
            day: Some(hours.day.date(self.zone)),
            hours: Some(hours.clone()),
            ..Row::new(when, text)
        }
    }

    fn ran(&self, time: &AgentTime) -> Row {
        Row {
            who: clean(&time.agent),
            day: Some(self.zone.to_datetime(time.at).date()),
            ..Row::new(self.when(Some(time.at)), time.text())
        }
    }

    fn is_for_all(&self) -> bool {
        matches!(self.page.span, Span::Whole { .. })
    }

    fn when(&self, at: Option<Timestamp>) -> String {
        let Some(at) = at else {
            return "no day".into();
        };
        let at = self.zone.to_datetime(at);
        if self.is_for_all() {
            short(at.date())
        } else {
            at.strftime("%H:%M").to_string()
        }
    }
}

fn short(day: Date) -> String {
    day.strftime("%-d %b").to_string()
}

fn pr_of(done: &Done) -> Option<PrId> {
    match done {
        Done::Opened { pr, .. }
        | Done::Merged { pr, .. }
        | Done::Reviewed { pr, .. }
        | Done::Answered(Place::Pr(pr)) => Some(pr.clone()),
        Done::Moved(_)
        | Done::Committed { .. }
        | Done::Answered(Place::Story)
        | Done::Deployed { .. } => None,
    }
}
