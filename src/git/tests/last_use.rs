//! What counts as use of a work folder.

use std::fs;
use std::time::Duration;

use jiff::Timestamp;
use tokio::time::sleep;

use super::story::Story;
use crate::git::Kept;

const OLD: &str = "src/old.rs";

async fn story() -> Story {
    let story = Story::with_files(&[(".gitignore", "*.log\n"), (OLD, "old\n")]).await;
    let _ = story.world.folders.state(&story.folder, None).await;
    story
}

async fn last_use(story: &Story) -> Timestamp {
    // The file system counts in steps of some milliseconds.
    sleep(Duration::from_millis(50)).await;
    let last = story.world.folders.last_use(&story.folder).await;
    last.expect("a look")
}

#[tokio::test]
async fn whatever_somebody_does_in_a_folder_is_its_last_use() {
    let story = story().await;
    let mut before = last_use(&story).await;
    let git = |words: &[&str]| drop(story.git(words));
    let same = || fs::write(story.path(OLD), "old\n").expect("write");
    let deeds: [(&str, &dyn Fn()); 7] = [
        ("a file with the same text", &same),
        ("a file that Git ignores", &|| story.write("src/a.log", "x")),
        ("fetch", &|| git(&["fetch", "--quiet"])),
        ("checkout", &|| git(&["checkout", "--quiet", "--detach"])),
        ("add", &|| {
            story.write("src/new.rs", "new");
            git(&["add", "src/new.rs"]);
        }),
        ("commit", &|| git(&["commit", "--quiet", "-m", "new"])),
        ("move", &|| {
            let away = story.world.path("away");
            fs::rename(story.folder.path(), &away).expect("move");
            fs::rename(&away, story.folder.path()).expect("move");
        }),
    ];
    for (what, does) in deeds {
        does();
        let now = last_use(&story).await;
        assert!(now > before, "{what}");
        before = now;
    }
}

/// Otherwise nobody would ever be away for a week.
#[tokio::test]
async fn our_own_looks_are_no_use() {
    let story = story().await;
    story.write("src/a.log", "x");
    let before = last_use(&story).await;
    let folders = &story.world.folders;
    for _ in 0..2 {
        folders.store().fetch().await.expect("fetch");
        let state = folders.state(&story.folder, Some(&story.start)).await;
        state.expect("a look");
        let may_have_lost = folders.may_have_lost(&story.folder).await;
        assert_eq!(may_have_lost, Ok(false));
        let kept = story.world.remove(&story.folder).await;
        assert!(matches!(kept, Err(Kept::Ignored(_))), "{kept:?}");
    }
    assert_eq!(last_use(&story).await, before);
}
