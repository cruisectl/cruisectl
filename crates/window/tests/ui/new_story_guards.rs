//! What the form of a story leaves alone while it waits, and what it says when it closes.

use cruisectl::domain::{
    AiRequest, AiTarget, BoardId, BoardKind, FoundText, JiraAccount, StoryAnswer, StoryKey,
    StoryRequest, Typing, UnsavedStage,
};
use cruisectl::protocol::{PROTOCOL, ToEngine, ToUi};
use cruisectl::ui::app::Effect;

use jiff::SignedDuration;
use uuid::Uuid;

use super::ai_ideas::suggested;
use super::detail_support::{detail, story};
use super::edit_story::{edit_page, form_of};
use super::new_story::filled;
use super::new_story_support::*;
use super::support::*;

const ASKS: &str = "Asking Jira what a new story needs";

fn refused(ui: &mut Ui, ask: u64) {
    let why = "Jira doesn't take it.".to_string();
    answer(ui, ask, StoryAnswer::NotSent { id: ID, why });
}

fn is_agreed(effects: &[Effect]) -> bool {
    match asked(effects).1 {
        StoryRequest::Send { agreed, .. } => agreed,
        other => panic!("a story, not {other:?}"),
    }
}

#[test]
fn a_key_from_before_the_form_was_there_does_not_close_it() {
    let mut ui = Ui::demo();
    ui.command(":backlog");
    asked(&ui.keys("w"));
    assert_eq!(ui.blind_key(ESC), []);
    assert!(ui.shows(ASKS), "{}", ui.text());
    ui.key(ESC);
    assert!(!ui.shows(ASKS), "{}", ui.text());
}

/// Jira may have the story as it was sent, so nothing in it changes until the answer.
#[test]
fn a_story_on_its_way_takes_no_keys_and_no_clicks() {
    let mut ui = filled();
    ui.click("Title");
    let (ask, _) = asked(&ui.ctrl('s'));
    assert_eq!(ui.keys("xyz"), []);
    assert_eq!(ui.click("Priority"), []);
    assert!(!ui.shows("1  High"), "{}", ui.text());
    refused(&mut ui, ask);
    assert_eq!(typed(&ui.ctrl('s')).title, "Pay by card");
}

#[test]
fn a_page_that_comes_late_is_not_for_the_next_form() {
    let mut ui = Ui::demo();
    ui.command(":backlog");
    let (first, _) = asked(&ui.keys("w"));
    ui.key(ESC);
    asked(&ui.keys("w"));
    answer(&mut ui, first, StoryAnswer::Page(Box::new(page())));
    assert!(ui.shows(ASKS), "{}", ui.text());
}

#[test]
fn a_yes_to_a_problem_does_not_count_for_other_words() {
    let mut ui = filled();
    ui.click("Title");
    let (ask, _) = asked(&ui.ctrl('s'));
    let problems = vec!["Still empty: Why.".to_string()];
    answer(&mut ui, ask, StoryAnswer::NeedsAgreement(problems));
    let sent = ui.keys("y");
    assert!(is_agreed(&sent));
    refused(&mut ui, asked(&sent).0);
    let again = ui.ctrl('s');
    assert!(is_agreed(&again), "nothing has changed");
    refused(&mut ui, asked(&again).0);
    ui.keys("s");
    assert!(!is_agreed(&ui.ctrl('s')));
}

#[test]
fn a_form_without_the_engine_shows_how_to_restart_it() {
    let mut ui = form();
    ui.keys("Pay");
    assert!(ui.shows("Ctrl+s Create"), "{}", ui.text());
    ui.app.on_disconnect();
    assert!(ui.shows("Ctrl+r Restart"), "{}", ui.text());
    assert!(!ui.shows("Ctrl+s Create"), "{}", ui.text());
    ui.app.on_message(welcome(PROTOCOL + 1, "0.0.1", 0));
    assert!(ui.shows("Ctrl+r Restart"), "{}", ui.text());
}

#[test]
fn another_work_type_that_jira_does_not_give_is_said_in_the_form() {
    let mut ui = form();
    ui.keys("Pay");
    ui.key(crossterm::event::KeyCode::Up);
    ui.key(ENTER);
    let (ask, _) = asked(&ui.keys("2"));
    let why = "Jira didn't answer in time.";
    answer(&mut ui, ask, StoryAnswer::Failed(why.into()));
    assert!(ui.shows(why), "{}", ui.text());
    assert!(ui.shows("Ctrl+s Create"), "{}", ui.text());
    assert_eq!(typed(&tick(&mut ui, 1)).title, "Pay");
}

#[test]
fn a_save_on_its_way_is_not_done_twice_when_the_form_closes() {
    let mut ui = form();
    ui.keys("Pay");
    let (ask, _) = asked(&tick(&mut ui, 1));
    let mut data = unsaved(&[(7, None, UnsavedStage::Writing)]);
    data.unsaved[0].is_on_disk = false;
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    assert_eq!(ui.key(ESC), []);
    kept_and_shown(&mut ui, ask);
    assert!(
        ui.bottom().trim_start().starts_with("Kept as a draft."),
        "{}",
        ui.bottom()
    );
}

#[test]
fn a_mistake_that_is_not_kept_is_named() {
    let mut ui = filled();
    ui.click("Due date");
    ui.keys("soon");
    asked(&ui.key(ESC));
    let text = "One thing wasn't kept: Due date has to be a date";
    assert!(ui.shows(text), "{}", ui.text());
}

/// Nobody finds a draft in a sprint that isn't there.
#[test]
fn a_draft_on_a_board_without_sprints_is_only_in_the_list() {
    let mut ui = form();
    let mut data = unsaved(&[(7, None, UnsavedStage::Writing)]);
    data.board = BoardKind::Columns;
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    ui.keys("Pay");
    let (ask, _) = asked(&ui.key(ESC));
    kept(&mut ui, ask);
    assert_eq!(ui.bottom().trim(), "Kept as a draft. It's in :backlog.");
}

#[test]
fn a_question_about_a_story_whose_form_has_closed_says_where_it_is() {
    let mut ui = filled();
    let (ask, _) = asked(&ui.ctrl('s'));
    show(&mut ui, &[(7, None, UnsavedStage::Saving)]);
    show(&mut ui, &[(7, None, UnsavedStage::Writing)]);
    let question = "Create this story? The whole team sees this.".to_string();
    answer(&mut ui, ask, StoryAnswer::NeedsConfirmation(question));
    assert!(
        ui.bottom().trim_start().starts_with("Kept as a draft."),
        "{}",
        ui.bottom()
    );
}

fn typing(effects: &[Effect]) -> Typing {
    match asked(effects).1 {
        StoryRequest::Keep { typing, .. } | StoryRequest::Send { typing, .. } => typing,
        other => panic!("something typed, not {other:?}"),
    }
}

/// A form whose text was still in the user's editor.
fn with_found_text(answer: &str) -> Ui {
    let mut page = page();
    page.found = Some(FoundText {
        file: Uuid::from_u128(9),
        field: None,
        text: "Found words\n".into(),
    });
    let mut ui = form_with(page);
    ui.keys(answer);
    ui
}

#[test]
fn the_engine_hears_only_once_that_a_file_of_the_editor_can_go() {
    let mut ui = with_found_text("y");
    let saved = tick(&mut ui, 1);
    assert_eq!(typing(&saved).edited.len(), 1);
    kept(&mut ui, asked(&saved).0);
    ui.click("Title");
    ui.keys("Pay");
    assert_eq!(typing(&tick(&mut ui, 5)).edited, []);
}

/// Nobody knows whether the engine had it, and the next one has to.
#[test]
fn a_story_whose_save_got_lost_with_the_engine_is_saved_again() {
    let mut ui = with_found_text("y");
    asked(&tick(&mut ui, 1));
    ui.app.on_disconnect();
    ui.app.on_message(same_version());
    assert!(ui.shows("Ctrl+s Create"), "{}", ui.text());
    let again = tick(&mut ui, 5);
    assert_eq!(typed(&again).text, "Found words\n");
    assert_eq!(typing(&again).edited.len(), 1);
}

#[test]
fn a_yes_does_not_count_for_a_draft_of_its_own() {
    let mut ui = filled();
    let (ask, _) = asked(&ui.ctrl('s'));
    let problems = vec!["Still empty: Why.".to_string()];
    answer(&mut ui, ask, StoryAnswer::NeedsAgreement(problems));
    let (ask, _) = asked(&ui.keys("y"));
    refused(&mut ui, ask);
    let (ask, _) = asked(&tick(&mut ui, 5));
    let moved = StoryAnswer::Kept {
        id: Uuid::from_u128(8),
        version: SAVED,
        remarks: Vec::new(),
        moved: Some("Another window has changed this draft.".into()),
    };
    answer(&mut ui, ask, moved);
    assert!(!is_agreed(&ui.ctrl('s')));
}

#[test]
fn what_the_engine_says_about_a_page_is_told() {
    let mut page = page();
    page.notes = vec!["The list of sprints is missing.".into()];
    let ui = form_with(page);
    assert!(ui.shows("The list of sprints is missing."), "{}", ui.text());
}

#[test]
fn a_story_with_a_new_key_is_saved_under_that() {
    let mut page = edit_page(&[], false);
    let new = StoryKey("SHOP-7".into());
    page.edit.as_mut().expect("an edit").key = new.clone();
    let mut ui = form_of(page);
    ui.click("Title");
    ui.keys("x");
    assert_eq!(typing(&tick(&mut ui, 5)).edits, Some(new));
}

/// Jira can have some of the change.
#[test]
fn a_story_is_read_again_after_a_change_that_failed() {
    let reads = |effects: Vec<Effect>| {
        let is_read = |x: &Effect| matches!(x, Effect::Send(ToEngine::Details { .. }));
        effects.iter().any(is_read)
    };
    let mut ui = detail(snapshot(), story(142));
    let (ask, _) = asked(&ui.keys("e"));
    let page = edit_page(&[], false);
    answer(&mut ui, ask, StoryAnswer::Page(Box::new(page)));
    ui.keys("x");
    let (ask, _) = asked(&ui.ctrl('s'));
    assert!(reads(tick(&mut ui, 1)));
    assert!(!reads(tick(&mut ui, 1)), "one is on its way");
    refused(&mut ui, ask);
    assert!(reads(tick(&mut ui, 1)));
}

#[test]
fn a_story_is_saved_once_in_a_while_and_not_at_each_key() {
    let at = |ui: &mut Ui, millis| {
        let now = now() + SignedDuration::from_millis(millis);
        ui.app.on_tick(now)
    };
    let mut ui = form();
    ui.keys("Pay");
    let (ask, _) = asked(&at(&mut ui, 5_000));
    kept(&mut ui, ask);
    ui.keys("x");
    assert_eq!(at(&mut ui, 5_010), []);
    assert_eq!(typed(&at(&mut ui, 7_000)).title, "Payx");
}

/// Whoever sends it wants it, also without a word of their own.
#[test]
fn a_refused_story_is_saved_although_nothing_was_typed() {
    let mut page = page();
    page.input.title = "Pay by card".into();
    let low = serde_json::json!({"id": "low"});
    page.input.fields = [("priority".to_string(), low)].into();
    let mut ui = form_with(page);
    let (ask, _) = asked(&ui.ctrl('s'));
    refused(&mut ui, ask);
    assert_eq!(typed(&tick(&mut ui, 5)).title, "Pay by card");
}

#[test]
fn a_no_to_the_text_of_the_editor_says_that_it_waits() {
    let ui = with_found_text("n");
    let text = "The other text waits. Open this story again to use it.";
    assert_eq!(ui.bottom().trim(), text);
}

/// Only what the engine has shown as saved is surely in the backlog.
#[test]
fn a_note_for_the_ai_that_is_not_on_disk_is_not_called_a_draft() {
    let mut ui = Ui::demo();
    let note = match asked(&ui.command(":ai pay by invoice")).1 {
        StoryRequest::Ai(AiRequest::Write { notes, .. }) => notes[0].id,
        other => panic!("a note, not {other:?}"),
    };
    let mut data = unsaved(&[(7, None, UnsavedStage::AiWrites("An AI".into()))]);
    data.unsaved[0].id = note;
    data.unsaved[0].is_on_disk = false;
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    ui.app.on_disconnect();
    let text = "The engine stopped before your note was saved.";
    assert!(ui.shows(text), "{}", ui.text());
}

#[test]
fn picks_that_got_lost_with_the_engine_can_be_sent_again() {
    let mut ui = suggested();
    let (_, first) = asked(&ui.key(ENTER));
    ui.app.on_disconnect();
    ui.app.on_message(same_version());
    let (_, second) = asked(&ui.key(ENTER));
    assert_eq!(first, second);
}

fn consent() -> StoryAnswer {
    let target = AiTarget {
        program: "claude".into(),
        provider: None,
        services: Vec::new(),
        secrets: Vec::new(),
    };
    StoryAnswer::NeedsAiConsent {
        question: "May Claude Code write stories for PAY?".into(),
        target: Box::new(target),
        unsaved: Vec::new(),
    }
}

/// The user has said no to the first one.
#[test]
fn a_yes_sends_the_note_that_it_was_about() {
    let mut ui = Ui::demo();
    let (ask, _) = asked(&ui.command(":ai pay by invoice"));
    answer(&mut ui, ask, consent());
    ui.keys("n");
    let (ask, _) = asked(&ui.command(":ai pay by card"));
    answer(&mut ui, ask, consent());
    match asked(&ui.keys("y")).1 {
        StoryRequest::Ai(AiRequest::Write { notes, .. }) => {
            assert_eq!(notes[0].text, "pay by card");
        }
        other => panic!("a note, not {other:?}"),
    }
}

#[test]
fn what_is_not_saved_without_the_engine_is_no_problem_once_it_is_back() {
    let mut ui = form();
    ui.keys("Pay");
    ui.app.on_disconnect();
    ui.key(ESC);
    let text = "so the last words aren't saved";
    assert!(ui.shows(text), "{}", ui.text());
    ui.app.on_message(same_version());
    assert!(!ui.shows(text), "{}", ui.text());
}

#[test]
fn another_account_hears_of_its_own_drafts() {
    let mut ui = Ui::demo();
    let data = |site: &str, elsewhere| {
        let mut data = snapshot();
        data.account = Some(JiraAccount {
            site: site.into(),
            email: "me@shop.example".into(),
            board: BoardId::Jira(7),
        });
        data.elsewhere = elsewhere;
        ToUi::Snapshot(Box::new(data))
    };
    ui.app.on_message(data("shop.example", 2));
    assert!(ui.bottom().contains("2 drafts"), "{}", ui.bottom());
    ui.keys("j");
    ui.app.on_message(data("other.example", 1));
    assert!(
        ui.text().contains("1 draft of a new story waits"),
        "{}",
        ui.text()
    );
}

#[test]
fn a_lost_answer_is_told_only_once() {
    let mut ui = filled();
    asked(&ui.ctrl('s'));
    let text = "unclear whether the story was created";
    ui.app.on_disconnect();
    assert!(ui.shows(text), "{}", ui.text());
    ui.app.on_message(same_version());
    for _ in 0..3 {
        ui.keys("x");
    }
    assert!(!ui.shows(text), "{}", ui.text());
    ui.app.on_disconnect();
    assert!(!ui.shows(text), "{}", ui.text());
}
