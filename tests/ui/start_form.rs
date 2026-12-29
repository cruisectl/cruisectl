//! The form before an agent starts: what the user decides comes first, and a last row starts it.

use crossterm::event::KeyCode;
use cruisectl::domain::{AgentAnswer, AgentOffer, StoryKey};
use cruisectl::protocol::ToUi;

use super::form_rows::{SEND_ROW, chosen, row_with};
use super::handing_over::{both, by_itself};
use super::starting::{answer, asked, form, offer, starts, with_form};
use super::starting_care::needs_login;
use super::support::*;

const FOLDED: &str = "It also gets the rules and the story (30 rows)";
const EARLY: u64 = 100;

/// Goes on with `Tab` until the row with this text has the keys.
#[track_caller]
fn goes_to(ui: &mut Ui, text: &str) {
    for _ in 0..9 {
        if chosen(ui).iter().any(|row| row.contains(text)) {
            return;
        }
        assert_eq!(ui.key(TAB), []);
    }
    panic!("no way to {text}\n{}", ui.text());
}

#[test]
fn the_form_has_the_whole_window_and_no_frame() {
    for ui in [form(), by_itself(both())] {
        assert!(!ui.shows("┌") && !ui.shows("│"), "{}", ui.text());
        assert!(ui.shows(" Start an agent for PAY-155"), "{}", ui.text());
        assert_eq!(chosen(&ui).len(), 1, "{}", ui.text());
    }
    // Its columns are those of the other forms.
    assert_eq!(row_with(&form(), "Claude Code"), "   Agent    Claude Code");
}

/// Nobody decides anything there, and it took half of a small window.
#[test]
fn the_rules_and_the_story_are_one_row_until_somebody_opens_them() {
    let mut ui = form();
    assert!(ui.shows(FOLDED), "{}", ui.text());
    assert!(!ui.shows("Line 1 of the story"), "{}", ui.text());

    for open in [ENTER, KeyCode::Right, KeyCode::Char(' ')] {
        goes_to(&mut ui, FOLDED);
        assert!(ui.shows("→ Unfold"), "{}", ui.text());
        ui.key(open);
        assert!(ui.shows("Line 1 of the story"), "{open:?}\n{}", ui.text());
        assert!(ui.shows("It also gets this (rows 1 to "), "{}", ui.text());
        assert!(ui.shows("← Fold"), "{}", ui.text());
        ui.key(KeyCode::Left);
        assert!(ui.shows(FOLDED), "{}", ui.text());
    }

    ui.click(FOLDED);
    assert!(ui.shows("Line 1 of the story"), "{}", ui.text());
    ui.click("It also gets this");
    assert!(ui.shows(FOLDED), "{}", ui.text());
}

/// Whoever hears that it has changed shouldn't have to look for it.
#[test]
fn a_story_that_changed_is_open() {
    let mut ui = form();
    let (ask, _) = starts(&ui.ctrl('s'));
    let new = AgentOffer {
        task: "Another story".into(),
        ..offer("PAY-155")
    };
    answer(&mut ui, ask, AgentAnswer::Changed(Box::new(new.clone())));
    assert!(ui.shows("because the story changed meanwhile"));
    assert!(ui.shows("Another story"), "{}", ui.text());

    let mut other = new;
    other.repos[0].branch = Ok("feat/other".into());
    let mut ui = form();
    let (ask, _) = starts(&ui.ctrl('s'));
    other.task = offer("PAY-155").task;
    answer(&mut ui, ask, AgentAnswer::Changed(Box::new(other)));
    assert!(ui.shows("because the branch changed meanwhile"));
    assert!(ui.shows(FOLDED), "{}", ui.text());
}

#[test]
fn the_last_row_starts_the_agent() {
    let mut ui = form();
    goes_to(&mut ui, SEND_ROW);
    assert!(chosen(&ui)[0].contains("Start the agent"), "{}", ui.text());
    assert!(ui.shows("Enter Start"), "{}", ui.text());
    starts(&ui.key(ENTER));

    starts(&form().click("Start the agent"));

    let mut ui = by_itself(both());
    goes_to(&mut ui, SEND_ROW);
    assert_ne!(ui.key(ENTER), [], "{}", ui.text());
}

/// Whoever types on doesn't look where the keys go.
#[test]
fn after_a_letter_on_the_last_row_enter_starts_nothing() {
    let typed = "Shift+Tab goes back, Ctrl+s or F2 sends it.";
    for mut ui in [form(), by_itself(both())] {
        goes_to(&mut ui, SEND_ROW);
        assert_eq!(ui.keys("and more"), []);
        assert!(chosen(&ui)[0].contains(typed), "{}", ui.text());
        assert!(ui.shows("Ctrl+s Start"), "{}", ui.text());
        for _ in 0..3 {
            assert_eq!(ui.key(ENTER), [], "{}", ui.text());
        }
        ui.key(KeyCode::BackTab);
        assert!(!ui.shows(typed), "{}", ui.text());
        goes_to(&mut ui, SEND_ROW);
        assert_ne!(ui.key(ENTER), [], "{}", ui.text());
    }
}

/// The rows between are a text and one that opens, so nobody gets there with `Enter` alone.
#[test]
fn enter_alone_never_starts_an_agent() {
    for mut ui in [form(), by_itself(both())] {
        for press in 0..40 {
            assert_eq!(ui.key(ENTER), [], "press {press}\n{}", ui.text());
        }
    }
    let mut ui = form();
    goes_to(&mut ui, FOLDED);
    for press in 0..40 {
        assert_eq!(ui.key(ENTER), [], "press {press}\n{}", ui.text());
    }
}

#[test]
fn a_key_that_came_too_early_starts_nothing_on_the_last_row() {
    let mut ui = form();
    let (ask, _) = starts(&ui.ctrl('s'));
    answer(
        &mut ui,
        ask,
        AgentAnswer::Failed("The disk is full.".into()),
    );
    goes_to(&mut ui, SEND_ROW);
    let (ask, _) = starts(&ui.key(ENTER));
    let changed = AgentAnswer::Changed(Box::new(offer("PAY-155")));
    answer(&mut ui, ask, changed);
    assert!(chosen(&ui)[0].contains(SEND_ROW), "{}", ui.text());
    assert_eq!(ui.key_after(EARLY, ENTER), [], "{}", ui.text());
    starts(&ui.key(ENTER));
}

/// The keys go back to a row that is there.
#[test]
fn what_can_not_start_has_no_row_for_it() {
    let mut ui = with_form(offer("PAY-155"));
    ui.click("shop/billing-api");
    ui.click("Claude Code, model");
    assert!(ui.shows("It can't start yet."), "{}", ui.text());
    assert!(!ui.shows(SEND_ROW), "{}", ui.text());
    for _ in 0..8 {
        assert_eq!(chosen(&ui).len(), 1, "{}", ui.text());
        ui.key(TAB);
    }

    // Somebody has logged out of GitHub meanwhile.
    let mut ui = by_itself(both());
    goes_to(&mut ui, SEND_ROW);
    let mut data = snapshot();
    data.github_me = None;
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    assert!(!ui.shows(SEND_ROW), "{}", ui.text());
    assert_eq!(chosen(&ui).len(), 1, "{}", ui.text());
    ui.keys("x");
    assert_eq!(chosen(&ui), [" ❯ x"]);
}

#[test]
fn while_it_starts_nothing_else_is_offered() {
    let mut ui = form();
    goes_to(&mut ui, SEND_ROW);
    starts(&ui.key(ENTER));
    assert!(ui.shows("Starting."), "{}", ui.text());
    assert!(!ui.shows(SEND_ROW), "{}", ui.text());
    assert!(ui.shows("Esc Close"), "{}", ui.text());
}

/// In a small window, the login needs three texts beside the names.
#[test]
fn the_last_row_is_there_beside_a_reason() {
    let mut ui = form();
    let (ask, _) = starts(&ui.ctrl('s'));
    answer(&mut ui, ask, needs_login());
    assert_eq!(ui.size, (80, 24));
    assert!(ui.shows("There is no login"), "{}", ui.text());
    assert!(ui.shows(SEND_ROW), "{}", ui.text());
}

fn of_backlog() -> Ui {
    let mut ui = Ui::showing(snapshot());
    ui.command(":backlog");
    ui.click("PAY-160");
    let (ask, _) = asked(&ui.keys("s"));
    answer(&mut ui, ask, AgentAnswer::Offer(Box::new(offer("PAY-160"))));
    ui
}

#[test]
fn a_story_of_the_backlog_says_that_it_stays_there_and_why() {
    let mut ui = of_backlog();
    let told = "stays in the backlog, because it is in no sprint";
    assert!(row_with(&ui, "Story ").contains(told), "{}", ui.text());
    // There is nothing to choose.
    for _ in 0..8 {
        assert!(!chosen(&ui)[0].contains(told), "{}", ui.text());
        ui.key(TAB);
    }

    // Somebody takes it into the sprint. Nobody has seen yet that it could move.
    let mut data = snapshot();
    let sprint = data.stories.iter().find_map(|story| story.sprint.clone());
    let mut stories = data.stories.iter_mut();
    let key = StoryKey("PAY-160".into());
    let story = stories.find(|story| story.key == key).expect("a story");
    story.sprint = sprint;
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    assert!(!ui.shows("in the backlog"), "{}", ui.text());
    assert!(ui.shows("now, so it stays there"), "{}", ui.text());
}
