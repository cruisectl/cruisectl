//! Keys that the user gave to another action than cruisectl does.

use std::collections::BTreeMap;

use cruisectl::protocol::ToUi;
use cruisectl::ui::app::App;
use cruisectl::ui::keymap::KeyMap;

use super::support::*;

/// `u` comments, and `g` opens a shell.
fn ui() -> Ui {
    let own = [("comment", "u"), ("shell", "g")];
    let own: BTreeMap<_, _> = own
        .map(|(name, key)| (name.to_string(), vec![key.to_string()]))
        .into();
    let mut ui = Ui::with(App::new(KeyMap::with(&own).expect("valid keys")));
    ui.size = (120, 100);
    ui.app.on_message(same_version());
    ui.app.on_message(ToUi::Snapshot(Box::new(snapshot())));
    ui.command(":board");
    ui
}

/// The row that ends with this text, without its other columns.
#[track_caller]
fn row(ui: &Ui, text: &str) -> String {
    let lines = ui.lines();
    let row = lines.iter().find(|line| line.contains(text));
    let row = row.unwrap_or_else(|| panic!("no {text:?} in\n{}", ui.text()));
    row.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_help_shows_your_key_and_what_has_none_left() {
    let mut ui = ui();
    ui.command(":help");
    assert!(row(&ui, "Comment on the story").contains("u Comment on the story"));
    assert!(row(&ui, "Undo the last change").contains("no key Undo the last change"));
    assert!(row(&ui, "Go to the board").contains("no key Go to the board"));
    // It has another one.
    assert!(row(&ui, "Go to the top").contains("Home Go to the top"));
}

#[test]
fn what_has_no_key_left_is_still_in_the_menu() {
    let mut ui = ui();
    for (words, shown) in [
        ("undo", "there is nothing to undo"),
        ("open the backlog", ":backlog"),
        ("comment on", "u"),
    ] {
        ui.keys(" ");
        ui.keys(words);
        let row = row(&ui, "\u{276f}");
        assert!(row.ends_with(&format!(" {shown}")), "{row}");
        ui.key(ESC);
        ui.key(ESC);
    }
}

#[test]
fn a_key_that_you_took_runs_at_once() {
    let mut comment = ui();
    comment.keys("u");
    assert!(comment.shows("Comment on PAY-"), "{}", comment.text());
    let mut shell = ui();
    shell.keys("g");
    assert!(shell.shows("new shell"), "{}", shell.text());
}
