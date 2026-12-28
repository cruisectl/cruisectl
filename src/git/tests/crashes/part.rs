//! While the folder for a part of a change is made.

use std::path::PathBuf;

use super::{ALL, FILES, LEAST, MOST, SOME, stops};
use crate::git::PartOfChange;
use crate::git::tests::story::Story;

const PART: &str = "feat/PAY-142-round-totals-part-1";

/// Either nothing is there, or all of it, and the engine can tell which.
async fn make_with_stops(each: usize) {
    let mut story = Story::with_files(&FILES).await;
    story.write("a.rs", "ours\n");
    story.write("new.rs", "new\n");
    let whole = story.commit(&story.start).await;
    story.push_by_hand().await;
    let main = story.main_moves(&[("a.rs", "theirs\n")], &[]).await;
    let files = ["a.rs", "new.rs"].map(PathBuf::from);
    let saved = story.world.save();
    let mut again = 0;
    for after in (0..MOST).step_by(each) {
        story.rewind(&saved).await;
        let part = PartOfChange {
            whole: &whole,
            files: &files,
        };

        let work = async |story: &Story| {
            let folders = &story.world.folders;
            folders.create_part(PART, &main, &part).await
        };
        let was_stopped = stops(&mut story, after, work).await;

        let folders = &story.world.folders;
        let made = match folders.find(PART).await.expect("look") {
            Some(folder) => folders.untouched_part(&folder, &part).await.expect("look"),
            None => {
                again += 1;
                folders.create_part(PART, &main, &part).await.ok()
            }
        };
        let made = made.unwrap_or_else(|| panic!("a part, {after}"));
        assert_eq!(made.conflicts, [PathBuf::from("a.rs")], "{after}");
        let text = std::fs::read_to_string(made.created.folder.path().join("new.rs"));
        assert_eq!(text.expect("a file"), "new\n", "{after}");
        if !was_stopped {
            assert!(after > LEAST && again > 0, "{after}");
            return;
        }
    }
    panic!("it never came to its end");
}

#[tokio::test]
async fn a_crash_while_a_part_is_made_leaves_nothing_half_done() {
    make_with_stops(SOME).await;
}

#[tokio::test]
#[ignore = "takes long, see `just crashes`"]
async fn no_crash_while_a_part_is_made_leaves_anything_half_done() {
    make_with_stops(ALL).await;
}
