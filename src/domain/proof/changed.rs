//! Which lines a pull request adds, from its files before and after.

use std::time::{Duration, Instant};

use similar::{Algorithm, ChangeTag, TextDiff};

use crate::domain::weakened::{FilePair, Text};
use crate::domain::{ChangeBody, ChangeKind, Changes, FileChange, Hunk, Row, RowKind, Sha};

/// Somebody waits for it, and with less time the difference only gets larger than it is.
const LONGEST: Duration = Duration::from_secs(2);

/// The lines that `head` adds to the files with these paths. Of the other lines it only
/// tells how many are gone, since they prove nothing.
pub fn added_lines(head: &Sha, files: &[FilePair], paths: &[&str]) -> Changes {
    let wanted = files.iter().filter(|file| paths.contains(&&*file.path));
    Changes {
        head: head.clone(),
        files: wanted.map(|file| change(file, LONGEST)).collect(),
        is_cut: false,
    }
}

/// How many lines come and go. `None` if nobody can tell.
pub(crate) fn lines_changed(file: &FilePair) -> Option<u32> {
    // `change` takes a picture for an empty text, if it is the old one.
    if file.was.as_ref().is_some_and(|was| !was.is_whole()) {
        return None;
    }
    let change = change(file, LONGEST);
    let is_known = matches!(change.body, ChangeBody::Rows(_));
    is_known.then(|| change.added.saturating_add(change.removed))
}

pub(super) fn change(file: &FilePair, longest: Duration) -> FileChange {
    let kind = match (&file.was, &file.now) {
        (None, _) => ChangeKind::Added,
        (_, None) => ChangeKind::Removed,
        _ if file.old_path.is_some() => ChangeKind::Renamed,
        _ => ChangeKind::Modified,
    };
    let mut change = FileChange {
        path: file.path.clone(),
        old_path: file.old_path.clone(),
        kind,
        added: 0,
        removed: 0,
        body: ChangeBody::Unreadable,
        // This one is the real path. Nobody shows it from here.
        has_odd_path: false,
        has_odd_old_path: false,
    };
    let now = match &file.now {
        None => "",
        Some(Text::Whole(now)) => now,
        Some(Text::TooLarge(_)) => {
            change.body = ChangeBody::TooLarge;
            return change;
        }
        Some(Text::NotText(_)) => {
            change.body = ChangeBody::Binary;
            return change;
        }
        Some(Text::Link(_) | Text::Submodule(_)) => return change,
    };
    let was = match &file.was {
        Some(Text::Whole(was)) => was,
        Some(Text::TooLarge(_)) => {
            change.body = ChangeBody::TooLarge;
            return change;
        }
        // It had no lines, so all of them are new.
        None | Some(Text::NotText(_) | Text::Link(_) | Text::Submodule(_)) => "",
    };
    let begun = Instant::now();
    // `Myers` gives up early on long texts, and then lines look new that aren't.
    let mut compare = TextDiff::configure();
    let compare = compare.algorithm(Algorithm::RawMyers).timeout(longest);
    let diff = compare.diff_lines(was, now);
    let mut lines = Vec::new();
    for line in diff.iter_all_changes() {
        match line.tag() {
            ChangeTag::Equal => {}
            ChangeTag::Delete => change.removed += 1,
            ChangeTag::Insert => {
                change.added += 1;
                let new = line.new_index().and_then(|at| u32::try_from(at + 1).ok());
                lines.push(Row {
                    kind: RowKind::Added,
                    old: None,
                    new,
                    text: line.value().trim_end_matches(['\n', '\r']).into(),
                    named: None,
                });
            }
        }
    }
    if begun.elapsed() >= longest {
        change.body = ChangeBody::TooLarge;
        return change;
    }
    let header = String::new();
    change.body = ChangeBody::Rows(vec![Hunk {
        named: None,
        header,
        lines,
    }]);
    change
}
