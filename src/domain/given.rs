//! Notes on lines that went into the terminal of an agent. Nobody can know whether it has read
//! them, so they stay here, apart from those that can still go to GitHub.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::pr_text::code_without_secrets;
use super::work::Noted;
use super::{Changes, LineRemark, ReviewDraft, Sha, Side};

#[cfg(test)]
mod tests;

/// For each pull request. Of more, the oldest go.
pub const MOST_GIVEN: usize = 100;
/// In lines, of the code of one note. The agent has the file, so it only has to find the place.
const MOST_CODE: usize = 20;
/// In characters, of one line of it.
const LONGEST_LINE: usize = 200;
const START: &str = "Here are my notes on lines of your changes. Do what each one asks. If you \
    don't, tell me why.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GivenNote {
    pub note: LineRemark,
    /// The commit in which its lines have their numbers. `None` if nobody knows it any more.
    pub commit: Option<Sha>,
    pub at: Timestamp,
}

impl GivenNote {
    /// Whether its lines still read as they did then. `None` if these changes can't tell.
    pub fn is_unchanged_in(&self, changes: &Changes) -> Option<bool> {
        let is_known = self.note.near.is_some() && !self.note.code.trim().is_empty();
        is_known.then(|| self.note.found_in(changes).is_some())
    }
}

impl ReviewDraft {
    /// The same after an agent got these notes. One that it got before counts from now on.
    #[must_use]
    pub fn with_given(mut self, notes: &[LineRemark], now: Timestamp) -> Self {
        let is_it = |note: &LineRemark| notes.iter().any(|given| given.is_same(note));
        let (given, lines) = self.lines.into_iter().partition(is_it);
        let (lost, others) = self.lost.into_iter().partition(is_it);
        let (again, earlier) = self.given.into_iter().partition(|old| is_it(&old.note));
        let (given, lost): (Vec<LineRemark>, Vec<LineRemark>) = (given, lost);
        let again: Vec<GivenNote> = again;
        let head = &self.head;
        let given = given.into_iter().map(|note| (note, Some(head.clone())));
        let given = given.chain(lost.into_iter().map(|note| (note, None)));
        let given = given.chain(again.into_iter().map(|old| (old.note, old.commit)));
        let given = given.map(|(note, commit)| GivenNote {
            note,
            commit,
            at: now,
        });
        let mut all: Vec<GivenNote> = earlier;
        all.extend(given);
        let too_many = all.len().saturating_sub(MOST_GIVEN);
        all.drain(..too_many);
        self.lines = lines;
        self.lost = others;
        self.given = all;
        self
    }
}

/// These notes as one text for a terminal. The agent reads it as words of the user, so
/// everything but their own words is marked as code.
pub fn notes_in_words(notes: &[Noted]) -> String {
    let notes = notes.iter().zip(1..);
    let notes = notes.map(|(one, number)| in_words(one, number));
    [START.into()]
        .into_iter()
        .chain(notes)
        .collect::<Vec<String>>()
        .join("\n\n")
}

fn in_words(one: &Noted, number: usize) -> String {
    let note = &one.note;
    let removed = match note.side {
        Side::Old => ", lines that are gone",
        Side::New => "",
    };
    let commit = one.commit.as_ref();
    let commit = commit.map_or(String::new(), |sha| format!(", in {}", sha.short()));
    let place = format!("{number}. {}{removed}{commit}{}", note.place(), one.doubt());
    let code = code_without_secrets(&note.code);
    let count = code.lines().count();
    let code = code.lines().take(MOST_CODE);
    let code = code.map(|line| match line.char_indices().nth(LONGEST_LINE) {
        Some((end, _)) => format!("   > {}...", &line[..end]),
        None => format!("   > {line}"),
    });
    let more = (count > MOST_CODE).then(|| "   > ...".to_owned());
    let body = code_without_secrets(note.body.trim());
    let body = body.lines().map(|line| format!("   {line}"));
    [place]
        .into_iter()
        .chain(code)
        .chain(more)
        .chain(body.map(|line| line.trim_end().to_owned()))
        .collect::<Vec<_>>()
        .join("\n")
}
