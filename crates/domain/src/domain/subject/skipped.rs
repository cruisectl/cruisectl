//! Which files a reader skips at first.

use super::{ChangeBody, FileChange};

/// More changed lines than this hide what stands below them.
const MOST_LINES: u32 = 400;

/// What package managers write. Others may use the same endings for real code.
const LOCK_FILES: [&str; 21] = [
    "Cargo.lock",
    "Gemfile.lock",
    "Package.resolved",
    "Pipfile.lock",
    "Podfile.lock",
    "bun.lock",
    "bun.lockb",
    "composer.lock",
    "deno.lock",
    "flake.lock",
    "go.sum",
    "gradle.lockfile",
    "mix.lock",
    "npm-shrinkwrap.json",
    "package-lock.json",
    "packages.lock.json",
    "pdm.lock",
    "pnpm-lock.yaml",
    "poetry.lock",
    "uv.lock",
    "yarn.lock",
];
const GENERATED_ENDS: [&str; 3] = [".min.js", ".min.css", ".snap"];
const SNAPSHOTS: &str = "__snapshots__";

/// Why a file shows only its name until the reader wants more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skipped {
    /// By its name. Nobody wrote it by hand.
    Generated,
    Large,
}

impl FileChange {
    /// One without lines has nothing to hide, and says why there are none.
    pub fn skipped(&self) -> Option<Skipped> {
        let ChangeBody::Rows(hunks) = &self.body else {
            return None;
        };
        if hunks.is_empty() {
            return None;
        }
        if self.is_generated() {
            return Some(Skipped::Generated);
        }
        let lines = self.added.saturating_add(self.removed);
        (lines > MOST_LINES).then_some(Skipped::Large)
    }

    /// By its name. Nobody wrote it by hand.
    pub fn is_generated(&self) -> bool {
        is_generated(&self.path)
    }
}

fn is_generated(path: &str) -> bool {
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    LOCK_FILES.contains(&name)
        || GENERATED_ENDS.iter().any(|end| name.ends_with(end))
        || folders.split('/').any(|folder| folder == SNAPSHOTS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{ChangeKind, Hunk};

    fn file(path: &str, added: u32, removed: u32) -> FileChange {
        FileChange {
            path: path.into(),
            has_odd_path: false,
            has_odd_old_path: false,
            old_path: None,
            kind: ChangeKind::Modified,
            added,
            removed,
            body: ChangeBody::Rows(vec![Hunk {
                named: None,
                header: "@@ -1 +1 @@".into(),
                lines: Vec::new(),
            }]),
        }
    }

    #[test]
    fn files_that_nobody_writes_by_hand_are_skipped() {
        for path in [
            "Cargo.lock",
            "web/package-lock.json",
            "go.sum",
            "public/app.min.js",
            "tests/ui/snapshots/board.snap",
            "src/__snapshots__/cart.test.ts.snap",
            "src/__snapshots__/cart.txt",
        ] {
            let skipped = file(path, 1, 0).skipped();
            assert_eq!(skipped, Some(Skipped::Generated), "{path}");
        }
        for path in [
            "src/lock.rs",
            "Cargo.lock/README.md",
            "docs/not-Cargo.lock",
            "door.lock",
            "src/min.js",
            "src/admin.js",
            "src/snap.rs",
            "my__snapshots__/a.rs",
            "",
        ] {
            assert_eq!(file(path, 1, 0).skipped(), None, "{path}");
        }
    }

    #[test]
    fn more_than_four_hundred_changed_lines_are_large() {
        assert_eq!(file("src/a.rs", 399, 1).skipped(), None);
        let large = Some(Skipped::Large);
        assert_eq!(file("src/a.rs", 400, 1).skipped(), large);
        assert_eq!(file("src/a.rs", 0, 401).skipped(), large);
        assert_eq!(file("src/a.rs", u32::MAX, u32::MAX).skipped(), large);
    }

    #[test]
    fn a_file_without_lines_is_not_skipped() {
        for body in [
            ChangeBody::TooLarge,
            ChangeBody::Binary,
            ChangeBody::Unreadable,
            ChangeBody::Rows(Vec::new()),
        ] {
            let file = FileChange {
                body,
                ..file("Cargo.lock", 900, 900)
            };
            assert_eq!(file.skipped(), None, "{file:?}");
        }
    }
}
