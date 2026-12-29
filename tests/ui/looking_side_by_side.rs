//! What several stories in view read from GitHub. The engine answers only the last question.

use cruisectl::domain::*;
use cruisectl::protocol::ToUi;

use super::detail_support::{detail, pr_id, story};
use super::lists::open;
use super::reading::at;
use super::split_support::Split;
use super::support::*;

/// PAY-148 and PAY-142 with their Changes, the last one with the focus. They are side by
/// side, or each in a tab of its own. Nothing was asked about them yet.
fn two(is_side_by_side: bool) -> Ui {
    let mut split = Split::new((220, 50));
    for (index, name) in ["PAY-148", "PAY-142"].into_iter().enumerate() {
        if index > 0 {
            split.list_beside(if is_side_by_side { 'v' } else { 't' });
        }
        split.keys(&format!("/{name}"));
        split.key(ENTER);
        split.keys("gs");
    }
    let mut ui = split.ui;
    let (there, back) = if is_side_by_side {
        ("h", "l")
    } else {
        ("gt", "gt")
    };
    ui.keys("4");
    window(&mut ui, there);
    ui.keys("4");
    window(&mut ui, back);
    ui
}

/// Without a tick, unlike [`Split::window`].
fn window(ui: &mut Ui, keys: &str) {
    ui.ctrl('w');
    ui.keys(keys);
}

type Question = (u64, Subject);

fn changes(number: u32) -> Subject {
    Subject::Changes(pr_id(number))
}

fn talk(number: u32) -> Subject {
    Subject::Talk(pr_id(number))
}

fn hints(number: u32) -> Subject {
    Subject::Hints(pr_id(number))
}

#[track_caller]
fn asks_for(ui: &mut Ui, seconds: i64, wanted: &Subject) -> Question {
    let question = ui.looks_for(at(seconds)).expect("a question");
    assert_eq!(question.1, *wanted, "at {seconds}");
    question
}

fn split(number: u32) -> Subject {
    Subject::Split(pr_id(number))
}

/// All that this tab reads, in the order of the questions.
fn all() -> [Subject; 8] {
    [
        changes(88),
        talk(88),
        hints(88),
        split(88),
        changes(90),
        talk(90),
        hints(90),
        split(90),
    ]
}

fn reply(ui: &mut Ui, (ask, at): Question) {
    let answer = look_in_demo(&at);
    let answer = answer.map(Box::new).map_err(|error| error.to_string());
    ui.app.on_message(ToUi::Look { ask, at, answer });
}

#[test]
fn pull_requests_side_by_side_are_read_one_after_the_other() {
    let mut ui = two(true);
    for wanted in all() {
        let question = asks_for(&mut ui, 1, &wanted);
        assert_eq!(ui.looks_for(at(1)), None, "{wanted:?} waits for its answer");
        reply(&mut ui, question);
    }
    assert!(!ui.shows("Loading..."), "{}", ui.text());
    assert_eq!(ui.looks_for(at(2)), None, "all of it is read");
}

/// Each answer takes longer than the time until the next regular question.
#[test]
fn slow_answers_keep_nothing_from_being_read() {
    let mut ui = two(true);
    for (wanted, seconds) in all().iter().cycle().zip((1..200).step_by(25)) {
        let question = asks_for(&mut ui, seconds, wanted);
        reply(&mut ui, question);
    }
}

/// The neighbor still shows what it has.
#[test]
fn a_page_that_nobody_has_read_goes_before_the_update_of_its_neighbor() {
    let mut ui = two(true);
    for wanted in all() {
        let question = asks_for(&mut ui, 1, &wanted);
        reply(&mut ui, question);
    }
    asks_for(&mut ui, 30, &changes(88));
    window(&mut ui, "h");
    ui.keys("6");

    let (ask, about) = ui.looks_for(at(31)).expect("a question");
    assert!(matches!(about, Subject::Failure { .. }), "{about:?}");
    assert_eq!(ui.looks_for(at(60)), None, "nothing goes before that");
    reply(&mut ui, (ask, about));

    asks_for(&mut ui, 61, &talk(88));
    assert!(!ui.shows("Loading..."), "{}", ui.text());
}

#[test]
fn a_pull_request_in_another_tab_is_asked_for_again_once_it_shows() {
    let mut ui = two(false);
    asks_for(&mut ui, 1, &changes(88));
    window(&mut ui, "gt");
    // This question ends the one before.
    asks_for(&mut ui, 2, &changes(90));

    window(&mut ui, "gt");

    asks_for(&mut ui, 3, &changes(88));
}

#[test]
fn reload_is_offered_only_for_a_failure_in_view() {
    for is_side_by_side in [true, false] {
        let mut ui = two(is_side_by_side);
        let (ask, at) = asks_for(&mut ui, 1, &changes(88));
        let answer = Err("GitHub can't be reached.".into());
        ui.app.on_message(ToUi::Look { ask, at, answer });
        assert!(ui.shows("R Reload"), "{}", ui.text());

        window(&mut ui, if is_side_by_side { "h" } else { "gt" });

        assert_eq!(ui.shows("R Reload"), is_side_by_side, "{}", ui.text());
    }
}

/// The form asks before anything behind it.
#[test]
fn a_form_leaves_no_neighbor_without_an_answer() {
    let mut ui = two(true);
    for wanted in [changes(88), talk(88), hints(88), split(88)] {
        let question = asks_for(&mut ui, 1, &wanted);
        reply(&mut ui, question);
    }
    asks_for(&mut ui, 2, &changes(90));
    ui.command(":merge");
    asks_for(&mut ui, 3, &Subject::MergePlan(pr_id(88)));

    ui.key(ESC);

    asks_for(&mut ui, 4, &changes(90));
}

#[test]
fn a_tab_that_was_left_too_early_is_asked_for_again_at_once() {
    let mut ui = detail(snapshot(), story(148));
    ui.keys("6");
    let (_, failure) = ui.looks_for(at(1)).expect("a question");
    ui.keys("4");
    asks_for(&mut ui, 2, &changes(90));

    ui.keys("6");

    asks_for(&mut ui, 3, &failure);
}

#[test]
fn the_screen_behind_a_story_asks_again_after_the_return() {
    let mut ui = open(":pipelines", snapshot());
    ui.size = (100, 24);
    let (_, failure) = ui.looks_for(at(1)).expect("a question");
    ui.key(ENTER);
    ui.keys("4");
    assert!(ui.looks_for(at(2)).is_some(), "{}", ui.text());

    ui.key(ESC);

    asks_for(&mut ui, 3, &failure);
}

/// Far more than are kept of what no page shows.
#[test]
fn a_page_with_many_failed_runs_asks_once_for_each() {
    let mut snapshot = snapshot();
    let failed = snapshot.runs.iter().find(|run| run.state.has_failed());
    let failed = failed.expect("a failed run").clone();
    snapshot.runs.extend((1000..1025).map(|id| Run {
        id,
        series: format!("series {id}"),
        ..failed.clone()
    }));
    let mut ui = detail(snapshot, story(148));
    ui.keys("6");

    let mut asked = Vec::new();
    while let Some((ask, at)) = ui.looks_for(at(1)) {
        assert!(!asked.contains(&at), "again: {at:?}");
        asked.push(at.clone());
        let answer = Err("GitHub can't be reached.".into());
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }

    assert!(asked.len() >= 25, "{asked:?}");
}
