//! `:ready` for several stories: the user knows the price first, sees how far it is, and can
//! end it from any window.

use crossterm::event::KeyCode;
use cruisectl::domain::*;

use super::detail_support::show;
use super::lists::go_to;
use super::new_story_support as new_story;
use super::ready::{asked, key, on_backlog, site};
use super::support::*;

const QUESTION: &str = "Check 2 stories with Claude Code?";

fn target() -> AiTarget {
    AiTarget {
        program: "claude".into(),
        provider: None,
        services: Vec::new(),
    }
}

/// What the engine was asked to check, and whether the user has agreed.
fn many(request: StoryRequest) -> (Vec<StoryKey>, Option<AiTarget>) {
    match request {
        StoryRequest::Ai(AiRequest::CheckMany {
            stories, agreed, ..
        }) => (stories, agreed),
        other => panic!("a check of several stories, not {other:?}"),
    }
}

fn question(stories: &[&str]) -> StoryAnswer {
    StoryAnswer::NeedsChecks {
        question: QUESTION.into(),
        target: Box::new(target()),
        stories: stories.iter().map(|name| key(name)).collect(),
    }
}

/// With the cursor on the first of two stories that nobody has started.
fn selected() -> Ui {
    let mut ui = on_backlog(snapshot(), "PAY-160");
    ui.keys("vjv");
    ui
}

fn checking(done: usize, all: usize) -> Snapshot {
    Snapshot {
        checks: Some(ChecksUnderWay { done, all }),
        ..snapshot()
    }
}

#[test]
fn the_selected_stories_are_checked_only_after_a_yes_to_the_price() {
    let mut ui = selected();

    let (ask, request) = asked(&ui.command(":ready"));

    let both = vec![key("PAY-160"), key("PAY-161")];
    assert_eq!(many(request), (both, None));
    assert!(ui.shows("Reading stories"), "{}", ui.text());
    new_story::answer(&mut ui, ask, question(&["PAY-161"]));
    assert!(ui.shows(QUESTION), "{}", ui.text());
    // Only what the question is about may cost something.
    let (_, request) = asked(&ui.keys("y"));
    assert_eq!(many(request), (vec![key("PAY-161")], Some(target())));
    assert!(ui.shows("Checking stories"), "{}", ui.text());

    let mut ui = selected();
    let (ask, _) = asked(&ui.command(":ready"));
    new_story::answer(&mut ui, ask, question(&["PAY-161"]));
    assert_eq!(ui.keys("n"), []);
    assert!(ui.shows("Nothing was sent."), "{}", ui.text());
    assert!(!ui.shows("Reading stories"), "{}", ui.text());
}

#[test]
fn stories_that_have_begun_are_left_out_and_named() {
    let mut data = snapshot();
    let begun = data.stories.iter().find(|one| one.key.0 == "PAY-142");
    let status = begun.expect("a story").status.clone();
    let mut stories = data.stories.iter_mut();
    stories
        .find(|one| one.key.0 == "PAY-161")
        .expect("a story")
        .status = status;
    let mut ui = on_backlog(data, "PAY-160");
    ui.keys("vjv");

    let (ask, request) = asked(&ui.command(":ready"));

    assert_eq!(many(request).0, [key("PAY-160")]);
    new_story::answer(&mut ui, ask, question(&["PAY-160"]));
    assert!(
        ui.shows("1 of the 2 selected stories has started already"),
        "{}",
        ui.text()
    );
}

#[test]
fn a_selection_of_begun_stories_asks_nothing() {
    let mut ui = on_backlog(snapshot(), "PAY-142");
    ui.keys("v");
    go_to(&mut ui, "PAY-151");
    ui.keys("v");

    assert_eq!(ui.command(":ready"), []);

    assert!(ui.shows("have started already"), "{}", ui.text());
}

/// The words of the user and the questions are about one story.
#[test]
fn the_other_commands_still_need_one_story() {
    for command in [":ready yes", ":ready no", ":ready ask"] {
        let mut ui = selected();
        assert_eq!(ui.command(command), []);
        assert!(ui.shows("one story at a time"), "{}", ui.text());
    }
}

#[test]
fn the_sprint_of_the_story_under_the_cursor_is_checked() {
    let mut ui = on_backlog(snapshot(), "PAY-164");

    let (ask, request) = asked(&ui.command(":ready sprint"));

    // In the order of the sprint.
    assert_eq!(many(request), (vec![key("PAY-163"), key("PAY-164")], None));
    new_story::answer(&mut ui, ask, question(&["PAY-164"]));
    assert!(
        ui.shows("Sprint 43 has 2 stories that nobody has started."),
        "{}",
        ui.text()
    );
}

#[test]
fn from_the_backlog_the_active_sprint_is_checked() {
    let mut data = snapshot();
    let mut stories = data.stories.iter_mut();
    let sub_task = stories.find(|one| one.key.0 == "PAY-158").expect("a story");
    sub_task.sub_task_of = Some(key("PAY-155"));
    let mut ui = on_backlog(data, "PAY-160");

    let (_, request) = asked(&ui.command(":ready sprint"));

    let (stories, _) = many(request);
    assert_eq!(stories, [key("PAY-155"), key("PAY-157")]);
}

#[test]
fn without_one_clear_sprint_nothing_is_guessed() {
    let mut data = snapshot();
    for sprint in &mut data.sprints {
        sprint.active = true;
    }
    let mut ui = on_backlog(data, "PAY-160");

    assert_eq!(ui.command(":ready sprint"), []);

    assert!(
        ui.shows("Go to a story of the sprint first"),
        "{}",
        ui.text()
    );
}

#[test]
fn every_window_shows_how_far_the_checks_are_and_can_end_them() {
    let mut ui = on_backlog(checking(2, 5), "PAY-160");
    assert!(ui.shows("Checking story 3 of 5"), "{}", ui.text());

    let (_, request) = asked(&ui.command(":ready stop"));
    assert_eq!(request, StoryRequest::Ai(AiRequest::StopChecks));

    ui.size = (100, 45);
    ui.right_click("PAY-160");
    let (_, request) = asked(&ui.click("Stop all checks"));
    assert_eq!(request, StoryRequest::Ai(AiRequest::StopChecks));
}

#[test]
fn a_second_list_waits_for_the_first() {
    let mut ui = on_backlog(checking(0, 2), "PAY-160");
    assert_eq!(ui.command(":ready sprint"), []);
    assert!(ui.shows("already"), "{}", ui.text());

    // Before the first answer, only this window knows of it.
    let mut ui = selected();
    ui.command(":ready");
    assert_eq!(ui.command(":ready"), []);
    assert!(ui.shows("already"), "{}", ui.text());
    ui.key(KeyCode::Esc);
    assert_eq!(ui.command(":ready"), [], "it is one of them");
}

#[test]
fn several_can_be_checked_with_the_mouse() {
    let mut ui = selected();
    ui.size = (100, 45);
    ui.right_click("PAY-160");
    assert!(!ui.shows("Check if it's ready"), "{}", ui.text());
    let (_, request) = asked(&ui.click("Check if they are ready"));
    assert_eq!(many(request).0.len(), 2);

    let mut ui = on_backlog(snapshot(), "PAY-164");
    ui.size = (100, 45);
    ui.right_click("PAY-164");
    let (_, request) = asked(&ui.click("Check the whole sprint"));
    assert_eq!(many(request).0.len(), 2);
}

#[test]
fn a_lost_engine_loses_no_paid_check() {
    let mut ui = selected();
    ui.command(":ready");

    ui.app.on_disconnect();

    assert!(
        ui.shows("Type the same again for the rest"),
        "{}",
        ui.text()
    );
}

/// The same keys can be other stories there.
#[test]
fn a_question_about_another_account_is_dropped() {
    let mut ui = on_backlog(site("shop.example"), "PAY-160");
    ui.keys("vjv");
    let (ask, _) = asked(&ui.command(":ready"));

    show(&mut ui, site("other.example"));
    new_story::answer(&mut ui, ask, question(&["PAY-160"]));

    assert!(!ui.shows(QUESTION), "{}", ui.text());
}

/// It would be about a story with the same key there.
#[test]
fn a_list_at_another_site_does_not_hold_up_this_story() {
    let mut ui = on_backlog(site("shop.example"), "PAY-160");
    ui.keys("vjv");
    asked(&ui.command(":ready"));
    show(&mut ui, site("other.example"));
    go_to(&mut ui, "PAY-160");

    let (_, request) = asked(&ui.command(":ready"));

    assert!(matches!(request, StoryRequest::Ai(AiRequest::Check { .. })));
}
