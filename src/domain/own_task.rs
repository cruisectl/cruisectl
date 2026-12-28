//! What a work is about if it belongs to no story: the user has said yes to a rule, or the repo
//! is tidied up. It is saved with the work and never changes, so nobody reads it from a service.

use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::rich::{Block, Span};
use super::{Closed, StoryDetails, StoryKey};
use crate::clean::{clean, clean_draft};

#[cfg(test)]
#[path = "own_task_tests.rs"]
pub mod tests;

/// In characters.
const LONGEST_TITLE: usize = 250;
/// In characters.
const LONGEST_TEXT: usize = 10_000;
/// In characters.
const LONGEST_CRITERION: usize = 1_000;
const MOST_CRITERIA: usize = 20;
/// Of the name in a key, in characters.
const NAME: usize = 8;

/// Where the task comes from. The key of the work tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OwnTaskKind {
    /// The user has accepted a rule for the repo.
    Rule,
    TidyUp,
}

impl OwnTaskKind {
    const ALL: [Self; 2] = [Self::Rule, Self::TidyUp];

    /// What the work type of a story is for branches and titles.
    pub const WORK_TYPE: &str = "Chore";

    fn word(self) -> &'static str {
        match self {
            Self::Rule => "rule",
            Self::TidyUp => "tidy",
        }
    }

    /// For a new work, from a random ID. In a branch it is `tidy-3f2a9c0b`. The digit in front and
    /// the letter at the end keep that from naming a story of Jira, whatever stands behind it:
    /// `TIDY-12` could be one, and so could `A3-2`.
    pub fn key(self, id: Uuid) -> StoryKey {
        let [first, second, third, .., letter, digit] = *id.as_bytes();
        let digit = digit % 10;
        let letter = 10 + letter % 6;
        let word = self.word();
        StoryKey(format!(
            "{word}:{digit}{first:02x}{second:02x}{third:02x}{letter:x}"
        ))
    }
}

impl StoryKey {
    /// `None` for a story of Jira and an issue on GitHub.
    pub fn own_task(&self) -> Option<OwnTaskKind> {
        let (word, name) = self.0.split_once(':')?;
        let kind = OwnTaskKind::ALL.into_iter().find(|it| it.word() == word)?;
        let is_hex = |sign: char| matches!(sign, '0'..='9' | 'a'..='f');
        let is_name = name.len() == NAME
            && name.chars().all(is_hex)
            && name.starts_with(|sign: char| sign.is_ascii_digit())
            && name.ends_with(|sign: char| sign.is_ascii_lowercase());
        is_name.then_some(kind)
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnTask {
    title: String,
    /// What to do, in several lines.
    text: String,
    /// When it is done. There is at least one.
    criteria: Vec<String>,
}

impl OwnTask {
    /// `None` if a part says nothing or is too long. It is never cut, since nobody would know
    /// what is missing.
    pub fn of(title: &str, text: &str, criteria: &[String]) -> Option<Self> {
        if criteria.is_empty() || criteria.len() > MOST_CRITERIA {
            return None;
        }
        let criteria = criteria
            .iter()
            .map(|text| fitting(&one_line(text), LONGEST_CRITERION));
        Some(Self {
            title: fitting(&one_line(title), LONGEST_TITLE)?,
            text: fitting(&clean_draft(text), LONGEST_TEXT)?,
            criteria: criteria.collect::<Option<_>>()?,
        })
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// As whoever works on a story reads it.
    pub fn details(&self, key: &StoryKey) -> StoryDetails {
        let lines = self.text.lines().filter(|line| !line.is_empty());
        let paragraphs = lines.map(|line| {
            Block::Paragraph(vec![Span {
                text: line.into(),
                ..Span::default()
            }])
        });
        StoryDetails {
            key: key.clone(),
            title: self.title.clone(),
            description: paragraphs.collect(),
            criteria: self.criteria.clone(),
            comments: Vec::new(),
            older_comments: 0,
            comment_total: 0,
            comments_problem: None,
            subtasks: Vec::new(),
            links: Vec::new(),
            attachments: Vec::new(),
            url: String::new(),
            closed: Closed::default(),
            updated: None,
        }
    }
}

fn one_line(text: &str) -> String {
    let text = clean(text);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn fitting(text: &str, most: usize) -> Option<String> {
    let text = text.trim();
    let is_fitting = !text.is_empty() && text.chars().nth(most).is_none();
    is_fitting.then(|| text.into())
}

/// It can name parts of private code.
impl fmt::Debug for OwnTask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OwnTask(***)")
    }
}
