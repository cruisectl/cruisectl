//! What the user changed in Jira shows on the open page at once, and not only with the next
//! regular question.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use cruisectl::domain::*;
use cruisectl::protocol::{ActionOutcome, ToEngine};

use super::edit_story::edit_page;
use super::new_story_support::{answer as answer_form, asked as asked_form};
use super::posts_support as posts;
use super::reading::{answer, key, paragraph, reading, whole};
use super::split_support::Split;
use super::support::*;
use super::way_back::{asked, first, follow};

const OLD: &str = "The old words.";
const NEW: &str = "The new words.";

fn saying(text: &str) -> StoryDetails {
    StoryDetails {
        description: vec![paragraph(text)],
        ..whole(142)
    }
}

/// A change of PAY-142 is on its way to Jira.
pub fn send_edit(ui: &mut Ui) -> u64 {
    let (ask, _) = asked_form(&ui.keys("e"));
    let page = Box::new(edit_page(&[], false));
    answer_form(ui, ask, StoryAnswer::Page(page));
    ui.keys("!");
    asked_form(&ui.ctrl('s')).0
}

pub fn saved() -> StoryAnswer {
    StoryAnswer::Done("Saved PAY-142.".into())
}

fn undone() -> ActionOutcome {
    ActionOutcome::Done("Undone: the edit of PAY-142.".into())
}

/// The engine has read this story.
fn reply(ui: &mut Ui, (ask, about): (u64, StoryKey)) {
    let number = about.0.trim_start_matches("PAY-").parse();
    let number = number.expect("a number");
    answer(ui, ask, number, Ok(whole(number)));
}

/// The tick asks for this story.
#[track_caller]
fn asks_for(ui: &mut Ui, seconds: i64, number: u32) -> (u64, StoryKey) {
    let one = asked(ui, seconds)
        .unwrap_or_else(|| panic!("nothing is asked, not {number}: {}", ui.text()));
    assert_eq!(one.1, key(number), "at {seconds}");
    one
}

/// Without a tick, unlike [`Split::window`].
fn window(ui: &mut Ui, keys: &str) {
    ui.ctrl('w');
    ui.keys(keys);
}

/// Opens this story in the pane with the focus, and the engine answers.
fn open_in_pane(split: &mut Split, number: u32) {
    split.keys(&format!("/PAY-{number}"));
    split.key(ENTER);
    split.keys("gs");
    split.keys("2");
    loop {
        let told = split.told();
        let asked = told.into_iter().rev().find_map(|message| match message {
            ToEngine::Details { ask, key, .. } => Some((ask, key)),
            _ => None,
        });
        let Some(one) = asked else {
            return;
        };
        reply(&mut split.ui, one);
        split.tick();
    }
}

/// PAY-151 and PAY-142 with their texts, the last one with the focus. They are side by
/// side, or each in a tab of its own.
fn two(is_side_by_side: bool) -> Split {
    let mut split = Split::new((220, 50));
    open_in_pane(&mut split, 151);
    split.list_beside(if is_side_by_side { 'v' } else { 't' });
    open_in_pane(&mut split, 142);
    split
}

/// The next tick asks for PAY-142, and the page shows the answer.
fn shows_new_words(ui: &mut Ui, seconds: i64) {
    let (ask, about) = asked(ui, seconds).expect("the story is read again");
    assert_eq!(about, key(142));
    answer(ui, ask, 142, Ok(saying(NEW)));
    assert!(ui.shows(NEW) && !ui.shows(OLD), "{}", ui.text());
}

#[test]
fn a_saved_change_shows_on_the_open_page_at_once() {
    let mut ui = reading(saying(OLD));
    let ask = send_edit(&mut ui);
    assert_eq!(asked(&mut ui, 1), None, "Jira doesn't have it yet");

    answer_form(&mut ui, ask, saved());

    shows_new_words(&mut ui, 2);
    assert_eq!(asked(&mut ui, 3), None, "once is enough");
}

/// Jira can have some of a change, or all of it, although not all went well.
#[test]
fn a_change_that_went_wrong_is_looked_at_too() {
    let page = || Box::new(edit_page(&[], true));
    let answers = [
        StoryAnswer::Replaced(Notice::new("Lena's text was replaced.".into())),
        StoryAnswer::Partly {
            page: page(),
            replaced: None,
        },
        StoryAnswer::NotSent {
            id: page().id,
            why: "Jira's answer got lost. The story has your change of: “Title”.".into(),
        },
        StoryAnswer::Failed("Jira didn't answer.".into()),
    ];
    for ended in answers {
        let mut ui = reading(saying(OLD));
        let ask = send_edit(&mut ui);
        answer_form(&mut ui, ask, ended.clone());
        let about = asked(&mut ui, 2).map(|(_, about)| about);
        assert_eq!(about, Some(key(142)), "{ended:?}");
    }
}

#[test]
fn an_answer_from_before_the_change_does_not_count() {
    let mut ui = reading(saying(OLD));
    let sent = send_edit(&mut ui);
    let (before, _) = asked(&mut ui, 300).expect("a question for all of it");
    answer_form(&mut ui, sent, saved());

    let (after, _) = asked(&mut ui, 301).expect("a question after the change");
    answer(&mut ui, after, 142, Ok(saying(NEW)));
    answer(&mut ui, before, 142, Ok(saying(OLD)));

    assert!(ui.shows(NEW) && !ui.shows(OLD), "{}", ui.text());
}

#[test]
fn an_answer_from_before_a_comment_does_not_count_either() {
    let mut ui = posts::story_with(posts::talk());
    let (ask, _) = posts::asked(&ui.keys("c"));
    let page = Box::new(posts::page(PostKind::Comment));
    posts::answer(&mut ui, ask, PostAnswer::Page(page));
    ui.keys("It works");
    let (sent, _) = posts::asked(&ui.ctrl('s'));
    assert!(asked(&mut ui, 300).is_some(), "a question for all of it");

    posts::answer(&mut ui, sent, PostAnswer::Done("Sent to PAY-142.".into()));

    assert!(asked(&mut ui, 301).is_some(), "one after the comment");
}

#[test]
fn an_undone_change_shows_at_once() {
    let mut ui = reading(saying(OLD));
    ui.app.on_message(can_undo(0, "the edit of PAY-142"));
    assert_eq!(ui.keys("u"), [act(1, undo(), false)]);
    assert_eq!(asked(&mut ui, 1), None, "Jira has the change still");

    ui.app.on_message(outcome(1, undone()));

    shows_new_words(&mut ui, 2);
}

/// The change is saved while the user has gone on to a linked story.
#[test]
fn only_the_changed_story_is_read_again() {
    let mut ui = first(snapshot());
    let sent = send_edit(&mut ui);
    ui.key(ESC);
    follow(&mut ui, 151);
    let (ask, about) = asked(&mut ui, 1).expect("a question for the new page");
    assert_eq!(about, key(151));
    answer(&mut ui, ask, 151, Ok(whole(151)));

    answer_form(&mut ui, sent, saved());
    assert_eq!(asked(&mut ui, 2), None, "PAY-151 hasn't changed");

    ui.key(ESC);
    let about = asked(&mut ui, 3).map(|(_, about)| about);
    assert_eq!(about, Some(key(142)));
}

/// The change is saved while the user has gone back from the story.
#[test]
fn a_changed_story_on_the_way_forward_is_read_again() {
    let mut ui = first(snapshot());
    let sent = send_edit(&mut ui);
    ui.key(ESC);
    ui.key(ESC);
    answer_form(&mut ui, sent, saved());
    ui.app.on_key(
        KeyEvent::new(KeyCode::Right, KeyModifiers::ALT),
        now() + Duration::from_secs(1),
    );
    let about = asked(&mut ui, 2).map(|(_, about)| about);
    assert_eq!(about, Some(key(142)));
}

/// The engine answers only the last question about a story.
#[test]
fn stories_side_by_side_are_read_one_after_the_other() {
    let mut ui = two(true).ui;
    ui.app.on_message(can_undo(0, "the edit of PAY-142"));
    assert_eq!(ui.keys("u"), [act(1, undo(), false)]);
    ui.app.on_message(outcome(1, undone()));

    let first = asks_for(&mut ui, 1, 142);
    assert_eq!(
        asked(&mut ui, 1),
        None,
        "the first one waits for its answer"
    );
    reply(&mut ui, first);
    let second = asks_for(&mut ui, 1, 151);
    reply(&mut ui, second);
    assert_eq!(asked(&mut ui, 2), None, "both are read");
}

#[test]
fn a_saved_story_leaves_its_neighbor_the_answer() {
    let mut ui = two(true).ui;
    let sent = send_edit(&mut ui);
    let own = asks_for(&mut ui, 20, 142);
    reply(&mut ui, own);
    let neighbor = asks_for(&mut ui, 20, 151);

    answer_form(&mut ui, sent, saved());

    assert_eq!(asked(&mut ui, 21), None);
    reply(&mut ui, neighbor);
    asks_for(&mut ui, 21, 142);
}

/// Each answer takes longer than the time until the next regular question.
#[test]
fn a_slow_story_does_not_keep_its_neighbor_waiting() {
    let mut ui = two(true).ui;
    for (seconds, number) in [(20, 142), (45, 151), (70, 142), (95, 151)] {
        let one = asks_for(&mut ui, seconds, number);
        reply(&mut ui, one);
    }
}

#[test]
fn a_story_in_another_tab_asks_again_once_it_shows() {
    let mut ui = two(false).ui;
    asks_for(&mut ui, 20, 142);
    window(&mut ui, "gt");
    let other = asks_for(&mut ui, 21, 151);
    reply(&mut ui, other);

    window(&mut ui, "gt");

    asks_for(&mut ui, 22, 142);
}

/// The change is saved while the user is in another pane, and there it isn't open but under
/// the story that is.
#[test]
fn the_way_back_in_another_pane_is_read_again_too() {
    let mut split = Split::new((220, 50));
    open_in_pane(&mut split, 142);
    let mut ui = split.ui;
    let linked = StoryDetails {
        links: vec![Linked {
            relation: "blocks".into(),
            key: key(151),
            title: "Linked".into(),
            status: "To Do".into(),
        }],
        ..whole(142)
    };
    let (ask, _) = asks_for(&mut ui, 20, 142);
    answer(&mut ui, ask, 142, Ok(linked));
    let sent = send_edit(&mut ui);
    ui.key(ESC);
    follow(&mut ui, 151);
    let next = asks_for(&mut ui, 21, 151);
    reply(&mut ui, next);
    window(&mut ui, "v");
    ui.click("The list of sessions");

    answer_form(&mut ui, sent, saved());

    window(&mut ui, "h");
    assert_eq!(asked(&mut ui, 22), None, "PAY-151 hasn't changed");
    ui.key(ESC);
    asks_for(&mut ui, 23, 142);
}

/// Jira can have it, and the user wants to see whether it does.
#[test]
fn a_comment_that_went_wrong_is_looked_for_too() {
    let page = || Box::new(posts::page(PostKind::Comment));
    let answers = [
        PostAnswer::Failed("Jira's answer got lost.".into()),
        PostAnswer::NotSent {
            id: page().id,
            why: "Jira didn't answer.".into(),
        },
    ];
    for ended in answers {
        let mut ui = posts::story_with(posts::talk());
        let (ask, _) = posts::asked(&ui.keys("c"));
        posts::answer(&mut ui, ask, PostAnswer::Page(page()));
        ui.keys("It works");
        let (sent, _) = posts::asked(&ui.ctrl('s'));
        posts::answer(&mut ui, sent, ended);
        asks_for(&mut ui, 1, 142);
    }
}

/// The story is in another project now. Jira finds it by its old key too.
#[test]
fn a_story_with_a_new_key_is_read_again() {
    let new = StoryKey("OPS-7".into());
    let mut ui = reading(StoryDetails {
        key: new.clone(),
        ..saying(OLD)
    });
    let (ask, _) = asked_form(&ui.keys("e"));
    let mut page = edit_page(&[], false);
    page.edit.as_mut().expect("a change").key = new;
    answer_form(&mut ui, ask, StoryAnswer::Page(Box::new(page)));
    ui.keys("!");
    let (sent, _) = asked_form(&ui.ctrl('s'));

    answer_form(&mut ui, sent, StoryAnswer::Done("Saved OPS-7.".into()));

    asks_for(&mut ui, 1, 142);
}

/// It changes no text, and that would be one more question to Jira for each.
#[test]
fn a_move_asks_for_nothing() {
    let mut ui = super::lists::open(":board", snapshot());
    ui.size = (160, 45);
    ui.click("PAY-142");
    assert_eq!(ui.keys("L").len(), 1, "one action");
    ui.key(ENTER);
    let one = asks_for(&mut ui, 1, 142);
    reply(&mut ui, one);

    ui.app
        .on_message(outcome(1, ActionOutcome::Done("Moved PAY-142.".into())));

    assert_eq!(asked(&mut ui, 2), None);
}
