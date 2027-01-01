//! Tabs that hold arrangements.

use crossterm::event::KeyCode;

use super::split_support::*;
use super::support::*;

/// Two shells in the first tab and one in the second, which is open.
fn two_tabs() -> Split {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.beside('t', "coral");
    split
}

#[test]
fn a_new_tab_has_an_arrangement_of_its_own() {
    let mut split = two_tabs();
    assert_eq!(split.titles(), ["coral"], "{}", split.ui.text());
    assert!(!split.is_open("alpha"), "nobody sees it");
    split.go_to_tab('t');
    assert_eq!(split.titles(), ["alpha", "bravo"]);
    assert!(split.is_open("alpha") && !split.is_open("coral"));
    split.go_to_tab('T');
    assert_eq!(split.titles(), ["coral"]);
}

#[test]
fn a_pane_moves_to_a_tab_of_its_own() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.window("T");
    assert_eq!(split.titles(), ["bravo"]);
    split.go_to_tab('t');
    assert_eq!(split.titles(), ["alpha"]);
}

/// They are for panes, as in Vim.
#[test]
fn next_and_previous_stay_in_the_tab() {
    let mut split = two_tabs();
    split.window("w");
    assert!(split.ui.shows("There is only one pane here."));
    assert_eq!(split.titles(), ["coral"]);
    split.window("p");
    assert_eq!(split.titles(), ["coral"]);
}

#[test]
fn what_is_open_in_another_tab_is_shown_there() {
    let mut split = two_tabs();
    split.list_beside('v');
    split.keys("/alpha");
    split.key(ENTER);
    split.window("v");
    assert!(
        split
            .ui
            .shows("This is open already, so you are there now.")
    );
    assert_eq!(split.titles(), ["alpha", "bravo"]);
    split.keys("ix");
    assert_eq!(split.typed(), text_of(&[("alpha", "x")]));
}

#[test]
fn a_click_opens_a_tab() {
    let mut split = two_tabs();
    let line = split.ui.lines().swap_remove(1);
    assert!(
        line.contains("1 bravo") || line.contains("1 shell"),
        "{line}"
    );
    let x = line.find("1 ").expect("the first tab");
    split.mouse(LEFT, (u16::try_from(x).expect("narrow"), 1));
    assert_eq!(split.titles(), ["alpha", "bravo"]);
}

#[test]
fn a_tab_closes_with_its_last_pane() {
    let mut split = two_tabs();
    split.window("q");
    assert_eq!(split.titles(), ["alpha", "bravo"]);
    split.go_to_tab('t');
    assert!(split.ui.shows("There is only one tab."));
}

/// The usual key is for the row at the top.
#[test]
fn the_tab_key_does_not_change_the_tabs_of_panes() {
    let mut split = two_tabs();
    split.key(TAB);
    assert!(split.ui.lines()[0].contains("[Log"), "{}", split.ui.text());
    split.key(KeyCode::BackTab);
    assert_eq!(split.titles(), ["coral"]);
}
