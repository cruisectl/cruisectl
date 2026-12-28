//! What a removed work folder or the old Git folder of an agent has, and nobody else.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::world::{BRANCH, World, has_sandbox};
use crate::git::{Agreed, Commit, GitError, Kept, LostCommit, OnlyThere, OpenFiles, Trashed};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

async fn look(world: &World, trashed: &Trashed) -> OnlyThere {
    let found = world.folders.only_there(trashed).await;
    found.expect("should look")
}

async fn removed(world: &World) -> Trashed {
    let folder = world.pushed().await;
    world.remove(&folder).await.expect("remove")
}

fn ids(commits: &[LostCommit]) -> Vec<&Commit> {
    commits.iter().map(|commit| &commit.id).collect()
}

/// Whatever is written there would count as new work, and then it stays forever.
#[tokio::test]
async fn a_look_at_a_removed_work_folder_changes_nothing_in_it() {
    let world = World::new().await;
    let trashed = removed(&world).await;

    let found = look(&world, &trashed).await;

    assert!(found.is_empty(), "{found:?}");
    let count = world.folders.clean_up(trashed.since + DAY * 15).await;
    assert_eq!(count, Ok(1));
    assert_eq!(world.leftovers(), 0);
}

#[tokio::test]
async fn commits_in_a_removed_work_folder_are_named() {
    let world = World::new().await;
    let folder = world.pushed().await;
    let dropped = world.work(&folder, "dropped.rs");
    world.git_in(folder.path(), &["reset", "--quiet", "--hard", "HEAD~1"]);
    let agreed = Agreed {
        forgotten: vec![dropped.clone()],
        ..Agreed::default()
    };
    let trashed = world.folders.remove(&folder, &agreed, None).await;
    let trashed = trashed.expect("remove");
    let git = |words: &[&str]| world.git_in(&trashed.path, words);
    fs::write(trashed.path.join("late.rs"), "late").expect("write");
    git(&["add", "late.rs"]);
    git(&["commit", "--quiet", "-m", "late"]);
    let late = world.commit_of(&trashed.path, "HEAD");

    let found = look(&world, &trashed).await;

    let mut own = ids(&found.own);
    own.sort_by_key(|id| id.as_str());
    let mut both = [&dropped, &late];
    both.sort_by_key(|id| id.as_str());
    assert_eq!(own, both, "each of them once");
    assert!(!found.is_empty());
    assert_eq!(found.files, Some(OpenFiles::default()));
}

/// Nobody but us has them once a branch is deleted without a merge.
#[tokio::test]
async fn commits_count_again_once_the_remote_has_deleted_the_branch() {
    let world = World::new().await;
    let trashed = removed(&world).await;
    let commit = world.commit_of(&trashed.path, "HEAD");
    // As the user's own `git push` leaves it. It only says what was there once.
    let pushed = format!("refs/remotes/origin/{BRANCH}");
    world.git_in(&trashed.path, &["update-ref", &pushed, "HEAD"]);
    world.git_in("remote", &["branch", "-D", BRANCH]);
    world.folders.store().fetch().await.expect("fetch");

    let found = look(&world, &trashed).await;

    assert_eq!(ids(&found.own), [&commit]);
}

#[tokio::test]
async fn files_in_a_removed_work_folder_are_named() {
    let world = World::new().await;
    let trashed = removed(&world).await;
    let write = |file: &str| fs::write(trashed.path.join(file), "hours of work").expect("write");
    write("total.rs");
    write("new.rs");
    write("notes.log");
    fs::write(trashed.path.join(".git/info/exclude"), "*.log\n").expect("write");

    let found = look(&world, &trashed).await;

    assert!(!found.is_empty());
    let files = found.files.expect("files");
    assert_eq!(files.changed, [Path::new("total.rs")]);
    assert_eq!(files.new, [Path::new("new.rs")]);
    assert_eq!(files.ignored, [Path::new("notes.log")]);
    assert_eq!(found.own, []);
}

#[tokio::test]
async fn work_of_the_agent_in_a_removed_work_folder_is_named_apart() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.pushed().await;
    let agent = world.prepare(&folder).await;
    let lost = world.agent_work(&agent, "more.rs");
    fs::write(folder.path().join("staged.rs"), "staged").expect("write");
    world.agent_git(&agent, &["add", "staged.rs"]);
    fs::write(folder.path().join("staged.rs"), "other").expect("write");
    world.agent_git(&agent, &["reset", "--quiet", "--soft", "HEAD~1"]);
    for file in ["more.rs", "staged.rs"] {
        fs::remove_file(folder.path().join(file)).expect("delete");
    }
    let Err(Kept::Forgotten(forgotten)) = world.remove(&folder).await else {
        panic!("should name them");
    };
    let agreed = Agreed {
        forgotten: forgotten.ids().cloned().collect(),
        ..Agreed::default()
    };
    let trashed = world.folders.remove(&folder, &agreed, None).await;
    let trashed = trashed.expect("remove");

    let found = look(&world, &trashed).await;

    assert_eq!(found.own, []);
    assert_eq!(ids(&found.agent.commits), [&lost]);
    let staged: Vec<&PathBuf> = found.agent.staged.iter().map(|file| &file.path).collect();
    assert_eq!(staged, [Path::new("staged.rs")]);
}

#[tokio::test]
async fn an_old_folder_of_an_agent_names_its_work() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.create().await;
    let agent = world.prepare(&folder).await;
    let commit = world.agent_work(&agent, "round.rs");
    fs::create_dir_all(agent.git.join("modules/lib")).expect("folder");
    world.folders.put_agent_aside(BRANCH).await.expect("aside");
    let old = world.folders.old_agents().await.expect("list");

    let found = look(&world, &old.entries[0]).await;

    assert_eq!(ids(&found.agent.commits), [&commit]);
    assert_eq!(found.own, []);
    assert_eq!(found.repos, [Path::new("modules/lib")]);
    assert_eq!(found.files, Some(OpenFiles::default()), "it has none");
    assert_eq!(world.leftovers(), 0);
}

/// Git would obey the settings in there, and we don't write into the folder to stop it.
#[tokio::test]
async fn files_beside_another_repo_are_not_called_fine() {
    let world = World::new().await;
    let trashed = removed(&world).await;
    fs::write(trashed.path.join("total.rs"), "changed").expect("write");
    world.git_in(&trashed.path, &["init", "--quiet", "inner"]);

    let found = look(&world, &trashed).await;

    assert_eq!(found.repos, [Path::new("inner/.git")]);
    assert_eq!(found.files, None);
    assert!(!found.is_empty());
}

#[tokio::test]
async fn what_can_not_be_read_there_is_an_error() {
    type Damage = fn(&Path);
    let damages: [(&str, Damage); 4] = [
        ("a branch", |folder| {
            fs::write(folder.join(".git/refs/heads/mine"), "no commit").expect("write");
        }),
        ("a commit", |folder| {
            fs::write(folder.join(".git/refs/heads/mine"), "1".repeat(40)).expect("write");
        }),
        ("the list of files", |folder| {
            fs::write(folder.join(".git/index"), "no list").expect("write");
        }),
        ("a pipe", |folder| {
            let made = std::process::Command::new("mkfifo")
                .arg(folder.join(".gitattributes"))
                .status();
            assert!(made.expect("mkfifo").success());
        }),
    ];
    let world = World::new().await;
    for (number, (what, damage)) in damages.into_iter().enumerate() {
        let folder = world.create_for(&format!("feat/{number}")).await;
        let trashed = world.remove(&folder).await.expect("remove");
        damage(&trashed.path);

        let found = world.folders.only_there(&trashed).await;

        assert!(found.is_err(), "{what}: {found:?}");
    }
}

#[tokio::test]
async fn only_what_was_put_aside_is_looked_at() {
    let world = World::new().await;
    let trashed = removed(&world).await;
    let folder = world.folders.restore(&trashed).await.expect("restore");
    let elsewhere = Trashed {
        path: folder.path().to_path_buf(),
        ..trashed.clone()
    };

    for gone in [trashed, elsewhere] {
        let found = world.folders.only_there(&gone).await;
        assert_eq!(found, Err(GitError::Missing(gone.path)));
    }
}
