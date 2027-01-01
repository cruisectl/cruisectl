//! What an AI may leave in a text that was there before, although it may not write
//! it itself: links with words, names after an `@`, and our placeholders. Each of
//! them came from Jira, and without them a story would lose what others put in.

use std::collections::{HashMap, HashSet};

use super::tidy::{Change, changes};

/// The marks around a hint.
pub(super) const MARKS: [&str; 2] = ["<!--", "-->"];

/// The parts of a text that may stay in its next version. Without any, all of them go.
#[derive(Clone, Debug, Default)]
pub(super) struct Kept {
    links: HashSet<String>,
    names: HashSet<String>,
    placeholders: Placeholders,
    marks: Marks,
}

/// The marks around a hint: how many there are of each, and the lines with them.
#[derive(Clone, Debug, Default)]
pub(super) struct Marks {
    count: [usize; 2],
    lines: HashMap<String, usize>,
}

/// As they stand in the text, and how often, by their kind and number. An escaped one
/// only looks like a placeholder.
#[derive(Clone, Debug, Default)]
pub(super) struct Placeholders(HashMap<(bool, String), (String, usize)>);

impl Kept {
    pub fn of(text: &str) -> Self {
        let mut kept = Self {
            marks: Marks::of(text),
            ..Self::default()
        };
        for change in changes(text) {
            let source = &text[change.range.clone()];
            if let Some(name) = change.name {
                kept.names.insert(name);
            } else if source.ends_with(')') {
                // Any other link gets its address from another line, which can change.
                kept.links.insert(source.into());
            }
        }
        let mut rest = text;
        let mut before = None;
        while let Some(start) = rest.find("{{") {
            before = rest[..start].chars().next_back().or(before);
            rest = &rest[start..];
            let end = match placeholder(rest) {
                Some((id, length)) => {
                    let place = kept.placeholders.0.entry((before == Some('\\'), id.into()));
                    place.or_insert_with(|| (rest[..length].into(), 0)).1 += 1;
                    length
                }
                None => 1,
            };
            before = rest[..end].chars().next_back();
            rest = &rest[end..];
        }
        kept
    }

    /// Whether this part of the text may stay.
    pub fn has(&self, text: &str, change: &Change) -> bool {
        match &change.name {
            Some(name) => self.names.contains(name),
            None => self.links.contains(&text[change.range.clone()]),
        }
    }

    /// The lines of the text, each with whether its marks may stay: in a line that was
    /// there, and in others as long as there are no more than before.
    pub fn lines_with_marks<'a>(&self, text: &'a str) -> Vec<(&'a str, bool)> {
        let Marks {
            count,
            lines: known,
        } = &mut self.marks.clone();
        let mut others = [0; 2];
        let look = |line: &'a str| {
            let marks = marks_in(line);
            if marks == [0; 2] {
                return (line, true);
            }
            let left = known.get_mut(line).filter(|left| **left > 0);
            let is_known = left.is_some();
            if let Some(left) = left {
                *left -= 1;
            }
            let sums = if is_known { &mut *count } else { &mut others };
            for (sum, marks) in sums.iter_mut().zip(marks) {
                *sum = if is_known { *sum - marks } else { *sum + marks };
            }
            (line, is_known)
        };
        let mut lines: Vec<_> = text.split('\n').map(look).collect();
        if others
            .iter()
            .zip(count)
            .all(|(others, left)| others <= left)
        {
            for (_, stays) in &mut lines {
                *stays = true;
            }
        }
        lines
    }

    pub fn placeholders(&self) -> Placeholders {
        self.placeholders.clone()
    }
}

impl Placeholders {
    /// The placeholder that this text starts with, as it was, and how much of the text
    /// it takes. Each one stays only as often as it was there.
    pub fn take(&mut self, text: &str, is_escaped: bool) -> Option<(&str, usize)> {
        if self.0.is_empty() {
            return None;
        }
        let (id, length) = placeholder(text)?;
        let (whole, left) = self.0.get_mut(&(is_escaped, id.to_string()))?;
        *left = left.checked_sub(1)?;
        Some((whole, length))
    }
}

impl Marks {
    fn of(text: &str) -> Self {
        let mut lines = HashMap::new();
        for line in text.split('\n').filter(|line| marks_in(line) != [0; 2]) {
            *lines.entry(line.to_string()).or_insert(0) += 1;
        }
        Self {
            count: marks_in(text),
            lines,
        }
    }
}

fn marks_in(text: &str) -> [usize; 2] {
    MARKS.map(|mark| text.matches(mark).count())
}

/// Such as `mention 1` for `{{mention 1: @Anna}}`, and its length with the braces.
fn placeholder(text: &str) -> Option<(&str, usize)> {
    let inside = text.strip_prefix("{{")?;
    let end = inside.find(['{', '}', '\n'])?;
    inside[end..].strip_prefix("}}")?;
    let id = inside[..end].split(':').next()?.trim_end();
    let (word, number) = id.split_once(' ')?;
    let is_one = !word.is_empty()
        && word.chars().all(|c| c.is_ascii_lowercase())
        && !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit());
    is_one.then_some((id, end + 4))
}
