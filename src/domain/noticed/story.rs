//! A new story that is made of what agents noticed.

use serde::{Deserialize, Serialize};

use super::{Noticed, NoticedFile, NoticedId};
use crate::clean::clean;
use crate::domain::pr_text::{without_names_of_homes, without_secrets};
use crate::domain::report::plain_in_markdown;
use crate::domain::{FilePlace, StoryKey};

/// Jira takes only so much text, and nobody reads more.
const MOST_NOTES: usize = 10;

/// What agents noticed that a new story is made of. Once Jira has the story, it is linked to
/// `stories`, and the notes go.
///
/// Drafts on disk have it, so if this changes, [`DraftStore`](crate::story_draft::DraftStore)
/// needs a new version number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticedPart {
    pub notes: Vec<NoticedId>,
    /// Those that the agents worked on, each once. A work without a story has none.
    pub stories: Vec<StoryKey>,
}

/// What a new story begins with. The user reads and changes it before anybody else sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticedStory {
    pub title: String,
    /// Markdown.
    pub text: String,
    pub part: NoticedPart,
    /// How many notes are too many for one story.
    pub left_out: usize,
}

impl NoticedStory {
    /// `None` without notes. The first one gives the title.
    pub fn of(notes: &[Noticed]) -> Option<Self> {
        let (notes, others) = notes.split_at(notes.len().min(MOST_NOTES));
        let first = notes.first()?;
        let mut stories: Vec<StoryKey> = Vec::new();
        let mut has_other_code = false;
        for note in notes {
            if note.from.story.own_task().is_some() {
                has_other_code = true;
            } else if !stories.contains(&note.from.story) {
                stories.push(note.from.story.clone());
            }
        }
        let who = match notes.len() {
            1 => "An agent noticed this while it worked",
            _ => "Agents noticed this while they worked",
        };
        let mut on: Vec<String> = stories.iter().map(name).collect();
        if has_other_code {
            let code = if on.is_empty() {
                "the code"
            } else {
                "other code"
            };
            on.push(code.into());
        }
        let entries: Vec<String> = notes.iter().map(entry).collect();
        Some(Self {
            title: for_others(first.what.as_str()),
            text: format!("{who} on {}:\n\n{}", listed(&on), entries.join("\n")),
            part: NoticedPart {
                notes: notes.iter().map(Noticed::id).collect(),
                stories,
            },
            left_out: others.len(),
        })
    }
}

/// Such as `PAY-1, PAY-2 and PAY-3`.
pub fn named(stories: &[StoryKey]) -> String {
    let names: Vec<_> = stories.iter().map(name).collect();
    listed(&names)
}

fn name(story: &StoryKey) -> String {
    clean(&story.0)
}

fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [others @ .., last] => format!("{} and {last}", others.join(", ")),
    }
}

/// An entry of a list, with what is known about the note below it.
fn entry(note: &Noticed) -> String {
    let repo = words(&note.from.repo);
    let place = match &note.file {
        NoticedFile::There(file) => format!("{} in {repo}", code(file)),
        NoticedFile::Unread(file) => format!(
            "{} in {repo}, but nobody could look whether it is there",
            code(file)
        ),
        NoticedFile::NotThere | NoticedFile::NotNamed => repo,
    };
    let mut entry = format!("- {}\n  - Where: {place}", words(note.what.as_str()));
    if let Some(why) = &note.why {
        entry.push_str("\n  - Why it matters: ");
        entry.push_str(&words(why.as_str()));
    }
    entry
}

/// The words of an agent for people who may not see this computer.
fn for_others(text: &str) -> String {
    without_names_of_homes(&without_secrets(text))
}

/// In Markdown, where they mean nothing but themselves. In Jira, a name behind an `@` calls
/// nobody. A template can have hints, which begin like a comment and are never sent.
fn words(text: &str) -> String {
    plain_in_markdown(&for_others(text)).replace("<!", r"<\!")
}

fn code(file: &FilePlace) -> String {
    let path = for_others(&file.path);
    let place = file
        .line
        .map_or_else(|| path.clone(), |line| format!("{path}:{line}"));
    // Neither could stand between two backticks.
    if place.contains('`') || place.contains("<!--") {
        return words(&place);
    }
    format!("`{place}`")
}
