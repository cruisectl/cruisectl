//! What was kept can be found again, and nobody says that there is nothing without having looked.

use std::fs;
use std::os::unix::fs::symlink;

use super::story::{Story, only};
use super::undo::half;
use crate::git::{Commit, GitError, KeptCommit};

const PLACE: &str = ".git/refs/agent/kept";

async fn listed(story: &Story) -> Result<Vec<KeptCommit>, GitError> {
    story.world.folders.kept_work(&story.folder).await
}

async fn kept(story: &Story) -> Vec<KeptCommit> {
    listed(story).await.expect("a list")
}

/// A story after an undo that has kept a commit.
async fn after_undo() -> (Story, Commit) {
    let (story, _) = half().await;
    story.write("total.rs", "solved\n");
    let undone = story.undo().await.expect("undone");
    (story, only(undone.kept))
}

fn commit(story: &Story, file: &str) {
    story.write(file, "x\n");
    story.git(&["add", "--all"]);
    story.git(&["commit", "--quiet", "-m", file]);
}

/// How many more come with the only one, and whether a branch has it.
#[track_caller]
fn facts(kept: &[KeptCommit]) -> (usize, bool) {
    let [commit] = kept else {
        panic!("{kept:?}");
    };
    (commit.others, commit.is_on_branch)
}

#[tokio::test]
async fn all_that_was_kept_is_listed_with_the_newest_first() {
    let (story, _) = half().await;
    assert_eq!(kept(&story).await, []);

    story.write("total.rs", "solved\n");
    let undone = story.undo().await.expect("undone");
    let work = only(undone.kept);
    let later = "alias.later=!GIT_COMMITTER_DATE=2099-01-01T00:00:00Z git commit-tree -m later";
    let newest = story.git(&["-c", later, "later", &format!("{work}^{{tree}}")]);
    // Behind all others by its name, so only its date can bring it to the front.
    story.git(&["update-ref", "refs/agent/kept/z", &newest]);
    // The same commit counts once.
    story.git(&["update-ref", "refs/agent/kept/y", work.as_str()]);

    let ids = kept(&story).await.into_iter().map(|commit| commit.id);
    let ids: Vec<String> = ids.map(|id| id.to_string()).collect();

    assert_eq!(ids, [newest, work.to_string()]);
}

#[tokio::test]
async fn a_folder_that_belongs_to_another_branch_has_no_list() {
    let (mut story, _) = half().await;
    story.folder.branch = "feat/other".into();
    let changed = GitError::Changed(story.folder.path().to_path_buf());
    assert_eq!(listed(&story).await, Err(changed));
}

/// A computer that goes off can leave each of these. Git often passes over them without a word.
#[tokio::test]
async fn a_name_that_leads_nowhere_is_not_left_out() {
    let (story, id) = after_undo().await;
    let file = story.path(PLACE).join(id.as_str());
    let tree = story.tree_of(&id);
    let broken = [
        String::new(),
        "\0".repeat(41),
        "garbage\n".into(),
        format!("{}\n", "1".repeat(40)),
        format!("{}\n", tree.as_str()),
    ];
    for text in broken {
        fs::write(&file, &text).expect("write");
        let listed = listed(&story).await;
        let is_said = matches!(listed, Err(GitError::Damaged { .. }));
        assert!(is_said, "{text:?}: {listed:?}");
    }
}

#[tokio::test]
async fn a_place_that_nobody_can_read_is_not_empty() {
    let (story, _) = after_undo().await;
    let place = story.path(PLACE);
    let aside = story.world.path("aside");
    fs::rename(&place, &aside).expect("move");
    assert_eq!(kept(&story).await, [], "nothing was kept yet");

    fs::write(&place, "").expect("write");
    let as_file = listed(&story).await;
    fs::remove_file(&place).expect("delete");
    symlink("kept", &place).expect("link");
    let in_circle = listed(&story).await;

    for listed in [as_file, in_circle] {
        let is_said = matches!(listed, Err(GitError::Damaged { .. }));
        assert!(is_said, "{listed:?}");
    }
}

#[tokio::test]
async fn a_commit_that_is_gone_is_not_left_out() {
    let (story, id) = after_undo().await;
    story.git(&["pack-refs", "--all"]);
    assert_eq!(kept(&story).await.len(), 1);
    let (start, rest) = id.as_str().split_at(2);
    let object = story.path(format!(".git/objects/{start}/{rest}"));

    fs::remove_file(&object).expect("delete");
    let gone = listed(&story).await;
    fs::write(&object, "").expect("write");
    let empty = listed(&story).await;

    for listed in [gone, empty] {
        assert!(listed.is_err(), "{listed:?}");
    }
}

/// The list says as much as the undo said.
#[tokio::test]
async fn the_commits_that_come_with_it_count() {
    let (story, _) = half().await;
    for file in ["total.rs", "one", "two"] {
        commit(&story, file);
    }
    story.write("total.rs", "staged\n");
    story.git(&["add", "--all"]);
    story.write("total.rs", "newer\n");
    let undone = story.undo().await.expect("undone");
    assert_eq!(undone.commits, 3);

    let kept = kept(&story).await;

    assert_eq!(
        story.parents(&kept[0].id).len(),
        2,
        "one has what was staged"
    );
    assert_eq!(facts(&kept), (3, false));
}

/// It isn't only here any more, whichever branch has it.
#[tokio::test]
async fn it_says_when_a_branch_has_it() {
    let (story, id) = after_undo().await;
    assert_eq!(facts(&kept(&story).await), (0, false));

    for place in ["refs/heads/own", "refs/remotes/origin/theirs"] {
        story.git(&["update-ref", place, id.as_str()]);
        assert_eq!(facts(&kept(&story).await), (0, true), "{place}");
        story.git(&["update-ref", "-d", place]);
    }

    // Only the Git data of the repo knows this one, not the work folder.
    let remote = story.world.path("remote").display().to_string();
    for (what, has_it) in [(id.as_str(), true), ("", false)] {
        let target = format!("{what}:refs/heads/theirs");
        story.git(&["push", "--quiet", &remote, &target]);
        story.world.folders.store().fetch().await.expect("fetch");
        assert_eq!(facts(&kept(&story).await), (0, has_it), "{target}");
    }

    story.git(&["merge", "--quiet", "--ff-only", id.as_str()]);
    commit(&story, "after.rs");
    assert_eq!(facts(&kept(&story).await), (0, true));
}

/// Only the extra commit for what was staged is left out, not another one beside it.
#[tokio::test]
async fn a_second_parent_with_work_of_its_own_counts() {
    let (story, id) = after_undo().await;
    story.git(&["update-ref", "-d", &format!("refs/agent/kept/{id}")]);
    let tree = story.tree_of(&id);
    let head = story.head();
    let make = |title: &str, parents: &[&str]| {
        let parents = parents.iter().flat_map(|parent| ["-p", parent]);
        let words = ["commit-tree", tree.as_str(), "-m", title];
        story.git(&words.into_iter().chain(parents).collect::<Vec<_>>())
    };
    let staged = make("Open changes", &[head.as_str()]);
    let other_title = make("Round up", &[head.as_str()]);
    let other_start = make("Open changes", &[]);

    for (second, others) in [(staged, 0), (other_title, 1), (other_start, 1)] {
        let both = make("Open changes", &[head.as_str(), &second]);
        story.git(&["update-ref", "refs/agent/kept/x", &both]);
        assert_eq!(facts(&kept(&story).await), (others, false));
    }
}
