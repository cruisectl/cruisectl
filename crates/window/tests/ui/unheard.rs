//! A key that does nothing in a question: the user learns why, and which ones count.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEventKind};
use cruisectl::protocol::{ActionOutcome, ToUi};
use insta::assert_snapshot;

use super::choosing::{TWO, field, needs, ways};
use super::support::*;

const Y: KeyCode = KeyCode::Char('y');
const X: KeyCode = KeyCode::Char('x');
const CLICK: &str = "! That click came too soon. Click again.";
const NOT_READ: &str = "Read to the end, then you can choose “Move the story”.";

fn too_soon(key: &str) -> String {
    format!("! That key came too soon. Press {key} again.")
}

/// More than a window has room for.
fn long(id: u64) -> ToUi {
    let text = "A long line of text about this.\n".repeat(40);
    outcome(id, ActionOutcome::NeedsConfirmation(text))
}

/// A question about the move with the ID 1.
fn asking() -> Ui {
    let mut ui = two_on_their_way();
    ui.app.on_message(asks(1));
    ui
}

#[test]
fn an_early_yes_asks_for_another_one() {
    let mut ui = asking();
    assert!(!ui.shows("!"), "{}", ui.text());
    for soon in [0, 399] {
        assert_eq!(ui.key_after(soon, Y), []);
        assert!(ui.shows(&too_soon("y")), "{}", ui.text());
    }
    assert_eq!(ui.key_after(400, Y), [act(1, move_story("PAY-129"), true)]);
    assert!(!ui.shows("too soon"), "{}", ui.text());

    // It is still held down.
    let mut ui = asking();
    ui.buffer();
    let held = KeyEvent::new_with_kind(Y, KeyModifiers::NONE, KeyEventKind::Repeat);
    assert_eq!(ui.app.on_key(held, now()), []);
    assert!(ui.shows(&too_soon("y")), "{}", ui.text());

    // An undo can be skipped too.
    let mut ui = two_on_their_way();
    ui.app.on_message(asks(2));
    assert_eq!(ui.key_after(399, KeyCode::Char('u')), []);
    assert!(ui.shows(&too_soon("u")), "{}", ui.text());
}

#[test]
fn any_other_key_names_those_that_count() {
    for key in [X, KeyCode::Char('Y'), KeyCode::PageDown] {
        // Also one that was meant for the screen before.
        for after in [0, 1_000] {
            let mut ui = asking();
            assert_eq!(ui.key_after(after, key), []);
            assert!(ui.shows("! Press n, y or Enter."), "{key} {}", ui.text());
            assert!(ui.shows("Question 1?"), "{key} {}", ui.text());
        }
    }

    let mut ui = two_on_their_way();
    ui.app.on_message(asks(2));
    ui.key(X);
    assert!(ui.shows("! Press n, y, u or Enter."), "{}", ui.text());
    assert_snapshot!("unheard_other_key", ui.text());
    // The last key wins.
    ui.key_after(10, Y);
    assert!(!ui.shows("Press n, y, u or Enter."), "{}", ui.text());
    assert!(ui.shows(&too_soon("y")), "{}", ui.text());
    // And the next question knows nothing of it.
    ui.keys("u");
    ui.app.on_message(asks(2));
    assert!(!ui.shows("!"), "{}", ui.text());
}

/// With Ctrl it is another key, however soon it comes.
#[test]
fn a_yes_with_ctrl_is_no_yes() {
    for (after, modifiers) in [
        (0, KeyModifiers::CONTROL),
        (0, KeyModifiers::ALT),
        (1_000, KeyModifiers::CONTROL),
    ] {
        let mut ui = asking();
        ui.buffer();
        let at = now() + Duration::from_millis(after);
        assert_eq!(ui.app.on_key(KeyEvent::new(Y, modifiers), at), []);
        assert!(ui.shows("! Press n, y or Enter."), "{}", ui.text());
    }
}

/// It was meant for the screen before, which the user still saw.
#[test]
fn a_key_before_the_first_look_gets_a_word_too() {
    for key in [Y, KeyCode::Char('n'), ESC] {
        let mut ui = asking();
        assert_eq!(ui.blind_key(key), []);
        assert!(ui.shows("! That key came too soon."), "{key} {}", ui.text());
        assert!(ui.shows("Question 1?"), "{}", ui.text());
    }
    let mut ui = asking();
    assert_eq!(ui.blind_key(X), []);
    assert!(ui.shows("! Press n, y or Enter."), "{}", ui.text());

    // What there is to read is only known now. Another y would change nothing.
    for key in [X, Y] {
        let mut ui = two_on_their_way();
        ui.app.on_message(long(1));
        assert_eq!(ui.blind_key(key), []);
        assert!(ui.shows(&format!("! {NOT_READ}")), "{key} {}", ui.text());
    }
    // A no needs no reading here.
    for (key, name) in [(KeyCode::Char('n'), "n"), (ESC, "Esc")] {
        let mut ui = two_on_their_way();
        ui.app.on_message(long(1));
        assert_eq!(ui.blind_key(key), []);
        assert!(ui.shows(&too_soon(name)), "{}", ui.text());
    }

    let mut ui = two_on_their_way();
    ui.app.on_message(ways(2, &TWO));
    for (key, says) in [
        ("1", too_soon("1")),
        ("j", too_soon("j")),
        ("u", too_soon("u")),
        ("3", "! Press 1-2, Up, Down, u or Esc.".into()),
        ("x", "! Press 1-2, Up, Down, u or Esc.".into()),
    ] {
        let mut ui = two_on_their_way();
        ui.app.on_message(ways(2, &TWO));
        let key = key.chars().next().map(KeyCode::Char).expect("a key");
        assert_eq!(ui.blind_key(key), []);
        assert!(ui.shows(&says), "{key} {}", ui.text());
    }
    assert_eq!(ui.blind_key(ESC), []);
    assert!(ui.shows(&too_soon("Esc")), "{}", ui.text());

    let mut ui = two_on_their_way();
    ui.app.on_message(needs(1, vec![field("Reason", &[])]));
    assert_eq!(ui.blind_key(X), []);
    assert!(ui.shows("! That key came too soon. Type it again."));
}

/// The text can still be long, but skipping it needs no reading.
#[test]
fn an_early_skip_of_a_long_question_came_too_soon() {
    let mut ui = two_on_their_way();
    ui.app.on_message(long(2));
    ui.size = (80, 24);
    assert_eq!(ui.key_after(100, KeyCode::Char('u')), []);
    assert!(ui.shows(&too_soon("u")), "{}", ui.text());
    assert_eq!(ui.key_after(100, Y), []);
    let not_read = "! Read to the end, then you can choose “Undo”.";
    assert!(ui.shows(not_read), "{}", ui.text());
}

#[test]
fn the_wheel_only_scrolls() {
    let down = MouseEventKind::ScrollDown;
    for after in [100, 1_000] {
        let mut ui = asking();
        let place = ui.place_of("Question 1?");
        assert_eq!(ui.blind_mouse(down, place, after), []);
        assert!(!ui.shows("!"), "{after} {}", ui.text());
        // And what a key was told stays.
        ui.key_after(after, X);
        ui.blind_mouse(down, place, after);
        assert!(ui.shows("! Press n, y or Enter."), "{after} {}", ui.text());
    }
    let mut ui = two_on_their_way();
    ui.app.on_message(long(1));
    ui.size = (80, 24);
    let place = ui.place_of("A long line");
    for _ in 0..20 {
        ui.blind_mouse(down, place, 1_000);
        ui.buffer();
    }
    assert!(!ui.shows(NOT_READ), "{}", ui.text());
    assert_eq!(ui.key(Y).len(), 1);
}

/// It still turned for the question before.
#[test]
fn the_wheel_says_nothing_in_a_list_or_a_text() {
    let down = MouseEventKind::ScrollDown;
    for next in [ways(2, &TWO), needs(2, vec![field("Reason", &[])])] {
        let mut ui = two_on_their_way();
        ui.app.on_message(asks(1));
        ui.app.on_message(next);
        let place = ui.place_of("Question 1?");
        ui.keys("n");
        assert_eq!(ui.blind_mouse(down, place, 1_500), []);
        assert!(!ui.shows("!"), "{}", ui.text());
        assert!(!ui.shows("Enter Choose"), "it moved: {}", ui.text());
    }

    // Once the list was seen, it moves there.
    let mut ui = two_on_their_way();
    ui.app.on_message(ways(1, &TWO));
    ui.key(X);
    let place = ui.place_of(TWO[0]);
    ui.mouse(down, place);
    assert!(ui.shows("Enter Choose"), "{}", ui.text());
    assert!(!ui.shows("!"), "{}", ui.text());

    // In a text it does nothing, so what a key was told stays.
    let mut ui = two_on_their_way();
    ui.app.on_message(needs(1, vec![field("Reason", &[])]));
    ui.key_after(0, ENTER);
    let place = ui.place_of("Reason");
    ui.blind_mouse(down, place, 1_000);
    assert!(ui.shows(&too_soon("Enter")), "{}", ui.text());
}

#[test]
fn an_early_click_asks_for_another_one() {
    for (what, effects) in [("Move the story", 1), ("❯ Not now", 0)] {
        let mut ui = asking();
        let place = ui.place_of(what);
        assert_eq!(ui.blind_mouse(LEFT, place, 399), []);
        assert!(ui.shows(CLICK), "{what} {}", ui.text());
        assert!(ui.shows("Question 1?"), "{}", ui.text());
        assert_eq!(ui.blind_mouse(LEFT, place, 799).len(), effects);
        assert!(!ui.shows("Question 1?"), "{}", ui.text());
    }
    let mut ui = two_on_their_way();
    ui.app.on_message(ways(1, &TWO));
    let place = ui.place_of("Esc Cancel");
    assert_eq!(ui.blind_mouse(LEFT, place, 0), []);
    assert!(ui.shows(CLICK), "{}", ui.text());

    let mut ui = Ui::demo();
    ui.command(":sprint create");
    let place = ui.place_of("Enter Go on");
    assert_eq!(ui.blind_mouse(LEFT, place, 0), []);
    assert!(ui.shows(CLICK), "{}", ui.text());
}

/// Terminals that tell this do so for every key.
#[test]
fn the_end_of_a_key_says_nothing() {
    let mut ui = asking();
    ui.buffer();
    let up = KeyEvent::new_with_kind(X, KeyModifiers::NONE, KeyEventKind::Release);
    assert_eq!(ui.app.on_key(up, now()), []);
    assert!(!ui.shows("!"), "{}", ui.text());
}

#[test]
fn a_long_question_says_when_a_yes_counts() {
    let mut ui = two_on_their_way();
    ui.app.on_message(long(1));
    ui.size = (80, 24);
    assert_snapshot!("unheard_to_read_80x24", ui.text());
    assert!(ui.shows(NOT_READ), "{}", ui.text());
    assert!(!ui.shows("!"), "{}", ui.text());

    for key in [Y, X] {
        assert_eq!(ui.key(key), []);
        assert!(ui.shows(&format!("! {NOT_READ}")), "{}", ui.text());
        ui.keys("j");
        assert!(ui.shows(NOT_READ), "{}", ui.text());
        assert!(!ui.shows("!"), "{}", ui.text());
    }
    ui.keys(&"j".repeat(40));
    assert!(!ui.shows(NOT_READ), "{}", ui.text());
    ui.key(X);
    assert!(ui.shows("! Press n, y or Enter."), "{}", ui.text());
    ui.keys("k");
    assert!(!ui.shows("!"), "{}", ui.text());
    assert_eq!(ui.key(Y).len(), 1);
}

#[test]
fn a_list_names_the_keys_that_choose() {
    let mut ui = two_on_their_way();
    ui.app.on_message(ways(1, &TWO));
    // Nothing is selected yet, and there is no third one.
    for key in [ENTER, KeyCode::Char('3'), X] {
        assert_eq!(ui.key(key), []);
        assert!(ui.shows("! Press 1-2, Up, Down or Esc."), "{}", ui.text());
    }
    assert_eq!(ui.key_after(399, KeyCode::Char('1')), []);
    assert!(ui.shows(&too_soon("1")), "{}", ui.text());

    ui.keys("j");
    assert!(!ui.shows("!"), "{}", ui.text());
    assert_eq!(ui.key_after(399, ENTER), []);
    assert!(ui.shows(&too_soon("Enter")), "{}", ui.text());
    ui.key(X);
    assert!(ui.shows("! Press Enter, Up, Down or Esc."), "{}", ui.text());

    let mut ui = two_on_their_way();
    ui.app.on_message(ways(2, &TWO));
    assert_eq!(ui.key_after(399, KeyCode::Char('u')), []);
    assert!(ui.shows(&too_soon("u")), "{}", ui.text());
    ui.key(X);
    assert!(
        ui.shows("! Press 1-2, Up, Down, u or Esc."),
        "{}",
        ui.text()
    );
}

#[test]
fn a_text_says_only_that_enter_came_too_soon() {
    let mut ui = two_on_their_way();
    ui.app.on_message(needs(1, vec![field("Reason", &[])]));
    assert_eq!(ui.key_after(0, ENTER), []);
    assert!(ui.shows(&too_soon("Enter")), "{}", ui.text());
    ui.key_after(0, X);
    assert!(!ui.shows("!"), "{}", ui.text());

    // The next field is a new question.
    let mut ui = two_on_their_way();
    ui.app
        .on_message(needs(1, vec![field("One", &["A"]), field("Two", &[])]));
    ui.key(X);
    ui.keys("1");
    assert!(ui.shows("Two"), "{}", ui.text());
    assert!(!ui.shows("!"), "{}", ui.text());
}

/// The user has gone on, so what was said about the last key is old.
#[test]
fn a_click_or_a_paste_takes_the_words_away() {
    let mut ui = two_on_their_way();
    ui.app.on_message(ways(1, &TWO));
    ui.key(X);
    assert!(ui.shows("! Press 1-2"), "{}", ui.text());
    ui.click(TWO[1]);
    assert!(!ui.shows("!"), "{}", ui.text());
    ui.key(X);
    assert!(ui.shows("! Press Enter, Up, Down or Esc."), "{}", ui.text());

    let with_text = |after: &dyn Fn(&mut Ui)| {
        let mut form = Ui::demo();
        form.command(":sprint create");
        let mut field_of_jira = two_on_their_way();
        let fields = vec![field("Reason", &[])];
        field_of_jira.app.on_message(needs(1, fields));
        for mut ui in [form, field_of_jira] {
            ui.key_after(0, ENTER);
            assert!(ui.shows(&too_soon("Enter")), "{}", ui.text());
            after(&mut ui);
            assert!(!ui.shows("too soon"), "{}", ui.text());
        }
    };
    with_text(&|ui| assert_eq!(ui.app.on_paste("because"), []));
    with_text(&|ui| {
        let (sign, row) = ui.place_of(" > ");
        assert_eq!(ui.mouse(LEFT, (sign + 3, row)), []);
    });
}

/// It asks for dates and texts of its own, one after another.
#[test]
fn the_form_of_a_sprint_says_it_too() {
    let mut ui = Ui::demo();
    ui.command(":sprint create");
    assert_eq!(ui.blind_key(X), []);
    assert!(ui.shows("! That key came too soon. Type it again."));
    let mut ui = Ui::demo();
    ui.command(":sprint create");
    assert_eq!(ui.blind_key(ENTER), []);
    assert!(ui.shows(&too_soon("Enter")), "{}", ui.text());
    assert_eq!(ui.key_after(399, ENTER), []);
    assert!(ui.shows(&too_soon("Enter")), "{}", ui.text());
    ui.keys("S");
    assert!(!ui.shows("too soon"), "{}", ui.text());
}
