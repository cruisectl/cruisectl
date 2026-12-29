//! Notes on lines that went into the terminal of an agent. Nobody can know whether it has read
//! them, so they stay here, apart from those that can still go to GitHub.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::pr_text::code_without_secrets;
use super::work::Noted;
use super::{ChangeBody, Changes, LineRemark, ReviewDraft, RowKind, Sha, Side};
use crate::clean::{clean_but_tabs, show_hidden};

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
    /// Whose terminal it was. `None` if nobody knows it any more.
    #[serde(default)]
    pub session: Option<Uuid>,
    pub at: Timestamp,
}

/// What newer changes say about the lines of a given note. They only have the parts of a file
/// around a change, so a line that isn't there can still be in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinesSince {
    /// They read the same. The note comes with the place where they are now.
    Same(Box<LineRemark>),
    /// Something else stands between the lines around them. These lines can also be around
    /// another place, such as the next `try`.
    MayHaveChanged,
    NotInChange,
    FileNotInChange,
}

impl GivenNote {
    /// `None` if these changes can't tell.
    pub fn since(&self, changes: &Changes) -> Option<LinesSince> {
        let note = &self.note;
        if note.near.is_none() || note.code.trim().is_empty() {
            return None;
        }
        if let Some(found) = note.found_in(changes) {
            return Some(LinesSince::Same(Box::new(found)));
        }
        let Some(file) = note.file_in(changes) else {
            return (!changes.is_cut).then_some(LinesSince::FileNotInChange);
        };
        let is_whole = match &file.body {
            ChangeBody::Rows(hunks) => {
                let mut rows = hunks.iter().flat_map(|hunk| &hunk.lines);
                rows.all(|row| row.kind != RowKind::Cut)
            }
            ChangeBody::OnlyRenamed => true,
            ChangeBody::TooLarge
            | ChangeBody::Binary
            | ChangeBody::NoPatch
            | ChangeBody::Unreadable => false,
        };
        // The same code is there, but nobody can say whether it is this one.
        if note.is_somewhere_in(file) {
            None
        } else if note.has_both_ends_in(file) {
            Some(LinesSince::MayHaveChanged)
        } else {
            is_whole.then_some(LinesSince::NotInChange)
        }
    }
}

impl ReviewDraft {
    /// The same after the agent in this terminal got these notes. One that it got before counts
    /// from now on.
    #[must_use]
    pub fn with_given(mut self, notes: &[Noted], session: Uuid, now: Timestamp) -> Self {
        let is_it = |note: &LineRemark| notes.iter().any(|given| given.note.is_same(note));
        let is_here = |given: &&Noted| {
            let earlier = self.given.iter().map(|given| &given.note);
            let mut all = self.lines.iter().chain(&self.lost).chain(earlier);
            all.any(|note| note.is_same(&given.note))
        };
        let given = notes.iter().filter(is_here).map(|given| GivenNote {
            note: given.note.clone(),
            commit: given.commit.clone(),
            session: Some(session),
            at: now,
        });
        let given: Vec<GivenNote> = given.collect();
        self.lines.retain(|note| !is_it(note));
        self.lost.retain(|note| !is_it(note));
        let mut all = self.given;
        all.retain(|old| !is_it(&old.note));
        all.extend(given);
        keep_newest(&mut all);
        self.given = all;
        self
    }
}

/// The oldest stand first.
pub(super) fn keep_newest(all: &mut Vec<GivenNote>) {
    let too_many = all.len().saturating_sub(MOST_GIVEN);
    all.drain(..too_many);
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

/// Without secrets. A look for them takes out hidden signs, so if there is none, these get
/// their names instead, and the user sees that there were some.
fn safe_words(text: &str) -> String {
    let safe = code_without_secrets(text);
    if safe == clean_but_tabs(text) {
        show_hidden(text)
    } else {
        safe
    }
}

fn in_words(one: &Noted, number: usize) -> String {
    let note = &one.note;
    let removed = match note.side {
        Side::Old => ", lines that are gone",
        Side::New => "",
    };
    let commit = one.commit.as_ref().and_then(Sha::commit);
    let commit = commit.map_or(String::new(), |sha| format!(", in {}", sha.short()));
    let place = format!("{number}. {}{removed}{commit}{}", note.place(), one.doubt());
    let code = safe_words(&note.code);
    let count = code.lines().count();
    let code = code.lines().take(MOST_CODE);
    let code = code.map(|line| match line.char_indices().nth(LONGEST_LINE) {
        Some((end, _)) => format!("   > {}...", &line[..end]),
        None => format!("   > {line}"),
    });
    let more = (count > MOST_CODE).then(|| "   > ...".to_owned());
    let body = safe_words(note.body.trim());
    let body = body.lines().map(|line| format!("   {line}"));
    [place]
        .into_iter()
        .chain(code)
        .chain(more)
        .chain(body.map(|line| line.trim_end().to_owned()))
        .collect::<Vec<_>>()
        .join("\n")
}
