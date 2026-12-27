//! What an AI may leave in a text that was there before, although it may not write
//! it itself: links with words, names after an `@`, and our placeholders. Each of
//! them came from Jira, and without them a story would lose what others put in.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::tidy::changes;

/// The marks around a hint.
pub(super) const MARKS: [&str; 2] = ["<!--", "-->"];

/// The parts of a text that may stay in its next version. Without any, all of them go.
#[derive(Clone, Debug, Default)]
pub(super) struct Kept {
    links: HashSet<String>,
    names: HashSet<String>,
    placeholders: Placeholders,
    marks: [usize; 2],
}

/// As they stand in the text, and how often, by their kind and number. An escaped one
/// only looks like a placeholder.
#[derive(Clone, Debug, Default)]
pub(super) struct Placeholders(HashMap<(bool, String), (String, usize)>);

impl Kept {
    pub fn of(text: &str) -> Self {
        let mut kept = Self {
            marks: MARKS.map(|mark| text.matches(mark).count()),
            ..Self::default()
        };
        for change in changes(text) {
            let source = &text[change.range.clone()];
            if source.starts_with(['@', '~']) {
                kept.names.insert(name_at(text, &change.range).into());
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
    pub fn has(&self, text: &str, range: &Range<usize>) -> bool {
        let source = &text[range.clone()];
        if source.starts_with(['@', '~']) {
            return self.names.contains(name_at(text, range));
        }
        self.links.contains(source)
    }

    /// Whether the marks in the text are no more than there were.
    pub fn has_marks_of(&self, text: &str) -> bool {
        let mut marks = MARKS.iter().zip(self.marks);
        marks.all(|(mark, most)| text.matches(mark).count() <= most)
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

/// The sign in this range with the whole name after it.
fn name_at<'a>(text: &'a str, sign: &Range<usize>) -> &'a str {
    let from = &text[sign.start..];
    let is_part = |c: char| c.is_alphanumeric() || "._-:".contains(c);
    let end = from[1..]
        .find(|c| !is_part(c))
        .map_or(from.len(), |end| end + 1);
    from[..end].trim_end_matches(['.', '_', '-', ':'])
}
