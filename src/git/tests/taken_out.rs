//! Commits that the user has taken out of the branch, while the Git folder of an agent
//! still has them.

use std::fs;
use std::time::Duration;

use tokio::time::timeout;

use super::world::{BRANCH, World, has_sandbox};
use crate::git::stand_in::StandIn;
use crate::git::taken_out::were_taken_out;
use crate::git::{Commit, GitError, Imported, WorkFolder};

/// Longer than a fresh folder takes, and shorter than anyone waits for a lock.
const MOMENT: Duration = Duration::from_secs(5);

fn titles(world: &World, folder: &WorkFolder) -> Vec<String> {
    let log = world.git_in(folder.path(), &["log", "--format=%s"]);
    log.lines().map(Into::into).collect()
}

fn waiting(world: &World, folder: &WorkFolder) -> Commit {
    world.commit_of(folder.path(), "refs/agent/head")
}

/// Whether the work folder says that `theirs` were on its branch before.
async fn are_taken_out(world: &World, folder: &WorkFolder, theirs: &Commit) -> bool {
    let store = world.folders.store();
    let own = StandIn::of_folder(store, folder.path()).await.expect("own");
    let ours = world.commit_of(folder.path(), BRANCH);
    let found = were_taken_out(&own, BRANCH, theirs, &ours).await;
    found.expect("an answer")
}

#[tokio::test]
async fn what_the_branch_had_before_was_taken_out() {
    let world = World::new().await;
    let folder = world.create().await;
    let git = |words: &[&str]| world.git_in(folder.path(), words);
    let first = world.work(&folder, "round.rs");
    let second = world.work(&folder, "tax.rs");
    git(&["reset", "--quiet", "--hard", "HEAD~1"]);
    assert!(are_taken_out(&world, &folder, &second).await, "a reset");
    let other = world.work(&folder, "other.rs");
    assert!(are_taken_out(&world, &folder, &second).await, "more work");

    // Somebody goes on from what is gone.
    git(&["checkout", "--quiet", "--detach", second.as_str()]);
    let later = world.work(&folder, "later.rs");
    assert!(are_taken_out(&world, &folder, &later).await, "based on it");
    git(&["checkout", "--quiet", BRANCH]);

    // Only the branch counts, and only what it has lost.
    git(&["checkout", "--quiet", "--detach", first.as_str()]);
    let new = world.work(&folder, "new.rs");
    git(&["checkout", "--quiet", BRANCH]);
    assert!(!are_taken_out(&world, &folder, &new).await, "new");
    git(&["merge", "--quiet", "-m", "both", second.as_str()]);
    assert!(!are_taken_out(&world, &folder, &second).await, "back");
    assert!(!are_taken_out(&world, &folder, &other).await, "still there");
}

/// A story whose branch the remote had already, with a commit for each file.
async fn adopted(world: &World, files: &[&str]) -> WorkFolder {
    world.git_in("repo", &["checkout", "--quiet", "-b", BRANCH]);
    for file in files {
        world.write(&format!("repo/{file}"), file);
        world.git_in("repo", &["add", "."]);
        world.git_in("repo", &["commit", "--quiet", "-m", file]);
    }
    world.git_in("repo", &["push", "--quiet", "origin", BRANCH]);
    world.folders.store().fetch().await.expect("fetch");
    let created = world.folders.adopt(BRANCH).await.expect("adopt");
    created.folder
}

/// The reflog only names what came after that.
#[tokio::test]
async fn what_the_branch_began_with_can_be_taken_out_too() {
    let world = World::new().await;
    let folder = adopted(&world, &["round.rs", "tax.rs"]).await;
    let last = world.commit_of(folder.path(), BRANCH);

    world.git_in(folder.path(), &["reset", "--quiet", "--hard", "HEAD~1"]);

    assert!(are_taken_out(&world, &folder, &last).await);
}

#[tokio::test]
async fn commits_that_the_remote_has_do_not_come_back_either_and_are_named() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = adopted(&world, &["round.rs", "tax.rs"]).await;
    let theirs = world.commit_of(folder.path(), BRANCH);
    world.prepare(&folder).await;
    world.git_in(folder.path(), &["reset", "--quiet", "--hard", "HEAD~2"]);

    let imported = world.folders.import(&folder).await;

    assert_eq!(imported, Ok(Imported::TakenOut { theirs }));
    let refused = world.folders.prepare_agent(&folder).await;
    assert_eq!(refused, Err(GitError::AgentWork));
    assert_eq!(titles(&world, &folder), ["start"]);
    let named = world.folders.only_agent_has(BRANCH).await.expect("a list");
    let named: Vec<_> = named.into_iter().map(|one| one.title).collect();
    assert_eq!(named, ["tax.rs", "round.rs"]);
}

/// Git doesn't write one for everybody, and forgets.
#[tokio::test]
async fn without_a_reflog_nothing_counts_as_taken_out() {
    let world = World::new().await;
    let folder = world.create().await;
    let gone = world.work(&folder, "round.rs");
    world.git_in(folder.path(), &["reset", "--quiet", "--hard", "HEAD~1"]);
    fs::remove_dir_all(folder.path().join(".git/logs")).expect("delete");

    assert!(!are_taken_out(&world, &folder, &gone).await);
}

/// Whatever the user did to them.
#[tokio::test]
async fn commits_that_the_user_took_out_do_not_come_back() {
    let reset = &["reset", "--quiet", "--hard", "HEAD~1"][..];
    let keeps_files = &["reset", "--quiet", "HEAD~1"][..];
    let amend = &["commit", "--quiet", "--amend", "-m", "better"][..];
    let rebase = &["rebase", "--quiet", "--onto", "HEAD~2", "HEAD~1"][..];
    for (change, left) in [
        (reset, &["round.rs", "start"][..]),
        (keeps_files, &["round.rs", "start"]),
        (amend, &["better", "round.rs", "start"]),
        (rebase, &["tax.rs", "start"]),
    ] {
        let world = World::new().await;
        if !has_sandbox(&world.git) {
            return;
        }
        let folder = world.create().await;
        world.work(&folder, "round.rs");
        let last = world.work(&folder, "tax.rs");
        let agent = world.prepare(&folder).await;
        world.git_in(folder.path(), change);
        let now = world.commit_of(folder.path(), "HEAD");

        let imported = world.folders.import(&folder).await;

        let theirs = last.clone();
        assert_eq!(imported, Ok(Imported::TakenOut { theirs }), "{change:?}");
        assert_eq!(waiting(&world, &folder), last, "{change:?}");
        let refused = world.folders.prepare_agent(&folder).await;
        assert_eq!(refused, Err(GitError::AgentWork), "{change:?}");
        assert!(agent.git.exists());
        assert_eq!(world.commit_of(folder.path(), "HEAD"), now);
        assert_eq!(titles(&world, &folder), left, "{change:?}");
    }
}

/// They were on the branch only because we had put them there.
#[tokio::test]
async fn commits_of_the_agent_itself_do_not_come_back_either() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    let agent = world.prepare(&folder).await;
    let theirs = world.agent_work(&agent, "round.rs");
    world.folders.import(&folder).await.expect("import");
    world.git_in(folder.path(), &["reset", "--quiet", "--hard", "HEAD~1"]);

    let imported = world.folders.import(&folder).await;

    assert_eq!(imported, Ok(Imported::TakenOut { theirs }));
    assert_eq!(titles(&world, &folder), ["start"]);
}

/// The user can have done it while the agent was at work.
#[tokio::test]
async fn new_commits_do_not_bring_back_what_they_are_based_on() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    world.work(&folder, "round.rs");
    let agent = world.prepare(&folder).await;
    world.git_in(folder.path(), &["reset", "--quiet", "--hard", "HEAD~1"]);
    let theirs = world.agent_work(&agent, "tax.rs");

    let imported = world.folders.import(&folder).await;

    assert_eq!(imported, Ok(Imported::TakenOut { theirs }));
    assert_eq!(titles(&world, &folder), ["start"]);
}

/// Whoever wants them after all, and commits that nobody has touched.
#[tokio::test]
async fn an_agent_starts_as_soon_as_the_commits_are_back() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    world.work(&folder, "round.rs");
    world.prepare(&folder).await;
    world.git_in(folder.path(), &["reset", "--quiet", "--hard", "HEAD~1"]);
    let refused = world.folders.prepare_agent(&folder).await;
    assert_eq!(refused, Err(GitError::AgentWork));

    world.git_in(folder.path(), &["merge", "--quiet", "refs/agent/head"]);

    world.prepare(&folder).await;
    assert_eq!(titles(&world, &folder), ["round.rs", "start"]);
}

#[tokio::test]
async fn a_fresh_folder_leaves_the_old_one_as_it_was() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    let last = world.work(&folder, "round.rs");
    let first = world.prepare(&folder).await;
    fs::write(first.git.join("note"), "x").expect("write");
    world.git_in(folder.path(), &["reset", "--quiet", "HEAD~1"]);
    let now = world.commit_of(folder.path(), "HEAD");
    let refused = world.folders.prepare_agent(&folder).await;
    assert_eq!(refused, Err(GitError::AgentWork));

    let fresh = world.folders.prepare_fresh(&folder).await;

    let (second, old) = fresh.expect("should prepare");
    let old = old.expect("the old one");
    assert_eq!(second, first, "at the same places");
    assert!(!second.git.join("note").exists());
    assert_eq!(fs::read_to_string(old.join("note")).expect("read"), "x");
    let place = old.parent().expect("a folder");
    assert_eq!(place, world.path("data/git/old/shop/pay"));
    assert_eq!(world.commit_of(folder.path(), "HEAD"), now);
    let text = fs::read_to_string(folder.path().join("round.rs"));
    assert_eq!(text.expect("the file stays"), "round.rs");
    let refs = world.git_in(folder.path(), &["for-each-ref", "refs/agent/head"]);
    assert_eq!(refs, "", "nothing waits any more");
    assert_eq!(world.leftovers(), 0);

    // Nobody asks again, and the commits are still to be had.
    assert_eq!(
        world.folders.import(&folder).await,
        Ok(Imported::Nothing),
        "the new one has none"
    );
    let (_, again) = world.folders.prepare_fresh(&folder).await.expect("again");
    assert!(again.is_some_and(|again| again != old));
    let old = old.display().to_string();
    world.git_in(folder.path(), &["fetch", "--quiet", &old, BRANCH]);
    assert_eq!(world.commit_of(folder.path(), "FETCH_HEAD"), last);
}

/// Then the old one is all that there is.
#[tokio::test]
async fn without_a_new_folder_the_old_one_stays_in_place() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    let agent = world.prepare(&folder).await;
    let git = |words: &[&str]| world.git_in(folder.path(), words);

    git(&["checkout", "--quiet", "--detach"]);
    let refused = world.folders.prepare_fresh(&folder).await;
    assert_eq!(refused, Err(GitError::OtherHead));
    assert!(agent.git.exists());

    git(&["checkout", "--quiet", BRANCH]);
    git(&["bisect", "start"]);
    let refused = world.folders.prepare_fresh(&folder).await;
    assert!(matches!(refused, Err(GitError::Busy(_))), "{refused:?}");
    assert!(agent.git.exists());
}

#[tokio::test]
async fn nobody_gets_a_fresh_folder_while_somebody_works_on_the_story() {
    let mut world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    let agent = world.prepare(&folder).await;
    fs::write(agent.git.join("note"), "x").expect("write");
    let lock = world.folders.lock(BRANCH).await.expect("a lock");

    let fresh = timeout(MOMENT, world.folders.prepare_fresh(&folder)).await;

    let is_refused = matches!(fresh, Err(_) | Ok(Err(GitError::AlreadyWorking)));
    assert!(is_refused, "{fresh:?}");
    assert!(agent.git.join("note").exists());
    drop(lock);

    world.git = world.git.clone().without_sandbox();
    world.start_again().await;
    let fresh = world.folders.prepare_fresh(&folder).await;
    assert_eq!(fresh, Err(GitError::NoSandbox));
    assert!(agent.git.join("note").exists());
}

/// So that nobody agrees to something that they haven't seen.
#[tokio::test]
async fn the_commits_that_only_the_agent_has_are_named() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    let named = async || {
        let found = world.folders.only_agent_has(BRANCH).await;
        let found = found.expect("a list");
        found.into_iter().map(|one| one.title).collect::<Vec<_>>()
    };
    assert!(named().await.is_empty(), "no agent yet");
    world.work(&folder, "round.rs");
    world.work(&folder, "tax.rs");
    world.prepare(&folder).await;
    assert!(named().await.is_empty(), "the same");
    world.work(&folder, "own.rs");
    assert!(named().await.is_empty(), "only the user has one");

    world.git_in(folder.path(), &["reset", "--quiet", "--hard", "HEAD~2"]);

    assert_eq!(named().await, ["tax.rs"]);
}
