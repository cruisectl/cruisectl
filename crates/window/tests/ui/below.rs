//! Questions and menus lie below the content, over the whole width.

use crossterm::event::{KeyCode, MouseEventKind};
use cruisectl::protocol::ActionOutcome;
use cruisectl::ui::app::Effect;
use insta::assert_snapshot;
use std::time::Duration;

use super::choosing::{TWO, field, moved, needs, ways};
use super::support::*;
use super::{lists, new_story_support};

const DOWN: KeyCode = KeyCode::Down;
const UP: KeyCode = KeyCode::Up;

fn asking() -> Ui {
    let mut ui = two_on_their_way();
    ui.app.on_message(asks(1));
    ui
}

fn long(id: u64, rows: usize) -> Ui {
    let mut ui = two_on_their_way();
    let text: String = (1..=rows).map(|row| format!("Row {row}.\n")).collect();
    let asks = ActionOutcome::NeedsConfirmation(text);
    ui.app.on_message(outcome(id, asks));
    ui
}

/// The question about the move of the first story.
fn yes() -> [Effect; 1] {
    [act(1, move_story("PAY-129"), true)]
}

fn row_of(ui: &Ui, text: &str) -> u16 {
    ui.place_of(text).1
}

#[test]
fn a_question_leaves_the_row_that_it_is_about_in_view() {
    for size in [(80, 24), (160, 45)] {
        let mut ui = lists::open(":backlog", snapshot());
        ui.size = size;
        for _ in 0..30 {
            ui.keys("j");
        }
        let story = lists::cursor_row(&ui).replace('❯', " ");
        ui.keys("b");
        ui.app.on_message(asks(1));

        let title = usize::from(row_of(&ui, "━ Please confirm ━"));
        let lines = ui.lines();
        let shown = lines[..title]
            .iter()
            .any(|line| line.trim() == story.trim());
        assert!(shown, "{story}\n{}", ui.text());
        let columns = lines[title].chars().filter(|c| *c == '━').count();
        assert_eq!(columns + " Please confirm ".len(), usize::from(size.0));
        // The last row but one is for messages.
        let keys = row_of(&ui, "Enter Choose");
        assert_eq!(keys, size.1 - 3, "{}", ui.text());
    }
}

#[test]
fn the_cursor_stands_on_the_answer_that_changes_nothing() {
    let mut ui = asking();
    assert!(ui.shows("❯ Not now"), "{}", ui.text());
    assert_snapshot!("below_question_80x24", ui.text());
    assert_eq!(ui.key(ENTER), []);
    assert!(!ui.shows("Question 1?"), "{}", ui.text());
}

#[test]
fn the_arrows_choose_an_answer_and_enter_gives_it() {
    for (down, up) in [(DOWN, UP), (KeyCode::Char('j'), KeyCode::Char('k'))] {
        let mut ui = asking();
        ui.key(down);
        assert!(ui.shows("❯ Move the story"), "{}", ui.text());
        // There is nothing behind the last one.
        ui.key(down);
        assert!(ui.shows("❯ Move the story"), "{}", ui.text());
        ui.key(up);
        assert!(ui.shows("❯ Not now"), "{}", ui.text());
        ui.key(down);
        assert_eq!(ui.key(ENTER), yes());
    }

    // An undo can also be skipped.
    let mut ui = two_on_their_way();
    ui.app.on_message(asks(2));
    for _ in 0..2 {
        ui.key(DOWN);
    }
    assert!(ui.shows("❯ Skip"), "{}", ui.text());
    assert_eq!(ui.key(ENTER).len(), 1);
}

/// Whoever still moves in the list behind it means nothing here.
#[test]
fn keys_for_the_list_behind_a_new_question_give_no_yes() {
    for down in [DOWN, KeyCode::Char('j')] {
        let mut ui = asking();
        for at in [50, 200, 350] {
            ui.key_after(at, down);
            assert!(ui.shows("❯ Not now"), "{}", ui.text());
            assert!(ui.shows("! That key came too soon."), "{}", ui.text());
        }
        // Each of them starts the wait again.
        assert_eq!(ui.key_after(500, ENTER), []);
        assert!(ui.shows("Press Enter again."), "{}", ui.text());
        assert_eq!(ui.key_after(899, ENTER), []);
        ui.key_after(1299, down);
        assert_eq!(ui.key_after(1300, ENTER), yes());
    }
}

#[test]
fn a_held_enter_does_not_close_a_question_that_nobody_has_read() {
    let mut ui = asking();
    for at in (0..=3000).step_by(30) {
        ui.key_after(at, ENTER);
    }
    assert!(ui.shows("Question 1?"), "{}", ui.text());
    ui.key_after(3400, ENTER);
    assert!(!ui.shows("Question 1?"), "{}", ui.text());
}

/// Its answers stand below each other, and a message pushes them up.
#[test]
fn a_click_waits_when_the_answers_have_just_moved() {
    for words in [1, 20, 30] {
        let mut ui = asking();
        let no = ui.place_of("❯ Not now");
        let first = ui.place_of("Move the story");
        ui.app.on_message(failed(2, &"word ".repeat(words)));
        ui.buffer_at(now() + Duration::from_millis(1950));
        let has_moved = ui.place_of("Move the story") != first;
        assert_eq!(ui.blind_mouse(LEFT, no, 2000), []);
        assert_eq!(ui.shows("Question 1?"), has_moved, "{}", ui.text());
        if has_moved {
            assert!(ui.shows("! That click came too soon."), "{}", ui.text());
            let place = ui.place_of("Move the story");
            assert_eq!(ui.blind_mouse(LEFT, place, 2400), yes());
        }
    }
}

#[test]
fn only_the_word_and_the_key_of_an_answer_can_be_clicked() {
    let mut ui = asking();
    ui.size = (160, 45);
    let (x, y) = ui.place_of("Move the story");
    for column in [x + 14, 40, 87, 90, 150] {
        assert_eq!(ui.mouse(LEFT, (column, y)), [], "{column}");
    }
    let key = ui.lines()[usize::from(y)].rfind('y').expect("its key");
    let key = u16::try_from(key).expect("a column");
    assert_eq!(ui.mouse(LEFT, (key, y)), yes());

    let mut ui = asking();
    let (x, y) = ui.place_of("Move the story");
    assert_eq!(ui.mouse(LEFT, (x + 2, y)), yes());
}

/// Otherwise a click on the one gives the other.
#[test]
fn no_answer_takes_the_place_of_another_once_all_was_read() {
    let mut ui = long(2, 40);
    let place = |ui: &Ui, text: &str| ui.place_of(text);
    let before = [place(&ui, "Not now"), place(&ui, "Skip")];
    for _ in 0..40 {
        ui.blind_mouse(MouseEventKind::ScrollDown, before[0], 1000);
        ui.buffer();
    }
    assert!(ui.shows("Undo  "), "{}", ui.text());
    assert_eq!([place(&ui, "Not now"), place(&ui, "Skip")], before);
}

#[test]
fn a_question_that_comes_next_starts_at_the_harmless_answer_again() {
    let mut ui = asking();
    ui.app.on_message(asks(2));
    ui.key(DOWN);
    ui.key(ENTER);
    assert!(
        ui.shows("Question 2?") && ui.shows("❯ Not now"),
        "{}",
        ui.text()
    );
}

#[test]
fn a_screen_reader_gets_the_question_first_and_then_each_answer() {
    let mut ui = asking();
    ui.buffer();
    let place = |ui: &Ui| ui.app.chosen_place().map(|place| place.y);
    assert_eq!(place(&ui), Some(row_of(&ui, "Question 1?")));
    for (key, answer) in [(DOWN, "❯ Move the story"), (UP, "❯ Not now")] {
        ui.key(key);
        ui.buffer();
        assert_eq!(place(&ui), Some(row_of(&ui, answer)));
    }
}

#[test]
fn a_long_question_is_read_to_its_end_before_the_arrows_choose() {
    let mut ui = long(1, 40);
    assert!(!ui.shows("Move the story  "), "{}", ui.text());
    assert!(ui.shows("Down Read on"), "{}", ui.text());
    let mut at = 1000;
    // As fast as a key that is held down, and longer than there are rows.
    for _ in 0..60 {
        at += 30;
        ui.key_after(at, DOWN);
    }
    assert!(ui.shows("Row 40."), "{}", ui.text());
    assert!(ui.shows("❯ Not now"), "it went on: {}", ui.text());
    assert!(ui.shows("Press Down again."), "{}", ui.text());
    ui.key_after(at + 400, DOWN);
    assert!(ui.shows("❯ Move the story"), "{}", ui.text());

    ui.key_after(at + 500, UP);
    assert!(
        ui.shows("❯ Not now") && ui.shows("Row 40."),
        "{}",
        ui.text()
    );
    assert!(ui.shows("Up Back up"), "{}", ui.text());
    ui.key_after(at + 600, UP);
    assert!(!ui.shows("Row 40."), "{}", ui.text());
    assert_eq!(ui.key_after(at + 700, KeyCode::Char('y')), yes());
}

/// Keyboards wait longer before the first repeat than between the others.
#[test]
fn a_key_held_down_on_the_last_row_does_not_go_on_to_a_yes() {
    let mut ui = long(1, 40);
    while !ui.shows("Row 39.") {
        ui.key_after(1000, DOWN);
    }
    for at in [5000, 5600, 5630, 5660, 6050] {
        ui.key_after(at, DOWN);
        assert!(
            ui.shows("Row 40.") && ui.shows("❯ Not now"),
            "{}",
            ui.text()
        );
    }
}

#[test]
fn a_screen_reader_goes_back_to_the_text_when_that_moves() {
    let mut ui = long(1, 40);
    for at in 0..40 {
        ui.key_after(1000 + at * 30, DOWN);
    }
    let place = |ui: &Ui| {
        ui.buffer();
        ui.app.chosen_place().map(|place| place.y)
    };
    for (at, key, text) in [
        (10_000, DOWN, "❯ Move the story"),
        (11_000, UP, "❯ Not now"),
        (12_000, UP, "Row 2"),
    ] {
        ui.key_after(at, key);
        assert_eq!(place(&ui), Some(row_of(&ui, text)), "{}", ui.text());
    }
}

/// What the user types would count, although nobody saw it.
#[test]
fn a_long_message_leaves_the_field_and_the_entries_in_view() {
    let question = "Which one of these should it be? ".repeat(12);
    let entries = [
        (&[][..], "\n >"),
        (&[][..], "! Please type something."),
        (&["One", "Two"][..], "1  One"),
    ];
    for (options, entry) in entries {
        for words in [100, 160, 400] {
            let mut ui = two_on_their_way();
            let message = needs(1, vec![field(&question, options)]);
            ui.app.on_message(message);
            if entry.contains("Please") {
                ui.key(ENTER);
            }
            ui.app.on_message(failed(2, &"word ".repeat(words)));
            for text in ["word word", "Which one", entry, "Esc Cancel"] {
                assert!(ui.text().contains(text), "{words} {text}\n{}", ui.text());
            }
        }
    }
}

#[test]
fn a_question_takes_no_more_rows_than_it_needs_and_no_more_than_there_are() {
    let short = asking();
    let many = long(1, 12);
    let too_many = long(1, 40);
    let title = |ui: &Ui| row_of(ui, "━ Please confirm");
    assert!(title(&short) > 14, "{}", short.text());
    assert!(many.shows("Row 1.") && many.shows("Row 12.") && many.shows("Move the story"));
    assert_eq!(title(&too_many), 2, "{}", too_many.text());
}

#[test]
fn a_wide_window_makes_no_row_longer_than_people_like_to_read() {
    let mut ui = two_on_their_way();
    ui.size = (200, 45);
    let text = "This is a sentence with some words. ".repeat(8);
    ui.app
        .on_message(outcome(1, ActionOutcome::NeedsConfirmation(text)));
    let lines = ui.lines();
    let rows = lines.iter().filter(|line| line.contains("sentence"));
    let longest = rows.map(|line| line.trim().chars().count()).max();
    assert!(longest.is_some_and(|longest| (70..=90).contains(&longest)));
    // A key far from its answer would be hard to find.
    let yes = lines.iter().find(|line| line.contains("Move the story"));
    assert!(yes.is_some_and(|line| line.trim_end().chars().count() <= 92));
}

#[test]
fn the_ways_of_a_story_lie_below_too_and_name_the_arrows() {
    let mut ui = two_on_their_way();
    ui.app.on_message(ways(1, &TWO));
    assert!(ui.shows("━ Choose a way ━"), "{}", ui.text());
    assert!(ui.shows("Up Down Move"), "{}", ui.text());
    assert!(!ui.shows("j Down"), "{}", ui.text());
    ui.key(DOWN);
    ui.key(DOWN);
    ui.key(UP);
    assert!(ui.shows("❯ 1  Approve"), "{}", ui.text());
    assert_eq!(ui.key(ENTER), moved(Some("31"), &[]));
}

#[test]
fn the_menu_of_a_click_lies_below_what_was_clicked() {
    for size in [(80, 24), (160, 45)] {
        let mut ui = Ui::demo();
        ui.size = size;
        ui.right_click("PAY-142");
        let title = row_of(&ui, "━ PAY-142 ━");
        let story = ui.places_of("PAY-142");
        assert!(story.iter().any(|place| place.1 < title), "{}", ui.text());
        assert!(!ui.shows("┌"), "{}", ui.text());
        assert!(ui.shows("Up Down Move"), "{}", ui.text());
    }
}

/// The list is longer than the room beside it.
#[test]
fn a_long_list_leaves_in_view_what_it_is_about() {
    let mut ui = lists::open(":backlog", snapshot());
    for _ in 0..9 {
        ui.keys("j");
    }
    let story = lists::cursor_row(&ui).replace('❯', " ");
    let name = story.split_whitespace().next().expect("a name").to_owned();
    ui.right_click(&name);
    let title = usize::from(row_of(&ui, &format!("━ {name} ━")));
    let lines = ui.lines();
    assert!(ui.shows("1-15 of"), "{}", ui.text());
    let mut above = lines[..title].iter();
    assert!(
        above.any(|line| line.trim() == story.trim()),
        "{}",
        ui.text()
    );

    // The rest comes with the arrows.
    ui.keys("G");
    assert!(!ui.shows("1  "), "{}", ui.text());
    assert!(ui.below().iter().any(|line| line.starts_with(" ❯ ")));
}

#[test]
fn an_address_and_a_question_of_a_sprint_lie_below() {
    let mut ui = Ui::demo();
    ui.app.on_no_browser("https://shop.example/browse/PAY-1");
    assert!(ui.shows("━ No browser could be started ━"), "{}", ui.text());
    assert_eq!(row_of(&ui, "Esc Close"), 21);

    let mut ui = Ui::demo();
    ui.command(":sprint create");
    assert!(ui.shows("━ Create a sprint (1 of 2) ━"), "{}", ui.text());
    assert_eq!(row_of(&ui, "Esc Cancel"), 21);
}

#[test]
fn a_list_over_a_form_has_the_only_cursor() {
    let mut ui = new_story_support::form();
    ui.click("Priority");
    ui.key(ENTER);
    assert!(
        ui.shows("━ Priority ━") && ui.shows("1  High"),
        "{}",
        ui.text()
    );
    assert_eq!(ui.text().matches('❯').count(), 0, "{}", ui.text());
    ui.key(DOWN);
    assert!(ui.shows("❯ 1  High"), "{}", ui.text());
    assert_eq!(ui.text().matches('❯').count(), 1, "{}", ui.text());
}
