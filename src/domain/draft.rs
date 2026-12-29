//! A review that the user writes, before it is sent, and notes on lines that no pull request
//! has yet.

use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::given::keep_newest;
use super::{ChangeBody, Changes, FileChange, GivenNote, Hunk, Pr, PrId, Row, RowKind, Sha};
use crate::clean::clean;

#[cfg(test)]
mod tests;

/// What the user's notes are about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NotesOf {
    Pr(PrId),
    Folder(NotedBranch),
}

/// The branch of a work folder, as long as no pull request shows its changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotedBranch {
    /// In small letters, because GitHub doesn't tell others apart. Two spellings would be two
    /// lists of notes.
    #[serde(deserialize_with = "in_small_letters")]
    repo: String,
    branch: String,
}

/// It is kept on this computer until it was sent or thrown away.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewDraft {
    /// Has the name of when there were only pull requests.
    #[serde(rename = "pr")]
    pub of: NotesOf,
    /// The commit that the user read, or what stands for the files of a work folder: then
    /// nobody but us knows it. The notes on lines are about this one.
    pub head: Sha,
    /// `None` as long as the user has not decided.
    pub verdict: Option<ReviewKind>,
    pub body: String,
    pub lines: Vec<LineRemark>,
    /// Notes about lines that aren't in the change any more. GitHub takes none of them,
    /// so the user decides what becomes of each.
    #[serde(default)]
    pub lost: Vec<LineRemark>,
    /// Those that went into the terminal of an agent, the newest last. They never go to
    /// GitHub, unless the user writes them again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub given: Vec<GivenNote>,
    /// The work folder from which notes have come here. If the pull request is closed, they go
    /// back there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<NotedBranch>,
    /// When it was changed last.
    pub at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReviewKind {
    Approve,
    RequestChanges,
    Comment,
}

/// A remark about lines of the change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineRemark {
    /// The engine gives each note its own, which stays when the text or the place
    /// changes. All zeros until then.
    #[serde(default)]
    pub id: Uuid,
    pub path: String,
    pub side: Side,
    /// The last line that it is about.
    pub line: u32,
    /// The first one, if there are several. It is on the same side.
    pub from: Option<u32>,
    /// These lines as the user saw them, to find them again after new commits.
    #[serde(default)]
    pub code: String,
    /// What tells these lines from others that read the same. `None` if nothing does.
    #[serde(default)]
    pub near: Option<Near>,
    /// Stands for all that was changed in this file, as the user saw it. As long as that is the
    /// same, the lines are where they were, whatever became of other files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The last line where the user wrote it, if new commits have moved it since.
    #[serde(default)]
    pub written_at: Option<u32>,
    pub body: String,
}

/// The nearest lines around some code that have a letter or a digit, as the user saw
/// them. Brackets are everywhere, so they say nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Near {
    /// `None` if the shown part of the file has none there.
    pub before: Option<String>,
    pub after: Option<String>,
    /// Whether the code was only there in the whole change of the file.
    pub is_alone: bool,
}

/// A note that went out with a review, without its text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentNote {
    id: Uuid,
    /// The hash of the text, because the user can have changed that since.
    text: String,
}

/// A place in a file that has the code of a note.
struct Spot {
    from: u32,
    line: u32,
    before: Option<String>,
    after: Option<String>,
}

impl Near {
    /// Whether all that is known of the lines around it is the same there. Where a shown
    /// part ends, more can follow.
    fn is_beside(&self, spot: &Spot) -> bool {
        let is_same = |was: &Option<String>, now: &Option<String>| was.is_none() || was == now;
        is_same(&self.before, &spot.before) && is_same(&self.after, &spot.after)
    }

    /// Whether at least one line around it says that this is the same place.
    fn is_known_at(&self, spot: &Spot) -> bool {
        let is_same = |was: &Option<String>, now: &Option<String>| was.is_some() && was == now;
        is_same(&self.before, &spot.before) || is_same(&self.after, &spot.after)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    /// As it was before the change.
    Old,
    New,
}

impl Side {
    /// The number of the row on this side, if it is there.
    fn number(self, row: &Row) -> Option<u32> {
        match self {
            Self::Old => row.old,
            Self::New => row.new,
        }
    }
}

impl From<PrId> for NotesOf {
    fn from(pr: PrId) -> Self {
        Self::Pr(pr)
    }
}

impl NotedBranch {
    pub fn new(repo: &str, branch: &str) -> Self {
        Self {
            repo: repo.to_ascii_lowercase(),
            branch: branch.into(),
        }
    }

    pub fn repo(&self) -> &str {
        &self.repo
    }

    pub fn branch(&self) -> &str {
        &self.branch
    }

    /// The open pull request of this branch, which gets all that is done in the work folder.
    pub fn open_pr<'a>(&self, prs: &'a [Pr]) -> Option<&'a PrId> {
        self.newest(prs, Pr::is_open)
    }

    /// Where notes from this time have to go. A merged one can have been open while nobody
    /// looked. One that was merged earlier has nothing of what they are about.
    pub fn pr_for_notes<'a>(&self, prs: &'a [Pr], written_at: Timestamp) -> Option<&'a PrId> {
        let is_since =
            |pr: &Pr| pr.is_merged() && pr.state.ended().is_some_and(|at| at > written_at);
        self.open_pr(prs).or_else(|| self.newest(prs, is_since))
    }

    /// The branch of a fork has its owner before it, so it is never the same.
    fn newest<'a>(&self, prs: &'a [Pr], is_right: impl Fn(&Pr) -> bool) -> Option<&'a PrId> {
        let is_same =
            |pr: &&Pr| pr.id.repo.eq_ignore_ascii_case(&self.repo) && pr.branch == self.branch;
        let found = prs.iter().filter(is_same).filter(|pr| is_right(pr));
        found.map(|pr| &pr.id).max_by_key(|id| id.number)
    }
}

impl ReviewDraft {
    /// `None` for a work folder.
    pub fn pr(&self) -> Option<&PrId> {
        match &self.of {
            NotesOf::Pr(pr) => Some(pr),
            NotesOf::Folder(_) => None,
        }
    }

    pub fn has_notes(&self) -> bool {
        !(self.lines.is_empty() && self.lost.is_empty() && self.given.is_empty())
    }

    /// Whether it has this note, also if an agent got it.
    pub fn holds(&self, note: Uuid) -> bool {
        let given = self.given.iter().map(|given| &given.note);
        let mut all = self.lines.iter().chain(&self.lost).chain(given);
        all.any(|its| its.id == note)
    }

    /// What stays of a review if its notes go somewhere else. `None` if that is nothing.
    pub fn without_notes(self) -> Option<Self> {
        let is_empty = self.body.is_empty();
        (!is_empty).then_some(Self {
            lines: Vec::new(),
            lost: Vec::new(),
            given: Vec::new(),
            folder: None,
            ..self
        })
    }

    /// Its notes go on from a work folder to the pull request, or back. The user may have
    /// written some there already. Two notes can only find their lines together if they are
    /// about the same files.
    #[must_use]
    pub fn moved_onto(self, of: NotesOf, there: Option<Self>) -> Self {
        let folder = match (&self.of, &of) {
            (NotesOf::Folder(from), NotesOf::Pr(_)) => Some(from.clone()),
            _ => None,
        };
        let Some(mut there) = there else {
            return Self {
                of,
                verdict: None,
                body: String::new(),
                folder,
                ..self
            };
        };
        let has_text = !there.body.is_empty();
        if there.lines.is_empty() && there.lost.is_empty() && !has_text {
            there.head = self.head.clone();
        }
        if there.head == self.head {
            there.lines.extend(self.lines);
        } else {
            there.lost.extend(self.lines);
        }
        there.lost.extend(self.lost);
        let given = self.given.into_iter().chain(there.given);
        let mut given: Vec<_> = given.collect();
        given.sort_by_key(|given| given.at);
        keep_newest(&mut given);
        let at = there.at.max(self.at);
        Self {
            of,
            given,
            folder,
            at,
            ..there
        }
    }

    /// The same review for the commit of `changes`. A note goes along if exactly one place
    /// there is surely the one that it was about. Otherwise it is lost: at a wrong line, it
    /// would say something wrong.
    ///
    /// In a work folder, lines come back, such as when an agent takes back what it did. A lost
    /// note goes back to them there. In a review, the user may have its words in the text
    /// already.
    #[must_use]
    pub fn moved_to(self, changes: &Changes) -> Self {
        let is_in_folder = self.pr().is_none();
        let mut lost = self.lost;
        let mut back = Vec::new();
        if is_in_folder {
            lost.retain(|note| match note.found_in(changes) {
                Some(found) => {
                    back.push(found);
                    false
                }
                None => true,
            });
        }
        if self.head == changes.head {
            let lines = self.lines.into_iter().chain(back).collect();
            return Self {
                lines,
                lost,
                ..self
            };
        }
        let mut lines = back;
        for note in self.lines {
            match note.found_in(changes) {
                Some(moved) => lines.push(moved),
                None => lost.push(note),
            }
        }
        Self {
            head: changes.head.clone(),
            lines,
            lost,
            ..self
        }
    }
}

fn in_small_letters<'de, D: Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    String::deserialize(from).map(|repo| repo.to_ascii_lowercase())
}

impl LineRemark {
    /// A note about these rows, which follow each other in the change of this file. GitHub
    /// wants all of its lines on one side: that with the new ones, unless some only went.
    pub fn about(path: &str, rows: &[&Row], body: &str) -> Option<Self> {
        let has = |kind| rows.iter().any(|row| row.kind == kind);
        let side = if has(RowKind::Removed) && !has(RowKind::Added) {
            Side::Old
        } else {
            Side::New
        };
        let is_part = |row: &&Row| match side {
            // Lines that didn't change count as new ones there.
            Side::Old => row.kind == RowKind::Removed,
            Side::New => row.new.is_some(),
        };
        let first = rows.iter().position(&is_part)?;
        let last = rows.iter().rposition(is_part)?;
        let rows = &rows[first..=last];
        let numbers: Vec<u32> = rows.iter().filter_map(|row| side.number(row)).collect();
        let (from, line) = (*numbers.first()?, *numbers.last()?);
        Some(Self {
            path: path.into(),
            side,
            line,
            from: (from != line).then_some(from),
            code: code(rows.iter().copied(), side),
            id: Uuid::nil(),
            near: None,
            file: None,
            written_at: None,
            body: body.into(),
        })
    }

    /// The same with what tells its lines from others in the change of its file. Without
    /// this, it is lost with the next commit.
    #[must_use]
    pub fn within(self, file: &FileChange) -> Self {
        let spots = self.spots_in(file);
        let mine = (self.from.unwrap_or(self.line), self.line);
        let own = spots.iter().find(|spot| (spot.from, spot.line) == mine);
        let near = own.map(|own| Near {
            before: own.before.clone(),
            after: own.after.clone(),
            is_alone: spots.len() == 1,
        });
        let is_telling = |near: &Near| {
            let has_lines = near.before.is_some() || near.after.is_some();
            has_lines && spots.iter().filter(|spot| near.is_beside(spot)).count() == 1
        };
        let near = near.filter(is_telling);
        Self {
            near,
            file: rows_as_seen(file),
            ..self
        }
    }

    /// Such as `src/pay.rs:3-5`, and safe to show.
    pub fn place(&self) -> String {
        let path = clean(&self.path);
        match self.from {
            Some(from) => format!("{path}:{from}-{}", self.line),
            None => format!("{path}:{}", self.line),
        }
    }

    /// Whether both are the same note with the same text, wherever it stands by now.
    pub fn is_same(&self, other: &Self) -> bool {
        let is_known = !self.id.is_nil() || self.is_at(other);
        self.id == other.id && self.body == other.body && is_known
    }

    pub fn as_sent(&self) -> SentNote {
        SentNote {
            id: self.id,
            text: in_hex(&Sha256::digest(&self.body)),
        }
    }

    /// Whether both are about the same lines.
    pub fn is_at(&self, other: &Self) -> bool {
        let place = |note: &Self| (note.path.clone(), note.side, note.line, note.from);
        place(self) == place(other)
    }

    /// Whether this row of the file is the last one that it is about.
    pub fn ends_at(&self, path: &str, row: &Row) -> bool {
        self.path == path && self.side.number(row) == Some(self.line)
    }

    /// The first row that it is about, if these are the changes for which it was written.
    pub fn first_row<'a>(&self, changes: &'a Changes) -> Option<&'a Row> {
        let first = self.from.unwrap_or(self.line);
        let ChangeBody::Rows(hunks) = &self.file_in(changes)?.body else {
            return None;
        };
        let mut rows = hunks.iter().flat_map(|hunk| &hunk.lines);
        rows.find(|row| self.side.number(row) == Some(first))
    }

    /// The same lines in these changes, as if the note were written there now. `None` if it
    /// isn't sure which they are.
    pub fn now_in(&self, changes: &Changes) -> Option<Self> {
        let found = self.found_in(changes)?;
        Some(Self {
            written_at: None,
            ..found
        })
    }

    pub(super) fn file_in<'a>(&self, changes: &'a Changes) -> Option<&'a FileChange> {
        let mut files = changes.files.iter();
        let same = files.find(|file| file.path == self.path);
        let mut files = changes.files.iter();
        let renamed = || files.find(|file| file.old_path.as_ref() == Some(&self.path));
        same.or_else(renamed)
    }

    /// Whether its code is there at all, wherever that is.
    pub(super) fn is_somewhere_in(&self, file: &FileChange) -> bool {
        !self.spots_in(file).is_empty()
    }

    /// Whether the lines around it are there, in one part, so that the change shows all that is
    /// between them now. Of lines that were gone, nothing can be there.
    pub(super) fn has_both_ends_in(&self, file: &FileChange) -> bool {
        let near = self.near.as_ref();
        let around = near.and_then(|near| near.before.as_ref().zip(near.after.as_ref()));
        let (Some((before, after)), Side::New, ChangeBody::Rows(hunks)) =
            (around, self.side, &file.body)
        else {
            return false;
        };
        let has_both = |hunk: &Hunk| {
            let rows = self.rows_of(hunk);
            let mut rows = rows.iter().map(|row| row.code().0);
            rows.any(|row| row == *before) && rows.any(|row| row == *after)
        };
        hunks.iter().any(has_both)
    }

    pub(super) fn found_in(&self, changes: &Changes) -> Option<Self> {
        let file = self.file_in(changes)?;
        if self.file.is_some() && self.file == rows_as_seen(file) && self.reads_the_same(file) {
            return Some(Self {
                path: file.path.clone(),
                ..self.clone()
            });
        }
        let spot = self.spot_in(file)?;
        let written_at = self.written_at.unwrap_or(self.line);
        let moved = Self {
            path: file.path.clone(),
            line: spot.line,
            from: (spot.from != spot.line).then_some(spot.from),
            written_at: (written_at != spot.line).then_some(written_at),
            ..self.clone()
        };
        Some(moved.within(file))
    }

    /// Whether its lines have the same code as when it was written.
    fn reads_the_same(&self, file: &FileChange) -> bool {
        let ChangeBody::Rows(hunks) = &file.body else {
            return false;
        };
        let range = self.from.unwrap_or(self.line)..=self.line;
        let rows = hunks.iter().flat_map(|hunk| &hunk.lines);
        let is_meant = |row: &&Row| self.side.number(row).is_some_and(|at| range.contains(&at));
        code(rows.filter(is_meant), self.side) == self.code
    }

    /// The place that is surely the one from before. Other lines can read the same, also
    /// if those of the note are gone.
    fn spot_in(&self, file: &FileChange) -> Option<Spot> {
        let near = self.near.as_ref()?;
        let mut spots = self.spots_in(file);
        let mut beside = spots
            .iter()
            .enumerate()
            .filter(|(_, spot)| near.is_beside(spot));
        match (beside.next(), beside.next()) {
            (Some((at, _)), None) => Some(spots.swap_remove(at)),
            (None, _) if near.is_alone && spots.len() == 1 => {
                spots.pop().filter(|spot| near.is_known_at(spot))
            }
            _ => None,
        }
    }

    /// All places with the same code.
    fn spots_in(&self, file: &FileChange) -> Vec<Spot> {
        let hunks = match &file.body {
            ChangeBody::Rows(hunks) => &hunks[..],
            _ => &[],
        };
        let length = self.code.split('\n').count();
        // An empty line is in every file, and an old draft doesn't know its code.
        let is_known = !self.code.trim().is_empty();
        let hunks = hunks.iter().filter(move |_| is_known);
        let spots = hunks.flat_map(move |hunk| {
            let all = self.rows_of(hunk);
            let says = |row: &&&Row| row.code().0.chars().any(char::is_alphanumeric);
            let text = |row: Option<&&Row>| row.map(|row| row.code().0.to_string());
            let places = all.windows(length).enumerate().filter(|(_, rows)| {
                let has_change =
                    self.side == Side::New || rows.iter().any(|row| row.kind == RowKind::Removed);
                has_change && code(rows.iter().copied(), self.side) == self.code
            });
            let spots = places.filter_map(|(at, rows)| {
                Some(Spot {
                    from: self.side.number(rows.first()?)?,
                    line: self.side.number(rows.last()?)?,
                    before: text(all[..at].iter().rev().find(says)),
                    after: text(all[at + length..].iter().find(says)),
                })
            });
            spots.collect::<Vec<_>>()
        });
        spots.collect()
    }

    fn rows_of<'a>(&self, hunk: &'a Hunk) -> Vec<&'a Row> {
        let rows = hunk.lines.iter();
        rows.filter(|row| self.side.number(row).is_some()).collect()
    }
}

/// `None` if there are none to compare.
fn rows_as_seen(file: &FileChange) -> Option<String> {
    let ChangeBody::Rows(hunks) = &file.body else {
        return None;
    };
    let mut hash = Sha256::new();
    for row in hunks.iter().flat_map(|hunk| &hunk.lines) {
        let place = (row.kind, row.old, row.new);
        hash.update(format!("{place:?} {}\n", row.text));
    }
    Some(in_hex(&hash.finalize()))
}

fn in_hex(hash: &[u8]) -> String {
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What these rows have on this side.
fn code<'a>(rows: impl Iterator<Item = &'a Row>, side: Side) -> String {
    let rows = rows.filter(|row| side.number(row).is_some());
    rows.map(|row| row.code().0).collect::<Vec<_>>().join("\n")
}
