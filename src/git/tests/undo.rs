//! Nothing is undone before it is kept elsewhere.

use std::fs;
use std::path::PathBuf;
use std::slice;

use super::finish::in_conflict;
use super::story::{Story, only};
use super::world::{BRANCH, has_sandbox};
use crate::git::{Agreed, Commit, GitError, Kept, MainMerged, Refused};

/// A half merge with `total.rs` in conflict.
pub async fn half() -> (Story, Commit) {
    let story = Story::with_files(&[("old.rs", "old\n")]).await;
    story.write("total.rs", "ours\n");
    let ours = story.commit(&story.start).await;
    let files = [("total.rs", "theirs\n"), ("added.rs", "added\n")];
    let main = story.main_moves(&files, &["old.rs"]).await;
    let merged = story.merge(&ours, &main).await;
    let is_half = matches!(merged, Ok(MainMerged::Conflict { .. }));
    assert!(is_half, "{merged:?}");
    (story, ours)
}

#[tokio::test]
async fn nothing_is_undone_without_a_rescue() {
    let (story, ours) = half().await;
    story.write("total.rs", "hours of work\n");
    story.write("new.rs", "also work\n");
    story.write(".env", "X=1\n");
    story.write("run.log", "ignored\n");
    let before = story.tree().await;

    let undone = story.undo().await.expect("undone");

    assert_eq!(undone.to, ours);
    assert_eq!(story.head(), ours);
    assert_eq!(story.read("total.rs").as_deref(), Some("ours\n"));
    assert_eq!(story.read("old.rs").as_deref(), Some("old\n"));
    assert_eq!((story.read("added.rs"), story.read("new.rs")), (None, None));
    assert_eq!(story.status(), "?? .env", "it was never in the commit");
    assert_eq!(story.read("run.log").as_deref(), Some("ignored\n"));
    let kept = only(undone.kept);
    assert_eq!(story.tree_of(&kept), before);
    let work = story.git(&["show", &format!("{kept}:total.rs")]);
    assert_eq!(work, "hours of work");
    let names = story.git(&["for-each-ref", "--format=%(objectname)", "refs/agent"]);
    assert_eq!(names, kept.to_string());
    assert_eq!(undone.left_out, [PathBuf::from(".env")]);
    assert_eq!((undone.commits, undone.is_agent_aside), (0, false));

    // The user is asked before that goes with the work folder.
    fs::remove_file(story.path(".env")).expect("delete");
    fs::remove_file(story.path("run.log")).expect("delete");
    story.world.push(&story.folder).await.expect("push");
    let agreed = Agreed::default();
    let removed = story.world.folders.remove(&story.folder, &agreed, None);
    let Err(Kept::Forgotten(forgotten)) = removed.await else {
        panic!("should ask");
    };
    assert!(forgotten.ids().any(|id| *id == kept));
}

#[tokio::test]
async fn open_changes_are_kept_without_touching_them() {
    let story = Story::new().await;
    let folders = &story.world.folders;
    let nothing = folders.keep_open_changes(&story.folder).await;
    assert_eq!(nothing.expect("should keep").commit, None);
    story.write("total.rs", "staged\n");
    story.git(&["add", "total.rs"]);
    story.write("total.rs", "later\n");
    story.write("new.rs", "new\n");
    // It has to work for somebody without a name too.
    story.world.write("home/settings", "");
    let status = story.status();

    let kept = folders.keep_open_changes(&story.folder).await;

    let kept = kept.expect("should keep").commit.expect("a commit");
    assert_eq!(story.status(), status);
    assert_eq!(story.head(), story.start);
    let show = |name: String| story.git(&["show", &name]);
    assert_eq!(show(format!("{kept}:total.rs")), "later");
    assert_eq!(show(format!("{kept}:new.rs")), "new");
    assert_eq!(show(format!("{kept}^2:total.rs")), "staged");
    let again = folders.keep_open_changes(&story.folder).await;
    let again = again.expect("should keep").commit;
    assert_eq!(again, Some(kept), "the same work is kept once");
}

#[tokio::test]
async fn without_a_half_merge_nothing_is_undone() {
    let story = Story::new().await;
    story.write("total.rs", "work\n");

    assert_eq!(story.undo().await, None);

    assert_eq!(story.read("total.rs").as_deref(), Some("work\n"));
}

/// The agent committed what it did in the half merge.
#[tokio::test]
async fn commits_in_a_half_merge_are_kept_and_do_not_come_back() {
    let (story, ours) = half().await;
    if !has_sandbox(&story.world.git) {
        return;
    }
    for is_taken_over in [false, true] {
        let agent = story.world.prepare(&story.folder).await;
        story.write("total.rs", format!("solved {is_taken_over}\n"));
        story.world.agent_git(&agent, &["add", "total.rs"]);
        let words = ["commit", "--quiet", "-m", "solved"];
        story.world.agent_git(&agent, &words);
        let theirs = story.world.agent_git(&agent, &["rev-parse", "HEAD"]);
        if is_taken_over {
            story.tree().await;
            assert_eq!(story.head().as_str(), theirs);
        }

        let undone = story.undo().await.expect("undone");

        assert_eq!((&undone.to, &story.head()), (&ours, &ours));
        assert_eq!(story.status(), "");
        let kept = only(undone.kept).to_string();
        let work = story.git(&["show", &format!("{kept}:total.rs")]);
        assert_eq!(work, format!("solved {is_taken_over}"));
        if is_taken_over {
            story.git(&["merge-base", "--is-ancestor", &theirs, &kept]);
        }
        let folders = &story.world.folders;
        assert!(!folders.old_agents().await.expect("old").entries.is_empty());
        assert!(undone.is_agent_aside);
        let none = story.try_commit(&ours).await.expect("commit");
        assert_eq!(none.commit, None, "it doesn't come back");
        let main = folders.store().tip("main").await.expect("tip");
        let again = story.merge(&ours, &main.expect("main")).await;
        assert!(again.is_ok(), "{again:?}");
    }
}

#[tokio::test]
async fn a_file_that_main_deleted_and_the_agent_ignores_is_kept() {
    let (story, _) = half().await;
    // Main has deleted `old.rs`, and the agent ignores a new one.
    story.write(".gitignore", "target\n*.log\nold.rs\n");
    story.write("old.rs", "another\n");

    let undone = story.world.folders.undo_merge(&story.folder).await;

    // Git knew it before the merge, so it counts as a change and is kept.
    let kept = only(undone.expect("undo").expect("undone").kept);
    let work = story.git(&["show", &format!("{kept}:old.rs")]);
    assert_eq!(work, "another");
    assert_eq!(story.read("old.rs").as_deref(), Some("old\n"));
}

#[tokio::test]
async fn a_folder_of_ignored_files_in_the_way_stops_the_undo() {
    let (story, ours) = half().await;
    story.write("old.rs/run.log", "mine\n");

    let undone = story.world.folders.undo_merge(&story.folder).await;

    let way: Vec<PathBuf> = vec!["old.rs/run.log".into()];
    assert_eq!(undone, Err(GitError::Refused(Refused::InTheWay(way))));
    assert_eq!(story.read("old.rs/run.log").as_deref(), Some("mine\n"));
    let half = story.world.folders.half_merge(&story.folder).await;
    assert_eq!(half.expect("look").expect("still there").ours, ours);
}

#[tokio::test]
async fn what_the_user_staged_is_kept_too() {
    let (story, ours) = half().await;
    story.write("total.rs", "staged\n");
    story.git(&["add", "total.rs"]);
    story.write("total.rs", "later\n");

    let undone = story.undo().await.expect("undone");

    let kept = only(undone.kept);
    assert_eq!(
        story.git(&["show", &format!("{kept}^2:total.rs")]),
        "staged"
    );
    assert_eq!(story.git(&["show", &format!("{kept}:total.rs")]), "later");
    assert_eq!(story.status(), "");
    assert_eq!(story.head(), ours);
}

/// Then others may have them already.
/// The connection was lost, so nobody knows whether the remote has them.
#[tokio::test]
async fn commits_that_may_be_pushed_are_not_undone() {
    let (story, _) = half().await;
    story.write("total.rs", "solved\n");
    story.git(&["commit", "--quiet", "--all", "-m", "solved"]);
    let commit = story.head();
    let note = format!("refs/agent/sent/{commit}");
    story.git(&["update-ref", &note, commit.as_str()]);

    let undone = story.world.folders.undo_merge(&story.folder).await;

    assert_eq!(undone, Err(GitError::Refused(Refused::Pushed)));
    assert_eq!(story.head(), commit);
    assert!(story.git(&["for-each-ref"]).contains(&note));
}

/// What only we have kept was never at the remote.
#[tokio::test]
async fn nothing_that_is_kept_gets_into_the_store() {
    let (story, _) = half().await;
    story.write("more.rs", "more\n");
    let kept = story.world.folders.keep_open_changes(&story.folder).await;
    let kept = kept.expect("keep").commit.expect("a commit");
    story.write("more.rs", "and more\n");
    let undone = only(story.undo().await.expect("undone").kept);

    for commit in [kept, undone] {
        let object = format!("{commit}^{{commit}}");
        let call = story
            .world
            .folders
            .store()
            .call(["cat-file", "-e", &object]);
        let answer = story.world.git.answer(&call).await.expect("ask");
        assert_ne!(answer.code, Some(0));
        story.git(&["cat-file", "-e", &object]);
    }
}

#[tokio::test]
async fn commits_that_are_pushed_are_not_undone() {
    let (story, _) = half().await;
    story.write("total.rs", "solved\n");
    story.git(&["commit", "--quiet", "--all", "-m", "solved"]);
    let commit = story.head();
    story.push_by_hand().await;

    let undone = story.world.folders.undo_merge(&story.folder).await;

    assert_eq!(undone, Err(GitError::Refused(Refused::Pushed)));
    assert_eq!(story.head(), commit);
    assert_eq!(story.read("total.rs").as_deref(), Some("solved\n"));

    // Another commit after that changes nothing.
    story.write("more.rs", "more\n");
    story.git(&["add", "more.rs"]);
    story.git(&["commit", "--quiet", "-m", "more"]);
    let undone = story.world.folders.undo_merge(&story.folder).await;
    assert_eq!(undone, Err(GitError::Refused(Refused::Pushed)));
}

/// Our store hears of such a push only with the next fetch.
#[tokio::test]
async fn commits_that_the_user_has_pushed_from_the_folder_are_not_undone() {
    for target in ["HEAD", "HEAD:refs/heads/another"] {
        let (story, _) = half().await;
        story.write("total.rs", "solved\n");
        story.git(&["commit", "--quiet", "--all", "-m", "solved"]);
        let commit = story.head();
        story.git(&["push", "--quiet", "origin", target]);

        let undone = story.world.folders.undo_merge(&story.folder).await;

        assert_eq!(undone, Err(GitError::Refused(Refused::Pushed)), "{target}");
        assert_eq!(story.head(), commit);
    }
}

/// Main has the commits of the branch then, but they didn't come in from there.
#[tokio::test]
async fn commits_that_are_in_main_by_now_are_not_undone() {
    for (store_knows, is_deleted) in [(true, false), (false, false), (true, true), (false, true)] {
        let (story, _) = half().await;
        story.write("total.rs", "solved\n");
        story.git(&["commit", "--quiet", "--all", "-m", "solved"]);
        let commit = story.head();
        story.git(&["push", "--quiet", "origin", "HEAD"]);
        let in_repo = |words: &[&str]| story.world.git_in("repo", words);
        in_repo(&["fetch", "--quiet", "origin"]);
        let theirs = format!("origin/{BRANCH}");
        let merge = ["merge", "--quiet", "--no-ff", "-m", "their pull request"];
        in_repo(&[&merge[..], &["-X", "theirs", &theirs]].concat());
        in_repo(&["push", "--quiet", "origin", "main"]);
        if is_deleted {
            in_repo(&["push", "--quiet", "origin", "--delete", BRANCH]);
        }
        if store_knows {
            story.world.folders.store().fetch().await.expect("fetch");
        } else {
            story.git(&["fetch", "--quiet", "--prune", "origin"]);
        }

        let looked = story.world.folders.look_at_merge(&story.folder).await;
        let undone = story.world.folders.undo_merge(&story.folder).await;

        let case = format!("store: {store_knows}, deleted: {is_deleted}");
        assert_eq!(undone, Err(GitError::Refused(Refused::Pushed)), "{case}");
        assert_eq!(story.head(), commit, "{case}");
        let looked = looked.expect("a look").expect("it waits");
        assert_eq!(looked.commits, 1, "{case}");
    }
}

/// Its commits are at the remote, but nobody has made them here.
#[tokio::test]
async fn a_newer_main_that_the_user_has_merged_does_not_stop_an_undo() {
    for store_knows in [false, true] {
        let (story, ours) = half().await;
        story.world.write("repo/newer.rs", "newer\n");
        story.world.git_in("repo", &["add", "."]);
        story
            .world
            .git_in("repo", &["commit", "--quiet", "-m", "newer"]);
        story
            .world
            .git_in("repo", &["push", "--quiet", "origin", "main"]);
        story.git(&["stash", "--quiet", "--include-untracked"]);
        // Without its name, Git doesn't note in the folder where that main is.
        let remote = story.world.path("remote").display().to_string();
        let from = if store_knows { &*remote } else { "origin" };
        story.git(&["fetch", "--quiet", from, "main"]);
        let words = [
            "merge",
            "--quiet",
            "-s",
            "ours",
            "-m",
            "by hand",
            "FETCH_HEAD",
        ];
        story.git(&words);
        if store_knows {
            story.world.folders.store().fetch().await.expect("fetch");
        }

        let looked = story.world.folders.look_at_merge(&story.folder).await;
        let undone = story.undo().await.expect("undone");

        assert_eq!(looked.expect("a look").expect("it waits").commits, 1);
        assert_eq!((undone.commits, undone.to), (1, ours));
    }
}

/// Nobody but us has its commits, unless it was pushed itself. That says nothing about ours.
#[tokio::test]
async fn commits_of_another_branch_that_was_merged_in_count_if_only_we_have_them() {
    for (is_pushed, commits) in [(false, 3), (true, 1)] {
        let (story, ours) = half().await;
        story.git(&["stash", "--quiet", "--include-untracked"]);
        story.git(&["checkout", "--quiet", "-b", "side"]);
        for name in ["one.rs", "two.rs"] {
            story.write(name, "side work\n");
            story.git(&["add", name]);
            story.git(&["commit", "--quiet", "-m", name]);
        }
        if is_pushed {
            story.git(&["push", "--quiet", "origin", "side"]);
        }
        story.git(&["checkout", "--quiet", BRANCH]);
        story.git(&["merge", "--quiet", "--no-ff", "-m", "side", "side"]);

        let looked = story.world.folders.look_at_merge(&story.folder).await;
        let undone = story.undo().await.expect("undone");

        let looked = looked.expect("a look").expect("it waits");
        assert_eq!(looked.commits, commits, "pushed: {is_pushed}");
        assert_eq!((undone.commits, undone.to), (commits, ours));
    }
}

#[tokio::test]
async fn an_undo_says_how_many_commits_the_branch_loses() {
    let (story, ours) = half().await;
    for name in ["one.rs", "two.rs"] {
        story.write(name, "mine\n");
        story.git(&["add", name]);
        story.git(&["commit", "--quiet", "-m", name]);
    }
    let last = story.head();

    let looked = story.world.folders.look_at_merge(&story.folder).await;
    let undone = story.undo().await.expect("undone");

    assert_eq!(looked.expect("a look").expect("it waits").commits, 2);
    assert_eq!((undone.commits, &undone.to), (2, &ours));
    let kept = only(undone.kept);
    story.git(&["merge-base", "--is-ancestor", last.as_str(), kept.as_str()]);
}

#[tokio::test]
async fn a_folder_that_we_cannot_trust_is_not_looked_at() {
    let (story, _) = half().await;
    story.write(".git/reftable/tables.list", "");

    let looked = story.world.folders.look_at_merge(&story.folder).await;

    let changed = GitError::Changed(story.folder.path().to_path_buf());
    assert_eq!(looked, Err(changed));
}

/// The user takes back their last commit first, and then the merge.
#[tokio::test]
async fn a_commit_that_was_taken_back_is_kept_by_an_undo() {
    for how in ["--soft", "--mixed"] {
        let (story, ours, _) = in_conflict().await;
        story.git(&["reset", "--quiet", how, "HEAD~1"]);

        let undone = story.undo().await.expect("undone");

        assert_eq!(undone.to, story.head());
        assert_eq!(undone.taken_back, std::slice::from_ref(&ours));
        assert_eq!(story.read("mine.rs"), None);
        let contains = format!("--contains={ours}");
        let names = story.git(&["for-each-ref", &contains]);
        assert!(!names.is_empty(), "{how}");
        assert_eq!(story.git(&["show", &format!("{ours}:mine.rs")]), "mine");
    }
}

/// An agent can be at work there, and has the lock then.
#[tokio::test]
async fn a_look_at_a_half_merge_waits_for_nobody_and_changes_nothing() {
    let (story, _) = half().await;
    let folders = &story.world.folders;
    let half = folders.half_merge(&story.folder).await;
    let lock = folders.lock(BRANCH).await.expect("a lock");

    let looked = folders.look_at_merge(&story.folder).await;

    drop(lock);
    assert!(matches!(looked, Ok(Some(_))), "{looked:?}");
    assert_eq!(looked.map(|look| look.map(|look| look.half)), half);
}

#[tokio::test]
async fn all_that_was_kept_can_be_listed_with_the_newest_first() {
    let (story, _) = half().await;
    let folders = &story.world.folders;
    let kept = async || {
        let kept = folders.kept_work(&story.folder).await.expect("a list");
        let ids = kept.into_iter().map(|commit| commit.id);
        ids.collect::<Vec<_>>()
    };
    assert_eq!(kept().await, []);

    story.write("total.rs", "solved\n");
    let undone = story.undo().await.expect("undone");
    let work = only(undone.kept);
    assert_eq!(kept().await, slice::from_ref(&work));

    let later = "alias.later=!GIT_COMMITTER_DATE=2099-01-01T00:00:00Z git commit-tree -m later";
    let newest = story.git(&["-c", later, "later", &format!("{work}^{{tree}}")]);
    // Behind all others by its name, so only its date can bring it to the front.
    story.git(&["update-ref", "refs/agent/kept/z", &newest]);
    let ids: Vec<String> = kept().await.iter().map(ToString::to_string).collect();
    assert_eq!(ids, [newest, work.to_string()]);
}

#[tokio::test]
async fn a_folder_that_belongs_to_another_branch_has_no_list() {
    let (mut story, _) = half().await;
    story.folder.branch = "feat/other".into();
    let kept = story.world.folders.kept_work(&story.folder).await;
    let changed = GitError::Changed(story.folder.path().to_path_buf());
    assert_eq!(kept, Err(changed));
}
