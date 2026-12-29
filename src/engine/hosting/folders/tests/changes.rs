//! The changes of a work folder, as the window shows them.

use std::os::unix::fs::PermissionsExt;

use super::*;
use crate::domain::folder_changes::FolderChanges;
use crate::domain::{ChangeBody, ChangeKind, Changes, FileChange, RowKind};
use crate::engine::hosting::folders::changes::changes_of;
use crate::engine::hosting::folders::{ChangedFolders, FolderPlace};
use crate::git::{ChangesNow, Commit, FileKind, FilePair, FileSide, Text, Tree};

fn on(branch: &str) -> FolderPlace {
    FolderPlace::Branch(branch.into())
}

impl Site {
    async fn changes(&self) -> FolderChanges {
        let changes = self.folders.changes_in("shop/pay", &on(BRANCH)).await;
        changes.expect("a look").expect("a folder")
    }
}

fn paths(changes: &FolderChanges) -> Vec<&str> {
    let files = changes.changes.files.iter();
    files.map(|file| &*file.path).collect()
}

fn file<'a>(changes: &'a FolderChanges, path: &str) -> &'a FileChange {
    let mut files = changes.changes.files.iter();
    let file = files.find(|file| file.path == path);
    file.unwrap_or_else(|| panic!("no {path} in {:?}", paths(changes)))
}

fn rows(file: &FileChange) -> Vec<(RowKind, Option<u32>, Option<u32>, &str)> {
    let ChangeBody::Rows(hunks) = &file.body else {
        panic!("no rows: {:?}", file.body);
    };
    let rows = hunks.iter().flat_map(|hunk| &hunk.lines);
    rows.map(|row| (row.kind, row.old, row.new, &*row.text))
        .collect()
}

#[tokio::test]
async fn the_files_come_with_their_lines_whether_committed_or_not() {
    let site = Site::new().await;
    site.main_moves("pay.rs", "one\ntwo\nthree\n");
    let from = site.main_moves("old.rs", "gone\n");
    let base = site.make().await;
    site.write("pay.rs", "one\n2\nthree\n").await;
    site.commit(&base).await;
    site.write("new.rs", "\tnew").await;
    fs::remove_file(site.folder().await.join("old.rs")).expect("remove");

    let changes = site.changes().await;

    assert_eq!(paths(&changes), ["new.rs", "old.rs", "pay.rs"]);
    assert_eq!((&*changes.repo, &*changes.branch), ("shop/pay", BRANCH));
    assert_eq!(changes.from, from);
    assert_eq!((changes.changes.is_cut, changes.left_out.total), (false, 0));
    let [new, old, pay] = &changes.changes.files[..] else {
        unreachable!("three were just seen");
    };
    let count = |file: &FileChange| (file.kind, file.added, file.removed);
    assert_eq!(count(new), (ChangeKind::Added, 1, 0));
    assert_eq!(count(old), (ChangeKind::Removed, 0, 1));
    assert_eq!(count(pay), (ChangeKind::Modified, 1, 1));
    let expected = [
        (RowKind::Same, Some(1), Some(1), "one"),
        (RowKind::Removed, Some(2), None, "two"),
        (RowKind::Added, None, Some(2), "2"),
        (RowKind::Same, Some(3), Some(3), "three"),
    ];
    assert_eq!(rows(pay), expected);
    let [first, end] = &rows(new)[..] else {
        panic!("{new:?}");
    };
    assert_eq!(*first, (RowKind::Added, None, Some(1), "\tnew"));
    assert_eq!(end.0, RowKind::NoNewline);
}

#[tokio::test]
async fn a_file_without_lines_says_why() {
    let site = Site::new().await;
    site.main_moves("moved.rs", "one\ntwo\nthree\nfour\n");
    site.main_moves("run.sh", "echo\n");
    site.make().await;
    let folder = site.folder().await;
    fs::rename(folder.join("moved.rs"), folder.join("there.rs")).expect("move");
    let run = fs::Permissions::from_mode(0o755);
    fs::set_permissions(folder.join("run.sh"), run).expect("rights");
    symlink("/etc/passwd", folder.join("link")).expect("link");
    fs::write(folder.join("picture"), b"a\0b").expect("write");
    site.write("empty", "").await;
    site.write("long", &"long\n".repeat(300_000)).await;

    let changes = site.changes().await;

    let moved = file(&changes, "there.rs");
    assert_eq!(moved.old_path.as_deref(), Some("moved.rs"));
    let of = |path| {
        let file = file(&changes, path);
        (file.kind, file.body.clone())
    };
    assert_eq!(
        of("there.rs"),
        (ChangeKind::Renamed, ChangeBody::OnlyRenamed)
    );
    assert_eq!(of("run.sh"), (ChangeKind::Other, ChangeBody::NoPatch));
    assert_eq!(of("picture"), (ChangeKind::Added, ChangeBody::Binary));
    assert_eq!(of("long"), (ChangeKind::Added, ChangeBody::TooLarge));
    assert_eq!(of("empty"), (ChangeKind::Added, ChangeBody::Rows(vec![])));
    // Only where it leads to, never what is there.
    let link = rows(file(&changes, "link"));
    assert_eq!(link[0], (RowKind::Added, None, Some(1), "/etc/passwd"));
    assert_eq!(link.len(), 2, "{link:?}");
}

#[tokio::test]
async fn names_and_lines_are_safe_to_show() {
    let site = Site::new().await;
    site.make().await;
    site.write("a\u{202e}b.rs", "pay\u{1b}[31m();\n").await;

    let changes = site.changes().await;

    let [file] = &changes.changes.files[..] else {
        panic!("{:?}", paths(&changes));
    };
    assert_eq!((&*file.path, file.has_odd_path), ("ab.rs", true));
    assert_eq!(rows(file)[0].3, "pay();");
}

#[tokio::test]
async fn a_file_that_looks_like_a_key_is_named_without_its_lines() {
    let site = Site::new().await;
    site.make().await;
    // In two parts, so that nobody takes this file for one with a key.
    let key = format!("-----BEGIN {}-----\nabc\n", "PRIVATE KEY");
    site.write("notes.txt", &key).await;

    let changes = site.changes().await;

    assert_eq!(paths(&changes), Vec::<&str>::new());
    assert_eq!(changes.left_out.first, ["notes.txt"]);
    assert_eq!(changes.left_out.total, 1);
}

#[tokio::test]
async fn the_folder_is_found_by_its_branch_and_by_its_path() {
    let site = Site::new().await;
    let look = async |at| site.folders.changes_in("shop/pay", &at).await;
    assert_eq!(look(on(BRANCH)).await, Ok(None));
    let store = site.world.path("works/git/stores/shop/pay");
    assert!(!store.exists(), "nothing is loaded only for a look");
    site.make().await;
    assert!(store.exists());
    site.write("new.rs", "new\n").await;
    let changes = site.changes().await;

    let by_path = look(FolderPlace::Path(site.folder().await)).await;

    assert_eq!(by_path, Ok(Some(changes)));
    let elsewhere = look(FolderPlace::Path(site.world.path("repo"))).await;
    assert_eq!(elsewhere, Ok(None));
    assert_eq!(look(on("feat/PAY-1")).await, Ok(None));
}

#[tokio::test]
async fn the_main_branch_can_have_another_name() {
    let site = Site::new().await;
    let git = |folder, words: &[&str]| site.world.git_in(folder, words);
    git("repo", &["push", "--quiet", "origin", "main:trunk"]);
    git("remote", &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
    git("repo", &["push", "--quiet", "origin", ":main"]);
    let base = site.make().await;
    site.write("new.rs", "new\n").await;
    // As after a new start.
    let folders = folders_in(&site.world, site.read_settings());

    let changes = folders.changes_in("shop/pay", &on(BRANCH)).await;

    let changes = changes.expect("a look").expect("a folder");
    assert_eq!(paths(&changes), ["new.rs"]);
    assert_eq!(changes.from, base);
}

#[tokio::test]
async fn a_look_changes_nothing_in_the_folder() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("new.rs", "new\n").await;
    let first = site.changes().await;

    assert_eq!(site.changes().await, first);

    assert_eq!(site.read("new.rs").await, "new\n");
    let newest = site.folders.newest(&place()).await.expect("a commit");
    assert_eq!(newest.commit, base);
    site.write("new.rs", "newer\n").await;
    assert_ne!(site.changes().await.changes.head, first.changes.head);
}

fn commit_id() -> Commit {
    Commit::parse(&"ab".repeat(20)).expect("a commit")
}

fn side(path: &str, text: Text) -> FileSide {
    FileSide {
        path: path.into(),
        kind: FileKind::Plain,
        id: String::new(),
        text,
    }
}

/// Files that are new, with these texts.
fn all_new(texts: impl IntoIterator<Item = String>) -> Changes {
    let pair = |(at, text)| FilePair {
        was: None,
        now: Some(side(&format!("{at}.rs"), Text::Whole(text))),
    };
    changes_of(&ChangesNow {
        from: commit_id(),
        files: Tree::parse(commit_id().as_str()).expect("a tree"),
        changes: texts.into_iter().enumerate().map(pair).collect(),
        left_out: Vec::new(),
    })
}

#[test]
fn too_many_files_are_cut_and_it_says_so() {
    let changes = all_new(vec![String::new(); 3000]);
    assert_eq!((changes.files.len(), changes.is_cut), (3000, false));

    let changes = all_new(vec![String::new(); 3001]);

    assert_eq!((changes.files.len(), changes.is_cut), (3000, true));
}

#[test]
fn files_that_are_too_long_together_come_without_lines_but_with_their_numbers() {
    let long = "line\n".repeat(15_000);
    let texts = [&long, &long, &long, &long, "short\n"];

    let changes = all_new(texts.map(ToString::to_string));

    let has_rows = |file: &FileChange| matches!(file.body, ChangeBody::Rows(_));
    let files = changes.files.iter();
    let seen: Vec<_> = files.map(|file| (file.added, has_rows(file))).collect();
    let expected = [
        (15_000, true),
        (15_000, true),
        (15_000, true),
        (15_000, false),
        (1, true),
    ];
    assert_eq!(seen, expected);
}

#[test]
fn another_repo_in_the_files_shows_its_commits() {
    let at = |id: &str| FileSide {
        kind: FileKind::Submodule,
        id: id.into(),
        ..side("vendor", Text::NotRead)
    };
    let changes = changes_of(&ChangesNow {
        from: commit_id(),
        files: Tree::parse(commit_id().as_str()).expect("a tree"),
        changes: vec![FilePair {
            was: Some(at("1a")),
            now: Some(at("2b")),
        }],
        left_out: Vec::new(),
    });

    let expected = [
        (RowKind::Removed, Some(1), None, "Subproject commit 1a"),
        (RowKind::Added, None, Some(1), "Subproject commit 2b"),
    ];
    assert_eq!(rows(&changes.files[0]), expected);
}
