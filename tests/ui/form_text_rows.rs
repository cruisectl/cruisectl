//! Forms with one text end with the same row as the others, which sends them.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use cruisectl::domain::*;
use cruisectl::protocol::ToEngine;
use cruisectl::ui::app::Effect;

use super::detail_support::*;
use super::support::*;
use super::{sending_notes, settling, telling_sessions, work_answers};

const SEND_ROW: &str = "Ctrl+s or F2";
const TAB: KeyCode = KeyCode::Tab;

/// A comment on a pull request.
fn comment() -> Ui {
    let mut ui = tab_with(snapshot(), pr(85), "5", |_| {});
    ui.keys("c");
    ui
}

/// Why a remark of an AI is wrong.
fn rejection() -> Ui {
    let mut ui = tab_with(snapshot(), pr(90), "5", |_| {});
    ui.click("`to_zoned` fails");
    ui.keys("x");
    ui
}

/// An answer to an agent that builds a story.
fn answer() -> Ui {
    let mut ui = work_answers::gave_up();
    ui.keys("C");
    ui
}

/// Why a weakened check is fine.
fn reason() -> Ui {
    let mut ui = settling::weakened_page(vec![settling::workflow(1)]);
    ui.size.1 = 40;
    ui.text();
    ui.keys("a");
    ui
}

type Case = (&'static str, fn() -> Ui);

const ALL: [Case; 4] = [
    ("Send", comment),
    ("Reject", rejection),
    ("Send", answer),
    ("Send", reason),
];

/// The rows with the sign of the cursor, without the head of the page.
fn chosen(ui: &Ui) -> Vec<String> {
    let rows = ui.lines().into_iter().skip(2);
    let rows = rows.filter(|row| row.contains('❯'));
    rows.map(|row| row.trim_end().to_owned()).collect()
}

/// Whatever it does, only the question for the engine goes out, never a key.
fn is_sent(effects: &[Effect]) -> bool {
    matches!(effects, [Effect::Send(_)])
}

/// Each form gives its text a name that nobody can foresee.
fn without_name(mut effects: Vec<Effect>) -> Vec<Effect> {
    if let [Effect::Send(ToEngine::Do { errand, .. })] = &mut effects[..] {
        errand.text = None;
    }
    effects
}

#[test]
fn each_text_can_be_sent_from_the_last_row() {
    for (what, open) in ALL {
        let written = || {
            let mut ui = open();
            ui.keys("Fine by me");
            ui
        };
        let mut ui = written();
        assert_eq!(chosen(&ui), [" ❯ Fine by me"], "{}", ui.text());
        assert!(ui.shows(&format!("Ctrl+s {what}")), "{}", ui.text());

        assert_eq!(ui.key(TAB), []);
        assert_eq!(chosen(&ui), [format!(" ❯ {what}   {SEND_ROW}")]);
        assert!(ui.shows(&format!("Enter {what}")), "{}", ui.text());

        let sent = without_name(ui.key(ENTER));
        assert!(is_sent(&sent), "{sent:?}\n{}", ui.text());
        assert_eq!(sent, without_name(written().ctrl('s')), "{what}");
        assert_eq!(sent, without_name(written().click(SEND_ROW)), "{what}");
    }
}

#[test]
fn enter_is_held_back_on_the_last_row_until_it_was_seen() {
    for (what, open) in ALL {
        let mut ui = open();
        ui.keys("Fine by me");
        ui.key(TAB);
        assert_eq!(ui.key_after(100, ENTER), [], "{what}, too early");
        let held = KeyEvent::new_with_kind(ENTER, KeyModifiers::NONE, KeyEventKind::Repeat);
        let later = now() + jiff::SignedDuration::from_secs(1);
        assert_eq!(ui.app.on_key(held, later), [], "{what}, held");
        assert!(is_sent(&ui.key(ENTER)), "{what}\n{}", ui.text());
    }
}

/// Whoever types on doesn't look where the keys go.
#[test]
fn letters_on_the_last_row_do_nothing_and_the_keys_find_back_to_the_text() {
    for (what, open) in ALL {
        let mut ui = open();
        ui.keys("One");
        ui.key(TAB);
        let before = ui.text();
        assert_eq!(ui.keys("a y"), [], "{what}");
        assert_eq!(ui.text(), before);

        for back in [KeyCode::Up, TAB, KeyCode::BackTab] {
            ui.key(back);
            ui.keys("!");
            assert!(chosen(&ui)[0].ends_with('!'), "{back:?}\n{}", ui.text());
            ui.key(TAB);
        }
        ui.click("One!!!");
        ui.keys(".");
        assert_eq!(chosen(&ui).len(), 1);
        assert!(chosen(&ui)[0].contains('.'), "{}", ui.text());
    }
}

#[test]
fn enter_in_a_text_begins_a_new_row() {
    for (what, open) in ALL {
        let mut ui = open();
        ui.keys("One");
        assert_eq!(ui.key(ENTER), [], "{what}");
        ui.keys("Two");
        assert_eq!(chosen(&ui), [" ❯ Two"], "{}", ui.text());
    }
}

#[test]
fn the_last_row_sends_no_empty_text() {
    for (what, open) in ALL {
        let mut ui = open();
        ui.key(TAB);
        assert_eq!(ui.key(ENTER), [], "{what}");
        assert!(ui.shows(SEND_ROW), "{}", ui.text());
    }
}

/// A text for the clipboard is never lost, wherever the keys are.
#[test]
fn what_is_pasted_goes_into_the_text_from_the_last_row_too() {
    for (_, open) in ALL {
        let mut ui = open();
        ui.key(TAB);
        assert_eq!(ui.app.on_paste("Pasted"), []);
        assert_eq!(chosen(&ui), [" ❯ Pasted"], "{}", ui.text());
    }
}

#[test]
fn only_a_reason_has_the_row_and_no_other_part_of_its_page() {
    let mut ui = reason();
    assert!(ui.shows(SEND_ROW), "{}", ui.text());
    ui.key(ESC);
    assert!(!ui.shows(SEND_ROW), "{}", ui.text());
}

/// Whoever comes back to a reason goes on with it.
#[test]
fn a_reason_is_opened_again_at_its_text() {
    let mut ui = reason();
    ui.keys("One");
    ui.key(TAB);
    ui.key(ESC);
    ui.keys("a");
    ui.keys(" two");
    assert_eq!(chosen(&ui), [" ❯ One two"], "{}", ui.text());
}

#[test]
fn with_notes_the_keys_go_from_the_text_to_the_last_row_and_to_the_notes() {
    let mut ui = sending_notes::form(Some(sending_notes::notes_of(2)));
    ui.keys("Go");
    let text = " ❯ Go".to_owned();
    let send = format!(" ❯ Send   {SEND_ROW}");
    let is_note = |ui: &Ui| matches!(&chosen(ui)[..], [row] if row.contains("Note 1"));

    ui.key(TAB);
    assert_eq!(chosen(&ui), [send.clone()]);
    ui.key(TAB);
    assert!(is_note(&ui), "{}", ui.text());
    ui.key(TAB);
    assert_eq!(chosen(&ui), [text.clone()]);

    ui.key(KeyCode::BackTab);
    assert!(is_note(&ui), "{}", ui.text());
    ui.key(KeyCode::BackTab);
    assert_eq!(chosen(&ui), [send]);
    ui.key(KeyCode::BackTab);
    assert_eq!(chosen(&ui), [text]);
}

#[test]
fn notes_for_a_terminal_can_be_shown_from_the_last_row() {
    let notes = || telling_sessions::draft(vec![telling_sessions::note(1, "Rename it")]);
    let mut ui = telling_sessions::form(notes());
    let is_note = |ui: &Ui| matches!(&chosen(ui)[..], [row] if row.contains("Rename it"));
    assert!(is_note(&ui), "{}", ui.text());

    for back in [TAB, KeyCode::BackTab, KeyCode::Up] {
        ui.key(TAB);
        assert_eq!(chosen(&ui), [format!(" ❯ Show the message   {SEND_ROW}")]);
        ui.key(back);
        assert!(is_note(&ui), "{back:?}\n{}", ui.text());
    }

    ui.key(TAB);
    let before = ui.text();
    ui.keys("x ");
    assert_eq!(ui.text(), before);
    ui.key_after(100, ENTER);
    assert_eq!(ui.text(), before);
    ui.key(ENTER);
    let with_enter = ui.text();
    let mut ui = telling_sessions::form(notes());
    ui.ctrl('s');
    assert_ne!(with_enter, before);
    assert_eq!(with_enter, ui.text());
}

#[test]
fn without_notes_for_a_terminal_nothing_can_be_sent() {
    let ui = telling_sessions::form(telling_sessions::draft(Vec::new()));
    assert!(!ui.shows(SEND_ROW), "{}", ui.text());
}
