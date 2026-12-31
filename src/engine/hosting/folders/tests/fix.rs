//! A fix for a comment, in a place of its own.

use std::cell::Cell;
use std::rc::Rc;

use tokio::task::JoinSet;

use super::*;
use crate::agent::made_up::noted;
use crate::engine::captured::Captured;
use crate::engine::fixes::FixFolders;
use crate::engine::hosting::folders::fix_place::{DELETIONS, FixPlace};
use crate::engine::hosting::folders::{Beside, ChangedFolders, FolderPlace};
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

/// The user has set it for this branch, and sees no other place where it could be wrong.
#[tokio::test]
async fn a_fix_names_whom_the_work_folder_of_the_branch_names() {
    let (site, head) = site().await;
    let folders = site.folders.linked.newest(&place().repo).await.expect("ok");
    let of_story = folders.adopt(PR).await.expect("adopt").folder;
    let address = ["config", "user.email", "robin@story.example"];
    site.world.git_in(of_story.path(), &address);

    let fix = fix(1);
    site.folders.begin_fix(&fix, &head).await.expect("begin");
    write(&site.folders, &fix, "round_up();\n").await;
    let commit = commit(&site.folders, &fix, &head).await.expect("commit");

    let commit = commit.expect("a change").0;
    let folder = folder(&site.folders, &fix).await;
    let words = ["show", "-s", "--format=%ae %ce", &commit];
    let expected = "robin@story.example robin@story.example";
    assert_eq!(site.world.git_in(folder, &words), expected);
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

pub(super) fn name(fix: &WorkPlace) -> String {
    fix.id.0.to_string()
}

/// As if the engine had died, or a file couldn't be deleted, right after the fix was dropped.
fn drop_half(site: &Site, fix: &WorkPlace) -> String {
    let fixes = site.world.path("works/fixes");
    let rest = format!("{}.0123abcd.dropped", name(fix));
    fs::rename(fixes.join(name(fix)), fixes.join(&rest)).expect("rename");
    rest
}

const FOLDERS: usize = 60;

/// With so many files that it takes a moment to delete them.
fn fill(folder: &Path) {
    for at in 0..FOLDERS {
        let inside = folder.join(at.to_string());
        fs::create_dir_all(&inside).expect("folder");
        for file in 0..50 {
            fs::write(inside.join(file.to_string()), "x").expect("write");
        }
    }
}

/// What a program finds there in place of the name and the port of a story.
async fn variables(folders: &GitFolders, fix: &WorkPlace) -> Vec<(String, String)> {
    let steps = folders.at_fix(&fix.id);
    let (folders, folder) = steps.open(fix).await.expect("a folder");
    let own = folders.own_variables(&folder, Vec::new()).await;
    own.expect("some")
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

    let failure = failure.expect_err("a question");
    assert!(
        !failure.again && failure.why.contains("changed files"),
        "{failure:?}"
    );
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

/// The repo is linked in the first engine. Another one only finds it on the disk.
#[tokio::test]
async fn the_changes_of_a_fix_come_from_its_own_folder() {
    let (site, head) = site().await;
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");
    write(&site.folders, &fix(1), "round_up();\n").await;
    let place = FolderPlace::Branch(PR.into());
    let another = site.next();

    for engine in [&site.folders, &another] {
        let own = engine.at_fix(&fix(1).id);
        for repo in ["shop/pay", "Shop/Pay"] {
            let changes = own.changes_in(repo, &place, &[fix(1).id]).await;

            let changes = changes.expect("a look").expect("a folder").changes.files;
            let [file] = &changes[..] else {
                panic!("{changes:?}");
            };
            assert_eq!((&*file.path, file.added), ("round.rs", 1));
        }
        let of_works = engine.changes_in("shop/pay", &place, &[fix(1).id]).await;
        assert_eq!(of_works.expect("a look"), None, "no work has such a folder");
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
    if has_sandbox(&site.world.git) {
        let place = site.folders.of_fix(&fix(1).id).agent_place(&fix(1)).await;
        place.expect("a place");
    }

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

/// The comment is read again after a crash, and somebody has pushed meanwhile.
#[tokio::test]
async fn a_fix_from_before_a_crash_is_not_used_for_a_newer_commit() {
    let (site, old) = site().await;
    site.folders.begin_fix(&fix(1), &old).await.expect("begin");
    let new = pr_moves(&site, "round(2);\n");

    let failure = site.next().begin_fix(&fix(1), &new).await;

    let failure = failure.expect_err("a question");
    assert!(
        !failure.again && failure.why.contains("at another commit"),
        "{failure:?}"
    );
}

#[tokio::test]
async fn a_push_while_a_fix_begins_does_not_change_where_it_begins() {
    let (site, head) = site().await;
    let site = Rc::new(site);
    site.folders.begin_fix(&fix(9), &head).await.expect("begin");
    site.folders.drop_fix(&fix(9).id).await.expect("drop");
    // As soon as the place is there, the look at the branch is over.
    let place = site.world.path("works/fixes").join(name(&fix(1)));
    let has_moved = Rc::new(Cell::new(false));
    let (moved, there) = (has_moved.clone(), site.clone());
    let move_on = move || {
        if place.exists() && !moved.get() {
            pr_moves(&there, "round(2);\n");
            let remote = there.world.path("remote").display().to_string();
            let words = ["fetch", "--quiet", &remote, "+refs/heads/*:refs/heads/*"];
            there.world.git_in("works/git/stores/shop/pay", &words);
            moved.set(true);
        }
    };
    let one = fix(1);

    let start = watch(move_on, Box::pin(site.folders.begin_fix(&one, &head))).await;

    assert!(has_moved.get());
    assert_eq!(start.expect("begin").base, head);
}

#[tokio::test]
async fn an_agent_of_before_a_crash_ends_first() {
    let (site, head) = site().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");
    let program = in_sandbox(&folder(&site.folders, &fix(1)).await);
    let next = site.next();

    let failure = next.begin_fix(&fix(1), &head).await;
    drop(program);

    let failure = failure.expect_err("not yet");
    assert!(failure.again && failure.why.contains("still runs"));
    assert!(next.begin_fix(&fix(1), &head).await.is_ok());
}

/// Such as with a data folder on another disk. The sandbox takes no path with a link in it.
#[tokio::test]
async fn an_agent_can_work_in_a_fix_behind_a_link() {
    let (site, head) = site().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    fs::create_dir_all(site.world.path("works")).expect("folder");
    let data = site.world.path("linked");
    symlink(site.world.path("works"), &data).expect("link");
    let env = environment(&site.world.root, &[]);
    let text = |part: std::ffi::OsString| part.into_string().expect("text");
    let env = env
        .into_iter()
        .map(|(name, value)| (text(name), text(value)));
    let runner = Arc::new(Runner::new(&data, env.collect()));
    let folders = GitFolders::new(&data, runner.clone(), site.read_settings());
    let folders = folders.of_world(&site.world);
    folders.begin_fix(&fix(1), &head).await.expect("begin");
    let place = folders.of_fix(&fix(1).id).agent_place(&fix(1)).await;
    let (place, limit) = (place.expect("a place"), Duration::from_secs(60));

    let run = runner.run_test(&place, "echo fine", limit, CancellationToken::new());
    let run = run.await.expect("it starts");

    assert!(run.output.contains("fine"), "{}", run.output);
    let program = in_sandbox(&folder(&folders, &fix(1)).await);
    let failure = folders.drop_fix(&fix(1).id).await;
    drop(program);
    assert!(failure.expect_err("a question").why.contains("still runs"));
    assert_eq!(left(&site), [name(&fix(1))]);
}

/// What is left of its files would look as if the agent had deleted the others.
#[tokio::test]
async fn a_drop_that_was_cut_off_leaves_no_half_of_a_fix() {
    let (site, head) = site().await;
    for number in [1, 2] {
        let one = fix(number);
        site.folders.begin_fix(&one, &head).await.expect("begin");
        write(&site.folders, &one, "round_up();\n").await;
        let rest = drop_half(&site, &one);

        let next = site.next();
        assert_eq!(next.of_fix(&one.id).path(&one).await, Ok(None));
        assert!(commit(&next, &one, &head).await.is_err());
        assert_eq!(left(&site), [rest]);
        // With the next try, or at the next start, even if the fix is still noted.
        if number == 1 {
            assert_eq!(next.drop_fix(&one.id).await, Ok(()));
        } else {
            next.keep_fixes(&[one.id]).await;
        }
        assert_eq!(left(&site), [""; 0]);
    }
}

/// However far the deletion is, nobody finds a part of the fix.
#[tokio::test]
async fn a_fix_gets_another_name_before_it_is_deleted() {
    let (site, head) = site().await;
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");
    let place = site.world.path("works/fixes").join(name(&fix(1)));
    let many = folder(&site.folders, &fix(1)).await.join("many");
    fill(&many);
    let look = std::thread::spawn(move || {
        while place.exists() {
            let files = fs::read_dir(&many).map(Iterator::count);
            // It can have got its other name during the look.
            if place.exists() && files.as_ref().ok() != Some(&FOLDERS) {
                return Err(format!("{files:?}"));
            }
        }
        Ok(())
    });

    let dropped = site.folders.drop_fix(&fix(1).id).await;

    assert_eq!(dropped, Ok(()));
    assert_eq!(look.join().expect("no panic"), Ok(()));
    assert_eq!(left(&site), [""; 0]);
}

/// The first one can go on after nobody waits for it any more.
#[tokio::test]
async fn two_drops_at_once_do_not_get_in_each_others_way() {
    let (site, head) = site().await;
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");
    fill(&folder(&site.folders, &fix(1)).await.join("many"));
    let id = fix(1).id;

    let both = tokio::join!(site.folders.drop_fix(&id), site.folders.drop_fix(&id));

    assert_eq!(both, (Ok(()), Ok(())));
    assert_eq!(left(&site), [""; 0]);
}

/// The other one can take longer than the engine waits. A fix that seems to be kept then would go
/// away while somebody uses it.
#[tokio::test]
async fn a_dropped_fix_is_gone_even_while_another_one_is_deleted() {
    let (site, head) = site().await;
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");
    let fixes = site.world.path("works/fixes");
    let place = FixPlace::new(&site.world.path("works"), fix(1).id);

    let is_there = std::thread::scope(|threads| {
        let _another = DELETIONS.lock();
        threads.spawn(|| place.drop().expect("drop"));
        let end = std::time::Instant::now() + Duration::from_secs(10);
        let path = fixes.join(name(&fix(1)));
        while path.exists() && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        path.exists()
    });

    assert!(!is_there);
    assert_eq!(left(&site), [""; 0]);
}

#[tokio::test]
async fn a_rest_that_can_not_be_deleted_keeps_no_other_fix() {
    let (site, head) = site().await;
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");
    // Since a terminal is open in it.
    let rest = drop_half(&site, &fix(1));
    let mut shell = Command::new("sleep");
    shell.arg("60");
    shell.current_dir(site.world.path("works/fixes").join(&rest));
    let mut shell = shell.spawn().expect("start");
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");

    let failure = site.folders.drop_fix(&fix(1).id).await;
    let is_there = left(&site);
    shell.kill().expect("kill");
    shell.wait().expect("wait");

    assert!(failure.is_err());
    assert_eq!(is_there, [rest]);
    assert_eq!(site.folders.drop_fix(&fix(1).id).await, Ok(()));
    assert_eq!(left(&site), [""; 0]);
}

/// The tests of a repo can delete the database with this name, and all fixes reach the same ones.
#[tokio::test]
async fn fixes_at_the_same_time_have_names_of_their_own() {
    let (site, head) = site().await;
    for number in [1, 2] {
        let begun = site.folders.begin_fix(&fix(number), &head).await;
        begun.expect("begin");
    }
    let one = variables(&site.folders, &fix(1)).await;
    let two = variables(&site.folders, &fix(2)).await;
    assert!(
        one.iter().zip(&two).all(|(one, two)| one != two),
        "{one:?} {two:?}"
    );
    assert!(one[0].1.starts_with("cruisectl_fix_"), "{one:?}");

    let next = site.next();
    assert_eq!(variables(&next, &fix(2)).await, two);
    // So that no database is left behind for each fix.
    next.drop_fix(&fix(1).id).await.expect("drop");
    next.begin_fix(&fix(3), &head).await.expect("begin");
    assert_eq!(variables(&next, &fix(3)).await, one);
    assert_eq!(variables(&next, &fix(2)).await, two);
}

#[tokio::test]
async fn fixes_that_ask_for_their_names_at_once_get_different_ones() {
    let (site, head) = site().await;
    for number in 1..=6 {
        let begun = site.folders.begin_fix(&fix(number), &head).await;
        begun.expect("begin");
    }
    let mut names = JoinSet::new();
    for one in (1..=6).map(fix) {
        let place = FixPlace::new(&site.world.path("works"), one.id);
        names.spawn(async move { place.find().await.expect("a place").1 });
    }

    let mut names = names.join_all().await;

    names.sort();
    names.dedup();
    assert_eq!(names.len(), 6, "{names:?}");
}

#[tokio::test]
async fn a_fix_becomes_a_commit_also_without_the_internet() {
    let (site, head) = site().await;
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");
    write(&site.folders, &fix(1), "round_up();\n").await;
    fs::rename(site.world.path("remote"), site.world.path("away")).expect("rename");

    let commit = commit(&site.folders, &fix(1), &head).await;

    assert!(commit.expect("a commit").is_some());
}

/// GitHub can write the name in other letters than the settings.
#[tokio::test]
async fn a_repo_in_other_letters_is_not_copied_again() {
    let (site, head) = site().await;
    let other = WorkPlace {
        repo: "Shop/Pay".into(),
        ..fix(1)
    };
    site.folders.begin_fix(&other, &head).await.expect("begin");
    write(&site.folders, &other, "round_up();\n").await;

    let commit = commit(&site.folders, &other, &head).await;

    assert!(commit.expect("a commit").is_some());
    let stores = fs::read_dir(site.world.path("works/git/stores")).expect("a list");
    let stores: Vec<_> = stores.flatten().map(|entry| entry.file_name()).collect();
    assert_eq!(stores, ["shop"]);
}

/// The agent of this fix has had this one.
pub(super) fn with_login(site: &Site, fix: &WorkPlace, value: &str) {
    let home = site.world.path("works/agent-homes/claude");
    fs::create_dir_all(home.join("works").join(name(fix))).expect("folder");
    fs::create_dir_all(home.join("login")).expect("folder");
    let login = format!(r#"{{"claudeAiOauth":{{"accessToken":"{value}"}}}}"#);
    fs::write(home.join("login/.credentials.json"), login).expect("write");
    noted(&site.world.path("works"), "claude", &name(fix), value);
}

#[tokio::test]
async fn a_login_of_the_agent_never_gets_into_a_fix() {
    let (site, head) = site().await;
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");
    let value = "made-up-value-0123456789";
    with_login(&site, &fix(1), value);
    write(&site.folders, &fix(1), value).await;

    let committed = commit(&site.folders, &fix(1), &head).await;

    let failure = committed.expect_err("a refusal");
    assert!(!failure.why.contains(value), "{failure:?}");
}

#[tokio::test]
async fn the_log_says_which_fixes_could_not_be_cleaned_up() {
    let (site, head) = site().await;
    site.folders.begin_fix(&fix(1), &head).await.expect("begin");
    let folder = folder(&site.folders, &fix(1)).await;
    let mut shell = Command::new("sleep");
    let mut shell = shell.arg("60").current_dir(folder).spawn().expect("start");
    let captured = Captured::start();

    site.folders.keep_fixes(&[]).await;
    shell.kill().expect("kill");
    shell.wait().expect("wait");
    let fixes = site.world.path("works/fixes");
    fs::remove_dir_all(&fixes).expect("delete");
    fs::write(&fixes, "").expect("write");
    site.folders.keep_fixes(&[]).await;

    let log = captured.text();
    assert!(log.contains("something still runs in it"), "{log}");
    assert!(log.contains("could not look for old fixes"), "{log}");
}

#[tokio::test]
async fn a_fix_also_works_on_the_thread_of_the_work_folders() {
    let (site, head) = site().await;
    let folders = Beside::new(site.next());
    let start = folders.begin_fix(&fix(1), &head).await.expect("begin");
    folders.begin_fix(&fix(2), &head).await.expect("begin");
    let steps = folders.of_fix(&fix(1).id);

    assert_eq!(steps.tree(&fix(1)).await, Ok(start.tree));
    folders.keep_fixes(&[fix(1).id]).await;
    assert_eq!(left(&site), [name(&fix(1))]);
    assert_eq!(folders.drop_fix(&fix(1).id).await, Ok(()));
    assert_eq!(steps.path(&fix(1)).await, Ok(None));
}
