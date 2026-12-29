//! Several ways to move a story, and fields that Jira needs for it.

use crossterm::event::{KeyCode, MouseEventKind};
use cruisectl::domain::{Action, Choice, FieldAnswer, FieldAsk};
use cruisectl::protocol::{ActionOutcome, ToUi};
use cruisectl::ui::app::Effect;

use super::support::*;

fn choice(via: &str, label: &str) -> Choice {
    Choice {
        via: via.into(),
        label: label.into(),
    }
}

/// Jira's question about the action with this ID.
pub fn ways(id: u64, labels: &[&str]) -> ToUi {
    let options = labels.iter().enumerate();
    let options = options.map(|(index, label)| choice(&format!("{}", 31 + index), label));
    let question = "Which way should PAY-129 go to Done?".into();
    let options = options.collect();
    outcome(id, ActionOutcome::Choose { question, options })
}

/// A field with these values, or for any text if there are none.
pub fn field(name: &str, values: &[&str]) -> FieldAsk {
    let options = values.iter().map(|value| choice(value, value));
    FieldAsk {
        id: name.to_lowercase(),
        name: name.into(),
        options: options.collect(),
    }
}

pub fn needs(id: u64, fields: Vec<FieldAsk>) -> ToUi {
    outcome(id, ActionOutcome::NeedsFields(fields))
}

fn answer(id: &str, value: &str) -> FieldAnswer {
    FieldAnswer {
        id: id.into(),
        value: value.into(),
    }
}

/// The move with the ID 1 once more, now with answers.
pub fn moved(via: Option<&str>, answers: &[(&str, &str)]) -> Vec<Effect> {
    let Action::MoveStory { key, to, .. } = move_story("PAY-129") else {
        unreachable!("a move")
    };
    let action = Action::MoveStory {
        key,
        to,
        via: via.map(Into::into),
        fields: answers.iter().map(|(id, v)| answer(id, v)).collect(),
        exactly: None,
    };
    // A choice is no yes to a question that the engine may have.
    vec![act(1, action, false)]
}

pub const TWO: [&str; 2] = ["Approve", "Skip the review"];

#[test]
fn a_number_or_enter_chooses_a_way() {
    let [j, k, last] = ['j', 'k', 'G'].map(KeyCode::Char);
    let (down, up) = (KeyCode::Down, KeyCode::Up);
    let keys: [(&[KeyCode], &str); 6] = [
        (&[KeyCode::Char('2')], "32"),
        (&[j, ENTER], "31"),
        (&[j, j, ENTER], "32"),
        (&[k, ENTER], "31"),
        (&[down, down, down, up, ENTER], "31"),
        (&[last, k, ENTER], "31"),
    ];
    for (keys, via) in keys {
        let mut ui = two_on_their_way();
        ui.app.on_message(ways(1, &TWO));
        assert!(ui.shows("Which way should PAY-129 go to Done?"));
        assert!(ui.shows("1  Approve"), "{}", ui.text());
        assert!(ui.shows("2  Skip the review"));

        let effects: Vec<Effect> = keys.iter().flat_map(|key| ui.key(*key)).collect();

        assert_eq!(effects, moved(Some(via), &[]), "{keys:?}");
        assert!(!ui.shows("Which way"), "{}", ui.text());
    }
}

/// They were on their way to the board, or to the field before.
#[test]
fn a_key_that_comes_too_soon_is_no_answer() {
    let one = KeyCode::Char('1');
    let mut ui = two_on_their_way();
    ui.app.on_message(ways(1, &TWO));
    ui.keys("j");
    assert!(ui.shows("❯ 1  Approve"), "{}", ui.text());
    let mut ui = two_on_their_way();
    ui.app
        .on_message(needs(1, vec![field("One", &["A"]), field("Two", &["B"])]));
    for key in [one, ENTER] {
        for soon in [0, 1, 399] {
            assert_eq!(ui.key_after(soon, key), [], "{key} after {soon} ms");
            assert!(ui.shows("One"), "{key} after {soon} ms");
        }
    }

    // Each of them starts the wait again.
    ui.key_after(799, KeyCode::Char('j'));
    assert_eq!(ui.key_after(800, ENTER), []);
    assert!(ui.shows("Two"), "{}", ui.text());
    assert_eq!(ui.key_after(399, one), [], "the next field");
    let both = [("one", "A"), ("two", "B")];
    assert_eq!(ui.key_after(799, one), moved(None, &both));

    // `Esc` changes nothing, so it always works.
    ui.app.on_message(ways(2, &TWO));
    assert_eq!(ui.key_after(0, ESC), []);
    assert!(!ui.shows("Which way"));
}

/// Whoever still moves in the list behind it means nothing here.
#[test]
fn keys_for_the_list_behind_choose_no_way() {
    for down in [KeyCode::Down, KeyCode::Char('j')] {
        let mut ui = two_on_their_way();
        ui.app.on_message(ways(1, &TWO));
        for at in [50, 200, 350] {
            ui.key_after(at, down);
            assert!(!ui.shows("❯ 1  Approve"), "{}", ui.text());
            assert!(ui.shows("! That key came too soon."), "{}", ui.text());
        }
        // Each of them starts the wait again.
        assert_eq!(ui.key_after(500, ENTER), []);
        ui.key_after(749, down);
        assert_eq!(ui.key_after(750, ENTER), []);
        ui.key_after(1150, down);
        assert_eq!(ui.key_after(1151, ENTER), moved(Some("31"), &[]));
    }
}

/// In an open story, 1 to 6 are its tabs.
#[test]
fn numbers_for_the_tabs_behind_choose_no_way() {
    let mut ui = two_on_their_way();
    ui.app.on_message(ways(1, &TWO));
    for (at, number) in [(200, '2'), (450, '1'), (700, '2'), (1099, '1')] {
        let sent = ui.key_after(at, KeyCode::Char(number));
        assert_eq!(sent, [], "{number} after {at} ms");
    }
    let sent = ui.key_after(1499, KeyCode::Char('2'));
    assert_eq!(sent, moved(Some("32"), &[]));
}

/// The same key undoes, so somebody presses it for one change after another.
#[test]
fn undoing_on_and_on_skips_nothing() {
    let u = KeyCode::Char('u');
    for question in [ways(2, &TWO), asks(2)] {
        let mut ui = two_on_their_way();
        ui.app.on_message(question);
        for at in [200, 450, 700, 1099] {
            assert_eq!(ui.key_after(at, u), [], "after {at} ms");
            assert!(ui.shows("! That key came too soon."), "{}", ui.text());
        }
        assert_eq!(ui.key_after(1499, u), [act(2, Action::SkipUndo, false)]);
    }
}

/// The rows of the list behind lie where the ways come.
#[test]
fn the_mouse_for_the_list_behind_chooses_no_way() {
    let wheel = (MouseEventKind::ScrollDown, "! The wheel turned too soon.");
    let click = (LEFT, "! That click came too soon.");
    for (kind, why) in [wheel, click] {
        let mut ui = two_on_their_way();
        ui.app.on_message(ways(1, &TWO));
        let place = ui.place_of("Skip the review");
        for at in [100, 300, 699] {
            assert_eq!(ui.blind_mouse(kind, place, at), []);
            assert!(ui.shows(why), "{}", ui.text());
            assert!(!ui.shows("❯ "), "{}", ui.text());
        }
        assert_eq!(ui.key_after(1098, ENTER), []);

        assert_eq!(ui.blind_mouse(kind, place, 1498), []);
        assert!(ui.shows("❯ 2  Skip the review"), "{}", ui.text());
        assert_eq!(ui.key_after(1499, ENTER), moved(Some("32"), &[]));
    }
}

#[test]
fn a_text_is_not_sent_too_soon_but_typing_works() {
    let mut ui = two_on_their_way();
    ui.app.on_message(needs(1, vec![field("Reason", &[])]));

    assert_eq!(ui.key_after(0, ENTER), []);
    assert!(!ui.shows("! Please"), "it wasn't meant for the field");
    ui.key_after(0, KeyCode::Char('x'));
    assert_eq!(ui.key_after(399, ENTER), []);

    // Typing doesn't start the wait again, an early `Enter` does.
    ui.key_after(700, KeyCode::Backspace);
    ui.key_after(701, KeyCode::Char('y'));
    assert_eq!(ui.key_after(798, ENTER), []);
    assert_eq!(ui.key_after(1198, ENTER), moved(None, &[("reason", "y")]));
}

#[test]
fn nothing_is_selected_before_the_user_moves() {
    let mut ui = two_on_their_way();
    ui.app.on_message(ways(1, &TWO));

    assert!(!ui.shows("❯"), "{}", ui.text());
    assert!(!ui.shows("Enter Choose"));
    assert!(ui.shows("1-2 Choose"), "{}", ui.text());
    assert_eq!(ui.key(ENTER), []);
    assert_eq!(ui.key(ENTER), []);
    assert!(ui.shows("Which way"));

    ui.keys("j");
    assert!(ui.shows("Enter Choose"), "{}", ui.text());
}

/// Both keys were pressed over the detail view of a story.
#[test]
fn a_digit_for_a_tab_answers_nothing() {
    let mut ui = Ui::demo();
    ui.command(":board");
    let action = ui.keys("L");
    assert_eq!(action.len(), 1);
    ui.key(ENTER);
    assert!(ui.shows("1 Overview"), "{}", ui.text());
    ui.app.on_message(ways(1, &TWO));

    assert_eq!(ui.key_after(0, KeyCode::Char('2')), []);

    assert!(ui.shows("Which way"), "{}", ui.text());
}

#[test]
fn esc_sends_nothing() {
    for question in [ways(1, &TWO), needs(1, vec![field("Reason", &[])])] {
        let mut ui = two_on_their_way();
        ui.app.on_message(question);

        assert_eq!(ui.key(ESC), []);

        assert_eq!(ui.bottom().trim(), "Nothing was changed.");
        assert!(ui.shows("cursor=0"));
        ui.app.on_message(failed(1, "Too late."));
        assert!(!ui.shows("Too late."), "the action is over");
    }
}

#[test]
fn other_keys_do_nothing_while_choosing() {
    let mut ui = two_on_their_way();
    ui.app.on_message(ways(1, &TWO));

    for key in ["3", "0", "9", "y", "n", ":", "?", "q", "L", "u"] {
        assert_eq!(ui.keys(key), [], "{key}");
        assert!(ui.shows("Which way"), "{key}");
    }
}

#[test]
fn required_fields_are_asked_one_after_another() {
    let mut ui = two_on_their_way();
    let fields = vec![
        field("Resolution", &["Fixed", "Won't do"]),
        field("Reason", &[]),
    ];
    ui.app.on_message(needs(1, fields));

    assert!(ui.shows("(1 of 2)"), "{}", ui.text());
    assert!(ui.shows("Resolution") && !ui.shows("Reason"));
    assert_eq!(ui.keys("2"), []);
    assert!(ui.shows("(2 of 2)"), "{}", ui.text());
    assert!(ui.shows("Reason") && !ui.shows("Won't do"));
    assert_eq!(ui.keys("Nobody 2 needs jt"), []);
    ui.key(BACKSPACE);
    ui.app.on_paste("\u{1b}[2J it\r\n");
    assert!(ui.shows("Nobody 2 needs j[2J it"), "{}", ui.text());
    let words = "Nobody 2 needs j[2J it";

    let expected = moved(None, &[("resolution", "Won't do"), ("reason", words)]);
    assert_eq!(ui.key(ENTER), expected);
}

#[test]
fn a_required_text_cannot_stay_empty() {
    let mut ui = two_on_their_way();
    ui.app.on_message(needs(1, vec![field("Reason", &[])]));

    ui.keys("  ");
    assert_eq!(ui.key(ENTER), []);

    assert!(ui.shows("! Please type something."), "{}", ui.text());
    ui.keys("Yes ");
    assert!(!ui.shows("! Please"));
    assert_eq!(ui.key(ENTER), moved(None, &[("reason", "Yes")]));
}

/// The way that was chosen may need a field.
#[test]
fn a_second_question_keeps_the_first_answer() {
    let mut ui = two_on_their_way();
    ui.app.on_message(ways(1, &TWO));
    ui.keys("2");

    ui.app
        .on_message(needs(1, vec![field("Reason", &[]), field("Team", &["A"])]));
    ui.keys("Old");
    ui.key(ENTER);
    ui.keys("j");
    let both = [("reason", "Old"), ("team", "A")];
    assert_eq!(ui.key(ENTER), moved(Some("32"), &both));

    // Jira did not like one of them.
    ui.app.on_message(needs(1, vec![field("Reason", &[])]));
    ui.keys("New");
    let both = [("team", "A"), ("reason", "New")];
    assert_eq!(ui.key(ENTER), moved(Some("32"), &both));
}

#[test]
fn an_undo_can_be_answered() {
    let undo = |via: Option<&str>, fields| Action::Undo {
        change: CHANGE,
        via: via.map(Into::into),
        fields,
    };
    let mut ui = two_on_their_way();
    ui.app.on_message(ways(2, &TWO));
    let chosen = undo(Some("31"), Vec::new());
    assert_eq!(ui.keys("1"), [act(2, chosen, false)]);

    ui.app
        .on_message(needs(2, vec![field("Resolution", &["Fixed"])]));
    let filled = undo(Some("31"), vec![answer("resolution", "Fixed")]);
    assert_eq!(ui.keys("1"), [act(2, filled, false)]);
}

#[test]
fn nothing_counts_before_the_question_was_drawn() {
    let mut ui = two_on_their_way();
    ui.app.on_message(ways(1, &TWO));
    for key in [KeyCode::Char('1'), ENTER, ESC] {
        assert_eq!(ui.blind_key(key), []);
        ui.app.on_paste("x");
    }
    assert!(ui.shows("Which way"));

    ui.app
        .on_message(needs(2, vec![field("One", &["A"]), field("Two", &["B"])]));
    ui.keys("1");
    assert_eq!(ui.blind_key(KeyCode::Char('1')), [], "the next question");
    assert_eq!(ui.keys("1"), []);
    assert_eq!(ui.blind_key(KeyCode::Char('1')), [], "the next field");
    assert!(ui.shows("Two"), "{}", ui.text());
}

#[test]
fn a_long_list_scrolls_with_the_cursor() {
    let labels: Vec<String> = (1..=300).map(|n| format!("Version {n}.")).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let mut ui = two_on_their_way();
    ui.app
        .on_message(needs(1, vec![field("Fix version", &labels)]));

    assert!(ui.shows("Version 1.") && !ui.shows("Version 20."));
    assert!(ui.shows("of 300"), "{}", ui.text());
    ui.keys("G");
    assert!(ui.shows("Version 300.") && !ui.shows("Version 1."));
    assert_eq!(ui.keys("1"), [], "the first one is out of sight");
    ui.keys("gg");
    assert!(ui.shows("Version 1."));
    ui.ctrl('d');
    ui.ctrl('d');
    ui.ctrl('u');
    ui.keys("kj");
    let picked = moved(None, &[("fix version", "Version 7.")]);
    assert_eq!(ui.key(ENTER), picked);
}

#[test]
fn texts_of_jira_are_cleaned_and_cut() {
    let mut ui = two_on_their_way();
    let long = format!("Skip\u{1b}[31m\n{}", "very ".repeat(200));
    let options = vec![choice("31\n", &long), choice("32", "")];
    let question = format!("Which\u{7} way? {}", "word ".repeat(500));
    ui.app
        .on_message(outcome(1, ActionOutcome::Choose { question, options }));

    let text = ui.text();
    assert!(!text.contains(['\u{1b}', '\u{7}']), "{text}");
    assert!(ui.shows("1  Skip[31m") && ui.shows("…"), "{text}");
    assert!(ui.shows("2  (no name)"), "{text}");
    assert!(ui.shows("Esc Cancel"), "{text}");
    assert_eq!(ui.keys("1"), moved(Some("31\n"), &[]), "Jira's own ID");
}

#[test]
fn a_question_without_a_choice_only_says_so() {
    for question in [ways(1, &[]), needs(1, Vec::new())] {
        let mut ui = two_on_their_way();
        ui.app.on_message(question);

        let text = "Jira needs an answer, but didn't say which. Move the story in Jira.";
        assert_eq!(ui.bottom().trim(), text);
        assert_eq!(ui.keys("1"), []);
    }
}

#[test]
fn an_address_is_counted_behind_a_question() {
    let mut ui = two_on_their_way();
    ui.app.on_message(asks(2));
    assert!(!ui.shows("more)"), "{}", ui.text());
    ui.app.on_no_browser("https://shop.example/browse/PAY-1");
    assert!(ui.shows("Question 2?") && ui.shows("(1 more)"));
}

#[test]
fn a_choice_waits_behind_a_question_and_ends_with_the_engine() {
    let mut ui = two_on_their_way();
    ui.app.on_message(asks(2));
    ui.app.on_message(ways(1, &TWO));
    assert!(ui.shows("Question 2?") && ui.shows("(1 more)"));
    ui.keys("n");
    assert!(ui.shows("Which way"), "{}", ui.text());

    ui.app.on_disconnect();

    assert!(!ui.shows("Which way"));
    assert_eq!(ui.keys("1"), []);
}
