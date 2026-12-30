//! Work that was put aside, as if stories had been dropped and handed over again.

use jiff::{SignedDuration, Timestamp};

use super::works::{ERRORS_BRANCH, first_of};
use super::{REPO, ago, diffs, key};
use crate::domain::Sha;
use crate::domain::put_aside::{
    AsideCommit, AsideEntry, AsideFiles, AsideId, AsideKind, AsideList, OnlyAside,
};

const DATES_BRANCH: &str = "PAY-148-fix-date-parsing";
/// The days for which a work folder stays at least.
const STAYS: i64 = 14;

/// The newest first.
pub(super) fn all(now: Timestamp) -> AsideList {
    let dates = entry(148, DATES_BRANCH, AsideKind::AgentGit, ago(now, 26 * 60));
    let errors = entry(
        157,
        ERRORS_BRANCH,
        AsideKind::WorkFolder,
        ago(now, 3 * 24 * 60),
    );
    AsideList {
        entries: vec![dates, errors],
        unread: Vec::new(),
    }
}

fn entry(story: u32, branch: &str, kind: AsideKind, since: Timestamp) -> AsideEntry {
    let folder = format!("{}~{branch}", since.as_millisecond());
    AsideEntry {
        branch: branch.into(),
        story: Some(key(story)),
        since,
        stays_until: since
            .checked_add(SignedDuration::from_hours(STAYS * 24))
            .ok(),
        // Nobody has such a folder.
        path: format!("/demo/trash/{REPO}/{folder}"),
        id: AsideId {
            repo: REPO.into(),
            kind,
            folder,
        },
    }
}

/// What would be lost with it.
pub(super) fn only_in(id: &AsideId, now: Timestamp) -> Option<OnlyAside> {
    let entries = all(now).entries;
    let entry = entries.into_iter().find(|entry| entry.id == *id)?;
    let commit = |id: &str, title: &str| AsideCommit {
        id: Sha(id.into()),
        title: title.into(),
        date: Some(entry.since),
        is_amended: false,
    };
    let nothing = OnlyAside {
        own: first_of([]),
        agent: first_of([]),
        staged: first_of([]),
        files: Some(AsideFiles {
            changed: first_of([]),
            new: first_of([]),
            ignored: first_of([]),
        }),
        repos: first_of([]),
        too_deep: first_of([]),
    };
    Some(match id.kind {
        AsideKind::AgentGit | AsideKind::LeftByAgent => OnlyAside {
            agent: first_of([commit(
                "b83c5e10f7a249d6c01e8b54a9f3d7260ce41b58",
                "Compare dates in the time zone of the customer",
            )]),
            ..nothing
        },
        AsideKind::WorkFolder => OnlyAside {
            own: first_of([commit(
                "2f96d1b7a04ce835f1d20b6c79a8e4530db7f1c6",
                "Try shorter messages for the import",
            )]),
            files: Some(AsideFiles {
                changed: first_of([diffs::IMPORT_FILE.into()]),
                new: first_of(["docs/import-errors.md".into()]),
                ignored: first_of([]),
            }),
            ..nothing
        },
    })
}
