//! A closed form says that its text is kept once that is true, and a new window
//! hears of what is left, however slow the disk is.

use cruisectl::domain::*;
use cruisectl::protocol::ToUi;
use jiff::SignedDuration;

use super::edit_story::{KEY, account, edit_page, form_of, with_edit};
use super::support::*;
use super::{new_story_support as stories, posts_support as posts};

const DISK: &str = "The disk is full.";
const SAVING: &str = "Saving...";
const UNKNOWN: &str = "It's unclear whether your last words were saved.";

/// Each kind of form with a text, just closed: the number of its save, and what it
/// says at the end.
fn closed() -> Vec<(Ui, u64, &'static str)> {
    let mut post = posts::form();
    post.keys("Half a tho");
    let (post_ask, _) = posts::asked(&posts::close(&mut post));

    let mut story = stories::form();
    story.keys("Pay by card");
    let (story_ask, _) = stories::asked(&posts::close(&mut story));

    let mut edit = form_of(edit_page(&[], false));
    edit.keys("!");
    let (edit_ask, _) = stories::asked(&posts::close(&mut edit));

    vec![
        (post, post_ask, "Kept as a draft."),
        (story, story_ask, "Kept as a draft."),
        (edit, edit_ask, "Kept, but PAY-142 isn't changed"),
    ]
}

/// The draft of one of these forms as the engine shows it once it is saved.
fn draft(kept: &str, is_story: bool) -> Snapshot {
    if kept.contains(KEY) {
        let mut data = with_edit(EditStage::Writing);
        data.account = Some(account());
        data
    } else if is_story {
        stories::unsaved(&[(7, None, UnsavedStage::Writing)])
    } else {
        posts::unsent(PostStage::Writing)
    }
}

/// The engine's answer to a save. Nobody else asked with this number.
fn answer(ui: &mut Ui, ask: u64, failed: Option<&str>, moved: Option<&str>) {
    let moved = moved.map(String::from);
    let (post, story) = match failed {
        Some(why) => (
            PostAnswer::NotSent {
                id: posts::ID,
                why: why.into(),
            },
            StoryAnswer::NotSent {
                id: stories::ID,
                why: why.into(),
            },
        ),
        None => (
            PostAnswer::Kept {
                id: posts::ID,
                version: posts::SAVED,
                moved: moved.clone(),
            },
            StoryAnswer::Kept {
                id: stories::ID,
                version: stories::SAVED,
                remarks: Vec::new(),
                moved,
            },
        ),
    };
    posts::answer(ui, ask, post);
    stories::answer(ui, ask, story);
}

#[test]
fn a_closed_form_says_kept_once_it_is_saved() {
    for (at, (mut ui, ask, kept)) in closed().into_iter().enumerate() {
        assert!(ui.bottom().contains(SAVING), "{}", ui.bottom());
        assert!(!ui.shows("Kept"), "{}", ui.text());
        posts::receive(&mut ui, draft(kept, at == 1));
        answer(&mut ui, ask, None, None);
        assert!(ui.bottom().contains(kept), "{}", ui.bottom());
    }
}

/// The text went to the engine by itself, but the disk has not answered yet.
#[test]
fn a_form_closed_during_a_save_waits_for_it() {
    let mut post = posts::form();
    post.keys("Half a tho");
    let (post_ask, _) = posts::asked(&posts::tick(&mut post, 1));
    let mut story = stories::form();
    story.keys("Pay by card");
    let (story_ask, _) = stories::asked(&stories::tick(&mut story, 1));

    for (mut ui, ask, is_story) in [(post, post_ask, false), (story, story_ask, true)] {
        assert_eq!(posts::close(&mut ui), []);
        assert!(!ui.shows("Kept"), "{}", ui.text());
        posts::receive(&mut ui, draft("", is_story));
        answer(&mut ui, ask, None, None);
        assert!(ui.bottom().contains("Kept as a draft."), "{}", ui.bottom());
    }
}

#[test]
fn a_form_that_is_saved_says_kept_at_once() {
    let mut post = posts::form();
    post.keys("Half a tho");
    let (post_ask, _) = posts::asked(&posts::tick(&mut post, 1));
    let mut story = stories::form();
    story.keys("Pay by card");
    let (story_ask, _) = stories::asked(&stories::tick(&mut story, 1));

    // The engine shows a draft before it answers.
    for (mut ui, ask, is_story) in [(post, post_ask, false), (story, story_ask, true)] {
        posts::receive(&mut ui, draft("", is_story));
        answer(&mut ui, ask, None, None);
        assert_eq!(posts::close(&mut ui), []);
        assert!(ui.bottom().contains("Kept as a draft."), "{}", ui.bottom());
    }
}

/// The message is about both, so it waits for the slower one.
#[test]
fn two_closed_forms_say_kept_once_both_are_saved() {
    for is_story_first in [false, true] {
        let mut ui = posts::form();
        ui.keys("Half a tho");
        let (post_ask, _) = posts::asked(&posts::close(&mut ui));
        ui.command(":backlog");
        let (ask, _) = stories::asked(&ui.keys("w"));
        let page = StoryAnswer::Page(Box::new(stories::page()));
        stories::answer(&mut ui, ask, page);
        ui.keys("Pay by card");
        let (story_ask, _) = stories::asked(&posts::close(&mut ui));
        let mut data = draft("", true);
        data.posts = draft("", false).posts;
        posts::receive(&mut ui, data);

        let mut order = [post_ask, story_ask];
        if is_story_first {
            order.reverse();
        }
        answer(&mut ui, order[0], None, None);
        assert!(ui.bottom().contains(SAVING), "{}", ui.bottom());
        answer(&mut ui, order[1], None, None);
        assert!(ui.bottom().contains("Kept as a draft."), "{}", ui.bottom());
    }
}

/// The same draft can be open in two windows.
#[test]
fn a_comment_that_another_window_sends_is_not_called_kept() {
    let sent = [
        (PostStage::Sending, "This is still on its way to Jira."),
        (PostStage::Arrived, "Jira has it, or it was thrown away."),
    ];
    for (stage, says) in sent {
        let mut ui = posts::form();
        ui.keys("Half a tho");
        let (ask, _) = posts::asked(&posts::tick(&mut ui, 1));
        posts::receive(&mut ui, draft("", false));
        answer(&mut ui, ask, None, None);
        posts::receive(&mut ui, posts::unsent(stage));
        assert_eq!(posts::close(&mut ui), []);
        assert!(!ui.shows("Who sees it"), "it is closed: {}", ui.text());
        assert!(ui.bottom().contains(says), "{}", ui.bottom());
    }
}

/// The text was saved by itself, but the disk was full, and then it was sent.
#[test]
fn a_comment_closed_while_it_is_sent_is_saved_if_it_was_not_before() {
    let mut ui = posts::form();
    ui.keys("Half a tho");
    let (ask, _) = posts::asked(&posts::tick(&mut ui, 1));
    posts::asked(&ui.ctrl('s'));
    answer(&mut ui, ask, Some(DISK), None);

    let effects = ui.key(ESC);

    assert!(matches!(
        posts::asked(&effects).1,
        PostRequest::Keep(post) if post.input.text == "Half a tho"
    ));
    assert!(ui.bottom().contains(SAVING), "{}", ui.bottom());
}

/// Nobody knows whether the engine had it, and the next one has to.
#[test]
fn a_save_that_got_lost_with_the_engine_is_done_again() {
    let mut ui = posts::form();
    ui.keys("Half a tho");
    posts::asked(&posts::tick(&mut ui, 1));
    ui.app.on_disconnect();
    ui.app.on_message(same_version());
    let again = posts::typed(&posts::tick(&mut ui, 5));
    assert_eq!(again.input.text, "Half a tho");
}

/// Without a new word, but only the memory of the engine has the old ones.
#[test]
fn closing_saves_a_comment_again_that_is_not_on_the_disk() {
    let mut ui = posts::form();
    ui.keys("Half a tho");
    let (ask, _) = posts::asked(&posts::tick(&mut ui, 1));
    let mut data = posts::unsent(PostStage::Writing);
    data.posts[0].is_on_disk = false;
    posts::receive(&mut ui, data);
    answer(&mut ui, ask, None, None);
    let again = posts::typed(&posts::close(&mut ui));
    assert_eq!(again.input.text, "Half a tho");
}

/// Nothing was typed, but the user wanted to send it.
#[test]
fn a_refused_comment_is_kept_although_nothing_was_typed() {
    let mut page = posts::page(PostKind::Edit("32".into()));
    page.input.text = "I will look.".into();
    let mut ui = posts::form_with(page);
    let (ask, _) = posts::asked(&ui.ctrl('s'));
    answer(&mut ui, ask, Some("Jira refused it."), None);
    let saved = posts::typed(&posts::close(&mut ui));
    assert_eq!(saved.input.text, "I will look.");
}

/// The one after it has the same words and more.
#[test]
fn only_the_last_save_of_a_closed_comment_counts() {
    let mut ui = posts::form();
    ui.keys("Half");
    let (first, _) = posts::asked(&posts::tick(&mut ui, 1));
    ui.keys(" a tho");
    let (last, _) = posts::asked(&posts::close(&mut ui));
    posts::receive(&mut ui, draft("", false));
    answer(&mut ui, first, Some(DISK), None);
    assert!(ui.bottom().contains(SAVING), "{}", ui.bottom());
    answer(&mut ui, last, None, None);
    assert!(ui.bottom().contains("Kept as a draft."), "{}", ui.bottom());
}

/// Another window was faster with the same text.
#[test]
fn a_late_save_of_what_another_window_sends_is_not_called_kept() {
    let mut ui = posts::form();
    ui.keys("Half a tho");
    let (ask, _) = posts::asked(&posts::close(&mut ui));
    posts::receive(&mut ui, posts::unsent(PostStage::Sending));
    answer(&mut ui, ask, None, None);
    let says = "This is still on its way to Jira.";
    assert!(ui.bottom().contains(says), "{}", ui.bottom());
}

/// Its form is closed, so nobody answers the question, and nothing goes to Jira.
#[test]
fn a_question_about_a_closed_comment_leaves_a_draft() {
    let mut ui = posts::form();
    ui.keys("It works.");
    let (ask, _) = posts::asked(&ui.ctrl('s'));
    ui.key(ESC);
    let question = PostAnswer::Ask {
        id: posts::ID,
        question: "Replace it?".into(),
        agree: posts::AGREE,
        audience: None,
    };
    posts::answer(&mut ui, ask, question);
    assert!(!ui.shows("Replace it?"), "{}", ui.text());
    assert!(ui.bottom().contains("Kept as a draft."), "{}", ui.bottom());
}

#[test]
fn an_engine_that_ends_while_a_comment_is_sent_leaves_a_doubt() {
    let mut ui = posts::form();
    ui.keys("It works.");
    posts::asked(&ui.ctrl('s'));
    ui.key(ESC);
    ui.app.on_disconnect();
    let says = "It's unclear whether Jira has your comment.";
    assert!(ui.bottom().contains(says), "{}", ui.bottom());
}

/// The engine has little to do while somebody types.
#[test]
fn a_comment_is_saved_twice_a_second_at_most() {
    let mut ui = posts::form();
    ui.keys("Half");
    let (ask, _) = posts::asked(&posts::tick(&mut ui, 1));
    answer(&mut ui, ask, None, None);
    ui.keys(" a tho");
    let later = |millis| now() + SignedDuration::from_millis(millis);
    assert_eq!(ui.app.on_tick(later(1_400)), []);
    let effects = ui.app.on_tick(later(1_500));
    assert_eq!(posts::typed(&effects).input.text, "Half a tho");
}

#[test]
fn a_save_that_failed_is_never_called_kept() {
    for (mut ui, ask, _) in closed() {
        answer(&mut ui, ask, Some(DISK), None);
        assert!(ui.bottom().contains(DISK), "{}", ui.bottom());
        assert!(ui.bottom().contains("Not saved"), "{}", ui.bottom());
        posts::close(&mut ui);
        assert!(!ui.shows("Kept") && !ui.shows(SAVING), "{}", ui.text());
    }
}

#[test]
fn a_text_that_became_a_draft_of_its_own_says_so() {
    for (mut ui, ask, _) in closed() {
        answer(&mut ui, ask, None, Some("It is on its own now."));
        assert!(ui.bottom().contains("It is on its own"), "{}", ui.bottom());
        posts::close(&mut ui);
        assert!(!ui.shows("Kept") && !ui.shows(SAVING), "{}", ui.text());
    }
}

#[test]
fn an_engine_that_ends_during_the_last_save_leaves_a_doubt() {
    for (mut ui, ask, _) in closed() {
        ui.app.on_disconnect();
        assert!(ui.bottom().contains(UNKNOWN), "{}", ui.bottom());
        posts::close(&mut ui);
        answer(&mut ui, ask, None, None);
        assert!(!ui.shows("Kept"), "{}", ui.text());
    }

    // It has said that this one is saved.
    for (mut ui, ask, _) in closed() {
        answer(&mut ui, ask, None, None);
        ui.app.on_disconnect();
        assert!(!ui.shows(UNKNOWN), "{}", ui.text());
    }
}

/// `:unsent` and the board show only what belongs to the account of now.
#[test]
fn a_text_kept_for_another_account_says_so() {
    for (mut ui, ask, _) in closed() {
        let mut data = snapshot();
        data.account = Some(JiraAccount {
            site: "other.example".into(),
            email: "me@other.example".into(),
            board: cruisectl::domain::BoardId::Jira(9),
        });
        posts::receive(&mut ui, data);
        // The change of the account is news too, and it goes first.
        posts::close(&mut ui);
        answer(&mut ui, ask, None, None);
        let kept = "Kept as a draft, in its own account.";
        assert!(ui.bottom().contains(kept), "{}", ui.bottom());
    }
}

const LEFT: &str = "1 comment or log entry isn't in Jira yet";

/// A window that starts now, and the draft of a comment that was begun this many
/// seconds later.
fn window(later: i64) -> (Ui, Snapshot) {
    let mut ui = Ui::fresh();
    ui.app.on_message(same_version());
    ui.app.on_tick(now());
    posts::receive(&mut ui, snapshot());
    assert!(!ui.shows(LEFT), "{}", ui.text());
    let mut data = posts::unsent(PostStage::Writing);
    data.posts[0].since = now() + SignedDuration::from_secs(later);
    (ui, data)
}

/// The window before this one was closed while the disk still wrote.
#[test]
fn a_draft_from_before_is_told_although_it_comes_late() {
    let (mut ui, data) = window(-5);
    posts::receive(&mut ui, data.clone());
    assert!(ui.bottom().contains(LEFT), "{}", ui.bottom());

    ui.key(ESC);
    posts::receive(&mut ui, data);
    assert!(!ui.shows(LEFT), "only once: {}", ui.text());
}

#[test]
fn a_draft_that_is_being_written_is_not_told() {
    let (mut ui, data) = window(5);
    posts::receive(&mut ui, data);
    assert!(!ui.shows(LEFT), "{}", ui.text());
}

/// It was told as a draft from before, and Jira refuses it later.
#[test]
fn a_draft_from_before_is_told_again_when_it_fails() {
    let (mut ui, data) = window(-5);
    posts::receive(&mut ui, data.clone());
    ui.key(ESC);
    for stage in [PostStage::Sending, PostStage::Refused("No.".into())] {
        assert!(!ui.shows(LEFT), "{}", ui.text());
        let mut next = data.clone();
        next.posts[0].stage = stage;
        ui.app.on_message(ToUi::Snapshot(Box::new(next)));
    }
    assert!(ui.bottom().contains(LEFT), "{}", ui.bottom());
}
