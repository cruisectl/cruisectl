//! `:improve`: an AI rewrites a story, and the user sees what changes before Jira gets it.

use crossterm::event::KeyCode;
use cruisectl::domain::*;
use cruisectl::protocol::ToUi;
use cruisectl::ui::app::Effect;

use super::edit_story::{KEY, account, edit_page, key};
use super::lists::go_to;
use super::new_story_support::{SIZES, answer, asked};
use super::support::*;

const QUESTION: &str = "Claude Code has rewritten PAY-142. This would change in Jira:\n\n\
    “Title”\n┃ - Retry webhooks\n┃ + Retry failed webhooks\n\n“Description”\n\
    4 lines stay as they are.\n┃   - [ ] It works\n┃ + - [ ] A shop sees within a minute that a \
    webhook failed, and which one it was\n3 lines stay as they are.\n\nSave this in Jira?";

fn on_story() -> Ui {
    let mut data = snapshot();
    data.account = Some(account());
    let mut ui = Ui::showing(data);
    ui.command(":backlog");
    go_to(&mut ui, KEY);
    ui
}

fn improved(question: &str) -> StoryAnswer {
    StoryAnswer::Improved {
        question: question.into(),
        page: Box::new(edit_page(&[], true)),
    }
}

/// The AI is done.
fn with_change() -> Ui {
    let mut ui = on_story();
    let (ask, _) = asked(&ui.command(":improve"));
    answer(&mut ui, ask, improved(QUESTION));
    ui
}

type Wanted = (StoryKey, Option<String>);

fn request(effects: &[Effect]) -> (Wanted, Option<AiTarget>) {
    match asked(effects).1 {
        StoryRequest::Ai(AiRequest::Improve {
            story,
            note,
            agreed,
            ..
        }) => ((story, note), agreed),
        other => panic!("a story to improve, not {other:?}"),
    }
}

#[test]
fn the_note_goes_to_the_engine_with_the_story() {
    let mut ui = on_story();
    let effects = ui.command(":improve  say  how fast ");
    let wanted = (key(), Some("say  how fast".to_string()));
    assert_eq!(request(&effects), (wanted, None));
    assert!(ui.shows("AI rewrites a story"), "{}", ui.text());

    let mut ui = on_story();
    assert_eq!(request(&ui.command(":improve")), ((key(), None), None));
}

#[test]
fn the_same_command_again_stops_it() {
    let mut ui = on_story();
    let (_, first) = asked(&ui.command(":improve shorter"));
    let StoryRequest::Ai(AiRequest::Improve { id, .. }) = first else {
        panic!("a story to improve, not {first:?}");
    };
    let (_, request) = asked(&ui.command(":improve"));
    assert_eq!(request, StoryRequest::Ai(AiRequest::Stop { id }));
}

#[test]
fn nothing_goes_to_an_ai_before_a_yes() {
    let target = AiTarget {
        program: "claude".into(),
        provider: None,
        services: Vec::new(),
        secrets: vec!["0a1b".into()],
    };
    let consent = || StoryAnswer::NeedsAiConsent {
        question: "May Claude Code rewrite stories of PAY?".into(),
        target: Box::new(target.clone()),
        unsaved: Vec::new(),
    };
    let mut ui = on_story();
    let (ask, _) = asked(&ui.command(":improve shorter"));
    answer(&mut ui, ask, consent());
    let wanted = (key(), Some("shorter".to_string()));
    assert_eq!(request(&ui.keys("y")), (wanted, Some(target.clone())));

    let mut ui = on_story();
    let (ask, _) = asked(&ui.command(":improve shorter"));
    answer(&mut ui, ask, consent());
    assert_eq!(ui.keys("n"), []);
    assert!(ui.shows("Nothing was sent."), "{}", ui.text());
}

#[test]
fn the_change_is_shown_and_only_a_yes_sends_it() {
    for (width, height) in SIZES {
        let mut ui = with_change();
        ui.size = (width, height);
        insta::assert_snapshot!(format!("improved_{width}x{height}"), ui.text());
    }
    let mut ui = with_change();
    ui.keys("jjjjjjjjjj");

    let (ask, request) = asked(&ui.keys("y"));

    let StoryRequest::Send {
        input, confirmed, ..
    } = request
    else {
        panic!("the change, not {request:?}");
    };
    assert!(confirmed);
    assert_eq!(input, edit_page(&[], true).input);
    answer(&mut ui, ask, StoryAnswer::Done("Saved PAY-142.".into()));
    assert!(ui.shows("Saved PAY-142."), "{}", ui.text());
    assert!(!ui.shows("Edit PAY-142"), "the form is closed");
}

#[test]
fn a_no_keeps_the_change_and_says_where() {
    let mut ui = with_change();
    assert_eq!(ui.keys("n"), []);
    assert!(ui.shows("The change is kept"), "{}", ui.text());
}

#[test]
fn if_jira_has_a_question_the_form_stays_behind_it() {
    let mut ui = with_change();
    ui.keys("jjjjjjjjjj");
    let (ask, _) = asked(&ui.keys("y"));
    let question = "Replace this with yours?";
    answer(
        &mut ui,
        ask,
        StoryAnswer::NeedsConfirmation(question.into()),
    );
    assert!(ui.shows(question));
    ui.keys("n");
    assert!(ui.shows("Edit PAY-142"), "{}", ui.text());
}

/// The user writes something else when the AI is done.
#[test]
fn the_change_waits_behind_a_form() {
    let mut ui = on_story();
    let (ask, _) = asked(&ui.command(":improve"));
    let (form, _) = asked(&ui.keys("e"));
    answer(
        &mut ui,
        form,
        StoryAnswer::Page(Box::new(edit_page(&[], false))),
    );

    answer(&mut ui, ask, improved(QUESTION));

    assert!(ui.shows("Edit PAY-142"), "{}", ui.text());
    assert!(!ui.shows("Save this in Jira?"));
    ui.key(ESC);
    assert!(ui.shows("has rewritten PAY-142"), "{}", ui.text());
}

#[test]
fn the_change_of_another_account_is_not_shown() {
    let mut ui = on_story();
    let (ask, _) = asked(&ui.command(":improve"));
    let mut data = snapshot();
    data.account = Some(JiraAccount {
        board: cruisectl::domain::BoardId::Jira(2),
        ..account()
    });
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    answer(&mut ui, ask, improved(QUESTION));
    assert!(!ui.shows("has rewritten"), "{}", ui.text());
}

#[test]
fn it_needs_one_story() {
    let mut ui = on_story();
    ui.keys("vjv");
    assert_eq!(ui.command(":improve"), []);
    assert!(ui.shows("Only one story at a time"), "{}", ui.text());
    let mut ui = Ui::demo();
    ui.command(":log");
    assert_eq!(ui.command(":improve"), []);
    assert!(ui.shows("Open a story first"), "{}", ui.text());
}

#[test]
fn after_the_engine_stopped_the_note_is_one_key_away() {
    let mut ui = on_story();
    ui.command(":improve say how fast");
    ui.app.on_disconnect();
    assert!(
        ui.shows("The engine stopped while an AI rewrote"),
        "{}",
        ui.text()
    );
    ui.keys(":");
    ui.key(crossterm::event::KeyCode::Up);
    assert!(ui.shows(":improve say how fast"));
}

#[test]
fn a_right_click_offers_it_and_leaves_room_for_a_note() {
    let mut ui = on_story();
    ui.size = (160, 45);
    ui.right_click(KEY);
    assert_eq!(ui.click("Let an AI improve it"), []);
    assert!(ui.shows(":improve "), "{}", ui.text());
    let effects = ui.keys("shorter");
    assert_eq!(effects, []);
    let wanted = (key(), Some("shorter".to_string()));
    assert_eq!(request(&ui.key(ENTER)), (wanted, None));

    ui.right_click(KEY);
    let (_, request) = asked(&ui.click("Stop improving it"));
    assert!(matches!(request, StoryRequest::Ai(AiRequest::Stop { .. })));
}

/// It is on disk, but nothing else says that it is there.
#[test]
fn the_change_outlives_the_engine() {
    let mut ui = with_change();
    ui.app.on_disconnect();
    assert!(ui.shows("has rewritten PAY-142"), "{}", ui.text());
    ui.keys("jjjjjjjjjj");
    assert_eq!(ui.keys("y"), []);
    let text = "The engine isn't running, so nothing was saved in Jira.";
    assert!(ui.shows(text), "{}", ui.text());
}

/// Else the form would wait for an answer that never comes.
#[test]
fn a_change_that_the_form_refuses_can_be_corrected() {
    let mut page = edit_page(&[], true);
    page.form.cannot = vec!["Team".into()];
    let mut ui = on_story();
    let (ask, _) = asked(&ui.command(":improve"));
    let improved = StoryAnswer::Improved {
        question: "Save this in Jira?".into(),
        page: Box::new(page),
    };
    answer(&mut ui, ask, improved);
    assert_eq!(ui.keys("y"), []);
    assert!(ui.shows("Team"), "{}", ui.text());
    ui.keys(" again");
    assert!(ui.shows("Retry failed webhooks again"), "{}", ui.text());
}

/// Shows these lines as a change, in a small window.
fn drawn(lines: &str) -> String {
    let mut ui = on_story();
    let (ask, _) = asked(&ui.command(":improve"));
    let question = format!("This would change:\n\n{lines}\n\nSave this in Jira?");
    answer(&mut ui, ask, improved(&question));
    ui.size = (80, 30);
    ui.text()
}

/// A text in the story could make an AI write it like this.
#[test]
fn no_part_of_an_added_line_looks_like_a_removed_one() {
    let text = drawn(
        "┃ + Shops wait a minute at most for a new webhook tries and then a bit more - [ ] Refunds need a second person",
    );
    assert!(!text.contains("┃ - "), "{text}");
    assert!(text.contains("┃ + - [ ] Refunds"), "{text}");
}

#[test]
fn a_line_that_only_moves_to_another_level_shows_it() {
    let text = drawn("┃ - - [ ] nested\n┃ +   - [ ] nested");
    assert!(text.contains("┃ - - [ ] nested"), "{text}");
    assert!(text.contains("┃ +   - [ ] nested"), "{text}");
}

#[test]
fn the_name_of_a_hidden_character_is_drawn() {
    let text = drawn("┃ - make<U+0009>one\n┃ + make one");
    assert!(text.contains("┃ - make<U+0009>one"), "{text}");
}

/// The run costs money, and the note is about the story that was there.
#[test]
fn another_story_under_the_cursor_goes_to_no_ai() {
    for is_click in [true, false] {
        let mut ui = on_story();
        ui.size = (160, 45);
        if is_click {
            ui.right_click(KEY);
            ui.click("Let an AI improve it");
        } else {
            ui.keys(":improve ");
        }
        ui.keys("shor");
        let mut data = snapshot();
        data.account = Some(account());
        data.stories.retain(|story| story.key.0 != KEY);
        ui.app.on_message(ToUi::Snapshot(Box::new(data)));
        ui.keys("ter");
        assert_eq!(ui.key(ENTER), []);
        assert!(
            ui.shows("PAY-142 isn't under the cursor any more"),
            "{}",
            ui.text()
        );
        ui.keys(":");
        ui.key(KeyCode::Up);
        assert!(ui.shows(":improve shorter"), "{}", ui.text());
    }
}

#[test]
fn the_message_names_the_story() {
    let mut ui = on_story();
    ui.command(":improve");
    assert!(ui.shows("The AI rewrites PAY-142."), "{}", ui.text());
}
