//! How much there is to review before a pull request goes to the team.

use std::cmp::Reverse;
use std::fmt::Display;

use serde::{Deserialize, Serialize};

use super::Changes;
use super::quote::without_quotes;

/// Changed lines. With more, people overlook things.
pub const USUAL_MOST: u32 = 400;
/// More don't help to see where it grew.
const MOST_NAMED: usize = 3;
const UNREAD: &str = "cruisectl couldn't read how big the change is.";
const NO_MOST: &str = "cruisectl couldn't read in your settings whether that is too big.";

/// What people have to read. Files that a program wrote don't count.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeSize {
    pub lines: u32,
    pub files: usize,
    /// GitHub didn't list all of them.
    pub is_cut: bool,
    /// The files with the most lines, and how many those are.
    pub largest: Vec<(String, u32)>,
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
        /// A change with more lines is too big. `None` if the settings can't be read.
        most: Option<u32>,
    },
}

impl ChangeSize {
    pub fn of(changes: &Changes) -> Self {
        let files = changes.files.iter().filter(|file| !file.is_generated());
        let mut files: Vec<_> = files
            .map(|file| (file.path.clone(), file.added.saturating_add(file.removed)))
            .collect();
        let count = files.len();
        let lines = files.iter().map(|(_, lines)| *lines);
        let lines = lines.fold(0, u32::saturating_add);
        files.retain(|(_, lines)| *lines > 0);
        files.sort_by_key(|(_, lines)| Reverse(*lines));
        files.truncate(MOST_NAMED);
        Self {
            lines,
            files: count,
            is_cut: changes.is_cut,
            largest: files,
        }
    }
}

impl HowBig {
    /// `most` is what the settings say, where 0 turns it off.
    #[must_use]
    pub fn with_most(self, most: Option<u32>) -> Self {
        match self {
            _ if most == Some(0) => Self::Unasked,
            Self::Known { size, .. } => Self::Known { size, most },
            other => other,
        }
    }

    pub fn is_too_big(&self) -> bool {
        matches!(self, Self::Known { size, most: Some(most) } if size.lines > *most)
    }

    /// Each is a line of its own, and none of a text from outside.
    pub fn lines(&self) -> Vec<String> {
        let (size, most) = match self {
            Self::Unasked => return Vec::new(),
            Self::Unread => return vec![UNREAD.into()],
            Self::Known { size, most } => (size, most),
        };
        let least = if size.is_cut { "at least " } else { "" };
        let lines = count(size.lines, "line");
        let files = count(size.files, "file");
        let how_big = format!("{least}{lines} in {least}{files}");
        match most {
            None => vec![format!("It changes {how_big}. {NO_MOST}")],
            Some(most) if self.is_too_big() => {
                let first = format!(
                    "It is a big change: {how_big}, and your settings say {most} at most. \
                     The largest files:"
                );
                let largest = size.largest.iter().map(|(path, lines)| {
                    let path = without_quotes(path);
                    format!("- \"{path}\": {}", count(lines, "line"))
                });
                [first].into_iter().chain(largest).collect()
            }
            Some(_) if size.is_cut => vec![format!(
                "GitHub doesn't list all changed files, so the change can be bigger than the \
                 {lines} that cruisectl has counted."
            )],
            Some(_) => Vec::new(),
        }
    }
}

fn count(number: impl Display, one: &str) -> String {
    let number = number.to_string();
    let many = if number == "1" { "" } else { "s" };
    format!("{number} {one}{many}")
}

#[cfg(test)]
mod tests;
