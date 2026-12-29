//! What the user hears, and whether a step is tried again by itself.

use super::*;
use crate::agent::{TestEnd, TestStop};
use crate::domain::work::{Need, OutOfMemory, Step};
use crate::git::{Commit, DroppedBranch, GitError, LostCommit, Refused};

fn commit() -> Commit {
    Commit::parse(&"a".repeat(40)).expect("a commit")
}

#[tokio::test]
async fn a_repo_on_a_disk_that_is_away_is_tried_again() {
    let site = Site::new().await;
    site.make().await;
    fs::rename(site.world.path("repo"), site.world.path("away")).expect("rename");
    let failure = site.folders.tree(&place()).await.expect_err("no");
    let folder = site.world.path("repo").display().to_string();
    let text = format!(
        "The folder {folder} of shop/pay is missing. Connect its disk, or correct the path in \
         your settings"
    );
    assert_eq!((failure.why, failure.again), (text, true));
}

/// Such an entry doesn't say which repo it is.
#[tokio::test]
async fn a_repo_without_a_name_can_be_away_too() {
    let site = Site::new().await;
    site.make().await;
    site.write_settings("[[repos]]\npath = \"/away/pay\"\n".into());
    let failure = site.folders.tree(&place()).await.expect_err("no");
    let text = "Your settings have no repo shop/pay any more, or its folder is missing. Bring it \
         back, or drop this work";
    assert_eq!((&*failure.why, failure.again), (text, false));
}

/// Nobody can start anew in the middle of a work.
#[tokio::test]
async fn a_commit_that_was_amended_is_a_question_with_a_way_out() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("new.rs", "new\n").await;
    let head = site.commit(&base).await;
    let folder = site.folder().await;
    let words = ["commit", "--quiet", "--amend", "-m", "better words"];
    site.world.git_in(&folder, &words);
    let tree = site.folders.tree(&place()).await.expect("tree");
    let committed = site
        .folders
        .commit(&place(), &head, &tree, "Round", &[])
        .await;
    let failure = committed.expect_err("a question");
    let text = format!(
        "The branch was rewritten: the commit {0} is no longer part of it. To put it back and \
         keep your files, run \"git reset --soft {0}\" in the work folder, or drop this work",
        head.0
    );
    assert_eq!((failure.why, failure.again), (text, false));
}

/// Its files are partly those of another commit, so nobody may test or commit them.
#[tokio::test]
async fn a_half_rebase_is_not_taken_back() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("new.rs", "new\n").await;
    site.commit(&base).await;
    let folder = site.folder().await;
    let data = site
        .world
        .git_in(&folder, &["rev-parse", "--absolute-git-dir"]);
    let begun = std::path::Path::new(data.trim()).join("rebase-merge");
    fs::create_dir(&begun).expect("a rebase");
    let failure = site.folders.tree(&place()).await.expect_err("no");
    let text = "The work folder is in the middle of a rebase. Finish it there, or throw it away \
         with \"git rebase --abort\"";
    assert_eq!(failure.why, text);
    fs::remove_dir(&begun).expect("its end");
    site.folders.tree(&place()).await.expect("the files");
}

/// The next try undoes the merge by itself, which the user can't do here.
#[test]
fn a_merge_that_was_cut_short_is_judged_by_what_went_wrong() {
    let unfinished = |inner| failed(Refused::Unfinished(Box::new(inner)).into());
    let full = GitError::File {
        path: "total.rs".into(),
        why: "no storage space".into(),
    };
    let failure = unfinished(full);
    let text = "Only a part of the files could be written. Could not use total.rs: no storage \
         space";
    assert_eq!((&*failure.why, failure.again), (text, true));

    let failure = unfinished(GitError::OtherHead);
    assert!(!failure.again, "{failure:?}");
    assert!(!failure.why.contains("undo"), "{failure:?}");

    let failure = failed(Refused::MergeCutOff.into());
    let text = "The merge of the main branch was cut off";
    assert_eq!((&*failure.why, failure.again), (text, true));
}

/// One work folder keeps all others from the remote, so its name has to be there.
#[test]
fn a_story_that_is_in_the_way_of_a_fetch_is_named() {
    let of = |why| {
        failed(GitError::NoNotes {
            folder: "/work/pay".into(),
            why: Box::new(why),
        })
    };

    let slow = of(GitError::TimedOut);

    assert!(slow.why.contains("the work folder /work/pay first"));
    assert!(slow.why.ends_with("stopped. Try again"), "{}", slow.why);
    assert!(slow.again);
    assert!(!of(GitError::NotInstalled).again);
}

#[test]
fn what_says_try_again_is_tried_again() {
    let failure = failed(GitError::TookTooLong(BRANCH.into()));
    assert!(failure.again, "{failure:?}");
}

/// Another try would find nothing any more, and nobody would hear of it.
#[test]
fn a_stash_of_an_agent_is_a_question() {
    let (folder, old) = ("/work/pay".into(), "/my data/it's/old/pay".into());
    let failure = failed(GitError::Stash { folder, old });
    let text = r#"The agent may have left work in a Git stash. Go on without it, or get it first: in /work/pay, run "git fetch '/my data/it'\''s/old/pay' refs/stash" and then "git stash apply FETCH_HEAD". Run nothing in the folder that the first one names, because the agent could write its settings"#;
    assert_eq!((&*failure.why, failure.again), (text, false));

    // The question has only its start, which has to be enough.
    let (step, why) = (Step::Build, failure.why);
    let question = Need::StepFailed { step, why }.to_string();
    assert!(question.contains("Go on without it, or get it first: in"));
    assert!(!question.contains("git fetch"), "{question}");
}

/// Nobody can say yes to it here.
#[test]
fn a_push_that_brings_commits_back_says_how_to_do_it() {
    let lost = LostCommit {
        id: commit(),
        title: "Round".into(),
        date: None,
        is_amended: false,
    };
    let branch = DroppedBranch {
        name: "other".into(),
        commits: vec![lost],
    };
    let failure = failed(GitError::Deleted(vec![branch]));
    let text = "1 commit comes from other, which the remote may have deleted or set back. A push \
         would bring that back. Push it yourself if you want that, then go on";
    assert_eq!((&*failure.why, failure.again), (text, false));
}

/// An agent can repair a loop without an end, but not a full disk.
#[test]
fn only_a_full_disk_is_no_failure_of_the_tests() {
    let has_passed = |how, code| {
        let end = TestEnd {
            how,
            code,
            output: "2 passed".into(),
            tests: Vec::new(),
            is_whole: true,
            is_memory_open: false,
            blocked: Vec::new(),
        };
        let cut = ended("just test", end, "the tests were")?;
        Ok::<_, Failure>(match cut {
            Cut::Stopped => None,
            Cut::Done(run) => {
                assert_eq!(run.command, "just test");
                Some(run.has_passed())
            }
        })
    };
    assert_eq!(has_passed(TestStop::Ended, Some(0)), Ok(Some(true)));
    assert_eq!(has_passed(TestStop::Ended, Some(1)), Ok(Some(false)));
    assert_eq!(has_passed(TestStop::Ended, None), Ok(Some(false)));
    assert_eq!(has_passed(TestStop::TimeUp, None), Ok(Some(false)));
    // The user is asked with its output beside.
    let full = TestStop::OutOfMemory(OutOfMemory::Shared);
    assert_eq!(has_passed(full, None), Ok(Some(false)));
    assert_eq!(has_passed(TestStop::Stopped, None), Ok(None));
    let failure = has_passed(TestStop::DiskFull, None).expect_err("no result");
    assert_eq!(
        failure.why,
        "The disk is nearly full, so the tests were stopped"
    );
    assert!(failure.again, "{failure:?}");
}

/// The login of Git can lack a right that the one of cruisectl has.
#[test]
fn a_workflow_that_git_may_not_push_is_a_question_with_a_way_out() {
    let note = "[remote rejected] (refusing to allow an OAuth App to create or update workflow \
        `.github/workflows/ci.yml` without `workflow` scope)";
    let failure = failed(GitError::Rejected(note.into()));
    assert!(
        failure.why.contains("gh auth refresh -s workflow"),
        "{failure:?}"
    );
    assert!(!failure.again);

    let other = failed(GitError::Rejected("[rejected] (fetch first)".into()));
    assert!(other.again && !other.why.contains("workflow"), "{other:?}");
}

/// Its tests, servers and programs, as the form for handing over tells them.
#[tokio::test]
async fn of_two_folders_of_a_repo_the_one_for_the_story_has_the_settings() {
    let site = Site::new().await;
    fs::create_dir(site.world.path("copy")).expect("folder");
    let first = settings(&site.world, "jira_projects = [\"OPS\"]\ntest = \"first\"");
    let copy = site.world.path("copy").display().to_string();
    let second = format!(
        "[[repos]]\npath = \"{copy}\"\ngithub = \"shop/pay\"\njira_projects = [\"PAY\"]\n\
         test = \"second\"\n"
    );
    site.write_settings(format!("{first}{second}"));

    let (_, of) = site
        .folders
        .linked
        .settings_of(&place())
        .await
        .expect("settings");
    assert_eq!(of.test.as_deref(), Some("second"));

    // Git goes on with the folder that it has always used.
    assert!(site.folders.make(&place()).await.is_ok());
}

/// The work folder after one commit of a round.
async fn begun() -> (Site, Sha, std::path::PathBuf) {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("new.rs", "new\n").await;
    let head = site.commit(&base).await;
    let folder = site.folder().await;
    (site, head, folder)
}

/// The text says how to put it back, so that has to work.
#[tokio::test]
async fn a_rewritten_branch_is_not_given_back_before_it_is_put_right() {
    let ways: [&[&str]; 2] = [
        &["commit", "--quiet", "--amend", "-m", "better words"],
        &["reset", "--quiet", "--hard", "HEAD~1"],
    ];
    for way in ways {
        let (site, head, folder) = begun().await;
        site.world.git_in(&folder, way);
        let refused = site.folders.given_back(&place(), &head).await;
        let why = refused.expect_err("a question").why;
        let (_, rest) = why.split_once("run \"git ").expect("a command");
        let (command, _) = rest.split_once('"').expect("its end");
        let words: Vec<&str> = command.split(' ').collect();
        site.world.git_in(&folder, &words);
        let back = site.folders.given_back(&place(), &head).await;
        let files = back.expect("nothing is in the way").files;
        site.folders
            .commit(&place(), &head, &files, "Round", &[])
            .await
            .expect("a commit");
    }
}

#[tokio::test]
async fn commits_of_the_user_are_given_back() {
    let (site, head, folder) = begun().await;
    let now = async || site.folders.tree(&place()).await.expect("files");
    let given = async || {
        let back = site.folders.given_back(&place(), &head).await;
        back.expect("nothing is open there")
    };
    let before = now().await;
    let (files, commit) = (before.clone(), before.clone());
    assert_eq!(given().await, GivenBack { files, commit });
    site.write("mine.rs", "mine\n").await;
    site.world.git_in(&folder, &["add", "mine.rs"]);
    site.world.git_in(&folder, &["commit", "-qm", "mine"]);
    let mine = now().await;
    assert_ne!(mine, before);
    let (files, commit) = (mine.clone(), mine.clone());
    assert_eq!(given().await, GivenBack { files, commit });

    // The commit is what an agent can go back to, and this would be gone then.
    site.write("mine.rs", "mine\nand more\n").await;
    let files = now().await;
    assert_ne!(files, mine);
    let commit = mine;
    assert_eq!(given().await, GivenBack { files, commit });
}

/// The agent would write into the same files.
#[tokio::test]
async fn a_folder_with_an_open_terminal_is_not_given_back() {
    let (site, head, folder) = begun().await;
    let mut shell = std::process::Command::new("sleep")
        .arg("60")
        .current_dir(&folder)
        .spawn()
        .expect("a program");
    let refused = site.folders.given_back(&place(), &head).await;
    shell.kill().expect("its end");
    shell.wait().expect("its end");
    let text = format!(
        "A terminal or another program is still open in the work folder {}",
        folder.display()
    );
    let failure = refused.expect_err("a question");
    assert_eq!((failure.why, failure.again), (text, false));
    assert!(site.folders.given_back(&place(), &head).await.is_ok());
}

/// Nobody can say yes to it here.
#[tokio::test]
async fn a_new_large_file_is_a_question_with_a_way_out() {
    let (site, head, _) = begun().await;
    site.write("big.bin", &"x".repeat(6 * 1024 * 1024)).await;
    let tree = site.folders.tree(&place()).await.expect("tree");
    let committed = site
        .folders
        .commit(&place(), &head, &tree, "Round", &[])
        .await;
    let failure = committed.expect_err("a question");
    let text = "Look at these before they are committed: big.bin. You can't agree to them here, \
                so take them out of the work folder or let Git ignore them, or drop this work";
    assert_eq!((&*failure.why, failure.again), (text, false));
}
