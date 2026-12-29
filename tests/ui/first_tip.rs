//! What the user hears once after the first setup.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent};
use cruisectl::domain::{Snapshot, StoryService, UnsavedStage};
use cruisectl::protocol::ToUi;
use cruisectl::ui::app::{App, FirstSetup};
use cruisectl::ui::keymap::KeyMap;

use super::new_story_support::unsaved;
use super::support::*;
use super::terminal_support::Running;

const MENU: &str = "The setup is done.   Space Menu of everything you can do";
const AGENT: &str = "You have allowed an agent.   s Start it on this story";
const WRITE: &str = "There are no stories yet.   w Write one";
const CONNECT: &str = "GitHub isn't connected yet.   :connect Connect GitHub";
const NO_GITHUB: &str = "No connection to GitHub yet.";
const DOWN: KeyCode = KeyCode::Down;

fn with_keys(own: &[(&str, &str)], has_agents: bool) -> Ui {
    let own = own
        .iter()
        .map(|(action, key)| (action.to_string(), vec![key.to_string()]));
    let app = App::new(KeyMap::with(&own.collect()).expect("valid keys"));
    let mut ui = Ui::with(app.with_first_setup(Some(FirstSetup { has_agents })));
    ui.app.on_message(same_version());
    ui
}

fn after_setup(has_agents: bool) -> Ui {
    with_keys(&[], has_agents)
}

fn receives(ui: &mut Ui, snapshot: Snapshot) {
    ui.app.on_message(ToUi::Snapshot(Box::new(snapshot)));
}

fn seeing(snapshot: Snapshot, has_agents: bool) -> Ui {
    let mut ui = after_setup(has_agents);
    receives(&mut ui, snapshot);
    ui.command(":board");
    ui
}

fn empty() -> Snapshot {
    Snapshot {
        stories: Vec::new(),
        unsaved: Vec::new(),
        edits: Vec::new(),
        posts: Vec::new(),
        prs: Vec::new(),
        ..quiet_snapshot()
    }
}

fn without_github(snapshot: Snapshot) -> Snapshot {
    Snapshot {
        problems: vec![NO_GITHUB.into()],
        ..snapshot
    }
}

fn says(ui: &Ui, text: &str) {
    assert_eq!(ui.bottom().trim(), text, "{}", ui.text());
}

#[test]
fn the_first_that_fits_is_offered() {
    says(&seeing(quiet_snapshot(), false), MENU);
    says(&seeing(quiet_snapshot(), true), AGENT);
    says(&seeing(without_github(quiet_snapshot()), true), CONNECT);
    says(&seeing(without_github(empty()), true), WRITE);
    insta::assert_snapshot!(seeing(quiet_snapshot(), true).text());
}

/// It stays for a moment, since the user can be pressing something as it comes.
#[test]
fn it_comes_once() {
    let mut ui = seeing(quiet_snapshot(), false);
    ui.key_after(1000, DOWN);
    says(&ui, MENU);
    ui.key_after(4000, DOWN);
    says(&ui, "");
    receives(&mut ui, quiet_snapshot());
    says(&ui, "");

    // Its time counts from the first look, however often it is drawn.
    let mut ui = seeing(quiet_snapshot(), false);
    ui.buffer();
    ui.buffer_at(now() + Duration::from_secs(3));
    ui.app
        .on_key(KeyEvent::from(DOWN), now() + Duration::from_secs(4));
    says(&ui, "");

    // A click is as good as a key.
    let mut ui = seeing(quiet_snapshot(), false);
    let place = ui.place_of("Board");
    ui.blind_mouse(LEFT, place, 4000);
    says(&ui, "");
}

#[test]
fn nobody_else_gets_it() {
    let mut ui = Ui::showing(quiet_snapshot());
    says(&ui, "");
    ui.command(":board");
    says(&ui, "");
}

#[test]
fn it_waits_for_the_stories() {
    let mut ui = after_setup(false);
    says(&ui, "");
    let early = Snapshot {
        synced_at: None,
        ..empty()
    };
    receives(&mut ui, early);
    says(&ui, "");
    ui.key_after(4000, DOWN);
    receives(&mut ui, quiet_snapshot());
    says(&ui, MENU);
}

#[test]
fn a_problem_goes_first() {
    let full = Snapshot {
        problems: vec!["The disk is full.".into()],
        ..quiet_snapshot()
    };
    let mut ui = seeing(full, false);
    says(&ui, "The disk is full.");
    ui.key_after(4000, DOWN);
    says(&ui, "The disk is full.");
    receives(&mut ui, quiet_snapshot());
    says(&ui, MENU);
}

/// Its time begins anew once nothing covers it.
#[test]
fn a_message_covers_it_only_for_a_while() {
    let mut ui = seeing(quiet_snapshot(), false);
    says(&ui, MENU);
    ui.keys("u");
    assert!(!ui.shows(MENU), "{}", ui.text());
    assert_ne!(ui.bottom().trim(), "");
    ui.key_after(4000, DOWN);
    says(&ui, MENU);
}

#[test]
fn it_is_not_behind_a_question_or_the_help() {
    let mut ui = seeing(quiet_snapshot(), false);
    ui.keys("?");
    assert!(!ui.shows(MENU), "{}", ui.text());
    ui.key_after(4000, KeyCode::Esc);
    says(&ui, MENU);
    ui.keys(":");
    assert!(!ui.shows(MENU), "{}", ui.text());
    // It wasn't there to be read meanwhile.
    ui.key_after(4000, KeyCode::Esc);
    says(&ui, MENU);
    ui.keys("w");
    assert!(!ui.shows(MENU), "{}", ui.text());
}

#[test]
fn it_waits_behind_a_page_that_is_read() {
    let mut ui = seeing(quiet_snapshot(), false);
    ui.command(":pipelines");
    ui.key(KeyCode::Enter);
    says(&ui, MENU);
    ui.key(KeyCode::Enter);
    ui.read();
    assert!(ui.hints().contains("Esc Close"), "{}", ui.text());
    assert!(!ui.shows(MENU), "{}", ui.text());
}

/// The keys are for the program then.
#[test]
fn it_waits_while_the_user_types_in_a_program() {
    let mut open = Running::typing("$ ", (100, 24));
    let has_agents = false;
    open.ui.app = open
        .ui
        .app
        .with_first_setup(Some(FirstSetup { has_agents }));
    assert!(!open.ui.shows(MENU), "{}", open.ui.text());
    open.leave();
    assert!(open.ui.shows(MENU), "{}", open.ui.text());

    // A click into the program is as good as any other.
    let place = open.ui.place_of("$");
    open.ui.blind_mouse(LEFT, place, 4000);
    open.leave();
    assert!(!open.ui.shows(MENU), "{}", open.ui.text());
}

/// Whoever has begun to write one knows how.
#[test]
fn a_story_that_is_not_saved_yet_is_one_too() {
    let begun = Snapshot {
        unsaved: unsaved(&[(1, None, UnsavedStage::Writing)]).unsaved,
        ..empty()
    };
    says(&seeing(begun, false), MENU);
}

#[test]
fn it_names_your_own_keys() {
    let own = |action, key, has_agents| {
        let mut ui = with_keys(&[(action, key)], has_agents);
        receives(&mut ui, quiet_snapshot());
        ui.command(":board");
        ui.bottom().trim().to_string()
    };
    assert_eq!(
        own("menu", "ctrl+k", false),
        MENU.replace("Space", "Ctrl+k")
    );
    assert_eq!(
        own("start_agent", "alt+s", true),
        AGENT.replace("s Start", "Alt+s Start")
    );
}

/// Nobody could read it yet, but a move of the cursor is no news.
#[test]
fn a_new_tip_has_its_own_time() {
    let later = |seconds| now() + Duration::from_secs(seconds);
    let mut ui = seeing(quiet_snapshot(), false);
    says(&ui, MENU);
    receives(&mut ui, without_github(quiet_snapshot()));
    ui.buffer_at(later(4));
    ui.app.on_key(KeyEvent::from(DOWN), later(5));
    says(&ui, CONNECT);

    let mut ui = seeing(quiet_snapshot(), true);
    says(&ui, AGENT);
    let log = ui.place_of("Log");
    ui.blind_mouse(LEFT, log, 1000);
    ui.buffer_at(later(3));
    says(&ui, MENU);
    ui.app.on_key(KeyEvent::from(DOWN), later(4));
    says(&ui, "");
}

/// Whoever does it has no use for it any more, however quick they were.
#[test]
fn it_goes_once_it_is_followed() {
    let mut ui = seeing(quiet_snapshot(), false);
    ui.click("Menu of everything");
    assert!(ui.shows("Search"), "{}", ui.text());
    ui.key(KeyCode::Esc);
    says(&ui, "");

    // Also if the prompt or the menu covers it by then.
    let by_key: fn(&mut Ui) = |ui| drop(ui.keys("w"));
    let by_command: fn(&mut Ui) = |ui| drop(ui.command(":new"));
    let by_menu: fn(&mut Ui) = |ui| {
        ui.keys(" ");
        ui.keys("write a story");
        ui.key(ENTER);
    };
    for write in [by_key, by_command, by_menu] {
        let mut ui = seeing(empty(), false);
        says(&ui, WRITE);
        write(&mut ui);
        assert!(!ui.shows("Search"), "{}", ui.text());
        ui.key(KeyCode::Esc);
        assert!(ui.shows("No cards"), "{}", ui.text());
        assert!(!ui.shows(WRITE), "{}", ui.text());
    }
}

/// Issues can be written here, but no agent starts on one yet.
#[test]
fn nothing_is_offered_that_is_not_possible() {
    let issues = |snapshot| Snapshot {
        service: StoryService::GitHub,
        ..snapshot
    };
    says(&seeing(issues(empty()), true), WRITE);
    says(&seeing(issues(quiet_snapshot()), true), MENU);
}
