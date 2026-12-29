//! What opens over the whole window to be read: why a run failed, a log, a proof, saved work and
//! a merge that waits. The keys work there as on every other page.

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, MouseEventKind};
use cruisectl::domain::half_merge::MergeStage;
use cruisectl::domain::{Content, Subject};
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use cruisectl::ui::keymap::KeyMap;

use super::detail_support::*;
use super::failing::{FAILED, RUNNING, log_with, numbered, why};
use super::lists::{assert_shows, cursor_row};
use super::support::*;
use super::{half_merge, proofs, put_aside_page};

const SPACE: KeyCode = KeyCode::Char(' ');

/// A page, and a text that only this one has.
type OnTop = (&'static str, fn() -> Ui);

const FAILURE: OnTop = ("Why it failed", || why(FAILED));
const LOG: OnTop = ("Log of Run tests", || log_with(FAILED, |_| {}));
const PROOF: OnTop = ("fn refunds_a_part() {", proofs::opened);
const SAVED: OnTop = ("To get a file back", put_aside_page::opened_full);
const MERGE: OnTop = ("Undo puts all files back", || {
    half_merge::page(MergeStage::InConflict)
});

/// Each of them in a small window.
fn all() -> impl Iterator<Item = (&'static str, Ui)> {
    [FAILURE, LOG, PROOF, SAVED, MERGE]
        .into_iter()
        .map(|(text, open)| {
            let mut ui = open();
            ui.size = (80, 40);
            assert!(ui.shows(text), "{text}\n{}", ui.text());
            (text, ui)
        })
}

fn long_log() -> Ui {
    log_with(FAILED, |log| {
        log.lines = numbered(300);
        log.lines[149].text = "a needle".into();
        log.lines[199].text = "another needle".into();
    })
}

fn has_menu(ui: &Ui) -> bool {
    ui.lines().iter().any(|line| line.starts_with("━ Menu"))
}

/// The row of the menu with this text.
fn entry(ui: &Ui, text: &str) -> String {
    let lines = ui.lines();
    let row = lines
        .iter()
        .find(|line| line.trim_start_matches([' ', '❯']).starts_with(text));
    row.unwrap_or_else(|| panic!("no {text:?} in\n{}", ui.text()))
        .clone()
}

#[test]
fn a_command_can_be_typed_on_each_of_them() {
    for (text, mut ui) in all() {
        ui.keys(":");
        assert!(ui.bottom().trim().starts_with(':'), "{text}\n{}", ui.text());
        ui.key(ESC);
        assert!(ui.shows(text), "{text}\n{}", ui.text());

        ui.command(":board");
        assert!(!ui.shows(text), "{text}\n{}", ui.text());
        assert!(ui.lines()[0].contains("[Board"), "{text}\n{}", ui.text());
    }
}

#[test]
fn the_menu_opens_on_each_of_them() {
    for (text, mut ui) in all() {
        ui.key(SPACE);
        assert!(has_menu(&ui), "{text}\n{}", ui.text());
        ui.key(ESC);
        assert!(!has_menu(&ui) && ui.shows(text), "{text}\n{}", ui.text());
    }
}

#[test]
fn the_keys_show_over_each_of_them() {
    for (text, mut ui) in all() {
        ui.keys("?");
        assert!(
            ui.shows("Show all keys") || ui.shows("Go to the top"),
            "{text}\n{}",
            ui.text()
        );
        assert!(!ui.shows(text), "{text}\n{}", ui.text());
        ui.key(ESC);
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
}

/// `Esc` leads back to what the page was opened from.
#[test]
fn a_letter_after_g_leads_to_another_screen_and_esc_back() {
    for (text, mut ui) in all() {
        ui.keys("gb");
        assert!(ui.lines()[0].contains("[Board"), "{text}\n{}", ui.text());
        ui.key(ESC);
        assert!(!ui.shows(text), "{text}\n{}", ui.text());
        assert!(!ui.lines()[0].contains("[Board"), "{text}\n{}", ui.text());
        // The keys are for that again.
        ui.keys(":");
        assert!(ui.bottom().trim().starts_with(':'), "{text}");
    }
}

#[test]
fn the_last_line_has_the_keys_of_each_of_them() {
    for (text, ui) in all() {
        for hint in ["/ Search", "Space Menu", "? Keys"] {
            assert!(ui.hints().contains(hint), "{text}: {hint}\n{}", ui.text());
        }
        let back = if text == LOG.0 {
            "Esc Back"
        } else {
            "Esc Close"
        };
        assert!(ui.hints().contains(back), "{text}\n{}", ui.text());
        // They stand there only once.
        assert_eq!(ui.text().matches("/ Search").count(), 1, "{}", ui.text());
    }
    let (_, merge) = MERGE;
    assert_shows(&merge(), &["u Undo", "a Sorted out"]);
    assert!(why(FAILED).hints().contains("Enter Whole log"));
}

#[test]
fn keys_of_the_user_work_there_too() {
    let own = [
        ("move_down", "z"),
        ("bottom", "Z"),
        ("filter", "f"),
        ("back", "q"),
    ];
    let own: BTreeMap<_, _> = own
        .map(|(name, key)| (name.to_owned(), vec![key.to_owned()]))
        .into();
    let keymap = KeyMap::with(&own).expect("valid keys");
    let mut ui = list_with(keymap, snapshot(), &[FAILED]);
    ui.size = (80, 40);
    ui.key(ENTER);
    ui.key(ENTER);
    ui.read();
    ui.key(ENTER);
    ui.read_changed(|content| {
        if let Content::Log(log) = content {
            log.lines = numbered(300);
        }
    });

    ui.keys("ggz");
    assert!(cursor(&ui).contains("log line 2"), "{}", ui.text());
    ui.keys("Z");
    assert!(cursor(&ui).contains("log line 300"), "{}", ui.text());
    ui.keys("fline 77");
    ui.key(ENTER);
    assert!(cursor(&ui).contains("log line 77"), "{}", ui.text());
    assert!(ui.hints().contains("q End search"), "{}", ui.text());
    ui.keys("qq");
    assert_shows(&ui, &["Why it failed"]);
}

#[test]
fn a_number_before_a_key_counts() {
    let mut ui = long_log();
    ui.keys("gg");
    ui.keys("7j");
    assert!(cursor(&ui).contains("log line 8"), "{}", ui.text());
    ui.keys("120G");
    assert!(cursor(&ui).contains("log line 120"), "{}", ui.text());
    ui.keys("20k");
    assert!(cursor(&ui).contains("log line 100"), "{}", ui.text());
}

/// It would be about the story behind, which nobody sees.
#[test]
fn a_key_for_what_is_behind_says_what_to_do_first() {
    for (text, mut ui) in all() {
        for key in ["x", "c", "s", "e", "m"] {
            assert_eq!(ui.keys(key), [], "{text}: {key}");
            let says = format!("Close this page first, then press {key}.");
            assert!(ui.shows(&says), "{text}: {says}\n{}", ui.text());
            assert!(ui.shows(text), "{text}: {key}\n{}", ui.text());
        }
    }
    let mut running = why(RUNNING);
    for key in ["x", "r"] {
        assert_eq!(running.keys(key), []);
        assert!(running.shows("Close this page first"), "{}", running.text());
    }
}

#[test]
fn the_menu_says_the_same() {
    let mut ui = why(FAILED);
    ui.size = (100, 250);
    ui.key(SPACE);

    let comment = entry(&ui, "Comment on the story");
    assert!(comment.contains("close this page first"), "{comment}");
    let next = entry(&ui, "Next match");
    assert!(next.contains("search for something first"), "{next}");
    let possible = [
        "Whole log",
        "Open the board",
        "Write a new story",
        "Go to the top",
    ];
    for row in possible.map(|text| entry(&ui, text)) {
        assert!(!row.contains("first") && !row.contains("not for"), "{row}");
    }

    // It does what its key does.
    ui.keys("whole log");
    ui.key(ENTER);
    ui.read();
    assert_shows(&ui, &["Log of Run tests"]);
}

#[test]
fn the_menu_ends_a_merge_as_its_key_does() {
    let (_, open) = MERGE;
    let mut ui = open();
    ui.key(SPACE);
    ui.keys("sorted out");
    let effects = ui.key(ENTER);
    assert!(
        matches!(&effects[..], [Effect::Send(ToEngine::EndMerge { .. })]),
        "{effects:?}\n{}",
        ui.text()
    );
    assert_shows(&ui, &[MERGE.0]);
}

/// A search is typed where every search is.
#[test]
fn a_search_is_typed_in_the_line_for_it() {
    let mut ui = long_log();
    ui.keys("gg/needle");
    assert!(ui.bottom().trim().starts_with("/needle"), "{}", ui.text());
    assert!(cursor(&ui).contains("a needle"), "{}", ui.text());
    ui.key(ENTER);
    ui.keys("n");
    assert!(cursor(&ui).contains("another needle"), "{}", ui.text());

    // The arrows bring back what was typed before.
    ui.key(ESC);
    ui.keys("/");
    ui.key(KeyCode::Up);
    assert!(ui.bottom().trim().starts_with("/needle"), "{}", ui.text());
}

#[test]
fn a_question_comes_over_the_page() {
    let (_, open) = MERGE;
    let mut merge = open();
    merge.keys("u");
    assert_shows(&merge, &["Undo the merge in", FOLDER_ROW]);
    merge.keys("n");
    assert_shows(&merge, &[MERGE.0, "u Undo"]);
}

/// A row of the page about the merge.
const FOLDER_ROW: &str = "/home/alex/work/feat-PAY-155";

#[test]
fn the_wheel_and_clicks_work_on_it() {
    let mut ui = long_log();
    ui.keys("gg");
    let place = ui.place_of("log line 3");
    ui.mouse(MouseEventKind::ScrollDown, place);
    assert!(!cursor(&ui).contains("log line 1 "), "{}", ui.text());

    ui.click("log line 9");
    assert!(cursor(&ui).contains("log line 9"), "{}", ui.text());
    ui.click("Esc Back");
    assert_shows(&ui, &["Why it failed"]);
    ui.double_click("running 48 tests");
    assert_shows(&ui, &["Log of Run tests"]);
}

/// No key is silent.
#[test]
fn a_key_with_no_use_there_says_why() {
    let (_, open) = PROOF;
    let mut ui = open();
    let says = [
        ("h", "This page only goes up and down."),
        ("l", "This page only goes up and down."),
        ("n", "Search for something first."),
        ("N", "Search for something first."),
    ];
    for (key, text) in says {
        ui.keys(key);
        assert!(ui.shows(text), "{key}: {text}\n{}", ui.text());
    }
    ui.key(ENTER);
    assert_shows(&ui, &["There is nothing to open here.", PROOF.0]);
}

/// The names of the screens stand above the page of a list.
#[test]
fn a_click_on_another_screen_leaves_it() {
    let (text, open) = SAVED;
    let mut ui = open();
    ui.click("Board");
    assert!(!ui.shows(text), "{}", ui.text());
    assert!(ui.lines()[0].contains("[Board"), "{}", ui.text());
}

#[test]
fn a_right_click_offers_what_works_there() {
    let mut ui = why(FAILED);
    ui.right_click("running 48 tests");
    assert_shows(&ui, &["Whole log (Enter)"]);
    assert!(!ui.shows("Comment"), "{}", ui.text());
    ui.click("Whole log (Enter)");
    ui.read();
    assert_shows(&ui, &["Log of Run tests"]);
}

/// Who reads doesn't lose the page because the story behind it is done.
#[test]
fn it_stays_if_what_is_behind_goes_away() {
    let mut ui = why(FAILED);
    let gone = with(|s| {
        s.runs.clear();
        s.prs.clear();
        s.stories.clear();
    });
    ui.app.on_message(ToUi::Snapshot(Box::new(gone)));
    assert_shows(&ui, &["Why it failed"]);
    ui.keys("G");
    assert_shows(&ui, &["Why it failed"]);
    ui.key(ESC);
    assert!(!ui.shows("Why it failed"), "{}", ui.text());
}

/// Nobody else is asked for something while the page is read.
#[test]
fn only_the_page_is_read_again() {
    let mut ui = why(RUNNING);
    for seconds in [21, 42, 63] {
        let at = now() + jiff::SignedDuration::from_secs(seconds);
        let (ask, about) = ui.looks_for(at).expect("a question");
        assert!(matches!(about, Subject::Failure { .. }), "{about:?}");
        let answer = look_in_demo(&about).map(Box::new);
        let answer = answer.map_err(|error| error.to_string());
        let at = about;
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
}

#[test]
fn what_could_not_be_read_can_be_read_again() {
    let mut ui = detail(snapshot(), FAILED);
    ui.key(ENTER);
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let answer = Err("GitHub didn't answer.".into());
    ui.app.on_message(ToUi::Look { ask, at, answer });

    assert_shows(&ui, &["GitHub didn't answer."]);
    assert!(ui.hints().contains("R Reload"), "{}", ui.hints());
    let effects = ui.keys("R");
    assert!(
        effects.contains(&Effect::Send(ToEngine::Sync)),
        "{effects:?}"
    );
    ui.read();
    assert_shows(&ui, &["Why it failed"]);
    assert!(!ui.hints().contains("R Reload"), "{}", ui.hints());
}

/// Its keys and those of the list behind it are not mixed.
#[test]
fn closing_it_brings_back_the_keys_from_before() {
    let (_, open) = SAVED;
    let mut ui = open();
    ui.key(ESC);
    assert!(!cursor_row(&ui).is_empty(), "{}", ui.text());
    assert!(ui.hints().contains("Enter Open"), "{}", ui.hints());
    assert!(!ui.hints().contains("Esc Close"), "{}", ui.hints());
}

#[test]
fn without_an_engine_it_can_still_be_read() {
    for (text, mut ui) in all() {
        ui.app.on_disconnect();
        ui.buffer();
        assert!(ui.shows(text), "{text}\n{}", ui.text());
        ui.keys("G/e");
        ui.key(ENTER);
        ui.key(ESC);
        ui.key(ESC);
        assert!(!ui.shows(text), "{text}\n{}", ui.text());
    }
}
