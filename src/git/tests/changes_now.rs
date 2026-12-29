//! What a story has changed so far, with the files as they are in its folder.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use super::finish::in_conflict;
use super::late::cut_off_without;
use super::story::{Story, key_file};
use super::world::has_sandbox;
use crate::domain::folder_changes::WhyLeftOut;
use crate::git::stops::{run_until, watch};
use crate::git::{ChangesNow, Commit, FilePair, GitError, MOST_CHANGED, Text};

async fn look(story: &Story, main: &Commit) -> ChangesNow {
    let looked = story.world.folders.changes_now(&story.folder, main).await;
    looked.expect("should look")
}

fn left_out(looked: &ChangesNow) -> Vec<(&str, WhyLeftOut)> {
    let files = looked.left_out.iter();
    files
        .map(|(path, why)| (path.to_str().expect("a name"), *why))
        .collect()
}

/// The path of each file, and its text by now.
fn now(looked: &ChangesNow) -> Vec<(&str, Option<&str>)> {
    let files = looked.changes.iter().map(|FilePair { was, now }| {
        let side = now.as_ref().or(was.as_ref()).expect("a side");
        let text = now.as_ref().map(|now| match &now.text {
            Text::Whole(text) => text.as_str(),
            other => panic!("{other:?}"),
        });
        (side.path.to_str().expect("a name"), text)
    });
    files.collect()
}

/// Everything in the Git folder of the user but what a look may write there.
fn git_data(story: &Story) -> Vec<(PathBuf, Vec<u8>)> {
    let mut folders = vec![story.path(".git")];
    let mut files = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                folders.push(path);
            } else if !path.ends_with("info/exclude") {
                files.push((path.clone(), fs::read(path).expect("a file")));
            }
        }
    }
    files.sort();
    files
}

#[tokio::test]
async fn files_count_with_and_without_a_commit() {
    let story = Story::new().await;
    assert_eq!(now(&look(&story, &story.start).await), []);
    story.write("total.rs", "committed\n");
    story.commit(&story.start).await;
    story.write("new.rs", "new\n");
    story.write("run.log", "ignored\n");
    fs::remove_file(story.path("src/tax.rs")).expect("delete");
    let before = git_data(&story);

    let looked = look(&story, &story.start).await;

    let expected = [
        ("new.rs", Some("new\n")),
        ("src/tax.rs", None),
        ("total.rs", Some("committed\n")),
    ];
    assert_eq!(now(&looked), expected);
    assert_eq!(looked.from, story.start);
    assert_eq!(left_out(&looked), []);
    assert_eq!(git_data(&story), before, "it only looks");
    assert_eq!(story.world.leftovers(), 0);
}

/// Notes on lines rely on it.
#[tokio::test]
async fn the_same_files_have_the_same_name_and_others_another() {
    let story = Story::new().await;
    story.write("total.rs", "ours\n");
    let first = look(&story, &story.start).await.files;
    assert_eq!(look(&story, &story.start).await.files, first);

    story.commit(&story.start).await;
    assert_eq!(look(&story, &story.start).await.files, first);

    story.write("total.rs", "else\n");
    assert_ne!(look(&story, &story.start).await.files, first);
}

#[tokio::test]
async fn a_running_agent_is_seen_before_its_commits_are_taken_over() {
    let story = Story::new().await;
    if !has_sandbox(&story.world.git) {
        return;
    }
    let agent = story.world.prepare(&story.folder).await;
    story.world.agent_work(&agent, "one.rs");
    story.write("two.rs", "two\n");

    let looked = look(&story, &story.start).await;

    let names: Vec<_> = now(&looked).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["one.rs", "two.rs"]);
    assert_eq!(story.head(), story.start, "its commits stay where they are");
}

#[tokio::test]
async fn what_main_has_changed_is_not_ours() {
    let story = Story::new().await;
    story.write("total.rs", "ours\n");
    let main = story.main_moves(&[("src/tax.rs", "theirs\n")], &[]).await;

    let looked = look(&story, &main).await;

    assert_eq!(now(&looked), [("total.rs", Some("ours\n"))]);
    assert_eq!(looked.from, story.start);
}

/// The files of main lie in the folder then, although no commit of the branch has them.
#[tokio::test]
async fn what_main_has_changed_is_not_ours_while_its_merge_waits() {
    let (story, _, main) = in_conflict().await;
    story.write("total.rs", "solved\n");

    let looked = look(&story, &main).await;

    let ours = [("mine.rs", Some("mine\n")), ("total.rs", Some("solved\n"))];
    assert_eq!(now(&looked), ours);
    assert_eq!(looked.from, main);
}

#[tokio::test]
async fn a_file_with_a_key_is_named_but_not_read() {
    let story = Story::with_files(&[("known.txt", "a word\n")]).await;
    story.write("known.txt", key_file("PRIVATE KEY"));
    story.write("new.txt", key_file("PRIVATE KEY"));
    story.write("total.rs", "ours\n");

    let looked = look(&story, &story.start).await;

    assert_eq!(now(&looked), [("total.rs", Some("ours\n"))]);
    let expected = ["known.txt", "new.txt"].map(|path| (path, WhyLeftOut::LooksPrivate));
    assert_eq!(left_out(&looked), expected);
}

/// Git would obey the settings of such a repo.
#[tokio::test]
async fn another_repo_in_the_folder_is_named_and_stays_closed() {
    let story = Story::new().await;
    let trap = story.world.path("trap");
    let repo = story.path("vendor/lib");
    fs::create_dir_all(&repo).expect("folder");
    story.world.git_in(&repo, &["init", "--quiet"]);
    let script = format!("touch '{}'", trap.display());
    story
        .world
        .git_in(&repo, &["config", "core.fsmonitor", &script]);
    story.write("vendor/lib/a.rs", "a\n");
    let ignored = || fs::read(story.path(".git/info/exclude")).ok();
    let before = ignored();

    let looked = look(&story, &story.start).await;

    assert_eq!(ignored(), before, "it only looks");

    assert_eq!(now(&looked), []);
    assert_eq!(left_out(&looked), [("vendor/lib", WhyLeftOut::OtherRepo)]);
    assert!(!trap.exists());
}

/// An agent can put a link where a file was, to anything that the user can read.
#[tokio::test]
async fn a_link_is_never_followed() {
    let story = Story::new().await;
    let secret = story.world.path("secret");
    fs::write(&secret, "made up\n").expect("write");
    fs::remove_file(story.path("total.rs")).expect("delete");
    symlink(&secret, story.path("total.rs")).expect("link");

    let looked = look(&story, &story.start).await;

    let sides = looked.changes.iter().filter_map(|pair| pair.now.as_ref());
    let texts: Vec<_> = sides.map(|side| &side.text).collect();
    assert_eq!(texts, [&Text::Whole(secret.display().to_string())]);
}

#[tokio::test]
async fn another_branch_in_the_folder_is_an_error() {
    let story = Story::new().await;
    story.git(&["checkout", "--quiet", "-b", "other"]);

    let folders = &story.world.folders;
    let looked = folders.changes_now(&story.folder, &story.start).await;

    assert_eq!(looked, Err(GitError::OtherHead));
    assert!(Path::new(&story.path("total.rs")).exists());
}

/// Whatever happened to it: committed by hand, changed, deleted or renamed.
#[tokio::test]
async fn a_key_is_not_read_on_either_side() {
    let key = key_file("PRIVATE KEY");
    let known = [(".env", "A=1\n"), ("gone.txt", &key), ("was.key", "abc\n")];
    let story = Story::with_files(&known).await;
    fs::remove_file(story.path(".env")).expect("delete");
    fs::remove_file(story.path("gone.txt")).expect("delete");
    fs::rename(story.path("was.key"), story.path("now.txt")).expect("move");
    // Another one, or Git takes it for the old file.
    story.write("mine.txt", key_file("RSA PRIVATE KEY") + "of my own\n");
    story.write(".env.local", "B=2\n");
    story.git(&["add", "--force", "mine.txt", ".env.local"]);
    story.git(&["commit", "--quiet", "-m", "By hand"]);

    let looked = look(&story, &story.start).await;

    assert_eq!(now(&looked), []);
    let names = [".env", ".env.local", "gone.txt", "mine.txt", "now.txt"];
    let expected = names.map(|path| (path, WhyLeftOut::LooksPrivate));
    assert_eq!(left_out(&looked), expected);
}

/// Only a part of what main has changed is there then.
#[tokio::test]
async fn nothing_is_told_while_files_of_main_are_missing() {
    let mut story = Story::with_files(&[("a.rs", "a\n"), ("b.rs", "b\n")]).await;
    cut_off_without(&mut story, "total.rs").await;
    let main = story.world.commit_of("remote", "main");
    let folders = &story.world.folders;
    let merging = folders.changes_now(&story.folder, &main).await;
    assert_eq!(merging, Err(GitError::HalfWritten));

    let (story, _, main) = in_conflict().await;
    let folders = &story.world.folders;
    let before = folders.changes_now(&story.folder, &main).await;
    let mut was_half = false;
    for after in [20, 40, 60, 80] {
        if run_until(after, Box::pin(story.undo())).await.is_some() {
            break;
        }
        let looked = folders.changes_now(&story.folder, &main).await;
        let is_half = looked == Err(GitError::HalfWritten);
        was_half |= is_half;
        assert!(is_half || looked == before, "after {after}: {looked:?}");
    }
    assert!(was_half);
}

/// Its files are main's, although the branch didn't have main yet when the look began.
#[tokio::test]
async fn a_merge_in_the_middle_of_a_look_does_not_count_as_ours() {
    let story = Story::new().await;
    story.write("total.rs", "ours\n");
    let ours = story.commit(&story.start).await;
    let main = story.main_moves(&[("src/tax.rs", "theirs\n")], &[]).await;
    story.git(&["merge", "--quiet", "--no-edit", main.as_str()]);
    let merged = story.head();
    let folder = story.folder.path().to_path_buf();
    let set_to = move |commit: &Commit| {
        let words = ["reset", "--quiet", "--hard", commit.as_str()];
        let git = Command::new("git")
            .arg("-C")
            .arg(&folder)
            .args(words)
            .status();
        assert!(git.expect("Git").success());
    };

    for step in 0.. {
        set_to(&ours);
        let done = Rc::new(Cell::new(false));
        let (is_done, set_to, merged) = (done.clone(), set_to.clone(), merged.clone());
        let mut steps = 0;
        let merge = move || {
            if steps == step {
                set_to(&merged);
                is_done.set(true);
            }
            steps += 1;
        };
        let looked = watch(merge, look(&story, &main)).await;
        assert_eq!(now(&looked), [("total.rs", Some("ours\n"))], "step {step}");
        if !done.get() {
            assert!(step > 10, "it was in the middle");
            break;
        }
    }
}

/// Every file below it, with its text.
fn files_below(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut folders = vec![root.to_path_buf()];
    let mut files = BTreeMap::new();
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("a folder") {
            let entry = entry.expect("an entry");
            let kind = entry.file_type().expect("a kind");
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() {
                files.insert(entry.path(), fs::read(entry.path()).expect("a file"));
            }
        }
    }
    files
}

/// The branch stays where it is then. Only the note says that the files are no longer main's.
#[tokio::test]
async fn a_merge_undone_in_the_middle_of_a_look_deletes_no_files_of_main() {
    let (story, _, main) = in_conflict().await;
    let data = story.world.path("data");
    let waiting = files_below(&data);
    let before = look(&story, &main).await;
    story.undo().await.expect("undo");
    let undone = files_below(&data);
    let after = look(&story, &main).await;
    assert_ne!(before, after);
    // Leaves alone what only the look has made.
    let set_to = |from: &BTreeMap<PathBuf, Vec<u8>>, to: &BTreeMap<PathBuf, Vec<u8>>| {
        for path in from.keys().filter(|path| !to.contains_key(*path)) {
            fs::remove_file(path).expect("delete");
        }
        for (path, text) in to
            .iter()
            .filter(|(path, text)| from.get(*path) != Some(text))
        {
            fs::create_dir_all(path.parent().expect("a folder")).expect("create");
            fs::write(path, text).expect("write");
        }
    };
    set_to(&undone, &waiting);

    // Every single one would take three times as long.
    for step in (0..).step_by(3) {
        let done = Rc::new(Cell::new(false));
        let (is_done, from, to) = (done.clone(), waiting.clone(), undone.clone());
        let mut steps = 0;
        let undo = move || {
            if steps == step {
                set_to(&from, &to);
                is_done.set(true);
            }
            steps += 1;
        };
        let looked = watch(undo, look(&story, &main)).await;
        assert!(
            looked == before || looked == after,
            "step {step}: {looked:?}"
        );
        if !done.get() {
            assert!(step > 10, "it was in the middle");
            break;
        }
        set_to(&undone, &waiting);
    }
}

#[tokio::test]
async fn a_change_that_git_was_told_not_to_see_is_named() {
    let files = [
        ("same.rs", "same\n"),
        ("away.rs", "away\n"),
        ("sparse.rs", "x\n"),
    ];
    let story = Story::with_files(&files).await;
    let skipped = ["src/tax.rs", "same.rs", "sparse.rs"];
    story.git(&[&["update-index", "--skip-worktree"][..], &skipped].concat());
    story.git(&["update-index", "--assume-unchanged", "total.rs", "away.rs"]);
    story.write("src/tax.rs", "changed\n");
    story.write("total.rs", "changed\n");
    story.write("seen.rs", "seen\n");
    for gone in ["away.rs", "sparse.rs"] {
        fs::remove_file(story.path(gone)).expect("delete");
    }

    let looked = look(&story, &story.start).await;

    assert_eq!(now(&looked), [("seen.rs", Some("seen\n"))]);
    let hidden = ["away.rs", "src/tax.rs", "total.rs"];
    let expected = hidden.map(|path| (path, WhyLeftOut::Hidden));
    assert_eq!(left_out(&looked), expected);
}

#[tokio::test]
async fn a_submodule_is_named_unless_it_is_empty() {
    let story = Story::new().await;
    let entry = format!("160000,{},lib", "1".repeat(40));
    let words = ["update-index", "--add", "--cacheinfo", &entry];
    story.world.git_in("repo", &words);
    let main = story.push_main("with a submodule").await;
    story.merge(&story.start, &main).await.expect("a merge");
    let looked = look(&story, &main).await;
    assert_eq!((now(&looked), left_out(&looked)), (vec![], vec![]));
    let named = [("lib", WhyLeftOut::Submodule)];

    story.write("lib/new.rs", "work\n");
    assert_eq!(left_out(&look(&story, &main).await), named);
    story.world.git_in(story.path("lib"), &["init", "--quiet"]);
    assert_eq!(left_out(&look(&story, &main).await), named);
    fs::remove_dir_all(story.path("lib")).expect("delete");
    assert_eq!(left_out(&look(&story, &main).await), named);
    story.write("lib", "a file\n");
    assert_eq!(left_out(&look(&story, &main).await), named);
}

/// Git would wait for somebody to write into it.
#[tokio::test]
async fn a_pipe_in_place_of_a_file_with_rules_is_an_error_at_once() {
    for name in [".gitattributes", "src/.gitignore"] {
        let story = Story::new().await;
        let pipe = story.path(name);
        let made = Command::new("mkfifo").arg(&pipe).status();
        assert!(made.expect("mkfifo").success());

        let folders = &story.world.folders;
        let looked = folders.changes_now(&story.folder, &story.start);
        let looked = tokio::time::timeout(Duration::from_secs(30), looked).await;

        let expected = Err(GitError::NotAFile(name.into()));
        assert_eq!(looked.expect("an answer"), expected);
    }
}

#[tokio::test]
async fn a_look_that_takes_too_long_ends() {
    let story = Story::new().await;
    let limit = Duration::from_millis(1);

    let folders = &story.world.folders;
    let looked = folders.changes_within(limit, &story.folder, &story.start);

    assert_eq!(looked.await, Err(GitError::TimedOut));
}

#[tokio::test]
async fn small_files_are_read_up_to_the_last_one_that_counts() {
    let story = Story::new().await;
    for at in 0..=MOST_CHANGED {
        story.write(format!("many/{at:04}.rs"), "one line\n");
    }

    let looked = look(&story, &story.start).await;

    let is_read = |pair: &FilePair| {
        let now = pair.now.as_ref().expect("a new file");
        now.text == Text::Whole("one line\n".into())
    };
    let read: Vec<bool> = looked.changes.iter().map(is_read).collect();
    assert_eq!(read, [vec![true; MOST_CHANGED], vec![false]].concat());
}

/// A build or a log does that beside an agent.
#[tokio::test]
async fn files_that_change_all_the_time_are_not_called_a_fault_of_git() {
    let story = Story::new().await;
    let paths: Vec<_> = (0..20).map(|at| story.path(format!("{at}.txt"))).collect();
    let is_over = Arc::new(AtomicBool::new(false));
    let ends = is_over.clone();
    let writer = thread::spawn(move || {
        let text = "a line that is written again and again\n".repeat(20_000);
        while !ends.load(Ordering::Relaxed) {
            for path in &paths {
                fs::write(path, &text).expect("write");
            }
        }
    });

    let mut answers = Vec::new();
    for _ in 0..8 {
        let folders = &story.world.folders;
        answers.push(folders.changes_now(&story.folder, &story.start).await);
    }

    is_over.store(true, Ordering::Relaxed);
    writer.join().expect("no panic");
    for answer in answers {
        let is_fine = answer.is_ok() || answer == Err(GitError::Changing);
        assert!(is_fine, "{:?}", answer.map(|looked| looked.left_out));
    }
}
