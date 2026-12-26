//! The place of what is chosen, where the terminal's hidden cursor stays. Screen
//! readers read the line with it after an arrow key.

use crossterm::event::KeyCode::{self, Down, Left, Right, Up};

use super::ai_ideas::suggested;
use super::choosing::{field, needs};
use super::detail_support::{detail, pr};
use super::failing::{FAILED, why};
use super::split_support::{LARGE, Split};
use super::support::*;
use super::terminal_support::Running;
use super::{new_story_support, starting};

/// The rest of the screen from the hidden cursor to the right.
#[track_caller]
fn read(ui: &Ui) -> String {
    let buffer = ui.buffer();
    let place = ui.app.chosen_place();
    let place = place.unwrap_or_else(|| panic!("nothing is chosen in\n{}", ui.text()));
    let row = (place.x..buffer.area.width).map(|x| buffer[(x, place.y)].symbol());
    row.collect::<String>().trim().into()
}

/// Each key with what has to be under the cursor then.
fn walk(ui: &mut Ui, steps: &[(KeyCode, &str)]) {
    for (key, expected) in steps {
        ui.key(*key);
        let read = read(ui);
        assert!(
            read.starts_with(expected),
            "{key:?}: {read:?}\n{}",
            ui.text()
        );
    }
}

#[test]
fn in_a_list_it_is_the_chosen_row_in_both_directions() {
    for size in [(80, 24), (200, 60)] {
        let mut ui = Ui::demo();
        ui.size = size;
        ui.command(":backlog");
        walk(
            &mut ui,
            &[
                (Down, "PAY-157"),
                (Down, "PAY-158"),
                (Down, "PAY-142"),
                (Up, "PAY-158"),
                (Up, "PAY-157"),
            ],
        );
    }
}

#[test]
fn in_a_list_that_scrolls_it_stays_on_the_chosen_row() {
    let mut ui = Ui::demo();
    ui.keys("G");
    walk(&mut ui, &[(Up, "PAY-133")]);
    ui.keys("gg");
    ui.command(":pipelines");
    let first = read(&ui);
    for _ in 0..4 {
        ui.key(Down);
    }
    assert_ne!(read(&ui), first);
    for _ in 0..4 {
        ui.key(Up);
    }
    assert_eq!(read(&ui), first);
}

#[test]
fn in_a_long_list_of_choices_it_scrolls_along() {
    let labels: Vec<String> = (1..=300).map(|n| format!("Version {n}.")).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let mut ui = two_on_their_way();
    ui.app
        .on_message(needs(1, vec![field("Fix version", &labels)]));
    ui.keys("G");
    assert!(read(&ui).contains("Version 300."), "{}", ui.text());
    ui.key(Up);
    assert!(read(&ui).contains("Version 299."), "{}", ui.text());

    // The next frame has other rows.
    ui.app.on_resize();
    assert_eq!(ui.app.chosen_place(), None);
}

#[test]
fn a_list_without_entries_has_no_place() {
    let mut ui = Ui::demo();
    ui.command("/nothing has this");
    ui.buffer();
    assert_eq!(ui.app.chosen_place(), None);

    // Only the names of its groups are left.
    let mut nothing = quiet_snapshot();
    nothing.stories.clear();
    nothing.prs.clear();
    nothing.runs.clear();
    let ui = Ui::showing(nothing);
    assert!(ui.shows("Nothing needs you."), "{}", ui.text());
    assert_eq!(ui.app.chosen_place(), None);
}

#[test]
fn on_the_board_it_is_the_chosen_card() {
    let mut ui = Ui::demo();
    ui.size = (160, 40);
    ui.command(":board");
    walk(
        &mut ui,
        &[
            (Down, "┃ PAY-157"),
            (Up, "┃ PAY-155"),
            (Right, "┃ PAY-142"),
            (Down, "┃ PAY-151"),
            (Up, "┃ PAY-142"),
            (Left, "┃ PAY-155"),
        ],
    );
}

#[test]
fn in_a_text_it_is_the_row_with_the_cursor() {
    let mut ui = Ui::demo();
    ui.command(":board");
    ui.key(Right);
    ui.key(ENTER);
    ui.read();
    for key in [Down, Down, Up] {
        ui.key(key);
        assert!(read(&ui).starts_with('▌'), "{key:?}\n{}", ui.text());
    }
}

#[test]
fn a_question_and_a_menu_take_it_from_the_list_behind() {
    let mut ui = Ui::showing(real_snapshot());
    ui.command(":shutdown");
    assert!(ui.shows("Please confirm"), "{}", ui.text());
    let place = ui.app.chosen_place().expect("a place");
    let title = ui.place_of("Please confirm");
    assert_eq!(place.y, title.1 + 1);

    let mut ui = Ui::demo();
    ui.right_click("PAY-142");
    ui.buffer();
    assert_eq!(ui.app.chosen_place(), None, "nothing in the menu yet");
    walk(
        &mut ui,
        &[(Down, "▌1"), (Down, "▌2"), (Down, "▌3"), (Up, "▌2")],
    );
}

#[test]
fn in_a_form_it_is_the_field_without_a_cursor_of_its_own() {
    let mut ui = new_story_support::form();
    walk(&mut ui, &[(TAB, "▌"), (TAB, "▌"), (Up, "▌")]);

    let mut ui = starting::form();
    walk(&mut ui, &[(TAB, "▌Story")]);
    // The instructions have a cursor that can be seen.
    ui.key(TAB);
    walk(&mut ui, &[(TAB, "▌It also gets this"), (TAB, "▌Repo")]);

    // A value of several rows has its name in the first one.
    let mut offer = starting::offer(starting::STORY);
    offer.repos[0].name = format!("shop/{}", "billing-".repeat(20));
    let mut ui = starting::with_form(offer);
    walk(&mut ui, &[(Up, "▌Repo")]);

    let mut ui = detail(snapshot(), pr(88));
    ui.keys("p");
    walk(&mut ui, &[(TAB, "Copilot")]);
}

#[test]
fn the_reason_of_a_failure_and_suggestions_have_one_too() {
    let mut ui = why(FAILED);
    let first = read(&ui);
    assert!(first.starts_with('▌'), "{first:?}");
    ui.key(Down);
    assert_ne!(read(&ui), first);
    ui.key(Up);
    assert_eq!(read(&ui), first);

    let mut ui = suggested();
    let steps = [
        (Down, "▌[ ] Refund in parts"),
        (Down, "▌[ ] Show the fee"),
        (Up, "▌[ ] Refund in parts"),
    ];
    walk(&mut ui, &steps);
}

#[test]
fn in_the_output_of_a_program_it_is_the_row_where_the_user_reads() {
    let mut open = Running::typing("one\ntwo\nthree\n$ ", (80, 24));
    open.leave();
    open.ui.buffer();
    // The program has a cursor of its own, which the keys don't move now.
    assert_eq!(open.ui.app.chosen_place(), None);

    open.ui.key(Up);
    open.load();
    walk(&mut open.ui, &[(Up, "two"), (Up, "one"), (Down, "two")]);
}

#[test]
fn of_several_panes_only_the_one_with_the_keys_counts() {
    let mut split = Split::columns(LARGE, &["alpha"]);
    split.window("vL");
    assert!(split.ui.app.chosen_place().is_some(), "a list");
    split.window("h");
    split.ui.buffer();
    assert_eq!(split.ui.app.chosen_place(), None, "{}", split.ui.text());
}
