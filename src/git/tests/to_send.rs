//! What a push would send.

use super::world::{BRANCH, World};
use crate::git::{GitError, ToSend, WorkFolder};

fn titles(found: &ToSend) -> Vec<&str> {
    let titles = found.commits.iter().map(|commit| &*commit.title);
    titles.collect()
}

async fn to_send(world: &World, folder: &WorkFolder) -> ToSend {
    world.folders.to_send(folder).await.expect("a look")
}

#[tokio::test]
async fn a_new_branch_sends_what_main_lacks_and_later_only_what_is_new() {
    let world = World::new().await;
    let folder = world.create().await;
    let base = world.commit_of(folder.path(), "HEAD");
    let nothing = to_send(&world, &folder).await;
    assert_eq!((nothing.commit, nothing.commits), (base, vec![]));

    world.work(&folder, "first.rs");
    let second = world.work(&folder, "second.rs");
    let found = to_send(&world, &folder).await;
    assert_eq!(found.commit, second);
    assert_eq!(titles(&found), ["second.rs", "first.rs"]);
    assert!(!world.has_branch("remote", BRANCH), "a look sends nothing");

    assert_eq!(world.push(&folder).await, Ok(second));
    assert_eq!(titles(&to_send(&world, &folder).await), [""; 0]);
    let third = world.work(&folder, "third.rs");
    let found = to_send(&world, &folder).await;
    assert_eq!((&found.commit, titles(&found)), (&third, vec!["third.rs"]));
    assert_eq!(world.leftovers(), 0);
}

/// The branch at the remote would still get it.
#[tokio::test]
async fn a_commit_that_only_another_branch_has_counts_as_new() {
    let world = World::new().await;
    let folder = world.create().await;
    world.work(&folder, "round.rs");
    world.git_in(
        folder.path(),
        &["push", "--quiet", "origin", "HEAD:refs/heads/other"],
    );
    world.folders.store().fetch().await.expect("fetch");
    assert_eq!(titles(&to_send(&world, &folder).await), ["round.rs"]);
}

#[tokio::test]
async fn a_branch_that_the_remote_would_not_take_is_told_before() {
    let world = World::new().await;
    let folder = world.pushed().await;
    world.colleague_pushes(BRANCH);
    world.work(&folder, "more.rs");
    world.folders.store().fetch().await.expect("fetch");

    let error = world.folders.to_send(&folder).await;

    assert!(
        matches!(&error, Err(GitError::Rejected(why)) if why.contains("non-fast-forward")),
        "{error:?}"
    );
}
