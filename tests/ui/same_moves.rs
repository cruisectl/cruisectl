//! The moves that work the same on every page.

use crossterm::event::KeyCode;

use super::detail_support::{cursor, story, tab};
use super::lists::{cursor_row, go_to, line_of, open};
use super::report::{facts, showing};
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

/// The rows with an item, or the cards, by how they begin. The one under the cursor may be
/// cut elsewhere.
fn items(ui: &Ui) -> Vec<String> {
    let lines = ui.lines().into_iter().skip(1);
    let lines = lines.map(|line| line.replace('❯', " "));
    let items = lines.filter(|line| line.starts_with("  "));
    let items = items.map(|line| line.chars().take(24).collect::<String>());
    items.filter(|item| !item.trim().is_empty()).collect()
}

/// Turns pages until nothing changes any more. Returns all items that were in view.
fn turn_pages(ui: &mut Ui, key: char) -> Vec<String> {
    let mut seen = items(ui);
    for page in 0..60 {
        let before = ui.text();
        ui.ctrl(key);
        let is_new = items(ui).iter().any(|item| !seen.contains(item));
        seen.extend(items(ui));
        if ui.text() == before {
            return seen;
        }
        assert!(
            page > 0 || is_new,
            "the first one shows more\n{}",
            ui.text()
        );
    }
    panic!("this never ends\n{}", ui.text());
}

#[test]
fn whoever_turns_the_pages_of_a_list_sees_every_row() {
    let pages: [fn() -> Ui; 5] = [
        || open(":backlog", long()),
        || open(":backlog", snapshot()),
        || open(":work", snapshot()),
        || open(":log", snapshot()),
        || showing(facts()),
    ];
    for (number, page) in pages.into_iter().enumerate() {
        for rows in [24, 27, 33] {
            let mut ui = page();
            ui.size = (80, 200);
            let all = items(&ui);
            ui.size = (80, rows);
            ui.keys("gg");
            if ui.lines()[1..]
                .iter()
                .filter(|line| !line.is_empty())
                .count()
                >= all.len()
            {
                continue;
            }
            for key in ['f', 'b'] {
                let seen = turn_pages(&mut ui, key);
                let missed: Vec<_> = all.iter().filter(|item| !seen.contains(item)).collect();
                assert!(missed.is_empty(), "{number} {rows} {key}: {missed:#?}");
            }
        }
    }
}

#[test]
fn two_rows_of_a_page_stay_in_view() {
    let mut ui = long_list();
    ui.keys("gg");
    let first = items(&ui);
    ui.ctrl('f');
    let second = items(&ui);
    assert_eq!(second[..2], first[first.len() - 2..], "{}", ui.text());
    ui.ctrl('b');
    assert_eq!(items(&ui), first);
}

#[test]
fn a_number_repeats_pages_and_groups() {
    let mut ui = long_list();
    ui.ctrl('f');
    let one = story_at(&ui);
    ui.keys("gg2");
    ui.ctrl('f');
    let two = story_at(&ui);
    ui.keys("2");
    ui.ctrl('b');
    assert!(two > one, "{one} {two}");
    assert!(story_at(&ui) < one, "{}", ui.text());

    let mut ui = open(":backlog", snapshot());
    ui.keys("gg}}");
    let third = cursor_row(&ui);
    ui.keys("gg2}");
    assert_eq!(cursor_row(&ui), third);
    ui.keys("2{");
    let first = cursor_row(&ui);
    ui.keys("gg");
    assert_eq!(cursor_row(&ui), first);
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

/// The page says already that there is nothing.
#[test]
fn where_nothing_is_shown_the_keys_that_scroll_are_silent() {
    for (page, filter) in [(":board", "/zzzz"), (":backlog", "/zzzz"), (":queue", "")] {
        let mut ui = open(page, snapshot());
        ui.size = (160, 45);
        ui.keys(filter);
        ui.key(ENTER);
        ui.keys("k");
        let before = ui.bottom();
        for key in ['e', 'y'] {
            ui.ctrl(key);
            assert_eq!(ui.bottom(), before, "{}", ui.text());
        }
        ui.keys("zz");
        assert_eq!(ui.bottom(), before, "{}", ui.text());
    }
}

#[test]
fn whoever_turns_the_pages_of_the_board_sees_every_card() {
    let keys = |ui: &Ui| {
        let text = ui.text();
        let parts = text.split("PAY-").skip(1);
        let keys = parts.map(|part| part.chars().take_while(char::is_ascii_digit).collect());
        keys.collect::<Vec<String>>()
    };
    for rows in [24, 29, 40] {
        let mut ui = open(":board", long());
        // One column at a time.
        ui.size = (80, 400);
        let all = keys(&ui);
        ui.size = (80, rows);
        ui.keys("gg");
        for key in ['f', 'b'] {
            let mut seen = keys(&ui);
            for page in 0..60 {
                let before = ui.text();
                ui.ctrl(key);
                let is_new = keys(&ui).iter().any(|x| !seen.contains(x));
                assert!(
                    page > 0 || is_new,
                    "the first one shows more\n{}",
                    ui.text()
                );
                seen.extend(keys(&ui));
                if ui.text() == before {
                    break;
                }
            }
            let missed: Vec<_> = all.iter().filter(|x| !seen.contains(x)).collect();
            assert!(missed.is_empty(), "{rows} {key}: {missed:?}");
        }
    }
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
fn a_story_scrolls_under_the_cursor() {
    let mut ui = tab(snapshot(), story(142), "4");
    ui.size = (80, 24);
    ui.keys("ggjjjjj");
    let (top, at, row) = (ui.text(), cursor(&ui), ui.place_of("❯").1);
    ui.ctrl('e');
    assert_eq!(ui.bottom(), "", "{}", ui.text());
    assert_eq!((cursor(&ui), ui.place_of("❯").1), (at, row - 1));
    ui.ctrl('y');
    assert_eq!(ui.text(), top);
    ui.ctrl('f');
    let before = (cursor(&ui), ui.place_of("❯").1);
    ui.keys("zz");
    assert_eq!(ui.bottom(), "", "{}", ui.text());
    assert_eq!(cursor(&ui), before.0);
    assert!(ui.place_of("❯").1 > before.1, "{}", ui.text());
}

/// The view can't move there, so the user goes on seeing what the program writes.
#[test]
fn keys_that_cannot_scroll_leave_a_terminal_running() {
    let output: String = (1..=200).map(|line| format!("line {line}\n")).collect();
    for keys in ["e", "zz"] {
        let mut shell = Running::open(&output, (80, 24));
        if keys == "zz" {
            shell.ui.keys(keys);
        } else {
            shell.ui.ctrl('e');
        }
        assert_ne!(shell.ui.bottom(), "", "{}", shell.ui.text());
        shell.write("more\n");
        assert!(shell.ui.shows("more"), "{keys}: {}", shell.ui.text());
    }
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

/// The older lines come only after the key.
#[test]
fn a_number_counts_in_a_terminal_that_is_still_running() {
    let output: String = (1..=600).map(|line| format!("line {line}\n")).collect();
    let land = |keys: &[&str]| {
        let mut shell = Running::open(&output, (80, 24));
        for typed in keys {
            shell.ui.keys(typed);
            shell.ui.ctrl('b');
            shell.load();
        }
        shell.ui.text()
    };
    assert!(land(&[""]).contains("line 560"), "{}", land(&[""]));
    assert_eq!(land(&["3"]), land(&["", "", ""]));
}
