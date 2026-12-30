//! Keys that the user gave to another action than cruisectl does.

use std::collections::BTreeMap;

use cruisectl::domain::work::Hold;
use cruisectl::domain::{BoardKind, Snapshot};
use cruisectl::protocol::ToUi;
use cruisectl::ui::app::{App, Effect};
use cruisectl::ui::keymap::KeyMap;

use super::kanban::kanban;
use super::support::*;
use super::terminal_support::{ID, with_shell};
use super::works_support::one;

fn showing(own: &[(&str, &str)], snapshot: Snapshot) -> Ui {
    let own = own.iter();
    let own: BTreeMap<_, _> = own
        .map(|(name, key)| (name.to_string(), vec![key.to_string()]))
        .collect();
    let mut ui = Ui::with(App::new(KeyMap::with(&own).expect("valid keys")));
    ui.size = (120, 100);
    ui.app.on_message(same_version());
    ui.app.on_message(ToUi::Snapshot(Box::new(snapshot)));
    ui
}

/// `u` comments, and `g` opens a shell.
fn ui() -> Ui {
    let mut ui = showing(&[("comment", "u"), ("shell", "g")], snapshot());
    ui.command(":board");
    ui
}

/// The part of the last line in quotes, which has to be a row of the menu.
#[track_caller]
fn named_in_menu(ui: &mut Ui) -> String {
    let bottom = ui.bottom();
    let name = bottom.split('"').nth(1);
    let name = name
        .unwrap_or_else(|| panic!("no name in {bottom}"))
        .to_string();
    ui.keys(" ");
    ui.keys(&name);
    let row = row(ui, "\u{276f}");
    assert!(row.contains(&name), "{name}: {row}");
    ui.key(ESC);
    name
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

#[test]
fn a_message_names_the_menu_for_what_has_no_key_left() {
    let paused = one(|work| work.hold = Some(Hold::Paused));
    let mut ui = showing(&[("comment", "a")], paused);
    ui.command(":queue");
    ui.keys("P");
    let name = named_in_menu(&mut ui);
    ui.keys("P");
    let text = format!("It is paused already. \"{name}\" in the menu lets it go on.");
    assert_eq!(ui.bottom().trim(), text);

    let mut ui = showing(&[("comment", "b")], kanban(BoardKind::ColumnsAndBacklog));
    ui.command(":backlog");
    ui.keys("M");
    let name = named_in_menu(&mut ui);
    ui.keys("M");
    let text = format!("This board has no sprints. Use \"{name}\" in the menu for its backlog.");
    assert_eq!(ui.bottom().trim(), text);
}

/// The menu isn't in the menu.
#[test]
fn a_message_names_a_command_for_the_menu_without_a_key() {
    let mut ui = showing(&[("redraw", "space")], snapshot());
    ui.command(":retab");
    let text = "That word of Vim has no use here. Press :menu for all you can do.";
    assert_eq!(ui.bottom().trim(), text);
}

fn without_engine(own: &[(&str, &str)]) -> Ui {
    let mut ui = showing(own, snapshot());
    ui.command(":board");
    ui.app.on_message(ToUi::Bye);
    ui
}

#[test]
fn the_key_for_a_restart_never_takes_one_of_yours() {
    let says = |ui: &Ui, how: &str| {
        let text = format!("The engine stopped. Press {how} to restart it.");
        assert_eq!(ui.bottom().trim(), text);
    };
    let mut ui = without_engine(&[("comment", "u")]);
    says(&ui, "r");
    assert_eq!(ui.keys("r"), [Effect::RestartEngine]);
    let mut ui = without_engine(&[("rerun", "z")]);
    says(&ui, "z");
    assert_eq!(ui.keys("r"), []);
    assert_eq!(ui.keys("z"), [Effect::RestartEngine]);

    for own in [("open", "r"), ("open", "r z")] {
        let mut ui = without_engine(&[own]);
        says(&ui, "Ctrl+r");
        assert!(ui.shows("Ctrl+r Restart the engine"), "{}", ui.text());
        assert_eq!(ui.keys(&own.1.replace(' ', "")), []);
        assert!(!ui.shows("Waiting for the engine"), "{}", ui.text());
        assert_eq!(ui.ctrl('r'), [Effect::RestartEngine], "{own:?}");
    }

    let mut ui = without_engine(&[("open", "r"), ("comment", "ctrl+r")]);
    let name = named_in_menu(&mut ui);
    says(&ui, &format!("\"{name}\" in the menu"));
    assert!(!ui.shows("menu Restart the engine"), "{}", ui.text());
    assert_eq!(ui.ctrl('r'), []);
    ui.keys(" ");
    ui.keys(&name);
    assert_eq!(ui.key(ENTER), [Effect::RestartEngine], "{}", ui.text());
}

#[test]
fn messages_name_your_keys() {
    let own = [
        ("back", "f"),
        ("open", "o"),
        ("select", "z"),
        ("command", ";"),
        ("help", "u"),
    ];
    let mut s = one(|work| work.hold = Some(Hold::Paused));
    s.sprints.iter_mut().for_each(|sprint| sprint.active = true);
    let mut ui = showing(&own, s);
    let typed = |ui: &mut Ui, text: &str| {
        ui.keys(";");
        ui.keys(text);
        ui.key(ENTER)
    };

    typed(&mut ui, "foozz");
    let text = "Unknown command \"foozz\". :help lists all.";
    assert_eq!(ui.bottom().trim(), text);

    typed(&mut ui, "backlog");
    ui.keys("Gzkz");
    for command in ["ready yes", "improve"] {
        typed(&mut ui, command);
        assert!(
            ui.bottom().contains("Press f to end the selection"),
            "{}",
            ui.bottom()
        );
    }
    ui.keys("m");
    assert!(
        ui.bottom().contains("Press f to end the selection first."),
        "{}",
        ui.bottom()
    );
    ui.keys("f");
    typed(&mut ui, "ready sprint");
    assert!(
        ui.bottom().contains("select stories with z"),
        "{}",
        ui.bottom()
    );

    typed(&mut ui, "ai pay by invoice");
    ui.app.on_message(ToUi::Bye);
    assert!(
        ui.bottom().contains("Press ; and then Up"),
        "{}",
        ui.bottom()
    );
}

#[test]
fn a_terminal_that_is_over_names_the_key_that_leaves_it() {
    let mut ui = showing(&[("back", "f")], with_shell());
    ui.command(":agents");
    ui.keys("/shell");
    ui.key(ENTER);
    ui.key(ENTER);
    ui.keys("i");
    ui.app.on_message(ToUi::SessionEnded { session: ID });
    // While typing, letters are nothing else.
    ui.keys("f");
    assert!(ui.shows("Press Esc to go back."), "{}", ui.text());

    let mut ui = showing(&[("back", "f")], with_shell());
    ui.command(":agents");
    ui.keys("/shell");
    ui.key(ENTER);
    ui.key(ENTER);
    ui.app.on_message(ToUi::SessionEnded { session: ID });
    assert!(ui.shows("Press f to go back."), "{}", ui.text());
    ui.keys("i");
    assert!(
        ui.bottom().contains("Press f to go back."),
        "{}",
        ui.bottom()
    );
    ui.keys("f");
    assert!(!ui.shows("ENDED"), "{}", ui.text());
}
