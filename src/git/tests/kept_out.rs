//! Copies of files that Git ignores never get into a commit or a push.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;

use super::finish::in_conflict;
use super::given::{give, original, story};
use super::story::{Story, agreed_to};
use super::world::has_sandbox;
use crate::git::{Commit, GitError, MainMerged, Refused};

const FILE: &str = "local/settings.toml";
const TEXT: &str = "value = \"made up 4711\"\n";

/// With a copy of [`FILE`], whose name doesn't look like a secret.
async fn with_copy() -> Story {
    let story = story().await;
    original(&story, FILE, TEXT);
    give(&story, &[FILE]).await.expect("give");
    story
}

fn given<T>(files: &[&str]) -> Result<T, GitError> {
    let files = files.iter().map(PathBuf::from).collect();
    Err(GitError::Refused(Refused::Given(files)))
}

/// A commit that nobody has looked at, as an agent makes one.
fn commit_by_hand(story: &Story, files: &[&str]) -> Commit {
    story.git(&[&["add", "--force", "--all", "--"], files].concat());
    story.git(&["commit", "--quiet", "-m", "by hand"]);
    story.head()
}

async fn push(story: &Story) -> Result<(), GitError> {
    let folders = &story.world.folders;
    folders.push(&story.folder, &story.head(), &[], &[]).await
}

async fn in_commits(story: &Story) -> Vec<PathBuf> {
    let folders = &story.world.folders;
    let found = folders.given_in(&story.folder, &story.head()).await;
    found.expect("should look")
}

#[tokio::test]
async fn other_work_is_committed_and_pushed() {
    let story = with_copy().await;
    story.write("total.rs", "a longer line of code\n");

    story.commit(&story.start).await;

    assert_eq!(in_commits(&story).await, [""; 0].map(PathBuf::from));
    assert_eq!(push(&story).await, Ok(()));
    assert!(!story.files_in("HEAD").contains(&FILE.into()));
}

#[tokio::test]
async fn a_given_file_is_refused_after_gitignore_changed() {
    let story = with_copy().await;
    story.write(".gitignore", "*.log\n");

    assert_eq!(story.try_commit(&story.start).await, given(&[FILE]));
    // It is about the path: this could be the secret in another form.
    story.write(FILE, "short\n");
    assert_eq!(story.try_commit(&story.start).await, given(&[FILE]));

    assert_eq!(story.head(), story.start);
    story.write(".gitignore", "*.log\n/local\n");
    story.commit(&story.start).await;
}

#[tokio::test]
async fn a_renamed_given_file_is_refused() {
    let story = with_copy().await;
    fs::rename(story.path(FILE), story.path("settings.txt")).expect("rename");

    let refused = story.try_commit(&story.start).await;

    assert_eq!(refused, given(&["settings.txt"]));
    assert_eq!(story.head(), story.start);
}

/// Also one from before that has another content by now.
#[tokio::test]
async fn every_content_that_was_ever_given_counts() {
    let story = with_copy().await;
    fs::copy(story.path(FILE), story.path("old.txt")).expect("copy");
    original(&story, FILE, "value = \"a newer one 4712\"\n");
    give(&story, &[FILE]).await.expect("give");
    assert_eq!(story.try_commit(&story.start).await, given(&["old.txt"]));

    // Nobody names it any more, and the copy is gone.
    give(&story, &[]).await.expect("give");

    assert_eq!(story.read(FILE), None);
    assert_eq!(story.try_commit(&story.start).await, given(&["old.txt"]));
}

/// The user or an agent has changed the copy.
#[tokio::test]
async fn the_content_of_a_changed_copy_counts_too() {
    let story = with_copy().await;
    let changed = "value = \"changed here 4713\"\r\n";
    story.write(FILE, changed);
    story.write("a.txt", changed);
    story.write("b.txt", changed.replace('\r', ""));

    let refused = story.try_commit(&story.start).await;

    assert_eq!(refused, given(&["a.txt", "b.txt"]));
}

/// Its content could be anywhere.
#[tokio::test]
async fn a_copy_that_cannot_be_read_stops_every_commit() {
    if rustix::process::getuid().is_root() {
        return;
    }
    let story = with_copy().await;
    story.write("total.rs", "a longer line of code\n");
    fs::set_permissions(story.path(FILE), PermissionsExt::from_mode(0o000)).expect("chmod");

    let refused = story.try_commit(&story.start).await;

    let Err(GitError::File { path, .. }) = refused else {
        panic!("nobody can read it: {refused:?}");
    };
    assert_eq!(path, story.path(FILE));
}

/// Then there is no copy whose content could be compared.
#[tokio::test]
async fn whatever_is_no_file_stops_nothing() {
    let story = with_copy().await;
    story.write("total.rs", "a longer line of code\n");
    fs::remove_file(story.path(FILE)).expect("delete");
    symlink("/nowhere", story.path(FILE)).expect("link");
    let first = story.commit(&story.start).await;
    fs::remove_dir_all(story.path("local")).expect("delete");
    symlink("/nowhere", story.path("local")).expect("link");
    story.write("total.rs", "another line of code\n");

    // Without a slash, the rule is also about a link.
    story.commit(&first).await;
}

/// Git saves the same file with other ends of lines than the original has.
#[tokio::test]
async fn other_ends_of_lines_hide_nothing() {
    let story = story().await;
    original(&story, FILE, &TEXT.replace('\n', "\r\n"));
    give(&story, &[FILE]).await.expect("give");
    story.write(".gitattributes", "*.txt text\n");
    fs::rename(story.path(FILE), story.path("settings.txt")).expect("rename");

    let refused = story.try_commit(&story.start).await;

    assert_eq!(refused, given(&["settings.txt"]));
}

#[tokio::test]
async fn a_commit_of_the_agent_with_it_is_refused() {
    let story = with_copy().await;
    if !has_sandbox(&story.world.git) {
        return;
    }
    let agent = story.world.prepare(&story.folder).await;
    story
        .world
        .agent_git(&agent, &["add", "--force", "--", FILE]);
    let commit = ["commit", "--quiet", "-m", "all"];
    story.world.agent_git(&agent, &commit);

    let refused = story.try_commit(&story.start).await;

    assert_eq!(refused, given(&[FILE]));
}

#[tokio::test]
async fn a_commit_that_somebody_made_is_not_pushed() {
    let story = with_copy().await;
    fs::copy(story.path(FILE), story.path("a.txt")).expect("copy");
    commit_by_hand(&story, &["a.txt", FILE]);

    assert_eq!(push(&story).await, given(&["a.txt", FILE]));

    assert_eq!(in_commits(&story).await, ["a.txt", FILE].map(PathBuf::from));
    assert_eq!(
        story.try_commit(&story.start).await,
        given(&["a.txt", FILE])
    );
    assert!(!story.world.has_branch("remote", super::world::BRANCH));
}

/// It would still be in the history.
#[tokio::test]
async fn added_and_removed_again_is_still_refused() {
    let story = with_copy().await;
    commit_by_hand(&story, &[FILE]);
    story.git(&["rm", "--quiet", "--cached", "--", FILE]);
    story.git(&["commit", "--quiet", "-m", "without it"]);

    // The work goes on from there, but nobody has pushed it.
    let since = story.head();

    assert_eq!(story.try_commit(&since).await, given(&[FILE]));
    assert_eq!(push(&story).await, given(&[FILE]));
    story.git(&["reset", "--quiet", "--soft", story.start.as_str()]);
    assert_eq!(push(&story).await, Ok(()));
}

/// Nobody can take it back, and the user knows it.
#[tokio::test]
async fn what_the_remote_has_is_no_reason_to_stop() {
    let story = with_copy().await;
    commit_by_hand(&story, &[FILE]);
    story.push_by_hand().await;
    story.write("total.rs", "a longer line of code\n");

    story.commit(&story.start).await;

    assert_eq!(push(&story).await, Ok(()));
}

#[tokio::test]
async fn a_short_file_with_the_same_content_is_fine() {
    let story = story().await;
    let texts = ["123456789012345", "1234567890123456"];
    original(&story, "local/a", texts[0]);
    original(&story, "local/b", texts[1]);
    give(&story, &["local/a", "local/b"]).await.expect("give");
    story.write("a.json", texts[0]);
    story.commit(&story.start).await;

    story.write("b.json", texts[1]);

    assert_eq!(story.try_commit(&story.start).await, given(&["b.json"]));
}

#[tokio::test]
async fn nobody_can_agree_to_it() {
    let story = with_copy().await;
    story.write(".gitignore", "*.log\n");
    let agreed = agreed_to(&[FILE]);

    let refused = story.commit_with(&story.start, &agreed).await;

    assert_eq!(refused, given(&[FILE]));
}

/// Many copy an example of the repo and change nothing in it.
#[tokio::test]
async fn what_the_repo_has_itself_is_no_secret() {
    let newer = "value = \"from main 4714\"\n";
    let example = [
        ("example.toml", TEXT),
        (".gitignore", "*.log\n.env*\n/local\n"),
    ];
    let story = Story::with_files(&example).await;
    original(&story, FILE, TEXT);
    original(&story, "newer.log", newer);
    give(&story, &[FILE, "newer.log"]).await.expect("give");
    // Or main would get them too.
    for name in [FILE, "newer.log"] {
        fs::remove_file(story.world.path("repo").join(name)).expect("delete");
    }
    story.write("sample.toml", TEXT);
    let first = story.commit(&story.start).await;

    // Its old content is still no secret, and the new one isn't either.
    story.main_moves(&[("example.toml", newer)], &[]).await;
    story.write("more.toml", TEXT);
    story.write("newer.toml", newer);

    story.commit(&first).await;
    assert_eq!(push(&story).await, Ok(()));
}

/// From then on it is a file of the repo like any other one.
#[tokio::test]
async fn a_file_that_main_has_by_now_can_be_changed() {
    let story = with_copy().await;
    let main = story
        .main_moves(&[(FILE, "for = \"everybody\"\n")], &[])
        .await;
    fs::remove_file(story.path(FILE)).expect("delete");
    let merged = story.merge(&story.start, &main).await;
    assert!(matches!(merged, Ok(MainMerged::Done(_))), "{merged:?}");
    let merged = story.head();
    story.write(FILE, "for = \"everybody here\"\n");

    story.commit(&merged).await;

    assert_eq!(push(&story).await, Ok(()));
    // What the user had there is still a secret.
    story.write(FILE, TEXT);
    assert_eq!(story.try_commit(&merged).await, given(&[FILE]));
}

/// It lies in the work folder while the conflict of another file is open.
#[tokio::test]
async fn a_file_that_comes_with_a_conflict_is_no_copy() {
    let story = with_copy().await;
    story.write("total.rs", "ours\n");
    let ours = story.commit(&story.start).await;
    let files = [("total.rs", "theirs\n"), (FILE, "for = \"everybody\"\n")];
    let main = story.main_moves(&files, &[]).await;
    fs::remove_file(story.path(FILE)).expect("delete");
    let merged = story.merge(&ours, &main).await;
    assert!(
        matches!(merged, Ok(MainMerged::Conflict { .. })),
        "{merged:?}"
    );
    story.write("total.rs", "ours\ntheirs\n");

    story.finish(&ours, &main).await.expect("finish");

    assert_eq!(push(&story).await, Ok(()));
}

#[tokio::test]
async fn a_merge_of_main_is_looked_at_too() {
    let (story, ours, main) = in_conflict().await;
    original(&story, "secret.log", TEXT);
    give(&story, &["secret.log"]).await.expect("give");
    story.write("total.rs", "ours\ntheirs\n");
    fs::copy(story.path("secret.log"), story.path("a.txt")).expect("copy");

    assert_eq!(story.finish(&ours, &main).await, given(&["a.txt"]));

    // Files that come from main are fine, and somebody else may end the merge.
    fs::remove_file(story.path("a.txt")).expect("delete");
    story.finish(&ours, &main).await.expect("finish");
    fs::copy(story.path("secret.log"), story.path("a.txt")).expect("copy");
    commit_by_hand(&story, &["a.txt"]);
    assert_eq!(story.finish(&ours, &main).await, given(&["a.txt"]));
    assert_eq!(story.merge(&ours, &main).await.map(drop), given(&["a.txt"]));
}

/// Without the list, nobody knows what a copy is.
#[tokio::test]
async fn a_list_that_cannot_be_read_stops_every_commit() {
    let story = with_copy().await;
    story.write("total.rs", "a longer line of code\n");
    story.write(".git/cruisectl-given.json", "{");

    for refused in [
        story.try_commit(&story.start).await.map(drop),
        push(&story).await,
    ] {
        assert!(matches!(refused, Err(GitError::File { .. })), "{refused:?}");
    }
}

#[tokio::test]
async fn the_message_says_what_to_do_and_nothing_of_the_content() {
    let refused: Result<(), _> = given(&["a.txt", FILE]);

    let message = refused.expect_err("refused").to_string();

    assert_eq!(
        message,
        "These files may hold secrets, because each is a copy of one that Git ignores: a.txt, \
         local/settings.toml. So nothing was committed or pushed. Delete them, or let Git ignore \
         them, and take them out of all commits that aren't pushed yet."
    );
}
