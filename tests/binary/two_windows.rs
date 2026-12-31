//! The same story in two windows of the demo, and what only looks like two.

use std::thread::sleep;
use std::time::Duration;
use std::{fs, io};

use cruisectl::paths::Profile;

use super::home::Home;
use super::ui::Ui;

/// The form for a change of PAY-142.
fn form(home: &Home) -> Ui {
    let mut ui = home.open_sized(&["--demo"], 160, 50);
    ui.open_story("PAY-142");
    ui.press("e");
    ui.wait_for(&["Edit PAY-142", "Ctrl+s Save"]);
    ui
}

/// Two windows that show the same change, whose words are on disk.
fn two_windows(home: &Home) -> (Ui, Ui) {
    let mut old = form(home);
    old.press(" one");
    old.wait_for(&["webhooks one"]);
    old.press("\x1b");
    old.wait_for(&["Kept, but PAY-142"]);
    old.press("e");
    old.wait_for(&["webhooks one", "Ctrl+s Save"]);
    let other = form(home);
    other.wait_for(&["webhooks one"]);
    (old, other)
}

/// All changes on the disk. One that is being written has a second file until it gets
/// the name of the old one.
fn changes(home: &Home) -> Vec<String> {
    let folder = home.paths(&Profile::demo()).data_dir.join("edits");
    let files = fs::read_dir(folder).expect("the folder");
    let text = |file: io::Result<fs::DirEntry>| {
        let path = file.expect("a file").path();
        if path.extension().is_some_and(|end| end == "partial") {
            return None;
        }
        match fs::read_to_string(path) {
            // The engine has removed it since the folder was read.
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            text => Some(text.expect("a change")),
        }
    };
    files.filter_map(text).collect()
}

/// It has old words, but nobody typed them in this window.
#[test]
fn closing_an_old_window_adds_no_second_change() {
    let home = Home::new();
    let (mut old, mut other) = two_windows(&home);
    other.press(" two");
    other.wait_for(&["webhooks one two"]);
    other.press("\x1b");
    other.wait_for(&["Kept, but PAY-142"]);

    old.press("\x1b");
    old.wait_for(&["Kept, but PAY-142"]);
    let left = changes(&home);
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(left[0].contains("webhooks one two"), "{left:?}");
    other.quit();
    old.quit();
}

#[test]
fn closing_an_old_window_brings_nothing_back() {
    let home = Home::new();
    let (mut old, mut other) = two_windows(&home);
    other.press(" two");
    other.wait_for(&["webhooks one two"]);
    other.press("\x18");
    other.wait_for(&["Throw your change away?"]);
    other.answer("y");
    other.wait_until("the change is gone", |_| changes(&home).is_empty());

    old.press("\x1b");
    // It may not have heard of that yet.
    old.wait_until("it is closed", |text| {
        text.contains("PAY-142 has no unsaved change any more.")
            || text.contains("Kept, but PAY-142")
    });
    assert_eq!(changes(&home), Vec::<String>::new());
    other.quit();
    old.quit();
}

/// The text is saved again as it was, which nobody can see from outside.
#[test]
fn a_letter_that_is_deleted_again_does_not_look_like_another_window() {
    let home = Home::new();
    let mut ui = form(&home);
    let is_saved = |words: &str| changes(&home).iter().any(|change| change.contains(words));
    ui.press(" one");
    ui.wait_until("it is saved", |_| is_saved("webhooks one"));
    ui.press("x\x7f");
    sleep(Duration::from_millis(1500));

    ui.press(" two");
    ui.wait_until("it is saved", |_| is_saved("webhooks one two"));
    let left = changes(&home);
    assert_eq!(left.len(), 1, "{left:?}");
    ui.press("\x1b");
    ui.wait_for(&["Kept, but PAY-142"]);
    assert!(!ui.shows("another window"), "{}", ui.text());
    ui.quit();
}
