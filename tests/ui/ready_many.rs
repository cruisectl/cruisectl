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
        secrets: Vec::new(),
    }
}

/// What the engine should read and count. That costs nothing.
fn counted(request: StoryRequest) -> ManyStories {
    match request {
        StoryRequest::Ai(AiRequest::CountChecks { of, .. }) => of,
        other => panic!("a count of checks, not {other:?}"),
    }
}

/// What the user has agreed to.
fn agreed(request: StoryRequest) -> (Vec<StoryKey>, AiTarget) {
    match request {
        StoryRequest::Ai(AiRequest::CheckMany {
            stories, agreed, ..
        }) => (stories, agreed),
        other => panic!("a check of several stories, not {other:?}"),
    }
}

fn both() -> ManyStories {
    ManyStories::Selected(vec![key("PAY-160"), key("PAY-161")])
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

    assert_eq!(counted(request), both());
    assert!(ui.shows("Reading stories"), "{}", ui.text());
    new_story::answer(&mut ui, ask, question(&["PAY-161"]));
    assert!(ui.shows(QUESTION), "{}", ui.text());
    // The program may be allowed already, so the yes is only about these.
    assert!(ui.shows("Allow the checks  "), "{}", ui.text());
    // Only what the question is about may cost something.
    let (_, request) = asked(&ui.keys("y"));
    assert_eq!(agreed(request), (vec![key("PAY-161")], target()));
    assert!(ui.shows("Checking stories"), "{}", ui.text());

    let mut ui = selected();
    let (ask, _) = asked(&ui.command(":ready"));
    new_story::answer(&mut ui, ask, question(&["PAY-161"]));
    assert_eq!(ui.keys("n"), []);
    assert!(ui.shows("Nothing was sent."), "{}", ui.text());
    assert!(!ui.shows("Reading stories"), "{}", ui.text());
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

/// The engine knows what the sprint has, and what of it couldn't be read.
#[test]
fn the_sprint_of_the_story_under_the_cursor_is_checked() {
    let mut ui = on_backlog(snapshot(), "PAY-164");

    let (ask, request) = asked(&ui.command(":ready sprint"));

    assert_eq!(counted(request), ManyStories::Sprint(43));
    new_story::answer(&mut ui, ask, question(&["PAY-164"]));
    let (_, request) = asked(&ui.keys("y"));
    assert_eq!(agreed(request).0, [key("PAY-164")]);
}

#[test]
fn from_the_backlog_the_active_sprint_is_checked() {
    let mut ui = on_backlog(snapshot(), "PAY-160");

    let (_, request) = asked(&ui.command(":ready sprint"));

    assert_eq!(counted(request), ManyStories::Sprint(42));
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
    assert_eq!(counted(request), both());

    let mut ui = on_backlog(snapshot(), "PAY-164");
    ui.size = (100, 45);
    ui.right_click("PAY-164");
    let (_, request) = asked(&ui.click("Check the whole sprint"));
    assert_eq!(counted(request), ManyStories::Sprint(43));
}

/// It would only say that there is nothing to check.
#[test]
fn the_menu_offers_no_check_that_would_be_for_nothing() {
    let mut ui = on_backlog(snapshot(), "PAY-142");
    ui.size = (100, 45);
    ui.right_click("PAY-142");
    assert!(!ui.shows("Check the whole sprint"), "begun: {}", ui.text());

    let mut ui = on_backlog(snapshot(), "PAY-160");
    ui.size = (100, 45);
    ui.right_click("PAY-160");
    assert!(ui.shows("Check if it's ready"), "{}", ui.text());
    let text = ui.text();
    assert!(
        !text.contains("Check the whole sprint"),
        "no sprint: {text}"
    );

    let mut ui = on_backlog(snapshot(), "PAY-142");
    ui.keys("v");
    go_to(&mut ui, "PAY-151");
    ui.keys("v");
    ui.size = (100, 45);
    ui.right_click("PAY-151");
    assert!(!ui.shows("Check if they are ready"), "{}", ui.text());
}

#[test]
fn a_story_whose_sprint_is_read_now_is_not_checked_on_its_own() {
    let mut ui = on_backlog(snapshot(), "PAY-164");
    ui.command(":ready sprint");

    assert_eq!(ui.command(":ready"), [], "it is one of them");

    go_to(&mut ui, "PAY-160");
    let (_, request) = asked(&ui.command(":ready"));
    assert!(matches!(request, StoryRequest::Ai(AiRequest::Check { .. })));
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
