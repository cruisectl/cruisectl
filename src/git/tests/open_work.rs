//! What an agent has not saved yet, seen while it runs.

use std::fs;
use std::path::Path;

use tokio::time::Instant;

use super::world::{World, has_sandbox};
use crate::git::stand_in::StandIn;
use crate::git::{GitError, OpenWork};

const NOTHING: OpenWork = OpenWork {
    files: 0,
    commits: 0,
    has_more: false,
    has_repos: false,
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

/// Git hides its folder here, as it often is with those of Claude Code.
#[tokio::test]
async fn further_worktrees_are_said_since_nobody_looks_into_them() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let more = OpenWork {
        has_repos: true,
        ..NOTHING
    };
    let add = "git worktree add --quiet --detach w.log && cd w.log && echo x >y.rs";
    for (branch, script) in [
        ("feat/file", add.to_string()),
        (
            "feat/commit",
            format!("{add} && git add y.rs && git commit --quiet -m x"),
        ),
    ] {
        let folder = world.create_for(branch).await;
        let agent = world.prepare(&folder).await;
        assert!(world.agent_runs(&agent, &script), "{script}");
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

#[tokio::test]
async fn a_work_folder_that_is_gone_is_an_error() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    fs::remove_dir_all(folder.path()).expect("delete");
    let looked = world.folders.open_work(&folder).await;
    let gone = folder.path().to_path_buf();
    assert_eq!(looked, Err(GitError::Missing(gone)));
}

#[tokio::test]
async fn commits_that_can_not_be_read_are_an_error() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    let agent = world.prepare(&folder).await;
    let first = world.agent_work(&agent, "one.rs").to_string();
    world.agent_work(&agent, "two.rs");
    let object = agent
        .git
        .join("objects")
        .join(&first[..2])
        .join(&first[2..]);
    fs::remove_file(object).expect("delete");
    let looked = world.folders.open_work(&folder).await;
    assert!(looked.is_err(), "{looked:?}");
}

/// Whoever wants to stop an agent doesn't wait for a minute.
#[tokio::test]
async fn a_slow_look_is_given_up_after_ten_seconds() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    world.prepare(&folder).await;
    // Now the time jumps ahead whenever Git lets it wait.
    tokio::time::pause();
    let start = Instant::now();
    let looked = world.folders.open_work(&folder).await;
    assert_eq!(looked, Err(GitError::TimedOut));
    assert_eq!(start.elapsed().as_secs(), 10);
}

/// It is a good index, so without the sandbox nothing would seem to be open.
#[tokio::test]
async fn a_link_in_the_folder_of_the_agent_leads_nowhere() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    let agent = world.prepare(&folder).await;
    let (index, copy) = (agent.git.join("index"), world.path("home/index"));
    fs::rename(&index, &copy).expect("move");
    std::os::unix::fs::symlink(&copy, &index).expect("link");

    let looked = world.folders.open_work(&folder).await;

    assert_ne!(looked, Ok(NOTHING));
}

#[tokio::test]
async fn a_pipe_in_the_folder_of_a_running_agent_is_named() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    let agent = world.prepare(&folder).await;
    assert!(world.agent_runs(&agent, "rm .git/packed-refs; mkfifo .git/packed-refs"));

    let looked = world.folders.open_work(&folder).await;

    let pipe = agent.git.join("packed-refs");
    assert_eq!(looked, Err(GitError::NotAFile(pipe)));
}

#[tokio::test]
async fn git_sees_the_work_folder_and_nothing_else_and_changes_nothing() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    let agent = world.prepare(&folder).await;
    let second = world.create_for("feat/PAY-143").await;
    let others = world.prepare(&second).await;
    let store = world.folders.store();
    let stand_in = StandIn::of_agent_at_work(store, &agent.git, folder.path()).await;
    let stand_in = stand_in.expect("stand-in");
    let can_read = async |path: &Path| {
        let call = stand_in.call(["hash-object", "--no-filters"]).path(path);
        stand_in.ask(&call).await.is_ok()
    };

    assert!(can_read(&agent.git.join("config")).await);
    assert!(can_read(&folder.path().join("total.rs")).await);
    for hidden in [
        world.path("home/settings"),
        others.git.join("config"),
        second.path().join("total.rs"),
        "/etc/passwd".into(),
    ] {
        assert!(!can_read(&hidden).await, "{}", hidden.display());
        assert!(fs::read(&hidden).is_ok());
    }
    for (place, name) in [(folder.path(), "new.rs"), (&*agent.git, "new")] {
        let new = place.join(name);
        let call = stand_in.call(["config", "--file"]).path(&new);
        assert!(stand_in.ask(&call.path("a.b").path("c")).await.is_err());
        assert!(!new.exists(), "{}", new.display());
    }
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
