//! What Git ignores and nobody would miss, so that a work folder can go without a question.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use tokio::time::sleep;

use super::given::{give, original};
use super::setup::{begins, end};
use super::story::Story;
use super::world::has_sandbox;
use crate::git::{Agreed, Kept, Trashed};

const PACKAGE: &str = "node_modules/pay/index.js";
const SETTINGS: &str = "local/settings.toml";

async fn story() -> Option<Story> {
    let rules = "*.log\n.env*\nnode_modules/\n/local\n/out\n";
    let story = Story::with_files(&[(".gitignore", rules)]).await;
    has_sandbox(&story.world.git).then_some(story)
}

/// Nobody has been asked.
async fn clean_up(story: &Story) -> Result<Trashed, Kept> {
    let agreed = Agreed {
        is_unasked: true,
        ..Agreed::default()
    };
    let folders = &story.world.folders;
    folders.remove(&story.folder, &agreed, None).await
}

/// The file system counts in steps of some milliseconds.
async fn a_moment() {
    sleep(Duration::from_millis(50)).await;
}

async fn remove(story: &Story) -> Result<Trashed, Kept> {
    let agreed = Agreed {
        originals: Some(story.world.path("repo")),
        ..Agreed::default()
    };
    story
        .world
        .folders
        .remove(&story.folder, &agreed, None)
        .await
}

/// How many files are in the way, and where.
async fn in_the_way(story: &Story) -> (usize, Vec<PathBuf>) {
    match remove(story).await {
        Err(Kept::Ignored(ignored)) => (ignored.count, ignored.paths),
        other => panic!("should ask: {other:?}"),
    }
}

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

#[tokio::test]
async fn installed_packages_do_not_keep_a_folder() {
    for has_worked in [true, false] {
        let Some(story) = story().await else { return };
        begins(&story, "npm ci").await;
        story.write(PACKAGE, "x");
        story.write("web/node_modules/pay/index.js", "x");
        end(&story, has_worked).await;

        let trashed = remove(&story).await.expect("nobody would miss them");
        assert!(trashed.path.join(PACKAGE).exists(), "for two weeks");
    }
}

/// A local database is often in such a folder. The first time, the setup itself has made it, so
/// only somebody who is asked can say that it may go.
#[tokio::test]
async fn unasked_no_folder_goes_in_which_a_setup_did_not_do_the_last_change() {
    for case in ["new", "changed", "deleted", "new far below"] {
        let Some(story) = story().await else { return };
        begins(&story, "npm ci").await;
        story.write(PACKAGE, "x");
        story.write("node_modules/old.js", "x");
        end(&story, true).await;
        a_moment().await;
        match case {
            "new" => story.write("node_modules/mine.db", "mine"),
            "changed" => fs::write(story.path(PACKAGE), "y").expect("write"),
            "deleted" => fs::remove_file(story.path(PACKAGE)).expect("delete"),
            _ => story.write("node_modules/pay/deep/mine.db", "mine"),
        }

        let kept = clean_up(&story).await;

        assert!(matches!(kept, Err(Kept::Ignored(_))), "{case}: {kept:?}");
        remove(&story).await.expect("the user has said so");
    }
}

#[tokio::test]
async fn unasked_a_folder_goes_that_is_as_the_last_setup_has_left_it() {
    let Some(story) = story().await else { return };
    begins(&story, "npm ci").await;
    story.write(PACKAGE, "x");
    end(&story, true).await;
    a_moment().await;
    begins(&story, "npm install").await;
    story.write(PACKAGE, "y");
    story.write("out/new.js", "x");
    end(&story, true).await;
    a_moment().await;

    clean_up(&story).await.expect("nobody would miss them");
}

/// The next setup changes the folder as well, and can end without a word.
#[tokio::test]
async fn unasked_no_folder_goes_that_somebody_has_changed_before_the_last_setup() {
    let Some(story) = story().await else { return };
    begins(&story, "npm ci").await;
    story.write(PACKAGE, "x");
    end(&story, true).await;
    a_moment().await;
    story.write("node_modules/mine.db", "mine");
    for has_worked in [false, true] {
        begins(&story, "npm install").await;
        story.write(PACKAGE, "y");
        end(&story, has_worked).await;
    }

    let kept = clean_up(&story).await;

    assert!(matches!(kept, Err(Kept::Ignored(_))), "{kept:?}");
}

/// Earlier versions didn't note how it was.
#[tokio::test]
async fn unasked_no_folder_goes_of_which_nobody_knows_how_a_setup_has_left_it() {
    let Some(story) = story().await else { return };
    begins(&story, "npm ci").await;
    story.write(PACKAGE, "x");
    end(&story, true).await;
    let file = story.path(".git/cruisectl-setup.json");
    let text = fs::read_to_string(&file).expect("read");
    let mut notes: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    let as_made = notes.as_object_mut().expect("notes").remove("as_made");
    assert!(as_made.is_some_and(|x| x.get("node_modules").is_some()));
    fs::write(&file, notes.to_string()).expect("write");

    let kept = clean_up(&story).await;

    assert!(matches!(kept, Err(Kept::Ignored(_))), "{kept:?}");
}

#[tokio::test]
async fn an_own_ignored_file_keeps_a_folder() {
    let Some(story) = story().await else { return };
    begins(&story, "npm ci").await;
    story.write(PACKAGE, "x");
    // Only folders of a setup go: a single file is more often what somebody has written.
    story.write("setup.log", "x");
    end(&story, true).await;
    story.write("mine.log", "mine");
    story.write("out/mine", "mine");

    let expected = paths(&["mine.log", "out", "setup.log"]);
    assert_eq!(in_the_way(&story).await, (3, expected));
}

#[tokio::test]
async fn a_folder_that_was_there_before_the_setup_keeps_it() {
    let Some(story) = story().await else { return };
    story.write("node_modules/mine.js", "mine");
    begins(&story, "npm ci").await;
    story.write(PACKAGE, "x");
    end(&story, true).await;
    assert_eq!(in_the_way(&story).await, (2, paths(&["node_modules"])));

    // Nor does it count after another run.
    begins(&story, "npm install").await;
    end(&story, true).await;
    assert_eq!(in_the_way(&story).await, (2, paths(&["node_modules"])));
}

/// The same command can be about other folders by then.
#[tokio::test]
async fn a_folder_that_a_later_setup_did_not_leave_is_nobodys() {
    let Some(story) = story().await else { return };
    begins(&story, "npm ci").await;
    story.write(PACKAGE, "x");
    end(&story, true).await;
    begins(&story, "make").await;
    fs::remove_dir_all(story.path("node_modules")).expect("delete");
    end(&story, true).await;

    story.write("node_modules/mine.js", "mine");

    assert_eq!(in_the_way(&story).await, (1, paths(&["node_modules"])));
}

/// Somebody else can have made what is there by then.
#[tokio::test]
async fn after_a_setup_cut_short_a_folder_stays() {
    let Some(story) = story().await else { return };
    begins(&story, "npm ci").await;
    story.write(PACKAGE, "x");
    begins(&story, "npm ci").await;
    end(&story, true).await;
    assert_eq!(in_the_way(&story).await, (1, paths(&["node_modules"])));
}

/// A new rule can make one of a folder in which something was ignored before.
#[tokio::test]
async fn a_folder_around_an_own_file_keeps_it() {
    let Some(story) = story().await else { return };
    story.write("run/mine.log", "mine");
    begins(&story, "npm ci").await;
    story.write(".gitignore", "*.log\n/run\n");
    end(&story, true).await;
    story.git(&["commit", "--quiet", "-am", "rules"]);
    story.git(&["push", "--quiet", "origin", "HEAD"]);

    assert_eq!(in_the_way(&story).await, (1, paths(&["run"])));
}

/// It wasn't ignored before, so only Git's list of new files had it.
#[tokio::test]
async fn a_new_file_of_the_user_keeps_a_folder_that_the_setup_has_git_ignore() {
    let Some(story) = story().await else { return };
    story.write("run/notes.txt", "mine");
    begins(&story, "npm ci").await;
    story.write(".gitignore", "node_modules/\n/run\n");
    story.write("run/made", "x");
    story.write(PACKAGE, "x");
    end(&story, true).await;
    story.git(&["commit", "--quiet", "-am", "rules"]);
    story.git(&["push", "--quiet", "origin", "HEAD"]);

    assert_eq!(in_the_way(&story).await, (2, paths(&["run"])));
}

/// The other way round: only a part of the folder from before is ignored by then.
#[tokio::test]
async fn a_folder_inside_of_an_own_one_keeps_it() {
    let Some(story) = story().await else { return };
    story.write("out/deep/mine", "mine");
    begins(&story, "npm ci").await;
    story.write(".gitignore", "/out/deep\n");
    end(&story, true).await;
    story.git(&["commit", "--quiet", "-am", "rules"]);
    story.git(&["push", "--quiet", "origin", "HEAD"]);

    assert_eq!(in_the_way(&story).await, (1, paths(&["out/deep"])));
}

#[tokio::test]
async fn a_folder_in_place_of_a_file_of_the_setup_is_nobodys() {
    let Some(story) = story().await else { return };
    begins(&story, "npm ci").await;
    story.write("setup.log", "x");
    end(&story, true).await;
    fs::remove_file(story.path("setup.log")).expect("delete");
    story.write("setup.log/mine", "mine");

    assert_eq!(in_the_way(&story).await, (1, paths(&["setup.log"])));
}

#[tokio::test]
async fn an_unchanged_copy_does_not_keep_a_folder() {
    let Some(story) = story().await else { return };
    let names = [".env.test", SETTINGS];
    for name in names {
        original(&story, name, "of the user\n");
    }
    give(&story, &names).await.expect("give");
    // Without the folder of the user, nobody knows whether they have it.
    let kept = story.world.remove(&story.folder).await;
    let Err(Kept::Ignored(ignored)) = kept else {
        panic!("should ask: {kept:?}");
    };
    assert_eq!(ignored.count, 2);

    story.write("local/mine", "mine");
    assert_eq!(in_the_way(&story).await, (1, paths(&["local"])));
    fs::remove_file(story.path("local/mine")).expect("delete");

    remove(&story).await.expect("the user has them");
}

#[tokio::test]
async fn a_changed_copied_file_keeps_a_folder() {
    let Some(story) = story().await else { return };
    let name = ".env.test";
    original(&story, name, "of the user\n");
    give(&story, &[name]).await.expect("give");
    story.write(name, "of the user and the agent\n");
    assert_eq!(in_the_way(&story).await, (1, paths(&[name])));

    // It is the last one.
    story.write(name, "of the user\n");
    fs::remove_file(story.world.path("repo").join(name)).expect("delete");
    assert_eq!(in_the_way(&story).await, (1, paths(&[name])));
}
