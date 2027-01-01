//! What was put aside goes for good only if the user has seen what is in it.

use std::cell::Cell;
use std::fs;
use std::path::Path;
use std::rc::Rc;

use super::world::{BRANCH, World};
use crate::git::stops::watch;
use crate::git::{GitError, GivenUp, Loss, Taken, TrashList, Trashed};

async fn removed(world: &World) -> Trashed {
    let folder = world.pushed().await;
    world.remove(&folder).await.expect("remove")
}

async fn asked(world: &World, trashed: &Trashed, agreed: Option<&str>) -> Loss {
    let answer = world.folders.give_up(trashed, agreed).await;
    let GivenUp::Asks(loss) = answer.expect("a look") else {
        panic!("should ask");
    };
    assert!(trashed.path.exists());
    loss
}

#[tokio::test]
async fn a_removed_work_folder_goes_only_after_a_yes() {
    let world = World::new().await;
    let trashed = removed(&world).await;
    fs::write(trashed.path.join("notes.rs"), "hours").expect("write");

    let first = asked(&world, &trashed, None).await;

    let files = first.only.files.clone().expect("files");
    assert_eq!(files.new, [Path::new("notes.rs")]);
    assert_eq!(
        asked(&world, &trashed, None).await,
        first,
        "a look changes nothing"
    );
    let gone = world.folders.give_up(&trashed, Some(&first.mark)).await;
    assert_eq!(gone, Ok(GivenUp::Deleted { rest: None }));
    assert!(!trashed.path.exists());
    assert_eq!(world.leftovers(), 0);
    let again = world.folders.give_up(&trashed, Some(&first.mark)).await;
    assert_eq!(again, Err(GitError::Missing(trashed.path.clone())));
}

#[tokio::test]
async fn a_yes_is_only_for_what_the_user_has_seen() {
    let world = World::new().await;
    let trashed = removed(&world).await;
    let inside = |name: &str| trashed.path.join(name);
    let deep = inside(&"d/".repeat(300));
    fs::create_dir_all(&deep).expect("folders");
    fs::write(inside("notes.rs"), "hours").expect("write");
    let mut before = asked(&world, &trashed, None).await;
    let mut ask_again = async |what: &str| {
        let now = asked(&world, &trashed, Some(&before.mark)).await;
        assert_ne!(now.mark, before.mark, "{what}");
        std::mem::replace(&mut before, now)
    };

    fs::write(inside("notes.rs"), "hours of work").expect("write");
    ask_again("a longer file").await;
    fs::write(inside("notes.rs"), "HOURS of work").expect("write");
    let old = ask_again("the same length").await;
    fs::write(deep.join("more"), "").expect("write");
    let more = ask_again("a file far below").await;
    assert_eq!(old.only, more.only, "a list of names doesn't show it");
    fs::remove_file(inside("notes.rs")).expect("remove");
    ask_again("one file less").await;
    world.git_in(
        &trashed.path,
        &["commit", "--quiet", "--allow-empty", "-m", "late"],
    );
    ask_again("a commit").await;

    assert_eq!(before.only.own.len(), 1);
}

/// Git looks for a second or more, and a terminal or an editor can save something in that time.
#[tokio::test]
async fn what_is_saved_during_the_yes_is_not_deleted() {
    let world = World::new().await;
    let trashed = removed(&world).await;
    let notes = trashed.path.join("notes.rs");
    fs::write(&notes, "old").expect("write");
    let mut steps = 0;
    loop {
        let before = asked(&world, &trashed, None).await;
        let (step, is_saved) = (Cell::new(0), Rc::new(Cell::new(false)));
        let (saved, notes) = (is_saved.clone(), notes.clone());
        let save = move || {
            if step.replace(step.get() + 1) == steps && notes.exists() {
                fs::write(&notes, format!("new {steps}")).expect("write");
                saved.set(true);
            }
        };

        let answer = watch(save, world.folders.give_up(&trashed, Some(&before.mark))).await;

        if !is_saved.get() {
            assert_eq!(answer, Ok(GivenUp::Deleted { rest: None }));
            break;
        }
        let Ok(GivenUp::Asks(now)) = answer else {
            panic!("saved before step {steps}: {answer:?}");
        };
        assert_ne!(now.mark, before.mark);
        steps += 1;
    }
    assert!(steps > 3, "it has more steps than {steps}");
}

/// It could be about to put the entry back.
#[tokio::test]
async fn nothing_goes_while_another_command_works_on_the_branch() {
    let world = World::new().await;
    let trashed = removed(&world).await;
    let mark = asked(&world, &trashed, None).await.mark;
    let lock = world.folders.lock(BRANCH).await.expect("the lock");

    let answer = world.folders.give_up(&trashed, Some(&mark)).await;

    assert_eq!(answer, Err(GitError::AlreadyWorking));
    assert!(trashed.path.exists());
    drop(lock);
}

/// Both have nothing of their own.
#[tokio::test]
async fn a_yes_is_not_for_another_entry() {
    let world = World::new().await;
    let one = removed(&world).await;
    let name = one
        .path
        .file_name()
        .and_then(|name| name.to_str())
        .expect("text");
    let (_, branch) = name.split_once('~').expect("a time");
    let other = Trashed {
        path: one.path.with_file_name(format!("1~{branch}")),
        ..one.clone()
    };
    let loss = asked(&world, &one, None).await;

    fs::rename(&one.path, &other.path).expect("rename");

    asked(&world, &other, Some(&loss.mark)).await;
}

#[tokio::test]
async fn what_an_agent_has_left_stays_once_there_is_a_work_folder() {
    let world = World::new().await;
    let folder = world.create().await;
    let agent = world.folders.agent_of(BRANCH);
    fs::create_dir_all(&agent).expect("folder");
    let away = world.path("away");
    fs::rename(folder.path(), &away).expect("rename");
    let left = TrashList::left_by_agents(&world.path("data"), &world.repo.name).entries;
    fs::rename(&away, folder.path()).expect("rename");

    let answer = world.folders.give_up(&left[0], None).await;

    assert_eq!(answer, Err(Taken::WorkFolder(folder).into()));
    assert!(agent.exists());
}
