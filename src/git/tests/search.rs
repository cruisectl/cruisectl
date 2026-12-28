//! A text that nobody else may read, in all places where Git could take it along.

use std::fs;
use std::os::unix::fs::symlink;
use std::sync::Arc;

use super::story::Story;
use super::world::World;
use crate::git::{Commit, Held, IsIn, WorkFolder};

const VALUE: &str = "made-up-value-0123456789";

type Change = fn(&World, &WorkFolder);

fn is_in() -> IsIn {
    Arc::new(|text| {
        let mut parts = text.windows(VALUE.len());
        parts.any(|part| part == VALUE.as_bytes())
    })
}

async fn in_commits(world: &World, folder: &WorkFolder) -> Option<Held> {
    let tip = world.commit_of(folder.path(), "HEAD");
    let found = world.folders.search_commits(folder, &tip, is_in());
    found.await.expect("a look")
}

/// Commits all as the user or an agent would, without us.
fn commit(world: &World, folder: &WorkFolder, message: &str) -> Commit {
    world.git_in(folder.path(), &["add", "--all"]);
    let words = ["commit", "--quiet", "--allow-empty", "-m", message];
    world.git_in(folder.path(), &words);
    world.commit_of(folder.path(), "HEAD")
}

#[tokio::test]
async fn all_that_a_push_would_send_is_searched() {
    let mut world = World::new().await;
    let folder = world.create().await;
    let path = folder.path().to_path_buf();
    let saved = world.save();
    let cases: [(&str, Change); 7] = [
        ("a file", |_, folder| {
            fs::write(folder.path().join("a.rs"), format!("x{VALUE}y")).expect("write");
        }),
        ("a large file", |_, folder| {
            let text = ["x".repeat(3 * 1024 * 1024), VALUE.into(), "end".into()].concat();
            fs::write(folder.path().join("large"), text).expect("write");
        }),
        ("a name", |_, folder| {
            fs::write(folder.path().join(VALUE), "").expect("write");
        }),
        ("a folder", |_, folder| {
            let inside = folder.path().join("deep").join(format!("a {VALUE}"));
            fs::create_dir_all(&inside).expect("create");
            fs::write(inside.join("b.rs"), "b").expect("write");
        }),
        ("a link", |_, folder| {
            symlink(VALUE, folder.path().join("link")).expect("link");
        }),
        ("a message", |world, folder| {
            commit(world, folder, &format!("Round\n\nSee {VALUE}."));
        }),
        ("an author", |world, folder| {
            let who = format!("{VALUE} <robin@example.com>");
            let words = [
                "commit",
                "--quiet",
                "--allow-empty",
                "--author",
                &who,
                "-m",
                "x",
            ];
            world.git_in(folder.path(), &words);
        }),
    ];
    for (what, change) in cases {
        world.rewind(&saved).await;
        fs::write(path.join("harmless.rs"), "harmless").expect("write");
        commit(&world, &folder, "harmless");
        assert_eq!(in_commits(&world, &folder).await, None, "{what}");

        let before = world.commit_of(&path, "HEAD");
        change(&world, &folder);
        if world.commit_of(&path, "HEAD") == before {
            commit(&world, &folder, "more");
        }
        let guilty = world.commit_of(&path, "HEAD");
        assert_eq!(
            in_commits(&world, &folder).await,
            Some(Held::Commit(guilty.clone())),
            "{what}"
        );

        // The one that brought it is told, not the next one that still has it.
        fs::write(path.join("later.rs"), "later").expect("write");
        commit(&world, &folder, "later");
        assert_eq!(
            in_commits(&world, &folder).await,
            Some(Held::Commit(guilty.clone())),
            "{what}"
        );

        // It goes along with the branch, though the newest files don't have it any more.
        world.git_in(&path, &["rm", "--quiet", "-r", "--ignore-unmatch", "."]);
        commit(&world, &folder, "all is gone");
        assert_eq!(
            in_commits(&world, &folder).await,
            Some(Held::Commit(guilty)),
            "{what}"
        );
    }
}

/// Everybody can read that already, and the user couldn't go on because of others.
#[tokio::test]
async fn what_the_remote_has_is_not_searched() {
    let mut world = World::new().await;
    world.write("repo/known.rs", VALUE);
    world.git_in("repo", &["add", "."]);
    world.git_in("repo", &["commit", "--quiet", "-m", "known"]);
    world.git_in("repo", &["push", "--quiet", "origin", "main"]);
    world.link().await;
    let folder = world.create().await;
    world.work(&folder, "new.rs");

    assert_eq!(in_commits(&world, &folder).await, None);
    let (_, held) = world
        .folders
        .search_files(&folder, is_in())
        .await
        .expect("a look");
    assert_eq!(held, None);

    fs::write(folder.path().join("known.rs"), format!("{VALUE}\nmore")).expect("write");
    let (_, held) = world
        .folders
        .search_files(&folder, is_in())
        .await
        .expect("a look");
    assert_eq!(held, Some(Held::File("known.rs".into())));
}

#[tokio::test]
async fn files_are_searched_before_anybody_commits_them() {
    let story = Story::new().await;
    let folders = &story.world.folders;
    let search = async || {
        let found = folders.search_files(&story.folder, is_in()).await;
        let (tree, held) = found.expect("a look");
        assert_eq!(folders.tree(&story.folder).await.expect("a tree"), tree);
        held
    };
    story.write("harmless.rs", "harmless");
    // No commit takes it.
    story.write("own.log", VALUE);
    assert_eq!(search().await, None);

    story.write("src/größe.rs", VALUE);
    assert_eq!(search().await, Some(Held::File("src/größe.rs".into())));
    fs::remove_file(story.path("src/größe.rs")).expect("remove");
    symlink(VALUE, story.path("link")).expect("link");
    assert_eq!(search().await, Some(Held::File("link".into())));
    fs::remove_file(story.path("link")).expect("remove");
    // Nobody may read that name either.
    story.write(VALUE, "");
    assert_eq!(search().await, Some(Held::Name));
    fs::remove_file(story.path(VALUE)).expect("remove");
    assert_eq!(search().await, None);

    // The next push would take it along.
    story.write("a.rs", VALUE);
    let guilty = commit(&story.world, &story.folder, "by hand");
    fs::remove_file(story.path("a.rs")).expect("remove");
    assert_eq!(search().await, Some(Held::Commit(guilty)));
}

/// Git keeps each part of a path by itself.
#[tokio::test]
async fn a_text_with_a_slash_is_found_in_a_path() {
    const SLASHED: &str = "made/up-value+0123456789/abc";
    let is_in: IsIn = Arc::new(|text| {
        let mut parts = text.windows(SLASHED.len());
        parts.any(|part| part == SLASHED.as_bytes())
    });
    let story = Story::new().await;
    let folders = &story.world.folders;
    // Git has a file with this text already, so it only names it once.
    story.write("known.rs", "known");
    commit(&story.world, &story.folder, "known");
    for path in [format!("a/{SLASHED}/new.rs"), format!("a/{SLASHED}")] {
        story.write(&path, "known");
        let found = folders.search_files(&story.folder, Arc::clone(&is_in));
        assert_eq!(found.await.expect("a look").1, Some(Held::Name), "{path}");
        fs::remove_dir_all(story.path("a")).expect("remove");
    }
    story.write(format!("a/{SLASHED}"), "known");
    let guilty = commit(&story.world, &story.folder, "by hand");
    let found = folders.search_commits(&story.folder, &guilty, is_in);
    assert_eq!(found.await.expect("a look"), Some(Held::Commit(guilty)));
}

/// They only get to the branch of the user when somebody looks.
#[tokio::test]
async fn commits_of_the_agent_are_searched_too() {
    let story = Story::new().await;
    if !super::world::has_sandbox(&story.world.git) {
        return;
    }
    let agent = story.world.prepare(&story.folder).await;
    let guilty = story.world.agent_work(&agent, VALUE);
    fs::remove_file(agent.folder.join(VALUE)).expect("remove");
    story
        .world
        .agent_git(&agent, &["commit", "--quiet", "-am", "gone"]);

    let found = story
        .world
        .folders
        .search_files(&story.folder, is_in())
        .await;
    assert_eq!(found.expect("a look").1, Some(Held::Commit(guilty)));
}

#[tokio::test]
async fn a_commit_that_can_not_be_read_is_an_error() {
    let story = Story::new().await;
    let nowhere = Commit::parse(&"1".repeat(40)).expect("a commit");
    let folders = &story.world.folders;
    let found = folders.search_commits(&story.folder, &nowhere, is_in());
    assert!(found.await.is_err());
}
