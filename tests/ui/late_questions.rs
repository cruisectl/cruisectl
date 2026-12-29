//! Questions that come by themselves, some time after the user asked for something. By
//! then the user can be typing somewhere else.

use crossterm::event::KeyCode::{self, Char, Down, Up};
use cruisectl::domain::*;
use cruisectl::protocol::ToUi;
use cruisectl::ui::app::Effect;

use super::ai_ideas::show_ideas;
use super::ai_stories::made;
use super::edit_story::edited_form;
use super::new_story_care::on_card;
use super::new_story_support::*;
use super::posts_support as posts;
use super::split_support::*;
use super::support::*;

const WAITS: &str = "Something needs your answer. It comes once you close this.";
const ESC: KeyCode = KeyCode::Esc;

/// The user has asked for something, and is at the board again or wherever that leads.
type Start = fn() -> (Ui, Late);
/// Brings the question.
pub type Late = Box<dyn FnOnce(&mut Ui)>;

fn story(ask: u64, late: StoryAnswer) -> Late {
    Box::new(move |ui| answer(ui, ask, late))
}

fn post(ask: u64, late: PostAnswer) -> Late {
    Box::new(move |ui| posts::answer(ui, ask, late))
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

pub fn an_ai_gets_the_note() -> (Ui, Late) {
    let mut ui = Ui::demo();
    let (ask, _) = asked(&ui.command(":ai pay by invoice"));
    (ui, story(ask, consent()))
}

fn a_story_gets_deleted() -> (Ui, Late) {
    let mut ui = Ui::demo();
    let (ask, _) = asked(&ui.command(":ai pay by invoice"));
    answer(&mut ui, ask, made(&["PAY-201"]));
    let (ask, _) = asked(&ui.keys("u"));
    let text = "Delete PAY-201 from Jira? Its text is gone then.";
    (ui, story(ask, StoryAnswer::NeedsConfirmation(text.into())))
}

fn a_story_is_created_anyway() -> (Ui, Late) {
    let mut ui = on_card(UnsavedStage::NotFound);
    ui.key(KeyCode::Enter);
    let (ask, _) = asked(&ui.click("Create it anyway"));
    let text = "Create this story in Sprint 42?";
    (ui, story(ask, StoryAnswer::NeedsConfirmation(text.into())))
}

fn a_draft_is_thrown_away() -> (Ui, Late) {
    let mut ui = on_card(UnsavedStage::Unclear);
    ui.key(KeyCode::Enter);
    let (ask, request) = asked(&ui.click("Throw it away"));
    let late = StoryAnswer::WouldLose {
        question: "Jira may have this story already.\nThrow it away?".into(),
        yes: Box::new(request),
    };
    (ui, story(ask, late))
}

fn a_text_was_replaced() -> (Ui, Late) {
    let mut ui = edited_form();
    ui.keys("!");
    let (ask, _) = asked(&ui.ctrl('s'));
    ui.key(ESC);
    ui.key(ESC);
    let late = StoryAnswer::Replaced(Notice::new(quoted("Theirs")));
    (ui, story(ask, late))
}

fn others_see_a_comment() -> (Ui, Late) {
    let mut ui = posts::form();
    ui.keys("It works.");
    let (ask, _) = posts::asked(&ui.ctrl('s'));
    ui.key(ESC);
    let notice = PostNotice {
        id: ID,
        key: StoryKey("PAY-142".into()),
        comment: None,
        text: "Others see it now.".into(),
    };
    (ui, post(ask, PostAnswer::Careful(Box::new(notice))))
}

fn a_comment_is_thrown_away() -> (Ui, Late) {
    let mut ui = posts::form();
    ui.keys("It works.");
    ui.ctrl('x');
    let (ask, request) = posts::dropped(&ui.keys("y"));
    let late = PostAnswer::WouldLose {
        question: "This text goes with it. Throw it away?".into(),
        yes: Box::new(request),
    };
    (ui, post(ask, late))
}

/// Each with a word of its question.
fn all() -> [(&'static str, Start); 7] {
    [
        ("May Claude Code write", an_ai_gets_the_note),
        ("Delete PAY-201 from Jira?", a_story_gets_deleted),
        ("Create this story in", a_story_is_created_anyway),
        ("Jira may have this story", a_draft_is_thrown_away),
        ("Theirs", a_text_was_replaced),
        ("Others see it now.", others_see_a_comment),
        ("This text goes with it.", a_comment_is_thrown_away),
    ]
}

/// An empty form for a new story, whatever is open.
fn open_form(ui: &mut Ui) {
    let (ask, _) = asked(&ui.command(":new"));
    answer(ui, ask, StoryAnswer::Page(Box::new(page())));
}

/// At the speed of somebody who types without a look at the screen, from right after a
/// question came until long after it could take an answer.
fn type_on(ui: &mut Ui, keys: &[KeyCode]) -> Vec<Effect> {
    let times = (100..).step_by(150);
    let pressed = times.zip(keys);
    pressed
        .flat_map(|(after, key)| ui.key_after(after, *key))
        .collect()
}

#[test]
fn nothing_typed_into_a_form_answers_a_question_that_comes_meanwhile() {
    for (question, start) in all() {
        let (mut ui, late) = start();
        open_form(&mut ui);
        ui.keys("Shops wa");

        late(&mut ui);

        assert!(!ui.shows(question), "{question}: {}", ui.text());
        assert_eq!(ui.bottom().trim(), WAITS, "{question}");
        let letters = "nt yes, no ke".chars().map(Char);
        let keys: Vec<KeyCode> = letters.chain([Down, Down, Up, Up, Char('y')]).collect();
        assert_eq!(type_on(&mut ui, &keys), [], "{question}");
        assert!(
            ui.shows("Shops want yes, no key"),
            "{question}: {}",
            ui.text()
        );

        // It comes when the form goes.
        ui.key(ESC);
        assert!(ui.shows(question), "{question}: {}", ui.text());
        assert_eq!(ui.key_after(399, Char('y')), [], "{question}");
        assert_ne!(ui.key_after(400, Char('y')), [], "{question}");
        assert!(!ui.shows(question), "{question}: {}", ui.text());
    }
}

/// In a question, these keys go to the yes and give it.
#[test]
fn no_enter_in_a_form_answers_a_question_that_comes_meanwhile() {
    for (question, start) in all() {
        let (mut ui, late) = start();
        open_form(&mut ui);
        ui.keys("Shops wa");

        late(&mut ui);

        // Opens the list of priorities and picks one there.
        ui.click("Priority");
        type_on(&mut ui, &[Down, KeyCode::Enter, Down, KeyCode::Enter]);
        assert!(!ui.shows(question), "{question}: {}", ui.text());
        assert_eq!(ui.bottom().trim(), WAITS, "{question}");
        ui.key(ESC);
        if !ui.shows(question) {
            // It closed the list first.
            ui.key(ESC);
        }
        assert!(ui.shows(question), "{question}: {}", ui.text());
    }
}

/// An idea can have a question, which the user answers in the box.
#[test]
fn nothing_typed_into_the_box_with_ideas_answers_a_question() {
    let (mut ui, late) = an_ai_gets_the_note();
    show_ideas(&mut ui);
    ui.keys("a");

    late(&mut ui);

    let keys: Vec<KeyCode> = "Only yours".chars().map(Char).collect();
    assert_eq!(type_on(&mut ui, &keys), []);
    assert!(ui.shows("Only yours"), "{}", ui.text());
    assert!(!ui.shows("May Claude Code write"), "{}", ui.text());
}

/// Its letters search.
#[test]
fn nothing_typed_into_the_search_for_an_action_answers_a_question() {
    let (mut ui, late) = an_ai_gets_the_note();
    ui.keys(" ");

    late(&mut ui);

    let keys: Vec<KeyCode> = "story y".chars().map(Char).collect();
    assert_eq!(type_on(&mut ui, &keys), []);
    assert!(!ui.shows("May Claude Code write"), "{}", ui.text());
    ui.key(ESC);
    assert!(ui.shows("May Claude Code write"), "{}", ui.text());
}

#[test]
fn a_second_question_waits_for_the_answer_to_the_first() {
    let (mut ui, late) = a_draft_is_thrown_away();
    let (ask, _) = asked(&ui.command(":ai pay by invoice"));
    late(&mut ui);

    answer(&mut ui, ask, consent());

    assert!(ui.shows("Please confirm (1 more)"), "{}", ui.text());
    assert!(ui.shows("Jira may have this story"), "{}", ui.text());
    assert_ne!(ui.bottom().trim(), WAITS);
    ui.keys("n");
    assert!(ui.shows("May Claude Code write"), "{}", ui.text());
}

/// The form waits for it, so no key is meant for the form.
#[test]
fn a_question_about_the_open_form_comes_before_it_and_before_others() {
    let (mut ui, late) = an_ai_gets_the_note();
    open_form(&mut ui);
    ui.keys("Shops want it");
    ui.click("Priority");
    ui.double_click("High");
    late(&mut ui);
    let (ask, _) = asked(&ui.ctrl('s'));

    let problems = vec!["It has no estimate.".into()];
    answer(&mut ui, ask, StoryAnswer::NeedsAgreement(problems));

    assert!(ui.shows("It has no estimate."), "{}", ui.text());
    assert!(ui.shows("Please confirm (1 more)"), "{}", ui.text());
    ui.keys("n");
    assert!(ui.shows("Shops want it"), "{}", ui.text());
    assert_eq!(ui.bottom().trim(), WAITS);
}

/// The same for a comment.
#[test]
fn a_question_about_the_open_comment_comes_before_it() {
    let mut ui = posts::form();
    ui.keys("It works.");
    let (ask, _) = posts::asked(&ui.ctrl('s'));
    let late = PostAnswer::Ask {
        question: "Your customers see this. Send it?".into(),
        id: ID,
        agree: VERSION,
        audience: Some(posts::developers()),
    };

    posts::answer(&mut ui, ask, late);

    assert!(ui.shows("Your customers see this."), "{}", ui.text());
}

/// The program in the terminal says only later that a paste needs a yes.
#[test]
fn a_late_question_about_a_paste_waits_for_an_open_form_too() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.write("bravo", "\x1b[?2004h");
    split.keys("i");
    let effects = split.ui.app.on_paste("one\ntwo\n");
    split.take(effects);
    split.ctrl('q');
    open_form(&mut split.ui);
    split.ui.keys("Shops wa");

    split.ui.app.on_message(ToUi::AskPaste {
        session: id("bravo"),
        number: 1,
    });

    assert!(!split.ui.shows("Paste 2 lines"), "{}", split.ui.text());
    let keys: Vec<KeyCode> = "nt yes".chars().map(Char).collect();
    assert_eq!(type_on(&mut split.ui, &keys), []);
    split.ui.key(ESC);
    assert!(split.ui.shows("Paste 2 lines"), "{}", split.ui.text());
}

/// Nothing else says which key sends, and the question comes in any case.
#[test]
fn in_zellij_the_last_row_still_says_how_to_send() {
    let (mut ui, late) = an_ai_gets_the_note();
    let app = std::mem::replace(&mut ui.app, Ui::fresh().app);
    ui.app = app.in_zellij(true);
    open_form(&mut ui);
    late(&mut ui);
    let advice = "If Zellij keeps Ctrl+s for itself, press F2.";
    assert_eq!(ui.bottom().trim(), advice);
    ui.key(ESC);
    assert!(ui.shows("May Claude Code write"), "{}", ui.text());
}
