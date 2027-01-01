//! The rows: what could not be read, the slides in their order, and all other stories.

use std::collections::HashMap;
use std::path::Path;

use ratatui::text::Span as Words;

use super::super::list::Entry;
use super::super::table::Group;
use crate::domain::StoryKey;
use crate::domain::report::{Detail, StoryLine};
use crate::domain::slides::{Deck, DemoMaterial, Slide, SlideChoice, StoryState, suggest};
use crate::ui::hits::{RowId, Spot};
use crate::ui::signs::LOOK;
use crate::ui::text::clean;
use crate::ui::theme::Theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Gaps,
    Slides,
    /// The user has chosen them, but they don't surely count as finished now.
    Dropped,
    Also,
    Unknown,
    Next,
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Self::Gaps => "Could not be read",
            Self::Slides => "Slides",
            Self::Dropped => "Chosen, but not counted as finished now",
            Self::Also => "Finished, without a slide",
            Self::Unknown => "Not counted as finished",
            Self::Next => "Comes next",
        }
    }
}

#[derive(Clone)]
pub(super) struct Row {
    id: RowId,
    pub part: Part,
    /// `None` for a gap.
    pub story: Option<StoryLine>,
    place: String,
    key: String,
    title: String,
    note: String,
    is_warning: bool,
    /// Whether an agent worked on it.
    by_agent: bool,
}

impl Entry for Row {
    type Id = RowId;

    fn id(&self) -> RowId {
        self.id.clone()
    }

    fn spot(&self) -> Spot {
        Spot::Slide(self.id.clone())
    }

    fn texts(&self) -> Vec<&str> {
        vec![&self.key, &self.title, &self.note]
    }
}

impl Row {
    pub fn cells(&self, theme: Theme) -> Vec<Words<'static>> {
        let place = if self.part == Part::Gaps {
            Words::styled(LOOK, theme.warning())
        } else {
            Words::raw(self.place.clone())
        };
        let note = if self.is_warning {
            theme.warning()
        } else {
            theme.dim()
        };
        let agent = if self.by_agent { "agent" } else { "" };
        vec![
            place,
            Words::raw(self.key.clone()),
            Words::raw(self.title.clone()),
            Words::styled(self.note.clone(), note),
            Words::styled(agent, theme.dim()),
        ]
    }

    fn of(part: Part, story: &StoryLine) -> Self {
        let title = story.title.as_deref().map_or(String::new(), clean);
        Self {
            story: Some(story.clone()),
            key: clean(&story.key.0),
            ..Self::text(part, title)
        }
    }

    fn text(part: Part, title: String) -> Self {
        Self {
            // The rest comes once all rows are there.
            id: RowId {
                part: part.name().into(),
                offset: 0,
                text: String::new(),
            },
            part,
            story: None,
            place: String::new(),
            key: String::new(),
            title,
            note: String::new(),
            is_warning: false,
            by_agent: false,
        }
    }

    fn slide(place: usize, slide: &Slide, note: Option<&str>, by: &str) -> Self {
        let picture = slide.picture.as_deref();
        // Whoever makes the presentation can start in another folder.
        let is_lost = picture.is_some_and(|path| !Path::new(path).is_absolute());
        let note = match note {
            _ if is_lost => "its picture needs the whole path",
            _ if !by.is_empty() => by,
            Some(reason) => reason,
            None => "",
        };
        Self {
            place: place.to_string(),
            title: clean(&slide.title()),
            note: note.into(),
            is_warning: is_lost,
            by_agent: slide.by_agent,
            ..Self::of(Part::Slides, &slide.story)
        }
    }
}

pub(super) fn groups(
    deck: &Deck,
    choice: &SlideChoice,
    material: &DemoMaterial,
) -> Vec<Group<Row>> {
    let picks = suggest(material).picks.into_iter();
    let reasons: HashMap<StoryKey, &str> =
        picks.map(|pick| (pick.key, pick.reason.text())).collect();
    let own = choice.of_user();
    // Who has written its text, as the user has to read one of an AI before others do.
    let written_by = |key: &StoryKey| match choice.is_changed(key) {
        true if own.contains(key) => "your text",
        true => "text by an AI",
        false => "",
    };
    let slides = deck.slides.iter().enumerate().map(|(index, slide)| {
        let key = &slide.story.key;
        let reason = reasons.get(key).copied();
        Row::slide(index + 1, slide, reason, written_by(key))
    });
    let mut gaps: Vec<String> = Vec::new();
    for unread in &deck.unread {
        gaps.extend(unread.text(Detail::All).filter(|gap| !gaps.contains(gap)));
    }
    // The reason stands in the wide column behind it.
    let gaps = gaps.into_iter().map(|gap| {
        let (what, why) = gap.split_once(": ").unwrap_or((&gap, ""));
        Row {
            note: why.into(),
            ..Row::text(Part::Gaps, what.into())
        }
    });
    let of = |part: Part, stories: &[StoryLine]| {
        let rows = stories.iter().map(|story| Row {
            note: written_by(&story.key).into(),
            ..Row::of(part, story)
        });
        (part, rows.collect::<Vec<Row>>())
    };
    let state_of = |key: &StoryKey| {
        let mut stories = material.stories.iter();
        let story = stories.find(|candidate| candidate.story.key == *key);
        story.map(|candidate| candidate.state)
    };
    let (name, mut dropped) = of(Part::Dropped, &deck.dropped);
    for (row, story) in dropped.iter_mut().zip(&deck.dropped) {
        let why = match state_of(&story.key) {
            Some(StoryState::Unknown) => "the top of the list says why",
            Some(_) => "not finished",
            None => "not among the stories any more",
        };
        let text = if row.note.is_empty() { "" } else { ", " };
        row.note = format!("{}{text}{why}", row.note);
    }
    // Each story stands there once, with one reason.
    let others = |stories: &[StoryLine]| {
        let is_dropped = |line: &&StoryLine| deck.dropped.iter().any(|x| x.key == line.key);
        let others = stories.iter().filter(|line| !is_dropped(line));
        others.cloned().collect::<Vec<_>>()
    };
    let parts = [
        (Part::Gaps, gaps.collect()),
        (Part::Slides, slides.collect()),
        (name, dropped),
        of(Part::Also, &deck.also),
        of(Part::Unknown, &others(&deck.unknown)),
        of(Part::Next, &others(&deck.next)),
    ];
    let is_shown = |(part, rows): &(Part, Vec<Row>)| *part == Part::Slides || !rows.is_empty();
    let parts = parts.into_iter().filter(is_shown);
    parts
        .map(|(part, mut entries)| {
            number(&mut entries);
            Group {
                name: part.name().into(),
                note: String::new(),
                entries,
                empty: if deck.also.is_empty() {
                    "No story has a slide yet."
                } else {
                    "No story has a slide yet. Pick one below."
                },
            }
        })
        .collect()
}

/// The same key can be there twice, and the cursor has to know which one it is on.
fn number(rows: &mut [Row]) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    for row in rows {
        let text = match &row.story {
            Some(story) => story.key.0.clone(),
            None => format!("{}: {}", row.title, row.note),
        };
        let count = seen.entry(text.clone()).or_default();
        row.id.offset = *count;
        row.id.text = text;
        *count += 1;
    }
}
