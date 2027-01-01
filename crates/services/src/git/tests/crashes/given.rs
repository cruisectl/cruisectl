//! The program vanishes, or somebody else writes a file, while ignored files are given to a
//! work folder.

use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use super::{ALL, MOST, stops};
use crate::git::stops::watch;
use crate::git::tests::given::{FILE, give, is_other, original, ours, story};

/// A single file takes few steps.
const FEW: usize = 3;
/// Fewer would mean that the test no longer stops at each step.
const LEAST: usize = 10;

/// Every copy has to be on the list, and none where Git would take it.
async fn give_with_stops(each: usize) {
    let mut story = story().await;
    original(&story, "old.log", "old\n");
    give(&story, &[FILE, "old.log"]).await.expect("give");
    original(&story, FILE, "VALUE=new\n");
    original(&story, "more.log", "more\n");
    let names = [FILE, "more.log"];
    let saved = story.world.save();
    for after in (0..MOST).step_by(each) {
        story.rewind(&saved).await;

        let was_stopped = stops(&mut story, after, async |story| give(story, &names).await).await;

        assert_eq!(story.status(), "", "{after}");
        let list = story.read(".git/cruisectl-given.json").expect("a list");
        for name in [FILE, "old.log", "more.log"] {
            if story.read(name).is_some() {
                let id = story.git(&["hash-object", "--no-filters", name]);
                assert!(list.contains(name) && list.contains(&id), "{after}: {name}");
            }
        }
        let stopped = story.world.save();
        for (next, text) in [
            (&names[..], "VALUE=new\n"),
            // The original has changed again, or nobody names the files any more.
            (&names, "VALUE=newest\n"),
            (&[], "VALUE=new\n"),
        ] {
            story.rewind(&stopped).await;
            original(&story, FILE, text);

            let given = give(&story, next).await.expect("give");

            assert_eq!(is_other(&given), vec![false; next.len()], "{after}");
            assert_eq!(given.left, [""; 0].map(PathBuf::from), "{after}");
            let texts = [FILE, "more.log", "old.log"].map(|name| story.read(name));
            let expected = if next.is_empty() {
                [None; 3]
            } else {
                [Some(text), Some("more\n"), None]
            };
            assert_eq!(
                texts,
                expected.map(|text| text.map(String::from)),
                "{after}"
            );
            assert_eq!(ours(&story), ["cruisectl-given.json"], "{after}");
        }
        if !was_stopped {
            assert!(after > LEAST, "{after}");
            return;
        }
    }
    panic!("it never came to an end");
}

#[tokio::test]
async fn a_crash_while_files_are_given_leaves_no_unknown_copy() {
    give_with_stops(FEW).await;
}

#[tokio::test]
#[ignore = "takes long, see `just crashes`"]
async fn no_crash_while_files_are_given_leaves_an_unknown_copy() {
    give_with_stops(ALL).await;
}

/// Somebody else writes the file while it is replaced, or deleted without `names`.
async fn give_with_writes(names: &[&str], each: usize) {
    let mut story = story().await;
    give(&story, &[FILE]).await.expect("give");
    original(&story, FILE, "VALUE=new\n");
    let saved = story.world.save();
    for after in (0..MOST).step_by(each) {
        story.rewind(&saved).await;
        let file = story.path(FILE);
        let reached = Rc::new(Cell::new(0));
        let count = Rc::clone(&reached);
        let write = move || {
            if count.get() == after {
                fs::create_dir_all(file.parent().expect("a folder")).expect("folder");
                fs::write(&file, "mine\n").expect("write");
            }
            count.set(count.get() + 1);
        };

        watch(write, give(&story, names)).await.expect("give");

        if reached.get() <= after {
            assert!(after > LEAST, "{after}");
            return;
        }
        assert_eq!(story.read(FILE).as_deref(), Some("mine\n"), "{after}");
    }
    panic!("it never came to an end");
}

#[tokio::test]
async fn a_change_in_the_last_moment_stays() {
    give_with_writes(&[FILE], FEW).await;
    give_with_writes(&[], FEW).await;
}

#[tokio::test]
#[ignore = "takes long, see `just crashes`"]
async fn no_change_in_the_last_moment_gets_lost() {
    give_with_writes(&[FILE], ALL).await;
    give_with_writes(&[], ALL).await;
}
