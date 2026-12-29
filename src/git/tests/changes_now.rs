//! What a story has changed so far, with the files as they are in its folder.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use super::finish::in_conflict;
use super::story::{Story, key_file};
use super::world::has_sandbox;
use crate::git::{ChangesNow, Commit, FilePair, GitError, Text};

async fn look(story: &Story, main: &Commit) -> ChangesNow {
    let looked = story.world.folders.changes_now(&story.folder, main).await;
    looked.expect("should look")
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
    assert_eq!(looked.left_out, [] as [PathBuf; 0]);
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
    assert_eq!(looked.left_out, ["known.txt", "new.txt"].map(PathBuf::from));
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
    assert_eq!(looked.left_out.len(), 1, "{looked:?}");
    assert!(looked.left_out[0].starts_with("vendor/lib"), "{looked:?}");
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
