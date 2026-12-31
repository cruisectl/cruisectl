//! The changes of a work folder, as the window shows them.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;

use super::*;
use crate::agent::made_up::noted;
use crate::domain::folder_changes::{FolderChanges, WhyLeftOut};
use crate::domain::{ChangeBody, ChangeKind, Changes, FileChange, RowKind};
use crate::engine::hosting::folders::changes::changes_of;
use crate::engine::hosting::folders::{Beside, ChangedFolders, FolderPlace};
use crate::git::{ChangesNow, Commit, FileKind, FilePair, FileSide, Text, Tree};

/// No agent has noted a login under it, unless a test does.
const AGENTS: [WorkId; 1] = [WorkId(Uuid::from_u128(7))];
/// Of an agent.
const LOGIN: &str = "made-up-value-0123456789";

fn on(branch: &str) -> FolderPlace {
    FolderPlace::Branch(branch.into())
}

impl Site {
    async fn changes(&self) -> FolderChanges {
        let changes = self
            .folders
            .changes_in("shop/pay", &on(BRANCH), &AGENTS)
            .await;
        changes.expect("a look").expect("a folder")
    }
}

fn left_out(changes: &FolderChanges) -> Vec<(Option<&str>, WhyLeftOut)> {
    let files = changes.left_out.first.iter();
    files.map(|file| (file.path.as_deref(), file.why)).collect()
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
    assert_eq!(
        left_out(&changes),
        [(Some("notes.txt"), WhyLeftOut::LooksPrivate)]
    );
    assert_eq!(changes.left_out.total, 1);
}

#[tokio::test]
async fn the_folder_is_found_by_its_branch_and_by_its_path() {
    let site = Site::new().await;
    let look = async |at| site.folders.changes_in("shop/pay", &at, &AGENTS).await;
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

    let changes = folders.changes_in("shop/pay", &on(BRANCH), &AGENTS).await;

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
    let second = site.changes().await.changes.head;
    assert_ne!(second, first.changes.head);
    assert_eq!(second.commit(), None, "nobody has committed these files");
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
        left_out: BTreeMap::new(),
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
        left_out: BTreeMap::new(),
    });

    let expected = [
        (RowKind::Removed, Some(1), None, "Subproject commit 1a"),
        (RowKind::Added, None, Some(1), "Subproject commit 2b"),
    ];
    assert_eq!(rows(&changes.files[0]), expected);
}

fn note_login(site: &Site) {
    let id = AGENTS[0].0.to_string();
    let own = site.world.path("works/agent-homes/claude/works").join(&id);
    fs::create_dir_all(own).expect("folder");
    noted(&site.world.path("works"), "claude", &id, LOGIN);
}

#[tokio::test]
async fn the_login_of_an_agent_is_never_shown() {
    let site = Site::new().await;
    site.main_moves("was.rs", &format!("let old = \"{LOGIN}\";\n"));
    site.main_moves(&format!("old/{LOGIN}.rs"), "one\ntwo\nthree\n");
    site.make().await;
    note_login(&site);
    let folder = site.folder().await;
    site.write("fine.rs", "fine\n").await;
    site.write("now.rs", &format!("let key = \"{LOGIN}\";\n"))
        .await;
    // Readers don't see what parts it here.
    let parted = LOGIN.replace("value", "va\u{200b}lue");
    site.write("parted.rs", &parted).await;
    site.write("was.rs", "let old = 1;\n").await;
    fs::rename(
        folder.join(format!("old/{LOGIN}.rs")),
        folder.join("moved.rs"),
    )
    .expect("move");
    site.write(&format!("deep/{LOGIN}/a.rs"), "x\n").await;
    let env = format!("{LOGIN}/.env");
    site.write(&env, "A=1\n").await;

    let changes = site.changes().await;

    assert!(!format!("{changes:?}").contains(LOGIN), "{changes:?}");
    assert_eq!(paths(&changes), ["fine.rs"]);
    let names = [
        None,
        None,
        Some("moved.rs"),
        Some("now.rs"),
        Some("parted.rs"),
        Some("was.rs"),
    ];
    let mut found = left_out(&changes);
    found.sort_by_key(|(path, _)| *path);
    assert_eq!(found, names.map(|path| (path, WhyLeftOut::AgentLogin)));
}

/// The error would name the file.
#[tokio::test]
async fn the_login_of_an_agent_is_not_shown_in_an_error_either() {
    let site = Site::new().await;
    site.make().await;
    note_login(&site);
    site.write(&format!("{LOGIN}/a.rs"), "x\n").await;
    let folder = site.folder().await.join(LOGIN);
    let (big, pipe) = (folder.join("big.bin"), folder.join(".gitignore"));
    let at = on(BRANCH);
    let look = async || {
        let looked = site.folders.changes_in("shop/pay", &at, &AGENTS).await;
        looked.expect_err("something is in the way").why
    };

    let file = fs::File::create(&big).expect("create");
    file.set_len(101 * 1024 * 1024).expect("make it large");
    let too_large = look().await;
    fs::remove_file(&big).expect("delete");
    let made = Command::new("mkfifo").arg(&pipe).status();
    assert!(made.expect("mkfifo").success());
    let no_file = look().await;

    let expected = "The changes can't be read, and the name of a file or folder there has your \
                    login for agents in it. Give it another name, then look again";
    assert_eq!([too_large.as_str(), no_file.as_str()], [expected; 2]);
}

#[tokio::test]
async fn nothing_is_shown_if_nobody_can_tell_which_logins_there_were() {
    let site = Site::new().await;
    site.make().await;
    note_login(&site);
    let noted = site.world.path("works/agent-homes/claude");
    let is_note = |path: &Path| path.is_file() && fs::read(path).is_ok_and(|text| !text.is_empty());
    let mut folders = vec![noted];
    let mut notes = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                folders.push(path);
            } else if is_note(&path) {
                notes.push(path);
            }
        }
    }
    for note in notes {
        fs::write(note, "damaged").expect("write");
    }

    let at = on(BRANCH);
    let look = site.folders.changes_in("shop/pay", &at, &AGENTS).await;

    let why = look.expect_err("nobody can tell").why;
    assert!(why.starts_with("Nobody can tell whether a login"), "{why}");
    assert!(!why.contains("drop this work"), "{why}");
}

/// Everything that our Git data of the repo says about the remote.
fn known_of_remote(site: &Site) -> (String, String) {
    let store = site.world.path("works/git/stores/shop/pay");
    let config = fs::read_to_string(store.join("config")).expect("settings");
    (config, site.world.git_in(&store, &["for-each-ref"]))
}

#[tokio::test]
async fn a_look_asks_no_remote_also_after_a_new_start() {
    let site = Site::new().await;
    site.make().await;
    site.write("new.rs", "new\n").await;
    let expected = site.changes().await;
    fs::rename(site.world.path("remote"), site.world.path("offline")).expect("move");
    let folders = folders_in(&site.world, site.read_settings());

    let changes = folders.changes_in("shop/pay", &on(BRANCH), &AGENTS).await;

    assert_eq!(changes, Ok(Some(expected)));
}

#[tokio::test]
async fn a_look_after_a_new_address_loads_nothing_and_says_so() {
    let site = Site::new().await;
    site.make().await;
    fs::create_dir_all(site.world.path("moved/shop")).expect("folder");
    symlink(site.world.path("remote"), site.world.path("moved/shop/pay")).expect("link");
    site.main_moves("more.rs", "more\n");
    let before = known_of_remote(&site);
    site.set_remote("moved/shop/pay");

    let at = on(BRANCH);
    let look = site.folders.changes_in("shop/pay", &at, &AGENTS).await;

    let why = look.expect_err("another address").why;
    assert!(
        why.starts_with("The address of its repo has changed"),
        "{why}"
    );
    assert_eq!(known_of_remote(&site), before);
}

/// The next one who links the repo learns it, and after a new start it is still known.
#[tokio::test]
async fn a_main_branch_that_gets_another_name_is_noted() {
    let site = Site::new().await;
    site.make().await;
    let git = |folder, words: &[&str]| site.world.git_in(folder, words);
    git("repo", &["push", "--quiet", "origin", "main:trunk"]);
    git("remote", &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
    git("repo", &["push", "--quiet", "origin", ":main"]);
    let other = WorkPlace {
        branch: "feat/PAY-9".into(),
        id: WorkId(Uuid::from_u128(9)),
        ..place()
    };
    let first = folders_in(&site.world, site.read_settings());
    first.make(&other).await.expect("a folder");
    let folders = folders_in(&site.world, site.read_settings());

    let look = folders
        .changes_in("shop/pay", &on("feat/PAY-9"), &AGENTS)
        .await;

    let changes = look.expect("a look").expect("a folder");
    assert_eq!(paths(&changes), Vec::<&str>::new());
}

#[tokio::test]
async fn a_look_leaves_the_folders_of_other_stories_alone() {
    let site = Site::new().await;
    site.make().await;
    let other = WorkPlace {
        branch: "feat/PAY-9".into(),
        id: WorkId(Uuid::from_u128(9)),
        ..place()
    };
    site.folders.make(&other).await.expect("a folder");
    // As after a crash in the middle of an import.
    let import = site.folder_of("feat/PAY-9").await.join(".git/import");
    fs::create_dir(&import).expect("folder");

    let at = FolderPlace::Path(site.folder().await);
    let look = site.folders.changes_in("shop/pay", &at, &AGENTS).await;

    assert!(matches!(look, Ok(Some(_))), "{look:?}");
    assert!(import.exists());
}

#[tokio::test]
async fn an_error_does_not_tell_to_drop_a_work() {
    let site = Site::new().await;
    site.make().await;
    site.write_settings(String::new());
    let folders = Beside::new(folders_in(&site.world, site.read_settings()));

    let look = folders.changes_in("shop/pay", &on(BRANCH), &AGENTS).await;

    let why = look.expect_err("no repo").why;
    assert!(why.ends_with("Bring it back"), "{why}");
}

#[test]
fn an_old_name_that_can_not_be_shown_is_marked() {
    let pair = |was: &str| FilePair {
        was: Some(side(was, Text::Whole("one\n".into()))),
        now: Some(side("new.rs", Text::Whole("one\n".into()))),
    };
    for (was, is_odd) in [("old.rs", false), ("o\u{202e}ld.rs", true)] {
        let changes = changes_of(&ChangesNow {
            from: commit_id(),
            files: Tree::parse(commit_id().as_str()).expect("a tree"),
            changes: vec![pair(was)],
            left_out: BTreeMap::new(),
        });
        let [file] = &changes.files[..] else {
            panic!("{changes:?}");
        };
        assert_eq!(file.old_path.as_deref(), Some("old.rs"));
        assert_eq!((file.has_odd_old_path, file.has_odd_path), (is_odd, false));
    }
}
