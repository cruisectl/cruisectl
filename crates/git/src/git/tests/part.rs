//! A work folder with only some files of a change that is finished elsewhere.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use super::story::Story;
use super::world::{BRANCH, has_sandbox};
use crate::git::{Commit, GitError, PartFolder, PartOfChange, Refused, Taken, WorkFolder};

const PART: &str = "feat/PAY-142-round-totals-part-1";
const FILES: [(&str, &str); 4] = [
    ("a.rs", "one\ntwo\nthree\nfour\nfive\n"),
    ("b.rs", "b\n"),
    ("old.rs", "a file that gets another name\n"),
    ("gone.rs", "gone\n"),
];

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

fn refused<T>(why: Refused) -> Result<T, GitError> {
    Err(GitError::Refused(why))
}

/// A change of all files, which the remote has.
async fn finished() -> (Story, Commit) {
    let story = Story::with_files(&FILES).await;
    story.write("a.rs", "ONE\ntwo\nthree\nfour\nfive\n");
    story.write("b.rs", "B\n");
    story.write("new/c.rs", "c\n");
    fs::rename(story.path("old.rs"), story.path("moved.rs")).expect("rename");
    fs::remove_file(story.path("gone.rs")).expect("delete");
    let whole = commit(&story).await;
    (story, whole)
}

async fn commit(story: &Story) -> Commit {
    let whole = story.commit(&story.start).await;
    story.push_by_hand().await;
    whole
}

async fn try_part(story: &Story, whole: &Commit, files: &[&str]) -> Result<PartFolder, GitError> {
    let main = story.world.commit_of("remote", "main");
    let files = paths(files);
    let part = PartOfChange {
        whole,
        files: &files,
    };
    let folders = &story.world.folders;
    folders.create_part(PART, &main, &part).await
}

/// Whether the folder is still as it was made for these files.
async fn known(
    story: &Story,
    folder: &WorkFolder,
    whole: &Commit,
    files: &[&str],
) -> Result<Option<PartFolder>, GitError> {
    let files = paths(files);
    let part = PartOfChange {
        whole,
        files: &files,
    };
    let folders = &story.world.folders;
    folders.untouched_part(folder, &part).await
}

/// The same world, seen from the folder of the part.
fn inside(story: Story, made: &PartFolder) -> Story {
    Story {
        folder: made.created.folder.clone(),
        start: story.world.commit_of("remote", "main"),
        world: story.world,
    }
}

/// A change that somebody has made with Git alone.
async fn changed_by_hand(files: &[(&str, &str)], change: impl FnOnce(&Story)) -> (Story, Commit) {
    let story = Story::with_files(files).await;
    change(&story);
    story.git(&["add", "--all", "--force"]);
    story.git(&["commit", "--quiet", "-m", "whole"]);
    story.push_by_hand().await;
    let whole = story.head();
    (story, whole)
}

async fn part(story: &Story, whole: &Commit, files: &[&str]) -> PartFolder {
    let part = try_part(story, whole, files).await;
    part.expect("a folder for the part")
}

fn read(folder: &WorkFolder, file: &str) -> Option<String> {
    fs::read_to_string(folder.path().join(file)).ok()
}

/// What Git says about the folder, without the spaces around it.
fn status(story: &Story, folder: &WorkFolder) -> Vec<String> {
    let words = ["status", "--porcelain", "--untracked-files=all"];
    let status = story.world.git_in(folder.path(), &words);
    status.lines().map(|line| line.trim().into()).collect()
}

#[tokio::test]
async fn a_part_has_its_files_as_they_are_in_the_whole_change() {
    let (story, whole) = finished().await;

    let made = part(&story, &whole, &["a.rs", "new/c.rs", "gone.rs"]).await;

    let folder = &made.created.folder;
    assert_eq!(folder.branch(), PART);
    let main = story.world.commit_of("remote", "main");
    assert_eq!(story.world.commit_of(folder.path(), "HEAD"), main);
    assert_eq!(
        read(folder, "a.rs").as_deref(),
        Some("ONE\ntwo\nthree\nfour\nfive\n")
    );
    assert_eq!(read(folder, "new/c.rs").as_deref(), Some("c\n"));
    assert_eq!(read(folder, "gone.rs"), None);
    // The others are as in main, and nothing is staged or committed.
    assert_eq!(read(folder, "b.rs").as_deref(), Some("b\n"));
    assert!(read(folder, "moved.rs").is_none() && read(folder, "old.rs").is_some());
    assert_eq!(
        status(&story, folder),
        ["M a.rs", "D gone.rs", "?? new/c.rs"]
    );
    assert_eq!((made.conflicts, made.missing), (vec![], vec![]));
    assert_eq!(made.held_up, paths(&[]));
    assert_eq!(story.world.leftovers(), 0);
    // The change itself stays as it is.
    assert_eq!((story.head(), story.status()), (whole, String::new()));
}

#[tokio::test]
async fn a_renamed_file_goes_along_with_both_names() {
    let (story, whole) = finished().await;
    let folder = part(&story, &whole, &["moved.rs", "old.rs"])
        .await
        .created
        .folder;
    assert_eq!(status(&story, &folder), ["D old.rs", "?? moved.rs"]);
}

#[tokio::test]
async fn a_program_and_a_link_stay_what_they_are() {
    let story = Story::with_files(&FILES).await;
    story.write("run.sh", "#!/bin/sh\n");
    let rights = fs::Permissions::from_mode(0o755);
    fs::set_permissions(story.path("run.sh"), rights).expect("rights");
    std::os::unix::fs::symlink("a.rs", story.path("link")).expect("link");
    let whole = commit(&story).await;

    let folder = part(&story, &whole, &["run.sh", "link"])
        .await
        .created
        .folder;

    let mode = fs::metadata(folder.path().join("run.sh")).expect("a file");
    assert_eq!(mode.permissions().mode() & 0o111, 0o111);
    let link = fs::read_link(folder.path().join("link")).expect("a link");
    assert_eq!(link, PathBuf::from("a.rs"));
}

/// Otherwise the part would take back what a colleague has done since.
#[tokio::test]
async fn what_main_has_changed_since_stays() {
    let (story, whole) = finished().await;
    let theirs = [
        ("a.rs", "one\ntwo\nthree\nfour\nFIVE\n"),
        ("b.rs", "theirs\n"),
    ];
    story.main_moves(&theirs, &[]).await;

    let made = part(&story, &whole, &["a.rs"]).await;

    let folder = &made.created.folder;
    assert_eq!(
        read(folder, "a.rs").as_deref(),
        Some("ONE\ntwo\nthree\nfour\nFIVE\n")
    );
    assert_eq!(read(folder, "b.rs").as_deref(), Some("theirs\n"));
    assert_eq!(made.conflicts, paths(&[]));
}

#[tokio::test]
async fn a_line_that_both_have_changed_waits_for_somebody_to_solve_it() {
    let (story, whole) = finished().await;
    let theirs = [("b.rs", "theirs\n"), ("gone.rs", "still in use\n")];
    story.main_moves(&theirs, &[]).await;

    let made = part(&story, &whole, &["a.rs", "b.rs", "gone.rs"]).await;

    let folder = &made.created.folder;
    assert_eq!(made.conflicts, paths(&["b.rs", "gone.rs"]));
    assert_eq!(made.held_up, paths(&[]));
    let text = read(folder, "b.rs").expect("a file");
    assert!(text.starts_with("<<<<<<< ") && text.contains("\ntheirs\n=======\nB\n"));
    assert_eq!(read(folder, "gone.rs").as_deref(), Some("still in use\n"));
    // It can't get into a commit like this.
    let since = story.world.commit_of(folder.path(), "HEAD");
    let part = Story {
        folder: folder.clone(),
        ..story
    };
    let committed = part.try_commit(&since).await;
    let is_refused = matches!(&committed, Err(GitError::Refused(Refused::Markers(_))));
    assert!(is_refused, "{committed:?}");
}

/// Git has it all the same if somebody has forced it to. A commit of ours would leave it out
/// without a word.
#[tokio::test]
async fn a_file_that_no_commit_takes_is_named() {
    let (story, _) = finished().await;
    story.write("run.log", "kept on purpose\n");
    story.git(&["add", "--force", "run.log"]);
    story.git(&["commit", "--quiet", "-m", "log"]);
    story.push_by_hand().await;

    let made = part(&story, &story.head(), &["a.rs", "run.log"]).await;

    assert_eq!(made.missing, paths(&["run.log"]));
    assert!(read(&made.created.folder, "run.log").is_some());
}

#[tokio::test]
async fn a_new_file_that_looks_like_a_key_is_named() {
    let (story, _) = finished().await;
    let key = format!("-----BEGIN {}-----\n", "PRIVATE KEY");
    story.write("deploy.txt", &key);
    story.git(&["add", "deploy.txt"]);
    story.git(&["commit", "--quiet", "-m", "key"]);
    story.push_by_hand().await;
    let made = part(&story, &story.head(), &["a.rs", "deploy.txt"]).await;
    assert_eq!(made.missing, paths(&["deploy.txt"]));
}

/// The folder has other bytes then than Git, which is no change of anybody.
#[tokio::test]
async fn other_ends_of_lines_are_no_change() {
    let files = [
        (".gitattributes", "*.txt text eol=crlf\n"),
        ("a.txt", "a\n"),
    ];
    let story = Story::with_files(&files).await;
    story.write("a.txt", "A\r\n");
    story.write("b.txt", "b\r\n");
    let whole = commit(&story).await;
    let made = part(&story, &whole, &["a.txt", "b.txt"]).await;
    let folder = made.created.folder.clone();
    assert_eq!(read(&folder, "b.txt").as_deref(), Some("b\r\n"));
    assert_eq!(made.missing, paths(&[]));
    let known = known(&story, &folder, &whole, &["a.txt", "b.txt"]).await;
    assert_eq!(known, Ok(Some(made)));
}

/// Without the mark, Git looks into the folder of a submodule, where a repo of an agent can be.
/// Git loses it when the change removes one, which no commit of ours does.
#[tokio::test]
async fn submodules_stay_hidden_from_git_and_as_they_are_in_main() {
    let story = Story::with_files(&FILES).await;
    let entry = format!("160000,{},lib", story.start);
    let words = ["update-index", "--add", "--cacheinfo", &entry];
    story.world.git_in("repo", &words);
    let main = story.push_main("a submodule").await;
    let git = |words: &[&str]| story.git(words);
    git(&["reset", "--quiet", "--hard", main.as_str()]);
    git(&["rm", "--quiet", "--cached", "lib"]);
    git(&["commit", "--quiet", "-m", "gone"]);
    story.push_by_hand().await;

    let made = part(&story, &story.head(), &["lib"]).await;

    assert_eq!(made.missing, paths(&["lib"]));
    assert_eq!(made.created.submodules, paths(&["lib"]));
    let folder = made.created.folder.path();
    let marks = story.world.git_in(folder, &["ls-files", "-v", "lib"]);
    assert_eq!(marks, "S lib");
}

/// The folder of the part was deleted by hand.
#[tokio::test]
async fn a_part_never_replaces_commits_of_an_agent() {
    let (story, whole) = finished().await;
    let world = &story.world;
    if !has_sandbox(&world.git) {
        return;
    }
    let made = part(&story, &whole, &["b.rs"]).await;
    let folder = made.created.folder;
    let agent = world.prepare(&folder).await;
    world.agent_work(&agent, "round.rs");
    fs::remove_dir_all(folder.path()).expect("delete");
    let again = try_part(&story, &whole, &["b.rs"]).await;
    assert_eq!(again, Err(GitError::AgentWork));
    assert!(!folder.path().exists() && agent.git.exists());
}

/// Then the list is about another commit, and something would get lost.
#[tokio::test]
async fn a_file_that_the_change_does_not_have_makes_no_folder() {
    let (story, whole) = finished().await;
    for file in ["total.rs", "nothing.rs", "new", "../a.rs"] {
        let made = try_part(&story, &whole, &["a.rs", file]).await;
        assert_eq!(
            made,
            refused(Refused::NotInChange(paths(&[file]))),
            "{file}"
        );
    }
    assert_eq!(
        try_part(&story, &whole, &[]).await,
        refused(Refused::NotInChange(vec![]))
    );
    let left = story.world.folders.list().await.expect("folders");
    assert_eq!((left.len(), story.world.leftovers()), (1, 0));
}

#[tokio::test]
async fn a_change_that_the_remote_does_not_have_makes_no_folder() {
    let story = Story::with_files(&FILES).await;
    story.write("a.rs", "mine\n");
    let whole = story.commit(&story.start).await;
    let made = try_part(&story, &whole, &["a.rs"]).await;
    assert_eq!(made, Err(GitError::NoCommit(whole.to_string())));
}

#[tokio::test]
async fn a_part_replaces_no_folder_that_is_there() {
    let (story, whole) = finished().await;
    let folder = part(&story, &whole, &["a.rs"]).await.created.folder;
    let again = try_part(&story, &whole, &["b.rs"]).await;
    assert_eq!(
        again,
        Err(GitError::Taken(Taken::WorkFolder(folder.clone())))
    );
    assert_eq!(read(&folder, "b.rs").as_deref(), Some("b\n"));
}

/// After a crash, the engine asks whether the folder is there already.
#[tokio::test]
async fn a_part_is_known_until_somebody_changes_it() {
    let (mut story, whole) = finished().await;
    story.main_moves(&[("b.rs", "theirs\n")], &[]).await;
    let made = part(&story, &whole, &["b.rs", "new/c.rs"]).await;
    assert_eq!(made.conflicts, paths(&["b.rs"]));
    story.world.start_again().await;
    let folder = made.created.folder.clone();

    let files = ["b.rs", "new/c.rs"];
    let known = async |folder| known(&story, folder, &whole, &files).await;
    assert_eq!(known(&folder).await, Ok(Some(made)));
    assert_eq!(known(&story.folder).await, Ok(None));

    let more = folder.path().join("more.rs");
    fs::write(&more, "more\n").expect("write");
    assert_eq!(known(&folder).await, Ok(None));
    // The same files, but somebody has committed something meanwhile.
    fs::remove_file(more).expect("delete");
    let words = ["commit", "--quiet", "--allow-empty", "-m", "mine"];
    story.world.git_in(folder.path(), &words);
    assert_eq!(known(&folder).await, Ok(None));

    let words = ["checkout", "--quiet", "-b", "mine"];
    story.world.git_in(folder.path(), &words);
    assert_eq!(known(&folder).await, Ok(None));
}

/// An agent would build on files that nobody means any more.
#[tokio::test]
async fn a_folder_for_another_part_is_not_this_one() {
    let (story, whole) = finished().await;
    let made = part(&story, &whole, &["a.rs", "b.rs"]).await;
    let folder = made.created.folder.clone();
    story.write("a.rs", "later\n");
    let later = story.commit(&whole).await;
    story.push_by_hand().await;

    let known = async |whole, files: &[&str]| known(&story, &folder, whole, files).await;
    assert_eq!(known(&later, &["a.rs", "b.rs"]).await, Ok(None));
    for files in [&["a.rs"][..], &["a.rs", "b.rs", "gone.rs"], &["a.rsb.rs"]] {
        assert_eq!(known(&whole, files).await, Ok(None), "{files:?}");
    }
    // Their order says nothing.
    assert_eq!(known(&whole, &["b.rs", "a.rs"]).await, Ok(Some(made)));
}

#[tokio::test]
async fn nobody_looks_at_a_part_in_the_middle_of_a_rebase() {
    let (story, whole) = finished().await;
    let folder = part(&story, &whole, &["a.rs"]).await.created.folder;
    fs::create_dir(folder.path().join(".git/rebase-merge")).expect("folder");
    let known = known(&story, &folder, &whole, &["a.rs"]).await;
    assert!(matches!(known, Err(GitError::Busy(_))), "{known:?}");
}

/// Nothing that was noted for the part counts as work of somebody.
#[tokio::test]
async fn a_pushed_part_can_be_removed_and_nothing_is_only_there() {
    let (story, whole) = finished().await;
    let made = part(&story, &whole, &["a.rs"]).await;
    let part = inside(story, &made);
    let done = part.commit(&part.start).await;
    let folders = &part.world.folders;
    let pushed = folders.push(&part.folder, &done, &[], &[]).await;
    pushed.expect("push");

    let removed = part.world.remove(&part.folder).await.expect("removed");

    let left = folders.only_there(&removed).await.expect("look");
    assert!(left.is_empty(), "{left:?}");
}

/// The files that stay as in main were written by the rules of main otherwise.
#[tokio::test]
async fn other_attributes_change_no_other_file() {
    let files = [
        (".gitattributes", "* text=auto eol=crlf\n"),
        ("a.txt", "a\n"),
        ("b.txt", "b\n"),
    ];
    let (story, whole) = changed_by_hand(&files, |story| {
        story.write(".gitattributes", "* -text\n");
        // As after a new checkout.
        story.write("a.txt", "a\n");
        story.write("b.txt", "b\n");
    })
    .await;

    let made = part(&story, &whole, &[".gitattributes"]).await;

    assert_eq!(made.missing, paths(&[]));
    let part = inside(story, &made);
    let done = part.commit(&part.start).await;
    let names = part.git(&["show", "--name-only", "--format=", done.as_str()]);
    assert_eq!(names, ".gitattributes");
}

/// Otherwise they would be gone from the part, and nobody would hear of it.
#[tokio::test]
async fn files_that_make_way_for_a_part_have_to_be_in_it() {
    let files = [("dir/x.rs", "x\n"), ("dir/y.rs", "y\n"), ("one", "one\n")];
    let (story, whole) = changed_by_hand(&files, |story| {
        fs::remove_dir_all(story.path("dir")).expect("delete");
        story.write("dir", "a file now\n");
        fs::remove_file(story.path("one")).expect("delete");
        story.write("one/z.rs", "z\n");
    })
    .await;
    let also_gone = |files: &[&str]| refused(Refused::AlsoGone(paths(files)));

    let made = try_part(&story, &whole, &["dir", "dir/x.rs"]).await;
    assert_eq!(made, also_gone(&["dir/y.rs"]));
    let made = try_part(&story, &whole, &["one/z.rs"]).await;
    assert_eq!(made, also_gone(&["one"]));

    // The other way round nothing is in the way.
    let made = part(&story, &whole, &["dir", "dir/x.rs", "dir/y.rs", "one"]).await;
    let status = status(&story, &made.created.folder);
    assert_eq!(status, ["D dir/x.rs", "D dir/y.rs", "D one", "?? dir"]);
}

/// An agent would only hear of it after all its work.
#[tokio::test]
async fn files_at_which_a_commit_stops_are_named() {
    let files = [
        (".gitattributes", "*.bin filter=lfs\n"),
        ("a.rs", "a\n"),
        ("key.rs", "none\n"),
        ("other.bin", "stays\n"),
        ("x.bin", "old\n"),
    ];
    let key = format!("-----BEGIN {}-----\n", "PRIVATE KEY");
    let (story, whole) = changed_by_hand(&files, |story| {
        story.write("a.rs", "A\n");
        story.write("key.rs", &key);
        story.write("x.bin", "new\n");
        story.write("large.txt", "x".repeat(6 * 1024 * 1024));
        story.write("marks.md", "<<<<<<< ours\nb\n=======\nc\n>>>>>>> theirs\n");
    })
    .await;
    let files = ["a.rs", "key.rs", "x.bin", "large.txt", "marks.md"];

    let made = part(&story, &whole, &files).await;

    let held_up = ["key.rs", "large.txt", "marks.md", "x.bin"];
    assert_eq!(made.held_up, paths(&held_up));
    assert_eq!(made.missing, paths(&[]));
    let known = known(&story, &made.created.folder, &whole, &files).await;
    assert_eq!(known, Ok(Some(made)));
}

/// The rest is what the whole change still has once main has the part.
#[tokio::test]
async fn once_main_has_the_part_the_whole_change_is_only_the_rest() {
    let (story, whole) = finished().await;
    let made = part(&story, &whole, &["a.rs", "moved.rs", "old.rs"]).await;
    let part = Story {
        folder: made.created.folder,
        start: story.world.commit_of("remote", "main"),
        world: story.world,
    };
    let done = part.commit(&part.start).await;
    // Most teams squash, so main gets other commits than the branch has.
    part.git(&[
        "push",
        "--quiet",
        "origin",
        &format!("{done}:refs/heads/main"),
    ]);
    part.world.folders.store().fetch().await.expect("fetch");
    let main = part.world.commit_of("remote", "main");
    let first = Story {
        folder: part.world.folders.folder_of(BRANCH),
        ..part
    };

    first.merge(&whole, &main).await.expect("merge");

    let range = format!("{main}..{BRANCH}");
    let rest = first.git(&["diff", "--name-status", &range]);
    assert_eq!(rest, "M\tb.rs\nD\tgone.rs\nA\tnew/c.rs");
}
