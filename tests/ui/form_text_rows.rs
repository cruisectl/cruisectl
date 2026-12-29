//! Forms with one text end with the same row as the others, which sends them.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use cruisectl::domain::work::Hold;
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;

use super::detail_support::*;
use super::support::*;
use super::{sending_notes, settling, telling_sessions, work_answers, works_support};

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

const TYPED_BESIDE: &str = "Shift+Tab goes back, Ctrl+s or F2 sends it.";

/// Whoever indents with `Tab` types on without a look, and their `Enter` is a new row.
#[test]
fn after_a_letter_on_the_last_row_enter_sends_nothing() {
    for (what, open) in ALL {
        let mut ui = open();
        ui.keys("One");
        ui.key(ENTER);
        ui.key(TAB);
        assert!(!ui.shows(TYPED_BESIDE), "{what}");
        assert_eq!(ui.keys("nested"), [], "{what}");
        assert_eq!(chosen(&ui), [format!(" ❯ {what}   {TYPED_BESIDE}")]);
        for _ in 0..3 {
            assert_eq!(ui.key(ENTER), [], "{what}\n{}", ui.text());
        }
        assert!(ui.shows(&format!("Ctrl+s {what}")), "{}", ui.text());
        assert!(!ui.shows(&format!("Enter {what}")), "{}", ui.text());

        // A key that moves shows that they know where they are.
        ui.key(KeyCode::Down);
        assert_eq!(chosen(&ui), [format!(" ❯ {what}   {SEND_ROW}")]);
        for typed in [KeyCode::Char(' '), KeyCode::Backspace] {
            ui.key(typed);
            assert_eq!(ui.key(ENTER), [], "{what}, {typed:?}");
            ui.key(KeyCode::BackTab);
            assert!(!ui.shows(TYPED_BESIDE), "{}", ui.text());
            ui.key(TAB);
        }
        assert!(is_sent(&ui.key(ENTER)), "{what}\n{}", ui.text());

        // The keys for it from everywhere always count.
        let mut ui = open();
        ui.keys("One");
        ui.key(TAB);
        ui.keys("x");
        assert!(is_sent(&ui.ctrl('s')), "{what}\n{}", ui.text());
    }
}

#[test]
fn the_keys_find_back_from_the_last_row_to_the_text() {
    for (_, open) in ALL {
        let mut ui = open();
        ui.keys("One");
        ui.key(TAB);
        for back in [KeyCode::Up, TAB, KeyCode::BackTab] {
            ui.keys("a y");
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

/// Then it has no last row.
#[test]
fn in_an_answer_that_nobody_takes_the_keys_go_between_the_text_and_the_notes() {
    let notes = || Some(sending_notes::notes_of(2));
    let mut ui = sending_notes::form(notes());
    ui.keys("Yes");
    let effects = sending_notes::refused_once(&mut ui);
    sending_notes::now_asks(&mut ui, |work| work.hold = Some(Hold::TakenOver));
    works_support::has_notes(&mut ui, &effects, notes());
    assert!(!ui.shows(SEND_ROW), "{}", ui.text());
    for key in [TAB, KeyCode::BackTab] {
        for _ in 0..3 {
            assert_eq!(chosen(&ui), [" ❯ Yes"], "{key:?}\n{}", ui.text());
            ui.key(key);
            assert!(chosen(&ui)[0].contains("Note 1"), "{key:?}\n{}", ui.text());
            ui.key(key);
        }
    }
}

/// A question without an end and all its notes leave the text its rows.
#[test]
fn a_long_text_shows_where_the_keys_are_below_whatever_stands_above_it() {
    let mut ui = sending_notes::form(Some(sending_notes::notes_of(9)));
    let effects = sending_notes::refused_once(&mut ui);
    let why = works_support::push_failed(&"word ".repeat(300));
    sending_notes::now_asks(&mut ui, |work| work.hold = Some(why));
    works_support::has_notes(&mut ui, &effects, Some(sending_notes::notes_of(9)));
    ui.size = (80, 24);
    ui.app.on_paste(&["Row"; 30].join("\n"));
    assert_eq!(chosen(&ui), [" ❯ Row"], "{}", ui.text());
    for _ in 0..30 {
        ui.key(KeyCode::Up);
        assert_eq!(chosen(&ui), [" ❯ Row"], "{}", ui.text());
    }
    assert!(ui.shows("more rows below"), "{}", ui.text());
}

/// Nobody can answer it any more, so its text and its row are gone.
#[test]
fn a_reason_for_what_is_not_asked_any_more_has_no_last_row() {
    for at_send in [false, true] {
        let mut ui = reason();
        ui.keys("Fine by me");
        if at_send {
            ui.key(TAB);
        }
        ui.app
            .on_message(ToUi::Snapshot(Box::new(works_support::one(|_| {}))));
        assert!(ui.shows("This isn't asked any more."), "{}", ui.text());
        assert!(!ui.shows(SEND_ROW), "{}", ui.text());
        assert!(!ui.shows("Fine by me"), "{}", ui.text());
        assert_eq!(ui.key(ENTER), []);
        assert_eq!(ui.ctrl('s'), []);
    }
}

/// The answer to `x` can come when the keys are already on the last row.
#[test]
fn once_the_last_note_for_a_terminal_is_gone_so_is_the_last_row() {
    let mut ui = telling_sessions::form(telling_sessions::given_one());
    let asked = ui.keys("x");
    ui.key(TAB);
    assert!(ui.shows(SEND_ROW), "{}", ui.text());
    let (ask, _) = works_support::draft_ask(&asked);
    let answer = Ok(Some(Box::new(telling_sessions::draft(Vec::new()))));
    ui.app.on_message(ToUi::Draft { ask, answer });
    let before = ui.text();
    assert!(!ui.shows(SEND_ROW), "{before}");
    assert!(!ui.shows("Ctrl+s"), "{before}");
    assert_eq!(ui.key(ENTER), []);
    assert_eq!(ui.text(), before);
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
    let text = [" ❯ Go"];
    let send = [format!(" ❯ Send   {SEND_ROW}")];
    let is_note = |ui: &Ui| matches!(&chosen(ui)[..], [row] if row.contains("Note 1"));

    ui.key(TAB);
    assert_eq!(chosen(&ui), send);
    ui.key(TAB);
    assert!(is_note(&ui), "{}", ui.text());
    ui.key(TAB);
    assert_eq!(chosen(&ui), text);

    ui.key(KeyCode::BackTab);
    assert!(is_note(&ui), "{}", ui.text());
    ui.key(KeyCode::BackTab);
    assert_eq!(chosen(&ui), send);
    ui.key(KeyCode::BackTab);
    assert_eq!(chosen(&ui), text);

    // Whoever typed there and came back later may send it.
    let beside_and_back = [TAB, KeyCode::BackTab];
    for way in [[TAB; 3].as_slice(), &beside_and_back] {
        let mut ui = sending_notes::form(Some(sending_notes::notes_of(2)));
        ui.keys("Go");
        ui.key(TAB);
        ui.keys("x");
        assert_eq!(ui.key(ENTER), [], "{}", ui.text());
        for key in way {
            ui.key(*key);
        }
        assert_eq!(chosen(&ui), send, "{way:?}");
        assert_ne!(ui.key(ENTER), [], "{way:?}\n{}", ui.text());
    }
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
    assert!(!ui.shows("Ctrl+s"), "{}", ui.text());
}
