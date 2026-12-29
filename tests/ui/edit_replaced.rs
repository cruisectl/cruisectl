//! A text of somebody else that a change replaced. The engine keeps it until the
//! user has read it, so nothing else may close the question with it.

use crossterm::event::KeyCode;
use cruisectl::domain::{
    BoardId, EditStage, JiraAccount, Notice, StoryAnswer, StoryKey, StoryRequest, quoted,
};
use cruisectl::protocol::{ActionOutcome, ToEngine, ToUi};
use cruisectl::ui::app::Effect;

use super::edit_story::{KEY, change_shown, edit_page, edited_form, form_of, key};
use super::new_story_support::*;
use super::support::*;

const OTHER: &str = "PAY-139";
const LATE: &str = "An older change can still arrive in Jira, or has by now. Look there first.";
const NOT_HERE: &str = "Edit the story in its own account to see it.";

/// A change on its way to Jira.
fn sent() -> (Ui, u64) {
    let mut ui = edited_form();
    ui.keys("!");
    let (ask, _) = asked(&ui.ctrl('s'));
    (ui, ask)
}

fn replaced(text: &str) -> StoryAnswer {
    StoryAnswer::Replaced(Notice::new(quoted(text)))
}

fn partly(text: &str) -> StoryAnswer {
    let mut page = edit_page(&[], true);
    page.notes = vec!["Not saved: “Estimate”. Lena.".into()];
    StoryAnswer::Partly {
        page: Box::new(page),
        replaced: Some(Notice::new(quoted(text))),
    }
}

fn long() -> String {
    (0..60).map(|i| format!("Line {i}\n")).collect()
}

fn requests(effects: &[Effect]) -> Vec<&StoryRequest> {
    let requests = effects.iter().filter_map(|effect| match effect {
        Effect::Send(ToEngine::NewStory { request, .. }) => Some(&**request),
        _ => None,
    });
    requests.collect()
}

fn is_shown(effects: &[Effect]) -> bool {
    let mut requests = requests(effects).into_iter();
    requests.any(|request| matches!(request, StoryRequest::Shown { .. }))
}

fn edits(effects: &[Effect], name: &str) -> bool {
    let key = StoryKey(name.into());
    requests(effects).contains(&&StoryRequest::Edit { key })
}

/// `n` also goes to the next match of a search, and `Esc` goes back several steps.
#[test]
fn keys_pressed_on_and_on_do_not_close_a_text_unread() {
    for no in [KeyCode::Char('n'), ESC] {
        let (mut ui, ask) = sent();
        ui.key(ESC);
        ui.key(ESC);
        answer(&mut ui, ask, replaced("Theirs"));
        for at in [200, 450, 700, 1099] {
            assert_eq!(ui.key_after(at, no), [], "{no} after {at} ms");
            assert!(ui.shows("Theirs"), "{no} after {at} ms\n{}", ui.text());
        }
        assert!(is_shown(&ui.key_after(1499, no)), "{}", ui.text());
    }
}

/// The number of an undo on its way.
fn undo_on_its_way(ui: &mut Ui) -> u64 {
    ui.app.on_message(can_undo(0, "the edit of PAY-139"));
    match ui.keys("u")[..] {
        [Effect::Send(ToEngine::Act { id, .. })] => id,
        ref other => panic!("an undo, not {other:?}"),
    }
}

fn undone(id: u64, name: &str, text: &str) -> ToUi {
    let key = StoryKey(name.into());
    let notice = Notice::new(quoted(text));
    outcome(id, ActionOutcome::Replaced { key, notice })
}

#[test]
fn a_no_right_after_it_came_closes_nothing() {
    for answer_ in [replaced("Theirs"), partly("Theirs")] {
        for (no, name) in [(KeyCode::Esc, "Esc"), (KeyCode::Char('n'), "n")] {
            let (mut ui, ask) = sent();
            answer(&mut ui, ask, answer_.clone());
            assert_eq!(ui.key_after(399, no), []);
            let too_soon = format!("! That key came too soon. Press {name} again.");
            assert!(ui.shows(&too_soon), "{}", ui.text());
            assert!(ui.shows("│ Theirs"), "{}", ui.text());
            assert!(is_shown(&ui.key_after(799, no)));
            assert!(!ui.shows("│ Theirs"), "{}", ui.text());
        }
    }
}

/// The question waits until the form in which the user types is closed.
#[test]
fn a_letter_for_another_form_closes_nothing() {
    let (mut ui, ask) = sent();
    ui.key(KeyCode::Esc);
    ui.key(KeyCode::Esc);
    let (next, _) = asked(&ui.keys("w"));
    answer(&mut ui, next, StoryAnswer::Page(Box::new(page())));
    ui.keys("Shops wa");
    answer(&mut ui, ask, replaced("Theirs"));
    for after in [1, 400, 2000] {
        assert_eq!(ui.key_after(after, KeyCode::Char('n')), []);
    }
    assert!(ui.shows("Shops wannn"), "{}", ui.text());
    assert!(!ui.shows("│ Theirs"), "{}", ui.text());
    assert!(!is_shown(&ui.key(KeyCode::Esc)));
    assert!(ui.shows("│ Theirs"), "{}", ui.text());
}

#[test]
fn a_no_waits_for_the_end_of_the_text() {
    let (mut ui, ask) = sent();
    answer(&mut ui, ask, replaced(&long()));
    assert!(ui.shows("Line 0") && !ui.shows("Line 59"), "{}", ui.text());
    assert!(!ui.shows("❯ Close"), "{}", ui.text());
    for no in [KeyCode::Char('n'), KeyCode::Esc] {
        assert!(ui.shows("Read to the end, then you can answer."));
        assert_eq!(ui.key_after(2000, no), []);
    }
    for _ in 0..70 {
        ui.keys("j");
    }
    assert!(ui.shows("Line 59"), "{}", ui.text());
    assert!(is_shown(&ui.click("❯ Close")));
}

/// Before the text was on the screen, too: another no would still not count.
#[test]
fn a_no_that_came_first_says_that_it_waits_for_the_end() {
    for no in [KeyCode::Char('n'), KeyCode::Esc] {
        let (mut ui, ask) = sent();
        answer(&mut ui, ask, replaced(&long()));
        assert_eq!(ui.blind_key(no), []);
        let waits = "! Read to the end, then you can answer.";
        assert!(ui.shows(waits), "{no} {}", ui.text());
    }
}

/// Any other question can be left at once: a no there changes nothing.
#[test]
fn a_no_to_another_question_counts_at_once() {
    let (mut ui, ask) = sent();
    answer(&mut ui, ask, StoryAnswer::NeedsConfirmation(long()));
    assert!(ui.shows("❯ Not now"), "{}", ui.text());
    ui.key_after(0, KeyCode::Esc);
    assert!(!ui.shows("Line 0"), "{}", ui.text());
}

#[test]
fn a_yes_edits_the_story_of_its_own_question() {
    for first in ["n", "y"] {
        let (mut ui, ask) = sent();
        ui.key(KeyCode::Esc);
        ui.key(KeyCode::Esc);
        let id = undo_on_its_way(&mut ui);
        answer(&mut ui, ask, replaced("In 142"));
        ui.app.on_message(undone(id, OTHER, "In 139"));
        assert!(ui.shows("│ In 142"), "{}", ui.text());
        assert_eq!(edits(&ui.keys(first), KEY), first == "y");
        if first == "y" {
            // The form of this story is in front.
            ui.key(KeyCode::Esc);
        }
        assert!(ui.shows("│ In 139"), "{first}: {}", ui.text());
        assert!(edits(&ui.keys("y"), OTHER), "{first}");
    }
}

/// A new story in which the user types while a change of another one is on its way.
fn new_story_meanwhile(text: &str) -> (Ui, u64) {
    let (mut ui, ask) = sent();
    ui.key(KeyCode::Esc);
    let (next, _) = asked(&ui.keys("w"));
    answer(&mut ui, next, StoryAnswer::Page(Box::new(page())));
    ui.keys(text);
    (ui, ask)
}

#[test]
fn the_words_of_a_form_are_saved_before_a_question_about_another_story() {
    let (mut ui, ask) = new_story_meanwhile("S");
    // The engine hasn't answered this save yet.
    asked(&tick(&mut ui, 0));
    ui.keys("hops want");
    answer(&mut ui, ask, replaced("Theirs"));
    ui.keys("y");
    let saved = ui.key(KeyCode::Esc);
    assert_eq!(typed(&saved).title, "Shops wanty");
    assert!(ui.shows("│ Theirs"), "{}", ui.text());
    let effects = ui.keys("y");
    assert!(is_shown(&effects) && edits(&effects, KEY), "{effects:?}");
    kept_and_shown(&mut ui, asked(&saved).0);
    assert!(ui.shows("Kept as a draft"), "{}", ui.text());
    ui.key(KeyCode::Esc);
    assert!(!ui.shows("Shops want"), "{}", ui.text());
}

#[test]
fn a_question_about_another_story_waits_for_a_story_on_its_way() {
    let (mut ui, ask) = new_story_meanwhile("Shops");
    ui.click("Priority");
    ui.double_click("High");
    let (create, _) = asked(&ui.ctrl('s'));
    answer(&mut ui, ask, replaced("Theirs"));
    assert_eq!(ui.keys("y"), []);
    assert!(!ui.shows("│ Theirs"), "{}", ui.text());
    answer(
        &mut ui,
        create,
        StoryAnswer::Done("Created PAY-170.".into()),
    );
    assert!(ui.shows("Created PAY-170."), "{}", ui.text());
    assert!(ui.shows("│ Theirs"), "{}", ui.text());
    let effects = ui.keys("y");
    assert!(is_shown(&effects) && edits(&effects, KEY), "{effects:?}");
}

#[test]
fn a_question_about_the_open_form_is_answered_first() {
    let (mut ui, ask) = new_story_meanwhile("Shops");
    ui.ctrl('x');
    assert!(ui.shows("Throw this story away?"), "{}", ui.text());
    answer(&mut ui, ask, replaced("Theirs"));
    assert!(ui.shows("Throw this story away?"), "{}", ui.text());
    let effects = ui.keys("y");
    let sent = requests(&effects);
    assert!(matches!(sent[..], [StoryRequest::Drop { .. }]), "{sent:?}");
    assert!(!ui.shows("Throw this story away?"), "{}", ui.text());
    assert!(ui.shows("│ Theirs"), "{}", ui.text());
    assert!(edits(&ui.keys("y"), KEY));
}

fn change_the_account(ui: &mut Ui) {
    let mut data = snapshot();
    data.account = Some(JiraAccount {
        site: "other.atlassian.net".into(),
        email: "alex@example.com".into(),
        board: BoardId::Jira(1),
    });
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
}

/// Nothing of the old account is shown, and its keys mean other stories now.
#[test]
fn what_was_replaced_in_another_account_stays_there() {
    for is_closed in [false, true] {
        for answer_ in [replaced("Theirs"), partly("Theirs")] {
            let (mut ui, ask) = sent();
            if is_closed {
                ui.key(KeyCode::Esc);
            }
            change_the_account(&mut ui);
            answer(&mut ui, ask, answer_);
            assert!(!ui.shows("Theirs"), "{}", ui.text());
            if ui.shows("(1 more)") {
                assert!(ui.shows("Not saved"), "{}", ui.text());
                ui.keys("j");
            }
            assert!(ui.shows(NOT_HERE), "{}", ui.text());
            let effects = ui.keys("y");
            assert!(!is_shown(&effects) && !edits(&effects, KEY), "{effects:?}");
        }
    }

    let mut ui = Ui::demo();
    let id = undo_on_its_way(&mut ui);
    change_the_account(&mut ui);
    ui.app.on_message(undone(id, KEY, "Theirs"));
    assert!(!ui.shows("Theirs"), "{}", ui.text());
    assert!(ui.shows(NOT_HERE), "{}", ui.text());
    assert!(!is_shown(&ui.keys("y")));
}

/// The form shows nothing of it, so only the question can say it.
#[test]
fn an_untouched_form_asks_as_long_as_an_older_change_can_arrive() {
    let mut page = edit_page(&[], false);
    page.edit.as_mut().expect("an edit").may_arrive = true;
    let mut ui = form_of(page);
    assert_eq!(ui.ctrl('x'), []);
    assert!(ui.shows("Throw your change away?"), "{}", ui.text());
}

/// Nothing was typed, but an older change can still arrive.
#[test]
fn closing_never_says_that_an_older_change_is_not_in_jira() {
    let mut page = edit_page(&[], true);
    page.edit.as_mut().expect("an edit").may_arrive = true;
    let mut ui = form_of(page);
    change_shown(&mut ui, EditStage::Writing);
    assert_eq!(ui.key(KeyCode::Esc), []);
    assert!(!ui.shows("isn't changed in Jira yet"), "{}", ui.text());
    let text = format!("An older change of {} can still arrive", key().0);
    assert!(ui.shows(&text), "{}", ui.text());
}

/// The usual case after a lost answer, with the words of the engine.
#[test]
fn a_late_change_is_told_in_a_small_window() {
    let mut page = edit_page(&[], true);
    page.edit.as_mut().expect("an edit").may_arrive = true;
    page.notes = [
        "Jira's answer got lost. It doesn't have your change of: “Title”. Save again to send \
         what is missing.",
        "These changes are from before and aren't in Jira yet.",
        LATE,
    ]
    .map(String::from)
    .into();
    let mut ui = form_of(page);
    ui.size = (80, 24);
    assert!(ui.shows(LATE), "{}", ui.text());
    ui.ctrl('x');
    assert!(ui.shows("Throw your change away?"), "{}", ui.text());
    assert!(!ui.shows("stays as it is"), "{}", ui.text());
    assert!(ui.shows("An older one of PAY-142 can"), "{}", ui.text());
}

/// The engine forgets the text with any answer, so "Not now" would promise too much.
#[test]
fn a_text_that_is_shown_only_once_is_closed_and_not_put_off() {
    let (mut ui, ask) = sent();
    ui.key(KeyCode::Esc);
    answer(&mut ui, ask, replaced("Theirs"));
    assert!(ui.shows("❯ Close"), "{}", ui.text());
    assert!(ui.shows("Esc Close"), "{}", ui.text());
    assert!(!ui.shows("Not now"), "{}", ui.text());
}

/// Both answers would do the same.
#[test]
fn a_text_beside_the_form_has_only_the_way_back_to_the_form() {
    let (mut ui, ask) = sent();
    answer(&mut ui, ask, partly("Theirs"));
    assert!(ui.shows("What isn't saved yet is still in the form."));
    assert!(ui.shows("❯ Back to the form"), "{}", ui.text());
    assert!(!ui.shows("Not now") && !ui.shows("Go on"), "{}", ui.text());
    assert_eq!(ui.keys("y"), []);
    assert!(ui.shows("│ Theirs"), "{}", ui.text());
    assert!(is_shown(&ui.key(KeyCode::Enter)));
    assert!(!ui.shows("│ Theirs"), "{}", ui.text());
    assert!(ui.shows("Not saved: “Estimate”"), "{}", ui.text());
}
