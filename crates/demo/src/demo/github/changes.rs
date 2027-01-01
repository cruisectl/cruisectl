//! The changed files of the pull requests.

use uuid::Uuid;

use super::diffs;
use super::runs::head;
use super::{MAIN, REPO, works};
use crate::domain::folder_changes::{FolderChanges, FolderOwner};
use crate::domain::put_aside::FirstOf;
use crate::domain::{ChangeBody, ChangeKind, Changes, FileChange, Pr, Row, RowKind, Sha, Since};
use crate::github::patch;

/// The pull request that the user knows already.
pub(super) const KNOWN: u32 = 88;

/// The commit of it that they have seen.
pub(super) fn seen() -> Sha {
    Sha("4b1d90c7e2a35f6808d1c9b7e3f2a6d5c4b3a291".into())
}

/// What came after a commit.
pub(super) fn since(pr: &Pr, from: &Sha) -> Since {
    if pr.id.number != KNOWN || *from != seen() {
        return Since::Gone;
    }
    let files = [
        ("src/webhook/retry.rs", diffs::RETRY_SINCE),
        ("config/shared.toml", diffs::SHARED_CONFIG),
    ];
    Since::Added(Changes {
        head: pr.head.clone(),
        files: files.map(|(path, text)| file(path, text)).into(),
        is_cut: false,
    })
}

pub(super) fn of(pr: &Pr) -> Option<Changes> {
    let files: &[(&str, &str)] = match pr.id.number {
        works::ERRORS_PR => &[(diffs::IMPORT_FILE, diffs::IMPORT)],
        83 => &[("src/audit.rs", diffs::AUDIT)],
        85 => &[
            ("src/export.rs", diffs::EXPORT),
            ("tests/export.rs", diffs::EXPORT_TEST),
        ],
        88 => &[
            ("src/webhook/retry.rs", diffs::RETRY),
            ("tests/webhook_retry.rs", diffs::RETRY_TEST),
            ("config/shared.toml", diffs::SHARED_CONFIG),
        ],
        90 => &[("src/date.rs", diffs::DATE)],
        91 => &[("src/auth/token.rs", diffs::TOKEN)],
        _ => return None,
    };
    let mut files: Vec<_> = files.iter().map(|(path, text)| file(path, text)).collect();
    if pr.id.number == 83 {
        files.extend(without_lines());
    }
    Some(Changes {
        head: pr.head.clone(),
        files,
        is_cut: false,
    })
}

/// What the agent on the rate limit has changed so far, which has no pull request yet, and what
/// is in the folder of a work.
pub(super) fn of_folder(owner: FolderOwner) -> Option<FolderChanges> {
    match owner {
        FolderOwner::Work(work) => return works::changes_of(work),
        FolderOwner::Session(id) if id != Uuid::from_u128(151) => return None,
        FolderOwner::Session(_) => {}
    }
    let new = FileChange {
        kind: ChangeKind::Added,
        ..file("src/http/limit.rs", diffs::RATE_LIMIT)
    };
    Some(FolderChanges {
        repo: REPO.into(),
        branch: "PAY-151-rate-limit".into(),
        from: head(MAIN),
        changes: Changes {
            // Made up, as the files are.
            head: Sha::of_files("8c2f5b7e01d94a63b8e7c5f2a1d06e93b47c8f15"),
            files: vec![new, file("src/http/mod.rs", diffs::WITH_RATE_LIMIT)],
            is_cut: false,
        },
        left_out: FirstOf {
            first: Vec::new(),
            total: 0,
        },
    })
}

/// The file with its known lines where they belong. All others are empty.
pub(super) fn text_of(pr: &Pr, path: &str) -> Option<String> {
    let files = of(pr)?.files;
    let file = files.into_iter().find(|file| file.path == path)?;
    let ChangeBody::Rows(hunks) = file.body else {
        return None;
    };
    let mut lines = vec!["The demo has only the parts of this file that changed.".to_string()];
    for row in hunks.into_iter().flat_map(|hunk| hunk.lines) {
        let Some(number) = row.new else {
            continue;
        };
        let at = usize::try_from(number).ok()?.checked_sub(1)?;
        lines.resize(lines.len().max(at + 1), String::new());
        lines[at] = row.text;
    }
    Some(lines.join("\n") + "\n")
}

/// What GitHub shows no lines of.
fn without_lines() -> [FileChange; 2] {
    let renamed = FileChange {
        path: "docs/audit.md".into(),
        has_odd_path: false,
        has_odd_old_path: false,
        old_path: Some("docs/logging.md".into()),
        kind: ChangeKind::Renamed,
        added: 0,
        removed: 0,
        body: ChangeBody::OnlyRenamed,
    };
    let large = FileChange {
        path: "Cargo.lock".into(),
        has_odd_path: false,
        has_odd_old_path: false,
        old_path: None,
        kind: ChangeKind::Modified,
        added: 2617,
        removed: 12,
        body: ChangeBody::TooLarge,
    };
    [renamed, large]
}

/// A changed file; its line counts are those of the patch.
pub(super) fn file(path: &str, text: &str) -> FileChange {
    let hunks = patch(text);
    let rows: Vec<&Row> = hunks
        .iter()
        .flatten()
        .flat_map(|hunk| &hunk.lines)
        .collect();
    let count = |kind| rows.iter().filter(|row| row.kind == kind).map(|_| 1).sum();
    FileChange {
        path: path.into(),
        has_odd_path: false,
        has_odd_old_path: false,
        old_path: None,
        kind: ChangeKind::Modified,
        added: count(RowKind::Added),
        removed: count(RowKind::Removed),
        body: hunks.map_or(ChangeBody::Unreadable, ChangeBody::Rows),
    }
}
