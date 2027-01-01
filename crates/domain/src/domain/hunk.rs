//! The changes of a file, line by line.

use serde::{Deserialize, Serialize};

use crate::clean::{can_stay, is_odd_space};

/// A changed place in a file, with the lines around it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hunk {
    /// The whole line that starts with `@@`.
    pub header: String,
    /// The same with names, as in [`Row::named`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named: Option<String>,
    pub lines: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub kind: RowKind,
    /// The line number before the change.
    pub old: Option<u32>,
    /// The line number after the change.
    pub new: Option<u32>,
    /// May have tabs. If the line was too long, a mark says so at its end.
    pub text: String,
    /// The same with a name such as `<U+202E>` for each hidden character, if the line of the
    /// file has any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named: Option<String>,
}

impl Row {
    /// Whatever comes after so many characters is no code.
    pub const MOST: usize = 4_000;

    /// The text without the mark, and whether something is missing.
    pub fn code(&self) -> (&str, bool) {
        let end = self.text.char_indices().nth(Self::MOST);
        end.map_or((&self.text, false), |(end, _)| (&self.text[..end], true))
    }

    /// Whether [`Self::text`] lacks a character that the line of the file has. A blank that only
    /// looks like a space has a name, but isn't missing.
    pub fn is_missing_some(&self) -> bool {
        let is_missing = |name: &str| {
            let digits = name.trim_start_matches("<U+").trim_end_matches('>');
            let c = u32::from_str_radix(digits, 16)
                .ok()
                .and_then(char::from_u32);
            !c.is_some_and(|c| is_odd_space(c) && can_stay(c))
        };
        let named = self.named.as_deref().map(with_names).unwrap_or_default();
        let mut names = named.into_iter().filter(|(_, is_name)| *is_name);
        names.any(|(name, _)| is_missing(name))
    }

    /// For a user who judges the line, so that it can't read differently from what it is.
    pub fn to_judge(&self) -> &str {
        self.named.as_ref().unwrap_or(&self.text)
    }
}

/// The parts of a line, and whether each is a name such as `<U+202E>`.
pub fn with_names(line: &str) -> Vec<(&str, bool)> {
    let mut parts = Vec::new();
    let (mut done, mut from) = (0, 0);
    while let Some(at) = line[from..].find("<U+").map(|at| from + at) {
        from = at + "<U+".len();
        let digits = line[from..].bytes().take_while(u8::is_ascii_hexdigit);
        let end = from + digits.count();
        if end > from && line[end..].starts_with('>') {
            parts.extend([(&line[done..at], false), (&line[at..=end], true)]);
            (done, from) = (end + 1, end + 1);
        }
    }
    parts.push((&line[done..], false));
    parts.retain(|(part, _)| !part.is_empty());
    parts
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowKind {
    Same,
    Added,
    Removed,
    /// Git's note that the line before is the last one and has no line break.
    NoNewline,
    /// Our own note that the rest was left out.
    Cut,
}
