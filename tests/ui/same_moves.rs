//! The moves that work the same on every page.

use crossterm::event::KeyCode;

use super::detail_support::{cursor, story, tab};
use super::lists::{cursor_row, go_to, line_of, open};
use super::support::*;
use super::terminal_support::Running;

/// The number behind `PAY-` in the row of the cursor.
#[track_caller]
fn story_at(ui: &Ui) -> u32 {
    let row = cursor_row(ui);
    let number = row.split_once("PAY-").map(|(_, rest)| rest);
    let number = number.and_then(|rest| rest.split_whitespace().next());
    let number = number.and_then(|number| number.parse().ok());
    number.unwrap_or_else(|| panic!("no story at the cursor in\n{}", ui.text()))
}

/// The backlog with the cursor on the first of many rows without a heading between them.
fn long_list() -> Ui {
    let mut ui = open(":backlog", long());
    go_to(&mut ui, "PAY-901");
    ui
}

#[test]
fn a_page_of_a_list_is_twice_as_far_as_half_a_page() {
    let mut ui = long_list();
    ui.ctrl('d');
    let half = story_at(&ui) - 901;
    ui.ctrl('u');
    ui.ctrl('f');
    let whole = story_at(&ui) - 901;
    assert!((half + 1..=2 * half).contains(&whole), "{half} {whole}");
    ui.ctrl('b');
    assert_eq!(story_at(&ui), 901);
}

#[test]
fn a_list_scrolls_by_a_line_and_the_cursor_stays_on_its_row() {
    let mut ui = long_list();
    ui.keys("jjjjjj");
    let (before, row) = (cursor_row(&ui), ui.place_of("❯").1);

    ui.ctrl('e');
    assert_eq!(cursor_row(&ui), before);
    assert_eq!(ui.place_of("❯").1, row - 1);
    ui.ctrl('y');
    assert_eq!(ui.place_of("❯").1, row);
    ui.keys("3");
    ui.ctrl('e');
    assert_eq!(ui.place_of("❯").1, row - 3, "a number repeats it");
}

#[test]
fn braces_go_from_group_to_group() {
    let mut ui = open(":backlog", snapshot());
    ui.keys("gg");
    let first = cursor_row(&ui);

    ui.keys("}");
    let second = line_of(&ui, " Sprint 43 ");
    assert_eq!(usize::from(ui.place_of("❯").1), second + 1, "{}", ui.text());
    // The same for keyboards on which braces are hard to type.
    ui.keys("gg");
    ui.ctrl_key(KeyCode::Down);
    assert_eq!(usize::from(ui.place_of("❯").1), second + 1);
    ui.keys("j");
    ui.ctrl_key(KeyCode::Up);
    assert_eq!(usize::from(ui.place_of("❯").1), second + 1);
    ui.keys("j{");
    assert_eq!(usize::from(ui.place_of("❯").1), second + 1);
    ui.keys("{");
    assert_eq!(cursor_row(&ui), first);
}

/// Whoever filters sees other rows, and other groups.
#[test]
fn braces_go_to_the_rows_that_a_filter_leaves() {
    let mut ui = open(":backlog", snapshot());
    ui.keys("}j");
    let last = cursor_row(&ui);
    let key = last.split_whitespace().nth(1).expect("a key").to_string();
    ui.keys("gg/");
    ui.keys(&key);
    ui.key(ENTER);

    ui.keys("{}");

    assert!(cursor_row(&ui).contains(&key), "{}", ui.text());
}

/// The first row of a group may be one that the filter hides.
#[test]
fn braces_go_to_the_first_row_that_is_left_of_a_group() {
    let mut ui = open(":backlog", snapshot());
    ui.keys("/lo");
    ui.key(ENTER);
    ui.keys("gg}");
    assert_eq!(story_at(&ui), 164, "{}", ui.text());
    ui.keys("}");
    assert_eq!(story_at(&ui), 161, "{}", ui.text());
}

#[test]
fn the_row_of_the_cursor_goes_to_the_middle_of_a_list() {
    let mut ui = long_list();
    ui.ctrl('f');
    let before = story_at(&ui);

    ui.keys("zz");

    assert_eq!(story_at(&ui), before);
    let row = ui.place_of("❯").1;
    assert!((11..=13).contains(&row), "{row}\n{}", ui.text());
}

/// The keys move only the view, so they have no use where all of it can be seen.
#[test]
fn where_nothing_can_scroll_the_keys_say_so() {
    let pages: [fn() -> Ui; 3] = [
        || open(":pipelines", snapshot()),
        || open(":board", snapshot()),
        || tab(snapshot(), story(142), "4"),
    ];
    for page in pages {
        let mut ui = page();
        ui.size = (160, 90);
        for keys in ["e", "y", "zz"] {
            ui.keys("k");
            assert_eq!(ui.bottom(), "", "{}", ui.text());
            if keys == "zz" {
                ui.keys(keys);
            } else {
                ui.ctrl(keys.chars().next().expect("a key"));
            }
            assert_eq!(ui.bottom(), " Everything is in view.", "{}", ui.text());
        }
    }
}

#[test]
fn the_board_goes_by_pages_and_lines_of_cards() {
    let mut ui = open(":board", long());
    ui.size = (160, 40);
    ui.keys("gg");
    let top = ui.text();
    ui.ctrl('f');
    let paged = ui.text();
    assert_ne!(paged, top);
    ui.ctrl('b');
    assert_eq!(ui.text(), top);
    ui.ctrl('d');
    assert_ne!(ui.text(), paged, "half a page is less");
}

#[test]
fn a_story_has_the_same_moves() {
    let mut ui = tab(snapshot(), story(142), "4");
    ui.size = (80, 24);
    ui.keys("gg");
    let top = ui.text();
    ui.ctrl('f');
    let paged = cursor(&ui);
    assert_ne!(ui.text(), top);
    ui.ctrl('b');
    assert_eq!(ui.text(), top);

    ui.keys("}");
    assert!(cursor(&ui).starts_with("❯▾ "), "{}", ui.text());
    let first = cursor(&ui);
    ui.keys("}");
    assert!(cursor(&ui).starts_with("❯▾ "), "{}", ui.text());
    assert_ne!(cursor(&ui), first);
    ui.keys("j{{");
    assert_eq!(cursor(&ui), first);
    assert_ne!(first, paged);
}

#[test]
fn a_terminal_at_rest_has_the_same_moves() {
    let output: String = (1..=200).map(|line| format!("line {line}\n")).collect();
    let mut shell = Running::open(&output, (80, 24));
    shell.ui.ctrl('b');
    shell.load();
    let paged = shell.ui.text();
    shell.ui.ctrl('y');
    assert_ne!(shell.ui.text(), paged);
    shell.ui.ctrl('e');
    assert_eq!(shell.ui.text(), paged);
    shell.ui.keys("{");
    assert_ne!(shell.ui.text(), paged);
}
