//! What an agent has not saved yet, seen while it runs.

use std::fs;

use super::world::{World, has_sandbox};
use crate::git::{GitError, OpenWork};

const NOTHING: OpenWork = OpenWork {
    files: 0,
    commits: 0,
    has_more: false,
};

#[tokio::test]
async fn an_agent_that_did_nothing_has_no_open_work() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    world.prepare(&folder).await;

    assert_eq!(world.folders.open_work(&folder).await, Ok(NOTHING));
    assert_eq!(world.leftovers(), 0);
}

#[tokio::test]
async fn files_without_a_commit_are_counted_and_ignored_ones_are_not() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    world.prepare(&folder).await;
    let write = |name: &str| fs::write(folder.path().join(name), "x").expect("write");
    write("total.rs");
    write("new.rs");
    write("run.log");
    fs::remove_file(folder.path().join("src/tax.rs")).expect("delete");

    let files = OpenWork {
        files: 3,
        ..NOTHING
    };
    assert_eq!(world.folders.open_work(&folder).await, Ok(files));
}

/// The Git folder of the user knows nothing of them yet.
#[tokio::test]
async fn commits_of_a_running_agent_are_not_pushed_but_its_files_are_committed() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    let agent = world.prepare(&folder).await;
    world.agent_work(&agent, "one.rs");
    world.agent_work(&agent, "two.rs");

    let commits = OpenWork {
        commits: 2,
        ..NOTHING
    };
    assert_eq!(world.folders.open_work(&folder).await, Ok(commits));
    let ours = world.commit_of(folder.path(), "HEAD");
    assert_eq!(ours, world.commit_of("repo", "main"), "it only looks");

    // What was pushed before doesn't count.
    world.folders.import(&folder).await.expect("import");
    world.push(&folder).await.expect("push");
    assert_eq!(world.folders.open_work(&folder).await, Ok(NOTHING));
}

#[tokio::test]
async fn commits_from_before_that_nobody_pushed_count_too() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    world.work(&folder, "round.rs");
    world.prepare(&folder).await;

    let commits = OpenWork {
        commits: 1,
        ..NOTHING
    };
    assert_eq!(world.folders.open_work(&folder).await, Ok(commits));
}

#[tokio::test]
async fn work_in_a_stash_or_on_another_branch_is_said() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let more = OpenWork {
        has_more: true,
        ..NOTHING
    };
    for script in [
        "echo x >total.rs && git stash --quiet",
        "git switch --quiet -c other && echo x >total.rs && git commit --quiet -am x \
         && git switch --quiet -",
    ] {
        let folder = world.create_for(&format!("feat/{}", script.len())).await;
        let agent = world.prepare(&folder).await;
        assert!(world.agent_runs(&agent, script), "{script}");
        assert_eq!(world.folders.open_work(&folder).await, Ok(more), "{script}");
    }
}

/// Without it, nobody knows what the agent has done.
#[tokio::test]
async fn a_git_folder_that_is_gone_or_broken_is_an_error() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    let looked = world.folders.open_work(&folder).await;
    assert!(matches!(looked, Err(GitError::Missing(_))), "{looked:?}");

    let agent = world.prepare(&folder).await;
    fs::write(agent.git.join("index"), "no index").expect("write");
    let looked = world.folders.open_work(&folder).await;
    assert!(looked.is_err(), "{looked:?}");
}

/// The agent chooses these settings.
#[tokio::test]
async fn nothing_that_the_agent_has_set_is_run() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    let agent = world.prepare(&folder).await;
    let mark = folder.path().join("ran.log");
    let script = world.script("home/run.sh", &format!("touch {}", mark.display()));
    let config = agent.git.join("config");
    let old = fs::read_to_string(&config).expect("read");
    let run = script.display();
    let more = format!(
        "[core]\n\tfsmonitor = {run}\n\thooksPath = {run}\n[filter \"x\"]\n\tclean = {run}\n"
    );
    fs::write(&config, old + &more).expect("write");
    fs::write(folder.path().join(".gitattributes"), "* filter=x\n").expect("write");
    fs::write(folder.path().join("total.rs"), "changed\n").expect("write");

    let files = OpenWork {
        files: 2,
        ..NOTHING
    };
    assert_eq!(world.folders.open_work(&folder).await, Ok(files));
    assert!(!mark.exists());
}
