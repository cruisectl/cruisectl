//! What a removed work folder or the old Git folder of an agent has, and nobody else.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::world::{BRANCH, World, has_sandbox};
use crate::git::{Agreed, Commit, GitError, Kept, LostCommit, OnlyThere, OpenFiles, Trashed};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

impl OnlyThere {
    /// Whether nothing at all would be gone with it.
    pub fn is_empty(&self) -> bool {
        let nothing = Self {
            files: Some(OpenFiles::default()),
            ..Self::default()
        };
        *self == nothing
    }
}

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

/// They can have commits that nobody else has, and Git keeps them beside its own data.
#[tokio::test]
async fn submodules_in_a_removed_work_folder_are_named() {
    let world = World::new().await;
    let trashed = removed(&world).await;
    fs::create_dir_all(trashed.path.join(".git/modules/lib")).expect("folder");

    let found = look(&world, &trashed).await;

    assert_eq!(found.repos, [Path::new(".git/modules/lib")]);
}

const NOWHERE: &str = "2222222222222222222222222222222222222222\n";

/// Git says nothing about most of these, and then looks at the rest.
#[tokio::test]
async fn what_can_not_be_read_there_is_an_error() {
    let zeros = "\0".repeat(300);
    let damages = [
        ("refs/heads/mine", "no commit"),
        ("refs/heads/mine", NOWHERE),
        ("refs/tags/mine", ""),
        ("refs/tags/mine", NOWHERE),
        ("refs/notes/commits", NOWHERE),
        ("packed-refs", "no list\n"),
        ("HEAD", NOWHERE),
        ("index", "no list"),
        ("logs/HEAD", &zeros),
        ("logs/refs/heads/mine", &zeros),
        ("rebase-merge/autostash", "no commit"),
        ("rebase-apply/autostash", NOWHERE),
        ("MERGE_AUTOSTASH", NOWHERE),
    ];
    let world = World::new().await;
    let trashed = removed(&world).await;
    for (file, text) in damages {
        let path = trashed.path.join(".git").join(file);
        fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
        let before = fs::read(&path).ok();
        fs::write(&path, text).expect("write");

        let found = world.folders.only_there(&trashed).await;

        assert!(found.is_err(), "{file} {text:?}: {found:?}");
        match before {
            Some(before) => fs::write(&path, before).expect("write"),
            None => fs::remove_file(&path).expect("delete"),
        }
    }
    assert!(look(&world, &trashed).await.is_empty());
}

#[tokio::test]
async fn what_is_no_file_there_is_an_error() {
    let world = World::new().await;
    let trashed = removed(&world).await;
    let pipe = |file: &str| {
        let made = std::process::Command::new("mkfifo")
            .arg(trashed.path.join(file))
            .status();
        assert!(made.expect("mkfifo").success());
    };
    let deep: PathBuf = std::iter::repeat_n("d", 210).collect();
    for file in [".gitattributes", ".git/refs/heads/pipe", ".git/logs/pipe"] {
        pipe(file);
        let found = world.folders.only_there(&trashed).await;
        assert!(found.is_err(), "{file}: {found:?}");
        fs::remove_file(trashed.path.join(file)).expect("delete");
    }
    fs::create_dir_all(trashed.path.join(".git/refs/heads").join(deep)).expect("folders");
    let found = world.folders.only_there(&trashed).await;
    assert!(matches!(found, Err(GitError::Damaged { .. })), "{found:?}");
}

/// Git looks at the rest and says nothing.
#[tokio::test]
async fn what_is_closed_there_is_an_error() {
    if rustix::process::geteuid().is_root() {
        return;
    }
    let world = World::new().await;
    let trashed = removed(&world).await;
    fs::create_dir(trashed.path.join(".git/refs/heads/mine")).expect("folder");
    fs::create_dir(trashed.path.join("closed")).expect("folder");
    let closed = [
        "closed",
        ".git/refs/heads/mine",
        ".git/logs",
        ".git/logs/HEAD",
    ];
    for name in closed {
        let path = trashed.path.join(name);
        let mode = |mode| fs::set_permissions(&path, fs::Permissions::from_mode(mode));
        let open = fs::metadata(&path).expect("facts").permissions().mode();
        mode(0).expect("close");

        let found = world.folders.only_there(&trashed).await;

        mode(open).expect("open");
        assert!(found.is_err(), "{name}: {found:?}");
    }
}

#[tokio::test]
async fn a_place_that_is_closed_is_not_called_gone() {
    if rustix::process::geteuid().is_root() {
        return;
    }
    let world = World::new().await;
    let trashed = removed(&world).await;
    let place = trashed.path.parent().expect("place");
    let mode = |mode| fs::set_permissions(place, fs::Permissions::from_mode(mode));
    mode(0).expect("close");

    let found = world.folders.only_there(&trashed).await;

    mode(0o700).expect("open");
    assert!(matches!(found, Err(GitError::File { .. })), "{found:?}");
}

/// While Git is in the middle of a rebase, nothing else leads to the changes from before.
#[tokio::test]
async fn changes_that_git_has_put_away_are_named() {
    let world = World::new().await;
    let trashed = removed(&world).await;
    let git = |words: &[&str]| world.git_in(&trashed.path, words);
    fs::write(trashed.path.join("total.rs"), "hours of work").expect("write");
    let stash = git(&["stash", "create"]);
    git(&["checkout", "--quiet", "--", "total.rs"]);
    assert!(look(&world, &trashed).await.is_empty());
    let begun = trashed.path.join(".git/rebase-merge");
    fs::create_dir(&begun).expect("folder");
    fs::write(begun.join("autostash"), stash.clone() + "\n").expect("write");

    let found = look(&world, &trashed).await;

    let own = ids(&found.own);
    assert!(own.iter().any(|id| id.as_str() == stash), "{own:?}");
}

/// An agent's Git folder with this in one of its files.
async fn old_agent(world: &World, file: &str, text: &str) -> Trashed {
    let folder = world.pushed().await;
    let agent = world.prepare(&folder).await;
    let path = agent.git.join(file);
    fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
    fs::write(path, text).expect("write");
    world.folders.put_agent_aside(BRANCH).await.expect("aside");
    let old = world.folders.old_agents().await.expect("list");
    old.entries[0].clone()
}

#[tokio::test]
async fn an_old_folder_of_an_agent_stays_if_it_can_not_be_read() {
    let damages = [
        ("refs/tags/mine", NOWHERE),
        ("HEAD", NOWHERE),
        ("logs/HEAD", "no list\n"),
    ];
    for (file, text) in damages {
        let world = World::new().await;
        if !has_sandbox(&world.git) {
            return;
        }
        let old = old_agent(&world, file, text).await;

        let found = world.folders.only_there(&old).await;

        assert!(
            matches!(found, Err(GitError::Damaged { .. })),
            "{file}: {found:?}"
        );
        let deleted = world.folders.give_up(&old, None).await;
        assert!(deleted.is_err(), "{file}");
        let count = world.folders.clean_up(old.since + DAY * 15).await;
        assert_eq!(count, Ok(0));
        assert!(old.path.exists(), "{file}");
    }
}

/// Otherwise a story could never get a work folder again.
#[tokio::test]
async fn a_damaged_folder_of_an_agent_can_be_put_aside_for_a_new_work_folder() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.pushed().await;
    let agent = world.prepare(&folder).await;
    fs::write(agent.git.join("refs/heads/mine"), NOWHERE).expect("write");
    fs::remove_dir_all(folder.path()).expect("delete");

    let adopted = world.folders.adopt(BRANCH).await;

    assert_eq!(adopted, Err(GitError::AgentWork));
    world.folders.put_agent_aside(BRANCH).await.expect("aside");
    assert!(world.folders.adopt(BRANCH).await.is_ok());
    let old = world.folders.old_agents().await.expect("list");
    assert_eq!(old.entries.len(), 1);
}

#[tokio::test]
async fn changes_that_git_has_put_away_for_an_agent_are_kept() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.pushed().await;
    let agent = world.prepare(&folder).await;
    fs::write(folder.path().join("total.rs"), "hours of work").expect("write");
    let stash = world.agent_git(&agent, &["stash", "create"]);
    fs::write(agent.git.join("MERGE_AUTOSTASH"), &stash).expect("write");
    fs::remove_dir_all(folder.path()).expect("delete");
    let base = world.commit_of("remote", "main");
    world.folders.put_agent_aside(BRANCH).await.expect("aside");
    let old = world.folders.old_agents().await.expect("list").entries;

    let rescued = world.folders.rescue(&old[0], &base).await.expect("rescue");
    let rescued = rescued.expect("commits");

    let name = format!("refs/agent/kept/{stash}");
    let kept = world.commit_of(rescued.created.folder.path(), &name);
    assert_eq!(kept.as_str(), stash);
    assert!(ids(&rescued.commits).contains(&&kept));
}

/// The user decides about these commits, so a part of them must not look like all.
#[tokio::test]
async fn commits_of_a_damaged_folder_of_an_agent_are_not_named_as_all() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.pushed().await;
    let agent = world.prepare(&folder).await;
    fs::create_dir_all(agent.git.join("logs")).expect("folder");
    fs::write(agent.git.join("logs/HEAD"), "no list\n").expect("write");

    let named = world.folders.only_agent_has(BRANCH).await;

    assert!(matches!(named, Err(GitError::Damaged { .. })), "{named:?}");
}

#[tokio::test]
async fn changes_that_git_has_put_away_for_an_agent_are_in_the_question() {
    let world = World::new().await;
    if !has_sandbox(&world.git) {
        return;
    }
    let folder = world.pushed().await;
    let agent = world.prepare(&folder).await;
    fs::write(folder.path().join("total.rs"), "hours of work").expect("write");
    let stash = world.agent_git(&agent, &["stash", "create"]);
    fs::write(agent.git.join("MERGE_AUTOSTASH"), &stash).expect("write");

    let named = world.folders.only_agent_has(BRANCH).await.expect("a list");

    assert!(ids(&named).iter().any(|id| id.as_str() == stash));
}

#[tokio::test]
async fn a_missing_commit_is_named_with_its_file() {
    let world = World::new().await;
    let trashed = removed(&world).await;
    let file = trashed.path.join(".git/MERGE_AUTOSTASH");
    fs::write(&file, NOWHERE).expect("write");

    let found = world.folders.only_there(&trashed).await;

    let why = "its commit is missing".to_string();
    assert_eq!(found, Err(GitError::Damaged { path: file, why }));
}

/// Nobody looks for a repo there, and Git could find one.
#[tokio::test]
async fn files_beside_very_deep_folders_are_not_called_fine() {
    let world = World::new().await;
    let trashed = removed(&world).await;
    let deep: PathBuf = std::iter::repeat_n("d", 210).collect();
    fs::create_dir_all(trashed.path.join(deep)).expect("folders");

    let found = look(&world, &trashed).await;

    assert_eq!(found.too_deep.len(), 1);
    assert_eq!((found.files, found.repos), (None, vec![]));
}

/// The branch has them, but nobody else does.
#[tokio::test]
async fn only_what_the_remote_has_in_another_version_counts_as_amended() {
    let world = World::new().await;
    let folder = world.create().await;
    let first = world.work(&folder, "round.rs");
    let git = |words: &[&str]| world.git_in(folder.path(), words);
    git(&["commit", "--quiet", "--amend", "-m", "better"]);
    world.push(&folder).await.expect("push");
    let agreed = Agreed {
        forgotten: vec![first.clone()],
        ..Agreed::default()
    };
    let trashed = world.folders.remove(&folder, &agreed, None).await;
    let trashed = trashed.expect("remove");
    let amended = async || {
        let own = look(&world, &trashed).await.own;
        let own = own.into_iter().map(|commit| (commit.id, commit.is_amended));
        own.collect::<Vec<_>>()
    };
    assert_eq!(amended().await, [(first.clone(), true)]);

    fs::write(trashed.path.join("late.rs"), "late").expect("write");
    world.git_in(&trashed.path, &["add", "late.rs"]);
    world.git_in(&trashed.path, &["commit", "--quiet", "-m", "late"]);
    let late = world.commit_of(&trashed.path, "HEAD");

    assert_eq!(amended().await, [(late, false), (first, false)]);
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
