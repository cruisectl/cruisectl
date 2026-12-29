//! Which file and line of the changes the user's own editor opens.

use super::doc::About;
use super::since::Shown;
use super::subject::Subject;
use super::{Detail, Tab};
use crate::domain::{ChangeBody, ChangeKind, FileChange, FileWish, PrId, Row, RowKind, Snapshot};

const NOT_READ: &str = "The changes aren't here yet. Try again in a moment.";
const IN_FOLDER: &str = "Only files of a pull request open here. Open this one in its folder.";
const NO_FOLDER: &str = "There is no work folder, so there is no file to open.";
const NO_FILE: &str = "Go to a file or a line first.";
const ODD_PATH: &str = "This file has signs in its name that can't be shown, so it can't be opened \
                        from here.";
const DELETED: &str = "The pull request deletes this file, so there is nothing to open.";

impl Detail {
    pub fn shows_changes_of(&self, pr: &PrId) -> bool {
        self.tab == Tab::Changes && self.pr() == Some(pr)
    }

    /// What the key for editing means in the changes, or why it does nothing there. `None`
    /// on the other tabs, where it is about the story.
    pub fn code_at_cursor(&self, s: &Snapshot) -> Option<Result<FileWish, &'static str>> {
        if self.tab != Tab::Changes {
            return None;
        }
        let subject = Subject::find(&self.item, s)?;
        let Some(pr) = self.pr().cloned() else {
            let folder = self.looks.folder(self.folder_in_front()?);
            let is_gone = folder.is_some_and(|found| found.is_none());
            return Some(Err(if is_gone { NO_FOLDER } else { IN_FOLDER }));
        };
        let shown = self.shown_changes();
        let Some(changes) = shown.as_ref().and_then(Shown::changes) else {
            return Some(Err(NOT_READ));
        };
        let Some((about, file)) = self
            .about_cursor(&subject)
            .and_then(|about| Some((about, changes.files.get(about.file()?)?)))
        else {
            return Some(Err(NO_FILE));
        };
        if file.kind == ChangeKind::Removed {
            return Some(Err(DELETED));
        }
        if file.has_odd_path {
            return Some(Err(ODD_PATH));
        }
        let row = place_in(file, about);
        Some(Ok(FileWish {
            pr,
            head: changes.head.clone(),
            path: file.path.clone(),
            line: row.and_then(|row| row.new).unwrap_or(1),
            text: row.map(|row| row.text.clone()),
        }))
    }
}

/// The row to open. A removed line isn't in the file any more, so the next one counts. From
/// the name of the file, it's the first one that was added.
fn place_in(file: &FileChange, about: About) -> Option<&Row> {
    let ChangeBody::Rows(hunks) = &file.body else {
        return None;
    };
    let is_there = |row: &&Row| row.new.is_some();
    if let About::Line { hunk, line, .. } = about {
        let (before, after) = hunks.get(hunk)?.lines.split_at_checked(line)?;
        let after = after.iter().find(is_there);
        return after.or_else(|| before.iter().rev().find(is_there));
    }
    let mut rows = hunks.iter().flat_map(|hunk| &hunk.lines);
    let added = rows.clone().find(|row| row.kind == RowKind::Added);
    added.or_else(|| rows.find(is_there))
}
