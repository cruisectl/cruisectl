//! How much there is to review before a pull request goes to the team.

use std::num::NonZeroU32;

use std::cmp::Reverse;
use std::fmt::Display;

use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use super::Changes;
use super::quote::without_quotes;

/// Changed lines. With more, people overlook things.
pub const USUAL_MOST: u32 = 400;
/// More don't help to see where it grew.
const MOST_NAMED: usize = 3;
/// In columns. With its lines, a path then fits into a row of the question.
const LONGEST: usize = 40;
const UNREAD: &str = "cruisectl couldn't read how big the change is.";
const HOW_TO_SPLIT: &str = "In the Changes tab, :split asks an AI how to split it.";

/// What people have to read. Files that count as generated are apart.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeSize {
    pub lines: u32,
    pub files: usize,
    /// Not all of them could be read.
    pub is_cut: bool,
    /// The files with the most lines, and how many those are.
    pub largest: Vec<(String, u32)>,
    pub generated: Generated,
}

/// The files that a program wrote, going by their names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Generated {
    pub lines: u32,
    pub files: usize,
}

/// With more lines, a change is too big.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Most {
    /// The settings say nothing, so it's [`USUAL_MOST`].
    Usual,
    Set(u32),
    /// The settings can't be read. Then the usual number counts too, or an agent's change
    /// of any size would pass.
    #[default]
    Unread,
}

/// What the user has to know of the size.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HowBig {
    /// The settings say that it doesn't matter.
    #[default]
    Unasked,
    Unread,
    Known {
        size: ChangeSize,
        most: Most,
    },
}

impl ChangeSize {
    pub fn of(changes: &Changes) -> Self {
        let mut size = Self {
            is_cut: changes.is_cut,
            ..Self::default()
        };
        for file in &changes.files {
            let lines = file.added.saturating_add(file.removed);
            let (all, files) = if file.is_generated() {
                (&mut size.generated.lines, &mut size.generated.files)
            } else {
                if lines > 0 {
                    size.largest.push((file.path.clone(), lines));
                }
                (&mut size.lines, &mut size.files)
            };
            *all = all.saturating_add(lines);
            *files += 1;
        }
        size.largest.sort_by_key(|(_, lines)| Reverse(*lines));
        size.largest.truncate(MOST_NAMED);
        size
    }
}

impl Most {
    /// What the settings say, if they say something.
    pub fn of(set: Option<u32>) -> Self {
        set.map_or(Self::Usual, Self::Set)
    }

    /// With more changed lines, a change is too big. `None` if its size doesn't matter.
    pub fn limit(self) -> Option<NonZeroU32> {
        NonZeroU32::new(self.lines())
    }

    fn lines(self) -> u32 {
        match self {
            Self::Set(most) => most,
            Self::Usual | Self::Unread => USUAL_MOST,
        }
    }
}

impl HowBig {
    /// As the settings say.
    #[must_use]
    pub fn with_most(self, most: Most) -> Self {
        match self {
            _ if most == Most::Set(0) => Self::Unasked,
            Self::Known { size, .. } => Self::Known { size, most },
            other => other,
        }
    }

    pub fn is_too_big(&self) -> bool {
        matches!(self, Self::Known { size, most } if size.lines > most.lines())
    }

    /// Each is a line of its own, and none of a text from outside.
    pub fn lines(&self) -> Vec<String> {
        let (size, most) = match self {
            Self::Unasked => return Vec::new(),
            Self::Unread => return vec![UNREAD.into()],
            Self::Known { size, most } => (size, most),
        };
        let is_too_big = self.is_too_big();
        if !is_too_big && !size.is_cut && *most != Most::Unread {
            return Vec::new();
        }
        let begins = if is_too_big {
            "It is a big change:"
        } else {
            "It changes"
        };
        let least = if size.is_cut { "at least " } else { "" };
        let lines = count(size.lines, "line");
        let files = count(size.files, "file");
        let mut says = vec![format!("{begins} {least}{lines} in {least}{files}.")];
        if size.is_cut {
            says.push("Not all changed files could be read.".into());
        }
        let Generated { lines, files } = size.generated;
        if files > 0 {
            let (files, lines) = (count(files, "generated file"), count(lines, "line"));
            says.push(format!("Not counted: {files} with {lines}."));
        }
        match most {
            Most::Unread => says.push(format!(
                "cruisectl couldn't read most_lines in your settings, so more than {USUAL_MOST} \
                 lines count as big."
            )),
            Most::Usual if is_too_big => says.push(format!(
                "More than {USUAL_MOST} lines count as big. Set most_lines for this repo to \
                 change that."
            )),
            Most::Set(most) if is_too_big => says.push(format!(
                "In your settings, most_lines is {most} for this repo."
            )),
            Most::Usual | Most::Set(_) => {}
        }
        if is_too_big {
            says.push(HOW_TO_SPLIT.into());
        }
        let largest = size.largest.iter().filter(|_| is_too_big);
        let mut largest = largest.map(|(path, lines)| {
            let path = end_of(&without_quotes(path));
            format!("- \"{path}\": {}", count(lines, "line"))
        });
        let first = largest.next();
        if first.is_some() {
            says.push("The largest files:".into());
        }
        [says.join(" ")]
            .into_iter()
            .chain(first)
            .chain(largest)
            .collect()
    }
}

/// The name of a file says more than its first folders.
fn end_of(path: &str) -> String {
    if path.width() <= LONGEST {
        return path.into();
    }
    let mut left = LONGEST - 1;
    let fits = |(_, part): &(usize, &str)| {
        let room = left.checked_sub(part.width());
        left = room.unwrap_or(left);
        room.is_some()
    };
    let parts = path.grapheme_indices(true).rev();
    let from = parts
        .take_while(fits)
        .last()
        .map_or(path.len(), |(at, _)| at);
    let end = &path[from..];
    let from = end.find('/').unwrap_or(0);
    format!("…{}", &end[from..])
}

fn count(number: impl Display, one: &str) -> String {
    let number = number.to_string();
    let many = if number == "1" { "" } else { "s" };
    format!("{number} {one}{many}")
}

#[cfg(test)]
mod tests;
