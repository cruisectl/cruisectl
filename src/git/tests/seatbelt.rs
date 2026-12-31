//! Our own Git looks into the Git folder of an agent, in the sandbox of macOS.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use super::world::{World, git_in};
use crate::git::inside::{Inside, Seatbelt, View};
use crate::git::{AgentGit, Commit, Imported};

async fn world() -> World {
    let mut world = World::new().await;
    let git = world.git.clone().look_for_seatbelt().await;
    world.git = git.expect("should look");
    assert!(world.git.has_sandbox(), "the sandbox of macOS doesn't work");
    world.link().await;
    world
}

/// Commits a file as an agent would, but without its sandbox.
fn agent_works(world: &World, agent: &AgentGit, file: &str) -> Commit {
    let (own, folder) = (path(&agent.git), path(&agent.folder));
    let own = ["--git-dir", own, "--work-tree", folder];
    let git = |words: &[&str]| git_in(&world.root, "", &[&own, words].concat());
    fs::write(agent.folder.join(file), file).expect("write");
    git(&["add", "--", path(&agent.folder.join(file))]);
    git(&["commit", "--quiet", "-m", file]);
    Commit::parse(&git(&["rev-parse", "HEAD"])).expect("commit")
}

fn path(path: &Path) -> &str {
    path.to_str().expect("text")
}

#[tokio::test]
async fn the_commits_of_an_agent_are_taken_over() {
    let world = world().await;
    let folder = world.create().await;
    let agent = world.prepare(&folder).await;
    let commit = agent_works(&world, &agent, "round.rs");

    let imported = world.folders.import(&folder).await.expect("should import");

    assert!(matches!(imported, Imported::Commits { to, .. } if to == commit));
    assert_eq!(world.commit_of(folder.path(), "HEAD"), commit);
}

#[tokio::test]
#[ignore = "tries to break out"]
async fn a_link_to_another_repo_brings_nothing_of_it() {
    let world = world().await;
    let folder = world.create().await;
    let agent = world.prepare(&folder).await;
    agent_works(&world, &agent, "round.rs");
    world.git_in("", &["init", "--quiet", "--initial-branch=main", "private"]);
    world.write("private/secret", "secret\n");
    world.git_in("private", &["add", "."]);
    world.git_in("private", &["commit", "--quiet", "-m", "private"]);
    world.git_in("private", &["repack", "-a", "-d", "-q"]);
    let stolen = world.commit_of("private", "main");
    let pack = agent.git.join("objects/pack");
    let _ = fs::remove_dir_all(&pack);
    symlink(world.path("private/.git/objects/pack"), &pack).expect("link");
    let branch = world.git_in(&agent.git, &["symbolic-ref", "HEAD"]);
    // Out here, it has that commit now.
    world.git_in(&agent.git, &["update-ref", &branch, stolen.as_str()]);
    world.git_in(&agent.git, &["cat-file", "-e", &format!("{branch}:secret")]);

    let imported = world.folders.import(&folder).await;

    assert!(
        matches!(imported, Err(_) | Ok(Imported::Nothing)),
        "{imported:?}"
    );
    let there = ["cat-file", "-e", stolen.as_str()];
    assert!(!world.try_git(folder.path(), &there).status.success());
}

/// Each of them works outside, so it's the sandbox that refuses it.
#[tokio::test]
#[ignore = "tries to break out"]
async fn only_what_is_shown_can_be_read_and_nothing_written() {
    let world = world().await;
    world.write("shown/file", "seen\n");
    world.write("hidden/file", "private\n");
    symlink(world.path("hidden/file"), world.path("shown/link")).expect("link");
    let programs = world.git_in("", &["--exec-path"]);
    let sandbox = Seatbelt::find(programs.as_ref()).expect("sandbox-exec");
    let view = View {
        folder: world.path("shown"),
        others: Vec::new(),
    };
    // Without the settings of the computer, as all our calls.
    let git = || {
        let mut command = sandbox.command("git".as_ref(), &view);
        command.envs([
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ]);
        command
    };
    let hash = ["hash-object", "--no-filters"];

    let seen = git().args(hash).arg("file").output().await;
    let seen = seen.expect("sandbox");
    assert!(seen.status.success(), "{seen:?}");
    for file in [world.path("hidden/file"), "link".into()] {
        world.git_in("shown", &[&hash[..], &[path(&file)]].concat());
        let output = git().args(hash).arg(&file).output().await;
        let output = output.expect("sandbox");
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(errors.contains("Operation not permitted"), "{errors}");
        assert!(!output.status.success(), "{}", file.display());
    }
    let new = git().args(["init", "--quiet", "new"]).output().await;
    assert!(!new.expect("sandbox").status.success());
    assert!(!world.path("shown/new").exists());
}
