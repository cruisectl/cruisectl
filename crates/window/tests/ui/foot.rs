//! The last line: the keys that work now, and the age of the data.

use std::collections::BTreeMap;

use cruisectl::domain::{ChecksUnderWay, Pause, Snapshot};
use cruisectl::ui::app::App;
use cruisectl::ui::keymap::KeyMap;
use jiff::SignedDuration;

use super::signs::on_white;
use super::split_support::Split;
use super::support::*;

const SPACE: crossterm::event::KeyCode = crossterm::event::KeyCode::Char(' ');
const FIXED: &str = "Space Menu   ? Keys";
const SIZES: [(u16, u16); 2] = [(80, 24), (160, 45)];

fn synced(seconds: i64) -> Snapshot {
    Snapshot {
        synced_at: Some(now() - SignedDuration::from_secs(seconds)),
        ..snapshot()
    }
}

/// Wide enough for everything.
fn wide(data: Snapshot) -> String {
    let mut ui = Ui::showing(data);
    ui.size = SIZES[1];
    ui.hints()
}

fn with_key(key: &[&str]) -> Ui {
    let keys = key.iter().map(ToString::to_string).collect();
    let own = BTreeMap::from([("menu".to_string(), keys)]);
    let keymap = KeyMap::with(&own).expect("valid keys");
    let mut ui = Ui::with(App::new(keymap));
    ui.app.on_message(same_version());
    ui.app
        .on_message(cruisectl::protocol::ToUi::Snapshot(Box::new(snapshot())));
    ui
}

/// A screen reader reads out every change of the line.
#[test]
fn the_age_of_the_data_changes_once_a_minute() {
    for (seconds, says) in [
        (-30, "   synced just now"),
        (0, "   synced just now"),
        (59, "   synced just now"),
        (60, "   synced 1m ago"),
        (119, "   synced 1m ago"),
        (599, "   synced 9m ago"),
        (600, "   ! synced 10m ago"),
        (3 * 3600, "   ! synced 3h ago"),
        (50 * 3600, "   ! synced 2d ago"),
    ] {
        let hints = wide(synced(seconds));
        assert!(hints.ends_with(says), "{says} in {hints}");
    }
    let never = Snapshot {
        synced_at: None,
        ..snapshot()
    };
    assert!(wide(never).ends_with("   not synced yet"));
}

/// What is fine can give way to the keys, but nobody may take old data for new.
#[test]
fn old_data_says_so_even_without_room() {
    for command in [":work", ":board", ":backlog", ":pipelines", ":agents"] {
        let mut ui = Ui::showing(synced(700));
        ui.command(command);
        assert!(ui.hints().ends_with(" ! synced 11m ago"), "{}", ui.hints());
        assert!(ui.hints().contains(FIXED), "{}", ui.hints());
        // While a question or a program has the keys, too.
        ui.key(SPACE);
        assert!(ui.hints().ends_with(" ! synced 11m ago"), "{}", ui.hints());
    }
    let mut paused = synced(5);
    paused.pauses = vec![Pause {
        service: "Jira".into(),
        until: Some(now() + SignedDuration::from_mins(5)),
        is_shortened: false,
    }];
    let ui = Ui::showing(paused);
    let says = " ! paused, synced just now";
    assert!(ui.hints().ends_with(says), "{}", ui.hints());
}

#[test]
fn only_the_age_of_the_data_is_pale() {
    let mut ui = Ui::showing(synced(60));
    ui.size = SIZES[1];
    ui.app = ui.app.with_theme(on_white());
    let buffer = ui.buffer();
    let last = buffer.area.height - 1;
    let pale: String = (0..buffer.area.width)
        .filter(|x| Some(buffer[(*x, last)].fg) == on_white().dim().fg)
        .map(|x| buffer[(x, last)].symbol())
        .collect();
    assert_eq!(pale, "synced 1m ago");
}

#[test]
fn the_key_of_the_menu_is_on_every_screen() {
    for size in SIZES {
        for command in [
            ":work",
            ":board",
            ":backlog",
            ":pipelines",
            ":agents",
            ":log",
        ] {
            let mut ui = Ui::demo();
            ui.size = size;
            ui.command(command);
            assert!(ui.hints().contains(FIXED), "{command} {}", ui.hints());
            // In a story too, and in the help.
            ui.key(ENTER);
            assert!(ui.hints().contains("Space Menu"), "{}", ui.text());
            ui.keys("?");
            assert!(ui.hints().contains("Space Menu"), "{}", ui.text());
            assert!(!ui.text().contains(": Type a command   "), "{}", ui.text());
        }
    }
    // Before any data and without an engine it helps as well.
    assert!(Ui::fresh().hints().contains(FIXED));
}

#[test]
fn where_the_keys_belong_to_something_else_it_isnt_shown() {
    let mut ui = Ui::demo();
    ui.command(":board");
    for keys in ["/", ":", "?/", " "] {
        ui.keys(keys);
        if keys != "?/" {
            assert!(!ui.hints().contains("Space Menu"), "{keys} {}", ui.text());
        }
        ui.key(ESC);
        ui.key(ESC);
    }
}

#[test]
fn a_click_on_it_opens_the_menu() {
    let mut ui = Ui::demo();
    ui.click("Space Menu");
    assert!(ui.shows("━ Menu"), "{}", ui.text());
}

#[test]
fn your_own_key_for_the_menu_is_shown() {
    let ui = with_key(&["Z"]);
    assert!(ui.hints().contains("Z Menu   ? Keys"), "{}", ui.hints());

    // Without a key there is still the command.
    let mut ui = with_key(&[]);
    assert!(ui.hints().contains(":menu Menu   ? Keys"), "{}", ui.hints());
    ui.click(":menu Menu");
    assert!(ui.shows("━ Menu"), "{}", ui.text());
}

/// More of them nobody reads. All are in the menu.
#[test]
fn a_small_window_shows_six_keys_at_most() {
    for command in [
        ":work",
        ":board",
        ":backlog",
        ":pipelines",
        ":agents",
        ":log",
    ] {
        let mut ui = Ui::demo();
        ui.command(command);
        for _ in 0..2 {
            let hints = ui.hints();
            let keys = hints.split("   ").filter(|x| !x.trim().is_empty());
            let keys = keys.filter(|x| !x.contains("synced")).count();
            assert!((3..=6).contains(&keys), "{keys} in {hints}");
            assert!(!hints.contains('…'), "{hints}");
            ui.key(ENTER);
        }
    }
}

#[test]
fn the_likely_next_step_comes_first() {
    let mut ui = Ui::demo();
    let first = |ui: &Ui, says: &str| {
        let hints = ui.hints();
        assert!(hints.starts_with(&format!(" {says}   ")), "{says}: {hints}");
        assert!(hints.contains(FIXED), "{hints}");
        // The same key isn't there twice.
        let key = says.split(' ').next().expect("a key");
        assert_eq!(hints.matches(&format!(" {key} ")).count(), 1, "{hints}");
    };
    ui.command(":board");
    ui.keys("/PAY-157");
    ui.key(ENTER);
    first(&ui, "Enter See what is unclear");
}

/// With several stories selected, a step for one of them would mislead.
#[test]
fn several_stories_have_no_next_step() {
    let mut ui = Ui::demo();
    ui.command(":backlog");
    ui.keys("vjv");
    assert!(ui.shows("2 selected"), "{}", ui.text());
    let hints = ui.hints();
    assert!(hints.starts_with(" Esc Clear the selection   "), "{hints}");
}

#[test]
fn the_key_to_go_back_says_what_it_does_now() {
    let mut ui = Ui::demo();
    for command in [":board", ":backlog", ":work", ":pipelines"] {
        ui.command(command);
        ui.keys("/a");
        ui.key(ENTER);
        let hints = ui.hints();
        assert!(hints.contains("Esc Clear the filter"), "{command} {hints}");
        ui.key(ESC);
        let hints = ui.hints();
        assert!(!hints.contains("Clear the filter"), "{command} {hints}");
    }
    ui.command(":board");
    ui.key(ENTER);
    assert!(ui.hints().contains("Esc Back"), "{}", ui.hints());
    ui.keys("/a");
    ui.key(ENTER);
    assert!(
        ui.hints().contains("Esc Clear the search"),
        "{}",
        ui.hints()
    );
}

/// Whatever else could be done, the engine has to be there first.
#[test]
fn without_the_engine_its_restart_comes_first() {
    for command in [":work", ":board"] {
        let mut ui = Ui::demo();
        ui.command(command);
        ui.app.on_disconnect();
        let hints = ui.hints();
        assert!(hints.starts_with(" r Restart the engine   "), "{hints}");
        assert!(hints.contains(FIXED), "{hints}");
    }
}

/// The menu can't help there: its key would belong to what has begun.
#[test]
fn all_keys_that_can_follow_are_shown_or_a_sign_says_that_some_are_missing() {
    let following = |size| {
        let mut split = Split::columns(size, &["alpha", "bravo"]);
        split.ctrl('w');
        split.ui.hints()
    };
    for size in [(240, 60), SIZES[1]] {
        let hints = following(size);
        assert!(hints.contains("n New"), "{hints}");
        assert!(!hints.contains('…'), "{hints}");
    }
    // The room decides, not a number. They move together before one is left out.
    let hints = following((99, 30));
    let keys = hints.split("  ").filter(|x| !x.trim().is_empty()).count();
    assert!(keys > 6, "{hints}");
    for size in [(80, 24), (99, 30)] {
        let hints = following(size);
        let keys = hints.split("   synced").next().unwrap_or_default();
        assert!(keys.trim_end().ends_with(" …"), "{hints}");
    }
    // At every width, also where only the sign itself has no room.
    for width in 80..=170 {
        let hints = following((width, 30));
        let is_whole = hints.contains("n New");
        assert_ne!(is_whole, hints.contains('…'), "{width}: {hints}");
    }
}

#[test]
fn old_data_and_the_work_of_an_ai_are_both_there() {
    let data = |minutes: i64| Snapshot {
        checks: Some(ChecksUnderWay { done: 3, all: 12 }),
        ..synced(minutes * 60)
    };
    let says = "   Checking story 4 of 12   ! synced 12m ago";
    assert!(wide(data(12)).ends_with(says), "{}", wide(data(12)));
    assert!(wide(data(0)).ends_with("   Checking story 4 of 12"));

    // Without room for both, nobody may take old data for new.
    let mut ui = Ui::showing(data(12));
    ui.command(":board");
    ui.keys("/PAY-157");
    ui.key(ENTER);
    let hints = ui.hints();
    assert!(
        hints.starts_with(" Enter See what is unclear   "),
        "{hints}"
    );
    assert!(hints.contains(FIXED), "{hints}");
    assert!(hints.ends_with("   ! synced 12m ago"), "{hints}");
    assert!(!hints.contains("Checking"), "{hints}");
}

/// Else it reads as a part of the last one.
#[test]
fn the_age_of_the_data_stands_as_far_from_the_keys_as_they_do_from_each_other() {
    let mut seen = 0;
    for width in 80..130 {
        for command in [":work", ":board", ":log"] {
            let mut ui = Ui::showing(synced(5));
            ui.size.0 = width;
            ui.command(command);
            let hints = ui.hints();
            if let Some((keys, _)) = hints.split_once("synced") {
                assert!(keys.ends_with("   "), "{width}: {hints}");
                seen += 1;
            }
        }
    }
    assert!(seen > 20, "{seen}");
}
