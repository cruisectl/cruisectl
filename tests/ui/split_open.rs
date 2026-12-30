//! What a new pane shows, and that nothing is open twice.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use cruisectl::domain::*;
use cruisectl::protocol::{ToEngine, ToUi};

use super::detail_support::session_in;
use super::split_support::*;
use super::support::*;

const OPEN_ALREADY: &str = "This is open already, so you are there now.";

/// The list, and beside it these shells. The last one has the focus.
fn list_and(names: &[&str]) -> Split {
    let mut split = Split::new(LARGE);
    for name in names {
        split.choose(name);
        split.window("v");
    }
    split
}

fn has_keys(split: &mut Split, name: &'static str) {
    split.keys("ix");
    split.ctrl('q');
    assert_eq!(
        split.typed(),
        text_of(&[(name, "x")]),
        "{}",
        split.ui.text()
    );
}

#[test]
fn a_chosen_session_opens_on_the_right_and_gets_the_keys() {
    let mut split = list_and(&["alpha"]);
    assert_eq!(split.titles(), ["alpha"], "{}", split.ui.text());
    assert_eq!(split.lists(), 1);
    assert!(split.title("alpha").0 > 78);
    has_keys(&mut split, "alpha");
}

#[test]
fn a_chosen_session_opens_below() {
    let mut split = Split::new(LARGE);
    split.choose("alpha");
    split.window("s");
    assert_eq!(split.lists(), 1);
    assert!(split.title("alpha").1 > 20, "{}", split.ui.text());
    assert_eq!(split.size_of("alpha").0, 160);
    has_keys(&mut split, "alpha");
}

#[test]
fn a_chosen_session_opens_in_a_new_tab() {
    let mut split = Split::new(LARGE);
    split.choose("alpha");
    split.window("t");
    assert_eq!((split.lists(), split.titles()), (0, vec!["alpha"]));
    split.go_to_tab('T');
    assert_eq!((split.lists(), split.titles()), (1, vec![]));
}

/// The list stays at its side, and the panes keep the order in which they came.
#[test]
fn from_the_list_the_next_one_opens_at_the_far_end() {
    let mut split = list_and(&["alpha", "bravo"]);
    assert_eq!(split.titles(), ["alpha", "bravo"], "{}", split.ui.text());
    assert!(split.ui.place_of("/work/c").0 < split.title("alpha").0);
    has_keys(&mut split, "bravo");

    // From a session, right beside it.
    split.window("h");
    split.beside('v', "coral");
    assert_eq!(split.titles(), ["alpha", "coral", "bravo"]);
}

#[test]
fn what_is_open_already_gets_the_focus_and_no_second_pane() {
    for keys in ["v", "s", "t"] {
        let mut split = list_and(&["alpha", "bravo"]);
        split.choose("alpha");
        split.window(keys);
        assert!(split.ui.shows(OPEN_ALREADY), "{}", split.ui.text());
        assert_eq!(split.titles(), ["alpha", "bravo"]);
        has_keys(&mut split, "alpha");
    }
}

#[test]
fn enter_goes_to_where_a_session_is_open() {
    let mut split = list_and(&["alpha", "bravo"]);
    split.choose("alpha");
    split.key(ENTER);
    assert_eq!((split.lists(), split.titles()), (1, vec!["alpha", "bravo"]));
    has_keys(&mut split, "alpha");
}

#[test]
fn esc_goes_to_the_list_if_it_is_open() {
    let mut split = list_and(&["alpha", "bravo"]);
    split.key(ESC);
    assert_eq!((split.lists(), split.titles()), (1, vec!["alpha", "bravo"]));
    split.window("q");
    assert_eq!(
        split.lists(),
        0,
        "the list has the focus: {}",
        split.ui.text()
    );
}

#[test]
fn a_session_asks_what_opens_beside_it() {
    let mut split = Split::columns(LARGE, &["alpha"]);
    split.told();
    let before = split.ui.text();
    for (key, question) in [
        ("v", "What opens on the right?"),
        ("s", "What opens below?"),
        ("t", "What opens in the new tab?"),
    ] {
        split.window(key);
        assert!(split.ui.shows(question), "{}", split.ui.text());
        assert!(split.ui.shows("shell in bravo"), "{}", split.ui.text());
        let own = split.ui.places_of("shell in alpha").len();
        assert_eq!(own, 1, "only its title: {}", split.ui.text());
        split.key(ESC);
        assert_eq!(split.ui.text(), before);
    }
    assert_eq!(split.told(), []);
}

#[test]
fn the_question_has_the_list_only_if_it_is_not_open() {
    let entry = "The list of sessions";
    let mut split = Split::columns(LARGE, &["alpha"]);
    split.window("v");
    assert!(split.ui.shows(entry), "{}", split.ui.text());
    split.pick(entry);
    assert_eq!(split.lists(), 1);

    let mut split = list_and(&["alpha"]);
    split.window("v");
    assert!(!split.ui.shows(entry), "{}", split.ui.text());
}

#[test]
fn the_question_names_first_who_needs_the_user_and_nobody_who_is_done() {
    let mut data = with_shells(4);
    data.shells[2].state = SessionState::Waiting(Why {
        wants: Wants::Permission,
        text: "Delete it?".into(),
    });
    data.shells[3].state = SessionState::Ended(How::Stopped);
    let mut ui = Ui::showing(data);
    ui.size = LARGE;
    let mut split = Split::of(ui);
    split.open("alpha");
    split.window("v");
    let row = |name| split.ui.place_of(&format!("shell in {name}")).1;
    assert!(row("coral") < row("bravo"), "{}", split.ui.text());
    assert!(!split.ui.shows("shell in delta"), "{}", split.ui.text());
}

#[test]
fn a_new_shell_opens_beside_a_session() {
    let mut split = Split::columns(LARGE, &["alpha"]);
    split.window("v");
    let ask = new_shell(&mut split);
    assert_eq!(split.titles(), ["alpha"], "{}", split.ui.text());
    assert!(split.ui.shows("new shell"), "{}", split.ui.text());
    assert!(split.is_open("alpha"));

    let session = Ok(id("bravo"));
    split.ui.app.on_message(ToUi::Started { ask, session });
    split.tick();
    assert_eq!(split.titles(), ["alpha", "bravo"], "{}", split.ui.text());
}

#[test]
fn without_the_engine_no_pane_opens_for_a_new_shell() {
    let mut split = Split::columns(LARGE, &["alpha"]);
    split.ui.app.on_disconnect();
    split.told();
    split.window("v");
    split.pick("New shell in your home folder");
    let told = split.told();
    let starts = |x: &ToEngine| matches!(x, ToEngine::StartShell { .. });
    assert!(!told.iter().any(starts), "{told:?}");
    assert_eq!(split.size_of("alpha").0, 160, "{}", split.ui.text());
    assert!(!split.ui.shows(" new shell"), "{}", split.ui.text());
    assert!(split.ui.shows("engine"), "{}", split.ui.text());
}

/// As in Vim, where it is a new window.
#[test]
fn a_new_pane_asks_even_if_a_session_is_chosen() {
    let mut split = Split::new(LARGE);
    split.choose("alpha");
    split.window("n");
    assert!(split.ui.shows("What opens below?"), "{}", split.ui.text());
    split.pick("shell in bravo");
    assert!(split.title("bravo").1 > 20, "{}", split.ui.text());
}

#[test]
fn a_list_without_a_chosen_session_asks() {
    let mut split = Split::new(LARGE);
    split.keys("/nothing like it");
    split.key(ENTER);
    split.window("v");
    let text = split.ui.text();
    assert!(text.contains("What opens on the right?"), "{text}");
}

#[test]
fn the_keys_go_round_and_back() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo", "coral"]);
    for (key, name) in [
        ("w", "alpha"),
        ("w", "bravo"),
        ("p", "alpha"),
        ("p", "bravo"),
        ("W", "alpha"),
        ("W", "coral"),
    ] {
        split.window(key);
        has_keys(&mut split, name);
    }
}

#[test]
fn arrows_go_to_the_pane_beside() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.ctrl('w');
    split.key(KeyCode::Left);
    has_keys(&mut split, "alpha");
    split.ctrl('w');
    split.key(KeyCode::Right);
    has_keys(&mut split, "bravo");
}

#[test]
fn ctrl_may_stay_held() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.ctrl('w');
    split.ctrl('h');
    has_keys(&mut split, "alpha");
    split.ctrl('w');
    split.ctrl('w');
    has_keys(&mut split, "bravo");

    // This one gives up what has begun, as in Vim.
    split.ctrl('w');
    split.ctrl('c');
    assert_eq!(split.titles(), ["alpha", "bravo"]);
}

#[test]
fn the_others_close_and_their_programs_go_on() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo", "coral"]);
    split.told();
    split.window("o");
    assert_eq!(split.titles(), ["coral"]);
    assert_eq!(split.size_of("coral").0, 160);
    let text = "The other panes are closed. What ran there runs on.";
    assert!(split.ui.shows(text), "{}", split.ui.text());
    let told = split.told();
    let stops = |x: &ToEngine| matches!(x, ToEngine::StopSession { .. });
    assert!(!told.iter().any(stops), "{told:?}");
    split.window("o");
    assert!(split.ui.shows("There is only one pane here."));
}

#[test]
fn both_keys_of_vim_close_a_pane() {
    for key in ["q", "c"] {
        let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
        split.window(key);
        assert_eq!(split.titles(), ["alpha"]);
    }
}

#[test]
fn a_session_that_is_open_moves_to_where_it_is_dropped() {
    let mut split = list_and(&["alpha", "bravo"]);
    let from = split.ui.place_of("/work/a");
    split.drag(from, (158, 20));
    assert_eq!(split.titles(), ["bravo", "alpha"], "{}", split.ui.text());

    // On its own pane, nothing happens.
    let before = split.ui.text();
    let (x, y) = split.title("bravo");
    split.drag(split.ui.place_of("/work/b"), (x + 5, y + 10));
    assert_eq!(
        split.titles(),
        ["bravo", "alpha"],
        "{before}\n{}",
        split.ui.text()
    );
    assert!(!split.ui.shows("too many panes"), "{}", split.ui.text());
}

/// A story that is open beside the list.
fn story_beside_the_list() -> Split {
    let mut split = Split::columns(LARGE, &["alpha"]);
    split.list_beside('v');
    split.keys("/PAY-151");
    split.key(ENTER);
    split.keys("gs");
    split.window("h");
    split.key(ESC);
    split
}

#[test]
fn a_story_is_open_only_once_too() {
    let mut split = story_beside_the_list();
    split.keys("/PAY-151");
    split.key(ENTER);
    assert_eq!(split.lists(), 1, "{}", split.ui.text());
    split.keys("gs");
    assert_eq!(split.lists(), 1, "{}", split.ui.text());
    assert_eq!(split.ui.places_of("1 Overview").len(), 1);
    split.keys("2");
    assert!(split.ui.shows("1 Overview"), "{}", split.ui.text());
}

/// Its pane closes, and the next one with the focus has a story.
#[test]
fn a_story_stays_when_the_session_with_the_focus_is_gone() {
    let mut split = Split::columns(LARGE, &["alpha"]);
    split.list_beside('v');
    split.keys("/PAY-151");
    split.key(ENTER);
    split.keys("gs");
    split.window("h");
    let mut data = with_shells(6);
    data.shells.remove(0);
    split.ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    split.tick();
    split.tick();
    assert!(split.ui.shows("1 Overview"), "{}", split.ui.text());
    assert_eq!((split.titles(), split.lists()), (vec![], 0));
}

/// The number of the question about a new shell.
fn new_shell(split: &mut Split) -> u64 {
    split.told();
    split.pick("New shell in your home folder");
    let told = split.told();
    let ask = told.iter().find_map(|message| match message {
        ToEngine::StartShell { ask, .. } => Some(*ask),
        _ => None,
    });
    ask.unwrap_or_else(|| panic!("no new shell in {told:?}"))
}

/// Until it has started, it is no second list.
#[test]
fn a_shell_that_is_starting_is_not_taken_for_the_list() {
    let mut split = Split::columns(LARGE, &["alpha"]);
    split.window("v");
    new_shell(&mut split);
    split.ctrl('q');
    split.window("h");
    split.window("v");
    let text = split.ui.text();
    assert!(text.contains("The list of sessions"), "{text}");
}

/// Who has left it at once may be asked before it has started.
#[test]
fn a_shell_that_starts_meanwhile_changes_nothing_about_the_question() {
    let mut split = list_and(&["alpha"]);
    split.window("v");
    let ask = new_shell(&mut split);
    split.ctrl('q');
    split.window("v");
    let session = Ok(id("bravo"));
    split.ui.app.on_message(ToUi::Started { ask, session });
    split.tick();
    split.pick("shell in coral");
    let text = split.ui.text();
    assert_eq!(split.titles(), ["alpha", "bravo", "coral"], "{text}");
}

#[test]
fn a_new_shell_opens_beside_the_list_too() {
    let mut split = list_and(&["alpha"]);
    split.window("v");
    let ask = new_shell(&mut split);
    let session = Ok(id("bravo"));
    split.ui.app.on_message(ToUi::Started { ask, session });
    split.tick();
    assert_eq!((split.lists(), split.titles()), (1, vec!["alpha", "bravo"]));
}

/// Its pane would be a second list. The next one with the focus has a story.
#[test]
fn a_shell_that_does_not_start_leaves_no_second_list() {
    for is_engine_gone in [false, true] {
        let mut split = story_beside_the_list();
        split.window("l");
        split.window("v");
        let ask = new_shell(&mut split);
        split.ctrl('q');
        if is_engine_gone {
            split.ui.app.on_disconnect();
        } else {
            let session = Err("There is no shell.".into());
            split.ui.app.on_message(ToUi::Started { ask, session });
        }
        split.tick();
        let text = split.ui.text();
        assert_eq!(split.lists(), 1, "{text}");
        assert!(text.contains("1 Overview"), "{text}");
        assert!(!text.contains("new shell"), "{text}");
        split.keys("2");
        assert!(split.ui.shows("Description"), "{}", split.ui.text());
    }
}

#[test]
fn esc_closes_the_pane_of_a_program_that_has_ended() {
    let mut split = list_and(&["alpha", "bravo"]);
    let session = id("bravo");
    split.ui.app.on_message(ToUi::SessionEnded { session });
    split.tick();
    split.key(ESC);
    assert_eq!((split.lists(), split.titles()), (1, vec!["alpha"]));

    // Without a list, the pane becomes one.
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.ui.app.on_message(ToUi::SessionEnded { session });
    split.tick();
    split.key(ESC);
    assert_eq!((split.lists(), split.titles()), (1, vec!["alpha"]));
}

#[test]
fn a_step_back_closes_the_pane_of_a_program_that_has_ended() {
    let mut split = list_and(&["alpha", "bravo"]);
    let session = id("bravo");
    split.ui.app.on_message(ToUi::SessionEnded { session });
    split.tick();
    split.ctrl('o');
    assert_eq!((split.lists(), split.titles()), (1, vec!["alpha"]));
}

#[test]
fn a_step_back_goes_to_the_open_list_and_a_step_forward_returns() {
    let mut split = list_and(&["alpha", "bravo"]);
    split.ctrl('o');
    assert_eq!((split.lists(), split.titles()), (1, vec!["alpha", "bravo"]));
    split.choose("alpha");
    split.key(ENTER);
    has_keys(&mut split, "alpha");

    split.ctrl('o');
    let alt = KeyEvent::new(KeyCode::Right, KeyModifiers::ALT);
    let effects = split.ui.app.on_key(alt, now());
    split.take(effects);
    split.tick();
    assert_eq!((split.lists(), split.titles()), (1, vec!["alpha", "bravo"]));
    has_keys(&mut split, "alpha");
}

#[test]
fn a_story_in_the_last_pane_closes_with_it() {
    let mut split = Split::new(LARGE);
    split.keys("/PAY-151");
    split.key(ENTER);
    split.keys("gs");
    split.window("q");
    split.tick();
    assert!(!split.ui.shows("1 Overview"), "{}", split.ui.text());
    assert_eq!(split.lists(), 1);
}

/// What it showed is the recorded output, and that is a part of the story.
#[test]
fn a_session_without_a_terminal_opens_no_second_story() {
    // Without an engine that answers.
    let mut ui = Ui::showing(with_shells(6));
    ui.size = LARGE;
    ui.command(":agents");
    ui.keys("/PAY-151");
    ui.key(ENTER);
    ui.keys("gs");
    for (key, name) in [("v", "claude on PAY-151"), ("s", "shell in bravo")] {
        ui.ctrl('w');
        ui.keys(key);
        ui.click(name);
    }
    let mut data = with_shells(6);
    let session = session_in(&mut data, 151).id;
    let why = "This agent has no terminal.".into();
    ui.app.on_message(ToUi::Refused { session, why });
    let text = ui.text();
    assert_eq!(text.matches("1 Overview").count(), 1, "{text}");
    assert!(!text.contains("claude on PAY-151"), "{text}");
    ui.keys("i");
    let text = ui.text();
    assert!(text.contains("TYPING to shell in bravo"), "{text}");
}

/// The list, and beside it the story of an agent whose recorded output is all there is.
fn recorded_beside_the_list() -> Split {
    let mut split = Split::new(LARGE);
    split.without_terminal = vec![session_in(&mut with_shells(6), 151).id];
    split.keys("/PAY-151");
    split.key(ENTER);
    split.window("v");
    only_these_two(&mut split);
    split.window("h");
    split
}

/// The list and the story, which has the keys. Nothing waits for a program.
fn only_these_two(split: &mut Split) {
    let text = split.ui.text();
    assert_eq!(split.lists(), 1, "{text}");
    assert_eq!(text.matches("1 Overview").count(), 1, "{text}");
    assert!(!text.contains("claude on PAY-151 ─"), "{text}");
    is_marked(split, "PAY-151");
}

fn is_marked(split: &Split, title: &str) {
    let thick = thick(split);
    assert!(
        matches!(&thick[..], [only] if only.starts_with(title)),
        "{}",
        split.ui.text()
    );
}

#[test]
fn a_new_pane_for_an_output_that_is_open_closes_again() {
    for key in ["v", "s"] {
        let mut split = recorded_beside_the_list();
        split.window(key);
        only_these_two(&mut split);
    }
}

#[test]
fn the_list_comes_back_from_an_output_that_is_open() {
    let mut split = recorded_beside_the_list();
    split.key(ENTER);
    only_these_two(&mut split);

    // Also if the user has gone on before the answer.
    split.window("h");
    let mut effects = split.ui.key(ENTER);
    effects.extend(split.ui.app.on_tick(now()));
    split.ui.ctrl('w');
    split.ui.keys("l");
    split.take(effects);
    split.tick();
    only_these_two(&mut split);
}

#[test]
fn an_agent_that_is_dropped_leaves_no_pane_that_waits() {
    // Onto the edge, and in the place of the list.
    for to in [(120, 42), (30, 20)] {
        let mut split = recorded_beside_the_list();
        let row = split.ui.place_of("claude   PAY-151");
        split.drag(row, to);
        only_these_two(&mut split);
    }
}

/// No list was there, so none comes.
#[test]
fn an_output_that_is_open_brings_no_list_that_was_not_there() {
    let mut split = recorded_beside_the_list();
    split.window("q");
    assert_eq!(split.lists(), 0, "{}", split.ui.text());
    split.window("v");
    split.pick("shell in bravo");
    split.window("s");
    split.pick("claude on PAY-151");
    let text = split.ui.text();
    assert_eq!(split.lists(), 0, "{text}");
    assert_eq!(split.titles(), ["bravo"], "{text}");
    assert!(!text.contains("claude on PAY-151 ─"), "{text}");
    is_marked(&split, "PAY-151");
}

/// The user has opened the list elsewhere before the answer.
#[test]
fn a_list_that_was_opened_meanwhile_stays_the_only_one() {
    let mut split = recorded_beside_the_list();
    let mut effects = split.ui.key(ENTER);
    effects.extend(split.ui.app.on_tick(now()));
    split.ui.ctrl('w');
    split.ui.keys("s");
    split.ui.click("The list");
    assert_eq!(split.lists(), 1, "{}", split.ui.text());
    split.take(effects);
    split.tick();
    let text = split.ui.text();
    assert_eq!(split.lists(), 1, "{text}");
    assert!(!text.contains("claude on PAY-151 ─"), "{text}");
}

/// Another page is shown when the answer comes.
#[test]
fn an_answer_that_comes_late_leaves_no_pane_that_waits() {
    let mut split = recorded_beside_the_list();
    let mut effects = split.ui.key(ENTER);
    effects.extend(split.ui.app.on_tick(now()));
    split.ui.command(":board");
    split.take(effects);
    split.tick();
    assert!(split.ui.shows("In Progress"), "{}", split.ui.text());
    split.ui.command(":agents");
    split.tick();
    only_these_two(&mut split);
}

/// Snapshots come all the time.
#[test]
fn the_question_stays_the_same_when_something_changes() {
    let mut split = Split::new(LARGE);
    split.keys("/PAY-151");
    split.key(ENTER);
    let mut empty = with_shells(6);
    empty.sessions.clear();
    split.ui.app.on_message(ToUi::Snapshot(Box::new(empty)));
    split.tick();
    split.window("v");
    // The cursor of the list has a session now.
    let data = Box::new(with_shells(6));
    split.ui.app.on_message(ToUi::Snapshot(data));
    split.tick();
    split.pick("shell in bravo");
    assert_eq!(split.titles(), ["bravo"], "{}", split.ui.text());
}
