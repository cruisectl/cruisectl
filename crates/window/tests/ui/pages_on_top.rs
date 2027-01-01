//! What opens over the whole window to be read: why a run failed, a log, a proof, saved work and
//! a merge that waits. The keys work there as on every other page.

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, MouseEventKind};
use cruisectl::domain::half_merge::MergeStage;
use cruisectl::domain::{Content, Snapshot, Subject};
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use cruisectl::ui::keymap::KeyMap;

use super::detail_support::*;
use super::failing::{FAILED, RUNNING, log_with, numbered, why};
use super::lists::{assert_shows, cursor_row};
use super::split_support::{Split, with_shells};
use super::support::*;
use super::way_forward::alt;
use super::{half_merge, news, proofs, put_aside_page};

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

/// What lay behind a page is gone then.
fn lose_stories(ui: &mut Ui, mut now: Snapshot) {
    now.runs.clear();
    now.prs.clear();
    now.stories.clear();
    ui.app.on_message(ToUi::Snapshot(Box::new(now)));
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

#[test]
fn the_last_line_of_the_help_says_that_esc_closes_it() {
    let mut helps = all().map(|(_, mut ui)| {
        ui.keys("/a");
        ui.key(ENTER);
        ui.keys("?");
        ui.hints()
    });
    let first = helps.next().expect("a page");
    assert!(first.contains("Esc Back"), "{first}");
    assert!(helps.all(|hints| hints == first));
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

#[test]
fn pages_paragraphs_and_lines_move_as_in_a_story() {
    let mut ui = long_log();
    ui.keys("gg");
    ui.ctrl('f');
    assert!(!ui.shows("log line 1 "), "{}", ui.text());
    let turned = cursor(&ui);
    ui.keys("zz");
    assert_eq!(cursor(&ui), turned);
    let row = ui.place_of("❯").1;
    ui.ctrl('e');
    assert_eq!((cursor(&ui), ui.place_of("❯").1), (turned.clone(), row - 1));
    ui.ctrl('y');
    assert_eq!((cursor(&ui), ui.place_of("❯").1), (turned, row));
    ui.ctrl('b');
    assert!(cursor(&ui).contains("log line 1"), "{}", ui.text());

    let mut ui = half_merge::page(MergeStage::InConflict);
    ui.keys("gg}");
    let next = cursor(&ui);
    ui.keys("{");
    assert_ne!(cursor(&ui), next, "{}", ui.text());
}

#[test]
fn a_page_in_view_says_that_it_cannot_scroll() {
    for (text, mut ui) in all() {
        ui.size = (160, 120);
        for keys in ["e", "y", "zz"] {
            ui.keys("k");
            if keys == "zz" {
                ui.keys(keys);
            } else {
                ui.ctrl(keys.chars().next().expect("a key"));
            }
            assert_shows(&ui, &["Everything is in view.", text]);
        }
    }
    // The page says already that there is nothing yet.
    let mut ui = detail(snapshot(), FAILED);
    ui.key(ENTER);
    assert_shows(&ui, &["Loading"]);
    ui.ctrl('e');
    assert!(!ui.shows("Everything is in view."), "{}", ui.text());
}

/// As in Vim: the page goes and not what is behind it, and never the program.
#[test]
fn each_way_out_closes_the_page_alone() {
    type Out<'a> = &'a dyn Fn(&mut Ui) -> Vec<Effect>;
    let ways: [(&str, Out<'_>); 5] = [
        ("q", &|ui| ui.keys("q")),
        (":q", &|ui| ui.command(":q")),
        (":close", &|ui| ui.command(":close")),
        ("Ctrl+o", &|ui| ui.ctrl('o')),
        ("Alt+Left", &|ui| alt(ui, KeyCode::Left)),
    ];
    for (name, out) in ways {
        for (text, mut ui) in all() {
            let closed = ui_after_esc(text);
            assert_eq!(out(&mut ui), [], "{name}: {text}");
            assert_eq!(ui.text(), closed.text(), "{name}: {text}");
        }
    }
}

/// This page after `Esc`, which leads from a log to why the run failed.
fn ui_after_esc(text: &str) -> Ui {
    let (_, mut ui) = all().find(|(at, _)| *at == text).expect("a page");
    ui.key(ESC);
    ui
}

#[test]
fn ctrl_o_goes_on_from_the_page_to_what_was_before() {
    let mut ui = why(FAILED);
    ui.ctrl('o');
    assert!(ui.shows("[6 Checks]"), "{}", ui.text());
    ui.ctrl('o');
    assert!(!ui.shows("[6 Checks]"), "{}", ui.text());
}

/// Else something would open behind the page, where nobody sees it.
#[test]
fn a_page_ends_the_way_forward() {
    let mut ui = detail(snapshot(), FAILED);
    ui.keys("gb");
    ui.ctrl('o');
    ui.key(ENTER);
    ui.read();
    assert_shows(&ui, &["Why it failed"]);
    let before = ui.lines();
    alt(&mut ui, KeyCode::Right);
    assert_shows(&ui, &["There is nothing to go forward to."]);
    let after = ui.lines();
    // Above the last line, the message has one of its own.
    assert_eq!(after[..after.len() - 2], before[..before.len() - 2]);
}

#[test]
fn the_words_of_vim_move_and_search_on_it() {
    let mut ui = long_log();
    ui.command(":42");
    assert!(cursor(&ui).contains("log line 42"), "{}", ui.text());
    ui.command(":+3");
    assert!(cursor(&ui).contains("log line 45"), "{}", ui.text());
    ui.command(":$");
    assert!(cursor(&ui).contains("log line 300"), "{}", ui.text());
    ui.keys("/needle");
    ui.key(ENTER);
    assert!(ui.hints().contains("n Next"), "{}", ui.hints());
    ui.command(":noh");
    assert!(!ui.hints().contains("n Next"), "{}", ui.hints());
    assert_shows(&ui, &["Log of Run tests"]);
}

/// The row of names that these go along is out of sight.
#[test]
fn tabs_and_panes_wait_until_it_is_closed() {
    for (text, mut ui) in all() {
        let closed = ui_after_esc(text).text();
        for keys in ["gt", "gT", "2gt"] {
            ui.keys(keys);
            assert_shows(&ui, &["Close this page first", text]);
        }
        for code in [KeyCode::Tab, KeyCode::BackTab] {
            ui.key(code);
            assert_shows(&ui, &["Close this page first", text]);
        }
        ui.size = (160, 40);
        ui.keys("g");
        assert!(ui.hints().contains("Top"), "{text}\n{}", ui.hints());
        assert!(!ui.hints().contains("Tabs"), "{text}\n{}", ui.hints());
        ui.key(ESC);
        ui.size = (80, 40);
        for command in [":split", ":vs"] {
            ui.command(command);
            assert_shows(&ui, &["Close this page first", text]);
        }
        ui.key(ESC);
        assert_eq!(ui.text(), closed, "{text}");
    }
}

/// As from the help over a list.
#[test]
fn tab_leads_from_the_help_over_it_to_another_screen() {
    for (text, mut ui) in all() {
        ui.keys("?");
        ui.key(KeyCode::Tab);
        assert!(!ui.shows(text), "{text}\n{}", ui.text());
        assert!(!ui.shows("Close this page first"), "{text}\n{}", ui.text());
        assert!(ui.lines()[0].contains('['), "{text}\n{}", ui.text());
    }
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
        "A page down",
        "Scroll up a line",
        "Next group or paragraph",
        "Cursor to the middle",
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
    lose_stories(&mut ui, snapshot());
    assert_shows(&ui, &["Why it failed"]);
    ui.keys("G");
    assert_shows(&ui, &["Why it failed"]);
    ui.key(ESC);
    assert!(!ui.shows("Why it failed"), "{}", ui.text());
}

/// Also if nothing else is there to go back to.
#[test]
fn the_menu_knows_that_ctrl_o_closes_it() {
    let mut ui = why(FAILED);
    lose_stories(&mut ui, snapshot());
    ui.size = (100, 250);
    ui.key(SPACE);
    let back = entry(&ui, "Back to where you were");
    assert!(!back.contains("nothing to go back to"), "{back}");
    ui.key(ESC);
    ui.ctrl('o');
    assert!(!ui.shows("Why it failed"), "{}", ui.text());

    ui.key(SPACE);
    let back = entry(&ui, "Back to where you were");
    assert!(back.contains("nothing to go back to"), "{back}");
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

/// Its keys and those of the list behind it aren't mixed.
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

/// What stood there before is out of sight.
#[test]
fn a_click_beside_the_text_does_nothing() {
    for (text, mut ui) in all() {
        let before = ui.text();
        // The last line but one is for messages.
        let lines = &ui.lines()[..38];
        let last = lines.iter().rposition(|line| !line.trim().is_empty());
        let below = last.expect("some text") + 1;
        for y in [1].into_iter().chain(below..38) {
            for x in [2, 40, 78] {
                let place = (x, u16::try_from(y).expect("a small window"));
                assert_eq!(ui.mouse(LEFT, place), [], "{text}: {x}, {y}");
                assert_eq!(ui.text(), before, "{text}: {x}, {y}");
            }
        }
    }
}

/// The page has changed since the user last saw it, so the click was for something else.
#[test]
fn a_click_on_what_is_gone_does_nothing() {
    let mut ui = why(FAILED);
    let whole_log = ui.place_of("Enter Whole log");
    ui.keys("G");
    ui.buffer();
    ui.blind_key(KeyCode::Char('k'));
    ui.blind_mouse(LEFT, whole_log, 1000);
    assert_shows(&ui, &["Why it failed"]);

    // The same key leads elsewhere now.
    let mut ui = detail(snapshot(), FAILED);
    ui.size = (80, 40);
    let back = ui.place_of("Esc Back");
    ui.blind_key(ENTER);
    ui.blind_mouse(LEFT, back, 1000);
    ui.read();
    assert_shows(&ui, &["Why it failed"]);

    let mut ui = long_log();
    ui.keys("gg");
    let row = ui.place_of("log line 6");
    ui.blind_key(ESC);
    ui.blind_mouse(LEFT, row, 1000);
    assert!(!cursor(&ui).contains("running"), "{}", ui.text());
    assert_shows(&ui, &["❯✗ unit tests"]);
}

/// The wheel was meant for the page, which has closed since the user last saw it.
#[test]
fn the_wheel_for_a_closed_page_doesnt_scroll_what_is_behind() {
    let open = || {
        let mut ui = proofs::opened();
        ui.size = (80, 24);
        ui.text();
        ui
    };
    let mut seen = open();
    seen.key(ESC);
    let mut ui = open();
    ui.blind_key(ESC);
    ui.blind_mouse(MouseEventKind::ScrollDown, (10, 6), 1000);
    assert_eq!(ui.text(), seen.text());

    ui.mouse(MouseEventKind::ScrollDown, (10, 6));
    assert_ne!(ui.text(), seen.text());
}

#[test]
fn two_clicks_open_only_what_can_be_opened() {
    let mut ui = long_log();
    ui.keys("gg");
    ui.double_click("log line 6");
    assert!(cursor(&ui).contains("log line 6"), "{}", ui.text());
    assert!(!ui.shows("nothing to open"), "{}", ui.text());
}

#[test]
fn a_right_click_offers_the_same_as_the_last_line() {
    let (_, open) = SAVED;
    let mut ui = open();
    ui.right_click("To get a file back");
    assert_shows(&ui, &["What to do", "Close (Esc)", "Search (/)"]);
    let (_, open) = PROOF;
    let mut ui = open();
    ui.right_click(PROOF.0);
    assert_shows(&ui, &["What to do", "Close (Esc)", "Search (/)"]);
    assert!(!ui.shows("pull request ("), "{}", ui.text());
}

#[test]
fn a_right_click_offers_no_check_of_a_story_behind() {
    for (text, mut ui) in all() {
        ui.right_click(text);
        assert_shows(&ui, &["What to do", "(Esc)"]);
        assert!(!ui.shows("(:ready"), "{text}\n{}", ui.text());
    }
}

/// Nothing of what is behind has a name there.
#[test]
fn the_menu_is_about_the_page() {
    for (text, mut ui) in all() {
        ui.size = (80, 250);
        ui.key(SPACE);
        assert!(ui.shows("━ Menu ━"), "{text}\n{}", ui.text());
        assert!(!entry(&ui, "Reload").contains("story"), "{text}");
        let check = entry(&ui, "Check a sprint's stories");
        assert!(check.contains("close this page first"), "{check}");
    }
}

#[test]
fn a_search_goes_on_if_what_is_behind_goes_away() {
    let mut ui = long_log();
    ui.keys("gg/nee");
    lose_stories(&mut ui, snapshot());
    ui.keys("dle");
    assert!(ui.bottom().trim().starts_with("/needle"), "{}", ui.text());
    ui.key(ENTER);
    assert_shows(&ui, &["1 of 2"]);

    ui.size = (80, 250);
    ui.key(SPACE);
    let down = entry(&ui, "Move down");
    assert!(!down.contains("not") && !down.contains("first"), "{down}");
}

#[test]
fn the_line_for_a_search_says_what_its_keys_do() {
    for (text, mut ui) in all() {
        ui.keys("/");
        assert!(
            ui.hints().contains("Enter Keep the search"),
            "{text}\n{}",
            ui.text()
        );
    }
}

/// A search that was kept doesn't say where the next one begins.
#[test]
fn a_search_begins_at_the_cursor() {
    let mut ui = long_log();
    ui.keys("gg/needle");
    ui.key(ENTER);
    ui.keys("180G/needle");
    assert!(cursor(&ui).contains("another needle"), "{}", ui.text());
    ui.key(ESC);
    assert!(cursor(&ui).contains("log line 180"), "{}", ui.text());
}

#[test]
fn it_says_that_it_reads_the_page_again() {
    let mut ui = why(FAILED);
    ui.keys("R");
    assert!(ui.shows("Reading this page again."), "{}", ui.text());
}

/// The engine answers only the last question, and that was the one of the page.
#[test]
fn what_is_behind_asks_again_once_it_shows() {
    let mut ui = detail(snapshot(), FAILED);
    let (_, behind) = ui.looks_for(now()).expect("a question");
    ui.key(ENTER);
    let (_, on_page) = ui.looks_for(now()).expect("a question");
    assert!(matches!(on_page, Subject::Failure { .. }), "{on_page:?}");
    assert_eq!(ui.looks_for(now()), None);
    ui.key(ESC);
    let (_, again) = ui.looks_for(now()).expect("a question");
    assert_eq!(again, behind);
}

/// Else it would wait for an answer that never comes.
#[test]
fn an_engine_that_comes_back_is_asked_again() {
    let mut ui = detail(snapshot(), FAILED);
    ui.key(ENTER);
    let (_, first) = ui.looks_for(now()).expect("a question");
    ui.app.on_disconnect();
    ui.buffer();
    ui.app.on_message(same_version());
    ui.app.on_message(ToUi::Snapshot(Box::new(snapshot())));
    let (_, again) = ui.looks_for(now()).expect("the same question");
    assert_eq!(again, first);
}

/// A terminal may keep something of the text from before.
#[test]
fn opening_and_closing_draw_the_window_anew() {
    let mut ui = detail(snapshot(), FAILED);
    let before = ui.app.scene();
    ui.key(ENTER);
    assert_ne!(ui.app.scene(), before);
    ui.key(ESC);
    assert_eq!(ui.app.scene(), before);
}

/// Its key would take back something that nobody sees.
#[test]
fn no_change_is_offered_to_be_undone() {
    let mut ui = why(FAILED);
    ui.app.on_message(can_undo(7, "Moved PAY-148"));
    assert!(!ui.shows("Undo"), "{}", ui.text());
    assert_eq!(ui.keys("u"), []);
    assert_shows(&ui, &["Close this page first, then press u."]);

    ui.right_click("running 48 tests");
    assert_shows(&ui, &["Whole log (Enter)"]);
    assert!(!ui.shows("PAY-148 ("), "{}", ui.text());
    assert!(!ui.shows("Undo"), "{}", ui.text());
}

#[test]
fn news_about_what_is_behind_are_told() {
    let mut ui = Ui::showing(news::failing());
    news::tell(&mut ui, news::RED_PR);
    ui.keys("gm");
    news::tell(&mut ui, news::RED_PR);
    news::is_silent(&ui);

    ui.key(ENTER);
    ui.read();
    assert_shows(&ui, &["Esc Close"]);
    news::tell(&mut ui, news::RED_PR);
    news::says(&ui, news::RED_PR);
}

#[test]
fn the_question_moves_what_the_cursor_is_on_up() {
    let (_, open) = MERGE;
    let mut ui = open();
    ui.size = (80, 30);
    ui.keys("G");
    let last = cursor(&ui);
    ui.keys("u");
    insta::assert_snapshot!("question_over_a_page_80x30", ui.text());
    assert!(ui.shows(last.trim_start_matches(['❯', ' '])), "{last}");
}

/// The last line has the keys of the page then too.
#[test]
fn without_an_engine_the_last_line_has_its_keys() {
    let mut ui = why(FAILED);
    ui.app.on_disconnect();
    for hint in ["Restart the engine", "Esc Close", "Enter Whole log"] {
        assert!(ui.hints().contains(hint), "{hint}\n{}", ui.text());
    }
}

#[test]
fn it_opens_from_a_story_beside_others_too() {
    let mut split = Split::columns((160, 45), &["alpha"]);
    split.list_beside('v');
    split.keys("/PAY-148");
    split.key(ENTER);
    split.keys("gs6");
    assert!(split.ui.shows("unit tests"), "{}", split.ui.text());
    split.ui.key(ENTER);
    split.ui.read();
    assert_shows(&split.ui, &["Why it failed", "Esc Close"]);
    split.window("l");
    assert_shows(&split.ui, &["Close this page first", "Why it failed"]);
    split.ui.command(":split");
    assert_shows(&split.ui, &["Close this page first", "Why it failed"]);
    split.keys("?");
    split.key(ESC);
    split.key(ESC);
    assert!(!split.ui.shows("Why it failed  "), "{}", split.ui.text());
    assert!(!split.ui.shows("Esc Close"), "{}", split.ui.text());
}

/// `:split` alone is about panes only where the user sees them.
#[test]
fn split_waits_also_if_the_story_over_the_panes_goes_away() {
    let mut split = Split::columns((160, 45), &["alpha"]);
    split.list_beside('v');
    split.keys("/PAY-148");
    split.key(ENTER);
    split.keys("gs6");
    split.ui.key(ENTER);
    split.ui.read();
    lose_stories(&mut split.ui, with_shells(6));
    split.ui.command(":split");
    assert_shows(&split.ui, &["Close this page first", "Why it failed"]);
    split.key(ESC);
    split.ui.command(":split");
    assert_shows(&split.ui, &["Use :sp for panes."]);
}
