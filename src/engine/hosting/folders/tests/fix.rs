//! A fix for a comment, in a place of its own.

use std::cell::Cell;
use std::rc::Rc;

use super::*;
use crate::engine::fixes::FixFolders;
use crate::git::stops::{run_until, watch};

pub(super) const PR: &str = "feat/PAY-142-rounding";

/// The fix with this number, for a comment on the branch [`PR`].
pub(super) fn fix(number: u128) -> WorkPlace {
    WorkPlace {
        id: WorkId(Uuid::from_u128(number)),
        branch: PR.into(),
        ..place()
    }
}

/// Somebody pushes this file to the branch of the pull request.
fn pr_moves(site: &Site, text: &str) -> Sha {
    pr_moves_with(site, "round.rs", text)
}

/// The same with another file.
pub(super) fn pr_moves_with(site: &Site, name: &str, text: &str) -> Sha {
    let git = |words: &[&str]| site.world.git_in("repo", words);
    if site.on_github(PR).is_none() {
        git(&["branch", PR]);
    }
    git(&["checkout", "--quiet", PR]);
    site.world.write(&format!("repo/{name}"), text);
    git(&["add", "."]);
    git(&["commit", "--quiet", "-m", "Round"]);
    git(&["push", "--quiet", "origin", PR]);
    git(&["checkout", "--quiet", "main"]);
    site.on_github(PR).expect("a commit")
}

async fn site() -> (Site, Sha) {
    site_with("").await
}

/// With this in the settings of the repo.
pub(super) async fn site_with(more: &str) -> (Site, Sha) {
    let site = Site::with(more).await;
    let head = pr_moves(&site, "round();\n");
    (site, head)
}

pub(super) async fn folder(folders: &GitFolders, fix: &WorkPlace) -> PathBuf {
    let path = folders.of_fix(&fix.id).path(fix).await.expect("a look");
    path.expect("a folder")
}

/// What an agent would do.
async fn write(folders: &GitFolders, fix: &WorkPlace, text: &str) {
    let file = folder(folders, fix).await.join("round.rs");
    fs::write(file, text).expect("write");
}

async fn commit(folders: &GitFolders, fix: &WorkPlace, head: &Sha) -> Result<Option<Sha>, Failure> {
    let folders = folders.of_fix(&fix.id);
    let files = folders.tree_of_agent(fix).await?;
    let committed = folders.commit(fix, head, &files, "Round up", &[]).await?;
    Ok(made(Ok(committed)))
}

/// Everything below `fixes` in the data folder.
pub(super) fn left(site: &Site) -> Vec<String> {
    let names = fs::read_dir(site.world.path("works/fixes")).into_iter();
    let names = names.flatten().flatten().map(|entry| entry.file_name());
    let mut names: Vec<_> = names
        .map(|name| name.into_string().expect("text"))
        .collect();
    names.sort();
    names
}

fn name(fix: &WorkPlace) -> String {
    fix.id.0.to_string()
}

#[tokio::test]
async fn a_fix_begins_with_the_newest_files_of_the_pull_request() {
    let (site, head) = site().await;
    site.main_moves("total.rs", "newer\n");

    let start = site.folders.begin_fix(&fix(1), &head).await.expect("begin");

    assert_eq!(start.base, head);
    let folder = folder(&site.folders, &fix(1)).await;
    let read = |name| fs::read_to_string(folder.join(name)).expect("read");
    assert_eq!(read("round.rs"), "round();\n");
    assert_ne!(read("total.rs"), "newer\n", "main isn't merged");
    let tree = site.folders.of_fix(&fix(1).id).tree(&fix(1)).await;
    assert_eq!(tree, Ok(start.tree));
}

#[tokio::test]
async fn a_fix_becomes_one_commit_that_stays_on_this_computer() {
    let (site, head) = site().await;
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");
    write(&site.folders, &fix(1), "round_up();\n").await;

    let commit = commit(&site.folders, &fix(1), &head).await;

    let commit = commit.expect("a commit").expect("a new one");
    let newest = site.folders.of_fix(&fix(1).id).newest(&fix(1)).await;
    let newest = newest.expect("a look");
    assert_eq!(
        (newest.commit, newest.parents),
        (commit, vec![head.clone()])
    );
    assert_eq!(site.on_github(PR), Some(head));
}

#[tokio::test]
async fn several_fixes_and_a_work_on_the_same_branch_do_not_meet() {
    let (site, head) = site().await;
    let folders = site.folders.linked.folders("shop/pay").await;
    let work = folders.expect("folders").adopt(PR).await.expect("adopt");
    let of_work = work.folder.path().join("round.rs");
    fs::write(&of_work, "of_the_work();\n").expect("write");
    for number in [1, 2] {
        site.folders
            .begin_fix(&fix(number), &head)
            .await
            .expect("begin");
        write(&site.folders, &fix(number), &format!("fix_{number}();\n")).await;
        let commit = commit(&site.folders, &fix(number), &head).await;
        assert!(commit.expect("a commit").is_some());
    }

    assert_eq!(site.folders.drop_fix(&fix(1).id).await, Ok(()));

    assert_eq!(left(&site), [name(&fix(2))]);
    let other = folder(&site.folders, &fix(2)).await.join("round.rs");
    assert_eq!(fs::read_to_string(other).expect("read"), "fix_2();\n");
    assert_eq!(
        fs::read_to_string(of_work).expect("read"),
        "of_the_work();\n"
    );
    let list = site
        .folders
        .linked
        .folders("shop/pay")
        .await
        .expect("folders");
    assert_eq!(list.list().await.expect("a list"), [work.folder]);
}

/// Nobody may work for something that can't be taken over.
#[tokio::test]
async fn a_fix_for_an_older_commit_does_not_begin() {
    let (site, old) = site().await;
    pr_moves(&site, "round(2);\n");

    let failure = site.folders.begin_fix(&fix(1), &old).await;

    let failure = failure.expect_err("a question");
    assert!(
        !failure.again && failure.why.contains("another newest commit"),
        "{failure:?}"
    );
    assert_eq!(left(&site), [""; 0]);
}

#[tokio::test]
async fn a_branch_that_is_not_in_this_repo_gets_no_fix() {
    let (site, head) = site().await;
    let of_fork = WorkPlace {
        branch: "feat/of-a-\u{202e}fork".into(),
        ..fix(1)
    };
    let failure = site.folders.begin_fix(&of_fork, &head).await;

    let failure = failure.expect_err("a question");
    assert!(
        !failure.again && failure.why.contains("feat/of-a-fork"),
        "{failure:?}"
    );
    assert_eq!(left(&site), [""; 0]);
}

/// Such as after a merge. Its last commit is still known here.
#[tokio::test]
async fn a_branch_that_was_deleted_gets_no_fix() {
    let (site, head) = site().await;
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");
    let git = |words: &[&str]| site.world.git_in("repo", words);
    git(&["push", "--quiet", "origin", "--delete", PR]);

    let failure = site.folders.begin_fix(&fix(2), &head).await;

    let failure = failure.expect_err("a question");
    assert!(
        !failure.again && failure.why.contains("deleted"),
        "{failure:?}"
    );
    assert_eq!(left(&site), [name(&fix(1))]);
}

/// Its commit would go there later.
#[tokio::test]
async fn the_main_branch_gets_no_fix() {
    let (site, _) = site().await;
    let main = WorkPlace {
        branch: "main".into(),
        ..fix(1)
    };
    let head = site.on_github("main").expect("a commit");
    let failure = site.folders.begin_fix(&main, &head).await;

    let failure = failure.expect_err("a question");
    assert!(
        !failure.again && failure.why.contains("main"),
        "{failure:?}"
    );
    assert_eq!(left(&site), [""; 0]);
}

#[tokio::test]
async fn a_fix_that_was_begun_before_a_crash_goes_on_but_never_loses_changes() {
    let (site, head) = site().await;
    let first = site.folders.begin_fix(&fix(1), &head).await;
    let next = site.next();
    assert_eq!(next.begin_fix(&fix(1), &head).await, first);

    write(&next, &fix(1), "round_up();\n").await;
    let failure = next.begin_fix(&fix(1), &head).await;

    assert!(!failure.expect_err("a question").again);
    let file = folder(&next, &fix(1)).await.join("round.rs");
    assert_eq!(fs::read_to_string(file).expect("read"), "round_up();\n");
}

/// Wherever the engine dies, the next one can do the same step again.
#[tokio::test]
async fn a_crash_loses_no_fix() {
    let steps = Rc::new(Cell::new(0));
    let (first, head) = site().await;
    first
        .folders
        .begin_fix(&fix(1), &head)
        .await
        .expect("begin");
    write(&first.folders, &fix(1), "round_up();\n").await;
    let count = steps.clone();
    let (one, all) = (fix(1), &first.folders);
    let work = Box::pin(commit(all, &one, &head));
    let done = watch(move || count.set(count.get() + 1), work).await;
    assert!(done.is_ok(), "{done:?}");

    for from_end in [1, 8, 24] {
        let (site, head) = site().await;
        site.folders.begin_fix(&fix(1), &head).await.expect("begin");
        write(&site.folders, &fix(1), "round_up();\n").await;
        let work = Box::pin(commit(&site.folders, &one, &head));
        let done = run_until(steps.get() - from_end, work).await;
        assert_eq!(done, None, "{from_end}");

        let next = site.next();
        next.keep_fixes(&[one.id]).await;
        let commit = commit(&next, &one, &head).await;

        assert!(commit.expect("a commit").is_some(), "{from_end}");
        let newest = next.of_fix(&one.id).newest(&one).await.expect("a look");
        assert_eq!(newest.parents, [head], "only one commit, {from_end}");
    }
}

#[tokio::test]
async fn a_begin_that_was_cut_off_can_be_done_again() {
    let steps = Rc::new(Cell::new(0));
    let (first, head) = site().await;
    let (one, count) = (fix(1), steps.clone());
    let work = Box::pin(first.folders.begin_fix(&one, &head));
    let done = watch(move || count.set(count.get() + 1), work).await;
    assert!(done.is_ok(), "{done:?}");

    for from_end in [1, 6, 12] {
        let (site, head) = site().await;
        let work = Box::pin(site.folders.begin_fix(&one, &head));
        let done = run_until(steps.get() - from_end, work).await;
        assert_eq!(done, None, "{from_end}");

        let start = site.next().begin_fix(&one, &head).await;

        assert_eq!(start.expect("begin").base, head, "{from_end}");
    }
}

#[tokio::test]
async fn a_dropped_fix_leaves_nothing_and_can_be_dropped_again() {
    let (site, head) = site().await;
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");
    write(&site.folders, &fix(1), "round_up();\n").await;
    // An agent has a Git folder of its own beside it.
    let place = site.folders.of_fix(&fix(1).id).agent_place(&fix(1)).await;
    assert!(place.is_ok());

    for _ in 0..2 {
        assert_eq!(site.folders.drop_fix(&fix(1).id).await, Ok(()));
        assert_eq!(left(&site), [""; 0]);
    }

    let path = site.folders.of_fix(&fix(1).id).path(&fix(1)).await;
    assert_eq!(path, Ok(None));
}

/// Its files would be gone under the program.
#[tokio::test]
async fn a_fix_in_which_a_terminal_is_open_stays() {
    let (site, head) = site().await;
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");
    let folder = folder(&site.folders, &fix(1)).await;
    let mut shell = Command::new("sleep");
    let mut shell = shell.arg("60").current_dir(folder).spawn().expect("start");

    let failure = site.folders.drop_fix(&fix(1).id).await;
    site.folders.keep_fixes(&[]).await;
    let is_there = left(&site);
    shell.kill().expect("kill");
    shell.wait().expect("wait");

    assert!(failure.expect_err("a question").why.contains("open"));
    assert_eq!(is_there, [name(&fix(1))]);
    assert_eq!(site.folders.drop_fix(&fix(1).id).await, Ok(()));
}

#[tokio::test]
async fn a_fix_in_which_an_agent_still_runs_stays() {
    let (site, head) = site().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");
    let program = in_sandbox(&folder(&site.folders, &fix(1)).await);

    let failure = site.folders.drop_fix(&fix(1).id).await;
    site.folders.keep_fixes(&[]).await;
    let is_there = left(&site);
    drop(program);

    assert!(failure.expect_err("a question").why.contains("still runs"));
    assert_eq!(is_there, [name(&fix(1))]);
}

#[tokio::test]
async fn only_fixes_that_nobody_knows_are_cleaned_up() {
    let (site, head) = site().await;
    for number in [1, 2] {
        site.folders
            .begin_fix(&fix(number), &head)
            .await
            .expect("begin");
    }
    let not_ours = ["0000000000000000000000000000000a", "of the user"];
    for name in not_ours {
        let folder = site.world.path("works/fixes").join(name);
        fs::create_dir(folder).expect("folder");
    }

    site.next().keep_fixes(&[fix(2).id]).await;

    let mut left = left(&site);
    left.retain(|name| !not_ours.contains(&name.as_str()));
    assert_eq!(left, [name(&fix(2))]);
    for name in not_ours {
        assert!(site.world.path("works/fixes").join(name).exists(), "{name}");
    }
    // Without any fix there isn't even the folder.
    Site::new().await.folders.keep_fixes(&[]).await;
}

/// The branch is the same, so the checks of a push hold for a fix too.
#[tokio::test]
async fn a_fix_can_go_to_its_branch_but_never_over_the_commits_of_others() {
    let (site, head) = site().await;
    let mut commits = Vec::new();
    for number in [1, 2] {
        site.folders
            .begin_fix(&fix(number), &head)
            .await
            .expect("begin");
        write(&site.folders, &fix(number), &format!("fix_{number}();\n")).await;
        let commit = commit(&site.folders, &fix(number), &head).await;
        commits.push(commit.expect("a commit").expect("a new one"));
    }

    let push = async |number: u128, commit: &Sha| {
        let folders = site.folders.of_fix(&fix(number).id);
        folders.push(&fix(number), commit).await
    };
    assert_eq!(push(1, &commits[0]).await, Ok(()));
    assert_eq!(site.on_github(PR), Some(commits[0].clone()));
    assert!(push(2, &commits[1]).await.is_err());
    assert_eq!(site.on_github(PR), Some(commits[0].clone()));
}
