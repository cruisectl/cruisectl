//! Inside of Zellij, which takes `Ctrl+q` to quit.

use crossterm::event::KeyCode;
use cruisectl::protocol::Signal;
use cruisectl::ui::pane::way_out::WayOut;

use super::support::*;
use super::terminal_support::*;

const F12: KeyCode = KeyCode::F(12);

/// A program in which the user types, opened inside of Zellij.
fn typing() -> Running {
    let mut open = Running::typing("$ ", (80, 24));
    let app = std::mem::replace(&mut open.ui, Ui::fresh()).app;
    open.ui.app = app.with_way_out(WayOut::usual(true));
    // For the terminals that open from now on.
    open.leave();
    open.ui.key(ESC);
    open.ui.key(ENTER);
    open.ui.keys("i");
    open.ui.app.on_tick(now());
    assert!(open.ui.shows("TYPING"), "{}", open.ui.text());
    open
}

#[test]
fn the_key_that_works_there_is_the_only_one_that_is_shown() {
    let mut open = typing();
    assert!(open.ui.shows("F12 Stop typing"), "{}", open.ui.text());
    assert!(!open.ui.shows("Ctrl+q"), "{}", open.ui.text());

    open.signal(Signal::Copy("text".into()));
    let hint = "Something needs your answer. Press F12 to see it.";
    assert!(open.ui.shows(hint), "{}", open.ui.text());

    open.ui.key(F12);
    assert!(!open.ui.shows("TYPING"), "{}", open.ui.text());
}

#[test]
fn the_old_ways_out_still_work_there() {
    let mut open = typing();
    open.ui.ctrl('q');
    assert!(open.ui.shows("NAVIGATION"), "{}", open.ui.text());

    open.ui.keys("i");
    open.ui.ctrl('\\');
    open.ui.ctrl('n');
    assert!(open.ui.shows("NAVIGATION"), "{}", open.ui.text());
}

/// So a program that needs it isn't cut off from it.
#[test]
fn the_key_pressed_twice_goes_to_the_program() {
    let mut open = typing();
    let press = |open: &mut Running, code, held, after| {
        open.ui.buffer();
        let event = crossterm::event::KeyEvent::new(code, held);
        let at = now() + std::time::Duration::from_millis(after);
        open.ui.app.on_key(event, at)
    };
    let none = crossterm::event::KeyModifiers::NONE;
    assert_eq!(press(&mut open, F12, none, 1_000), []);
    assert!(open.ui.shows("NAVIGATION"), "{}", open.ui.text());
    let sent = press(&mut open, F12, none, 1_400);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(open.ui.shows("TYPING"), "{}", open.ui.text());
}
