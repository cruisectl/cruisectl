//! What the user changed in Jira shows on the open page at once, and not only with the next
//! regular question.

use cruisectl::domain::*;
use cruisectl::protocol::ActionOutcome;

use super::edit_story::edit_page;
use super::new_story_support::{answer as answer_form, asked as asked_form};
use super::posts_support as posts;
use super::reading::{answer, key, paragraph, reading, whole};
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
fn send_edit(ui: &mut Ui) -> u64 {
    let (ask, _) = asked_form(&ui.keys("e"));
    let page = Box::new(edit_page(&[], false));
    answer_form(ui, ask, StoryAnswer::Page(page));
    ui.keys("!");
    asked_form(&ui.ctrl('s')).0
}

fn saved() -> StoryAnswer {
    StoryAnswer::Done("Saved PAY-142.".into())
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

    let undone = ActionOutcome::Done("Undone: the edit of PAY-142.".into());
    ui.app.on_message(outcome(1, undone));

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
