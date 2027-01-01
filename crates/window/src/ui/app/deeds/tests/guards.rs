//! What a form and its deed leave alone, and what they never do twice.

use super::texts::{kept, open, with};
use super::*;
use crate::domain::fixtures::pr as pr_of;
use crate::domain::{Answered, Deed, KeptText, MadeItem, RemarkId};
use crate::protocol::PROTOCOL;

const FORM: &str = "text=<";

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

#[test]
fn a_key_from_before_the_form_was_there_does_not_close_it() {
    let mut ui = Ui::empty();
    ui.gets(ToUi::Snapshot(Box::new(data(alex()))));
    ui.app
        .show_form(Box::new(Probe::default()), Some(alex().id));
    assert_eq!(ui.app.on_key(KeyCode::Esc.into(), ui.now), []);
    ui.shows(FORM);
    ui.key(KeyCode::Esc);
    assert!(!ui.text().contains(FORM));
}

#[test]
fn the_key_to_try_again_does_nothing_if_all_went_well() {
    let mut ui = Ui::new();
    assert_eq!(ui.press(ctrl('r')), []);
}

#[test]
fn a_form_that_goes_aside_says_what_becomes_of_its_text() {
    let mut ui = Ui::sent("Thanks");
    ui.key(KeyCode::Esc);
    ui.shows("This goes on. If it doesn't work, your text comes back.");
}

/// Each question costs GitHub's limit.
#[test]
fn what_is_on_its_way_is_not_asked_for_twice() {
    let mut ui = Ui::new();
    ui.press(ctrl('l'));
    let (first, _) = ui.asks_to_read(0).expect("a question");
    ui.press(ctrl('n'));
    assert_eq!(ui.asks_to_read(0), None);
    ui.look(first, Ok(talk()));
    ui.shows("seen=1");

    // What is here is old by now.
    ui.press(ctrl('n'));
    assert!(ui.asks_to_read(0).is_some());
}

/// Nobody had said yes, so GitHub can't have it.
#[test]
fn a_deed_that_waits_for_a_question_is_not_unclear() {
    let mut ui = Ui::sent("Thanks");
    ui.app.on_disconnect();
    assert!(!ui.text().contains("Nobody knows"));
    ui.shows("text=<Thanks>");
}

#[test]
fn an_answer_that_nobody_knows_says_so() {
    let mut ui = Ui::sent("Thanks");
    ui.answer(ActionOutcome::NeedsFields(Vec::new()));
    ui.shows("The engine asked something that this version doesn't know.");
}

/// Whoever writes one is there already, or went somewhere else meanwhile.
#[test]
fn a_comment_does_not_open_its_pull_request() {
    let mut ui = Ui::sent("Thanks");
    let item = MadeItem::Comment {
        pr: pr(),
        id: RemarkId("IC_1".into()),
    };
    ui.answer(ActionOutcome::Made {
        text: "Commented on shop/pay#87.".into(),
        item: Some(item),
        is_whole: true,
    });
    let snapshot = Snapshot {
        prs: vec![pr_of(87)],
        ..data(alex())
    };
    assert_eq!(snapshot.prs[0].id, pr());
    ui.gets(ToUi::Snapshot(Box::new(snapshot)));
    assert!(ui.app.detail.is_none());
}

/// The next key was meant for the text.
#[test]
fn a_question_about_another_deed_waits_behind_the_open_form() {
    let mut ui = Ui::sent("Thanks");
    ui.key(KeyCode::Esc);
    open(&mut ui);
    ui.types("Hi");
    ui.answer(ActionOutcome::NeedsConfirmation("Send it?".into()));
    ui.shows("text=<Hi>");
    ui.types("y");
    ui.shows("text=<Hiy>");
}

#[test]
fn a_no_to_the_word_says_that_nothing_was_changed() {
    let mut ui = asks_for_a_word("Type production to go on.");
    ui.key(KeyCode::Esc);
    ui.shows("Nothing was changed.");
}

/// GitHub never gets it, so nothing is missing there.
#[test]
fn a_reason_that_is_back_says_nothing_about_github() {
    let reason = KeptText {
        deed: Deed::Answer {
            pr: pr(),
            remark: RemarkId("IC_1".into()),
            answer: Answered::Rejected("Half a rea".into()),
            edited: None,
        },
        ..kept(7, "")
    };
    let mut ui = with(vec![reason]);
    ui.app
        .show_form(Box::new(Probe::for_reasons()), Some(alex().id));
    ui.shows("text=<Half a rea>");
    ui.shows("Your last text is back.");
    assert!(!ui.text().contains("GitHub."));
}

/// The engine still has it as it was.
#[test]
fn a_kept_text_that_was_emptied_goes_only_after_a_yes() {
    let mut ui = with(vec![kept(7, "Hi")]);
    open(&mut ui);
    ui.key(KeyCode::Backspace);
    ui.key(KeyCode::Backspace);
    ui.shows("text=<>");
    ui.key(KeyCode::Esc);
    ui.shows("Throw your text away?");
}

#[test]
fn the_engine_hears_nothing_of_a_text_that_it_never_had() {
    let mut ui = Ui::new();
    ui.types("Hi");
    ui.key(KeyCode::Esc);
    assert_eq!(ui.key(KeyCode::Char('y')), []);
    assert!(!ui.text().contains(FORM));
}

/// Otherwise the form would wait for an answer that never comes.
#[test]
fn a_question_about_notes_ends_at_once_without_an_engine() {
    let mut ui = Ui::new();
    ui.app.on_disconnect();
    assert_eq!(ui.press(ctrl('d')), []);
    ui.app.on_tick(ui.now);
    ui.shows("drafts=1");
}

#[test]
fn the_texts_from_before_are_told_once() {
    const TOLD: &str = "One of your texts may not be on GitHub.";
    let snapshot = || Snapshot {
        texts: vec![kept(7, "Hello")],
        ..data(alex())
    };
    let mut ui = with(snapshot().texts);
    ui.shows(TOLD);
    ui.app.front.messages.inform("Something else.");
    ui.gets(ToUi::Snapshot(Box::new(snapshot())));
    assert!(!ui.text().contains(TOLD));
}

/// The next key was meant for the question.
#[test]
fn nothing_opens_behind_a_question() {
    let mut ui = Ui::sent("Thanks");
    ui.answer(made::opened());
    let other = Question::leave("Something is on its way.", Leaving::ForGood);
    ui.app.front.dialogs.push_front(other.into());
    ui.gets(made::with_new_pr());
    assert!(!made::is_open(&mut ui));
}

/// They did that before the answer came, so they are somewhere else by now.
#[test]
fn nothing_opens_while_the_user_types_a_command_or_reads_the_help() {
    for key in [':', '?'] {
        let mut ui = Ui::sent("Thanks");
        ui.key(KeyCode::Esc);
        ui.key(KeyCode::Char(key));
        ui.answer(made::opened());
        ui.gets(made::with_new_pr());
        assert!(!made::is_open(&mut ui), "{key}");
    }
}

#[test]
fn a_click_opens_what_was_made_in_front_of_the_help() {
    let mut ui = Ui::sent("Thanks");
    ui.key(KeyCode::Esc);
    ui.key(KeyCode::Char('?'));
    ui.answer(made::opened());
    ui.gets(made::with_new_pr());
    ui.click("Opened shop/pay#99.");
    assert!(made::is_open(&mut ui));
    ui.shows("A new one");
}

/// The engine has the text, but GitHub may not.
#[test]
fn quitting_asks_about_a_text_without_a_form() {
    let mut ui = Ui::new();
    ui.key(KeyCode::Esc);
    ui.app
        .deed_part()
        .send_new(Some(alex().id), comment("Hi").into());
    ui.answer(question());
    assert_eq!(ui.click("Post").len(), 1);
    assert_eq!(quit::quit(&mut ui), []);
    ui.shows(quit::ASKS);

    // Without the engine, nobody will ever say what became of it.
    let mut ui = Ui::new();
    ui.key(KeyCode::Esc);
    ui.app
        .deed_part()
        .send_new(Some(alex().id), comment("Hi").into());
    ui.answer(question());
    ui.click("Post");
    ui.app.on_disconnect();
    assert_eq!(quit::quit(&mut ui), [Effect::Quit]);
}

/// It is on disk, and the next engine still knows of it.
#[test]
fn what_github_has_taken_stays_aside_and_keeps_nobody() {
    let mut ui = ended::taken();
    assert_eq!(quit::quit(&mut ui), [Effect::Quit]);

    let mut ui = ended::taken();
    ui.app.on_disconnect();
    assert!(!ui.text().contains(FORM));
}

#[test]
fn an_open_form_waits_for_nothing_from_an_engine_that_is_gone() {
    let mut ui = Ui::new();
    ui.press(ctrl('d'));
    ui.app.on_disconnect();
    ui.app.on_tick(ui.now);
    ui.shows("drafts=1");

    let mut ui = Ui::new();
    ui.press(ctrl('l'));
    ui.asks_to_read(0).expect("a question");
    ui.app.on_disconnect();
    ui.gets(ToUi::Welcome {
        protocol: PROTOCOL,
        version: env!("CARGO_PKG_VERSION").into(),
        busy: 0,
    });
    ui.gets(ToUi::Snapshot(Box::new(data(alex()))));
    assert!(ui.asks_to_read(0).is_some());
}

/// Nobody had asked for it a second time.
#[test]
fn what_was_made_opens_only_once() {
    let mut ui = Ui::sent("Thanks");
    ui.answer(made::opened());
    ui.gets(made::with_new_pr());
    assert!(made::is_open(&mut ui));
    ui.gets(ToUi::Snapshot(Box::new(data(alex()))));
    assert!(!made::is_open(&mut ui));
    ui.gets(made::with_new_pr());
    assert!(!made::is_open(&mut ui));
}

/// The key was meant for what the user saw at that time.
#[test]
fn a_key_from_before_a_form_came_back_does_not_close_it() {
    let mut ui = Ui::sent("Thanks");
    ui.key(KeyCode::Esc);
    let outcome = ActionOutcome::Failed("No connection.".into());
    ui.gets(ToUi::Outcome { id: 1, outcome });
    assert_eq!(ui.app.on_key(KeyCode::Esc.into(), ui.now), []);
    ui.shows("text=<Thanks>");
}

/// Or the same text could be sent twice.
#[test]
fn the_end_of_an_earlier_try_says_nothing_about_the_next_one() {
    let mut ui = ended::taken();
    ui.gets(ToUi::Snapshot(Box::new(ended::ended(50, false))));
    ui.shows("text=<Thanks>");
    ui.key(KeyCode::Enter);
    ui.key(KeyCode::Esc);
    assert!(!ui.text().contains(FORM));
    ui.gets(ToUi::Snapshot(Box::new(ended::ended(50, false))));
    assert!(!ui.text().contains(FORM), "it is on its way");
}

/// A yes must never send what another question was about.
#[test]
fn an_answer_belongs_to_the_deed_with_its_number() {
    let mut ui = Ui::sent("Thanks");
    ui.key(KeyCode::Esc);
    open(&mut ui);
    ui.types("Hi");
    assert_eq!(ui.key(KeyCode::Enter), sends(2, "Hi", Consent::None));
    ui.gets(ToUi::Outcome {
        id: 2,
        outcome: question(),
    });
    ui.text();
    assert_eq!(ui.key(KeyCode::Char('y')), sends(2, "Hi", Consent::Yes));
}
