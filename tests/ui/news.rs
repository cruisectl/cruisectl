//! What the engine tells by itself, and the way there.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent};
use cruisectl::domain::*;
use cruisectl::protocol::{Signal, ToUi};
use uuid::Uuid;

use super::detail_support::{REPO, pr_id, with};
use super::support::*;
use super::terminal_support::{ID, Running};

const LATER: Duration = Duration::from_secs(4);

fn tell(ui: &mut Ui, text: &str, from: Option<Caller>) {
    let text = text.into();
    ui.app.on_message(ToUi::News { text, from });
}

fn session() -> Uuid {
    snapshot().sessions[0].id
}

fn tell_of_agent(ui: &mut Ui) {
    let from = Caller::Session(session());
    tell(ui, "PAY-155: claude asks you", Some(from));
}

fn tell_of_pr(ui: &mut Ui, number: u32) {
    let text = format!("PAY-{number}: a colleague commented");
    tell(ui, &text, Some(Caller::Pr(pr_id(number))));
}

/// Presses a key after the user had time to read.
fn key_later(ui: &mut Ui, code: KeyCode) {
    ui.buffer();
    ui.app.on_key(KeyEvent::from(code), now() + LATER);
}

#[test]
fn news_say_how_to_open_what_they_are_about() {
    let mut ui = Ui::real();
    tell_of_agent(&mut ui);
    let expected = " PAY-155: claude asks you. Press gm to open it.";
    assert_eq!(ui.bottom(), expected);

    ui.keys("gm");

    assert!(!ui.shows("asks you."), "{}", ui.text());
    let told = ui.app.on_tick(now());
    let opened = format!("{told:?}");
    assert!(opened.contains(&session().to_string()), "{opened}");
}

#[test]
fn a_click_on_the_news_opens_it_too() {
    let mut ui = Ui::real();
    tell_of_pr(&mut ui, 85);
    ui.click("a colleague commented");
    assert!(ui.shows("Review"), "{}", ui.text());
    assert!(!ui.shows("a colleague commented"), "{}", ui.text());
}

#[test]
fn news_stay_while_the_user_types_and_go_with_a_key_after_a_while() {
    let mut ui = Ui::real();
    tell_of_agent(&mut ui);
    ui.keys("jjkk");
    assert!(ui.bottom().contains("asks you"), "{}", ui.bottom());

    key_later(&mut ui, KeyCode::Char('j'));
    assert!(!ui.bottom().contains("asks you"), "{}", ui.bottom());
}

#[test]
fn news_that_are_gone_can_still_be_opened() {
    let mut ui = Ui::real();
    ui.keys("gm");
    assert!(ui.bottom().contains("There is no news to open."));

    tell_of_pr(&mut ui, 85);
    key_later(&mut ui, KeyCode::Char('j'));
    ui.keys("gm");
    assert!(ui.shows("Review"), "{}", ui.text());

    ui.command(":board");
    assert!(!ui.shows("Checks"), "{}", ui.text());
    ui.keys("gm");
    assert!(ui.shows("Checks"), "{}", ui.text());
}

#[test]
fn the_keys_open_the_news_that_was_there_when_the_first_one_was_pressed() {
    let mut ui = Ui::real();
    tell_of_pr(&mut ui, 85);
    tell(&mut ui, "api: a pipeline failed", Some(branch()));
    assert!(ui.bottom().contains("(1 more)"), "{}", ui.bottom());

    key_later(&mut ui, KeyCode::Char('g'));
    assert!(ui.bottom().contains("a pipeline failed"), "{}", ui.bottom());
    key_later(&mut ui, KeyCode::Char('m'));

    assert!(ui.shows("Review"), "{}", ui.text());
    assert!(ui.bottom().contains("a pipeline failed"), "{}", ui.bottom());
    ui.keys("gm");
    assert!(ui.shows("Nightly e2e"), "{}", ui.text());
}

fn branch() -> Caller {
    Caller::DefaultBranch(REPO.into())
}

#[test]
fn many_news_become_one_that_leads_to_the_first_list() {
    let mut ui = Ui::real();
    ui.command(":board");
    for number in 81..=83 {
        tell_of_pr(&mut ui, number);
    }
    assert!(ui.bottom().contains("(2 more)"), "{}", ui.bottom());
    tell_of_pr(&mut ui, 84);
    let expected = " More than 3 things need you. Press gm to see them.";
    assert_eq!(ui.bottom(), expected);

    ui.keys("gm");
    assert!(ui.shows("Needs you"), "{}", ui.text());
}

#[test]
fn newer_news_of_the_same_agent_take_the_place_of_older_ones() {
    let mut ui = Ui::real();
    tell_of_agent(&mut ui);
    ui.buffer();
    let from = Some(Caller::Session(session()));
    tell(&mut ui, "PAY-155: claude has finished", from);
    let expected = " PAY-155: claude has finished. Press gm to open it.";
    assert_eq!(ui.bottom(), expected);
}

#[test]
fn news_never_cover_the_answer_to_what_the_user_did() {
    let mut ui = Ui::real();
    ui.keys("Q");
    tell_of_agent(&mut ui);
    assert!(ui.bottom().contains("muted"), "{}", ui.bottom());

    // It has its full time after that.
    key_later(&mut ui, KeyCode::Char('j'));
    assert!(ui.bottom().contains("asks you"), "{}", ui.bottom());
    ui.keys("j");
    assert!(ui.bottom().contains("asks you"), "{}", ui.bottom());

    // Also if it was there before.
    ui.keys("Q");
    assert!(ui.bottom().contains("muted"), "{}", ui.bottom());
    key_later(&mut ui, KeyCode::Char('j'));
    assert!(ui.bottom().contains("asks you"), "{}", ui.bottom());
}

#[test]
fn what_the_user_has_before_them_is_no_news() {
    let mut open = Running::open("$ ", (80, 24));
    let from = Some(Caller::Session(ID));
    let text = "api: claude asks you";
    tell(&mut open.ui, text, from.clone());
    assert!(!open.ui.shows(text), "{}", open.ui.text());

    // In another window, they don't see it.
    open.ui.app.on_focus(false);
    tell(&mut open.ui, text, from);
    assert!(open.ui.shows(text), "{}", open.ui.text());
}

#[test]
fn an_open_pull_request_is_no_news_but_another_tab_of_its_story_is() {
    let mut ui = Ui::real();
    tell_of_pr(&mut ui, 85);
    ui.keys("gm");
    tell_of_pr(&mut ui, 85);
    assert!(!ui.shows("a colleague commented"), "{}", ui.text());

    ui.keys("1");
    tell_of_pr(&mut ui, 85);
    assert!(ui.shows("a colleague commented"), "{}", ui.text());
}

#[test]
fn the_pipelines_are_no_news_for_whoever_looks_at_them() {
    let mut ui = Ui::real();
    ui.command(":pipelines");
    tell(&mut ui, "api: a pipeline failed", Some(branch()));
    assert!(!ui.shows("a pipeline failed"), "{}", ui.text());
    ui.keys("?");
    tell(&mut ui, "api: a pipeline failed", Some(branch()));
    assert!(ui.shows("a pipeline failed"), "{}", ui.text());
}

#[test]
fn an_agent_does_not_say_the_same_twice() {
    for (from, stays) in [(ID, false), (session(), true)] {
        let mut open = Running::open("$ ", (80, 24));
        open.ui.command(":board");
        open.signal(Signal::Attention("I need you".into()));

        let text = "api: claude asks you";
        tell(&mut open.ui, text, Some(Caller::Session(from)));
        assert!(open.ui.shows(text), "{}", open.ui.text());
        key_later(&mut open.ui, KeyCode::Char('j'));
        assert_eq!(open.ui.shows("I need you"), stays, "{}", open.ui.text());
    }
}

#[test]
fn what_is_gone_is_said_and_nothing_opens() {
    let mut ui = Ui::showing(with(|s| s.sessions.clear()));
    let before = ui.lines()[0].clone();
    tell_of_agent(&mut ui);
    ui.keys("gm");
    let expected = "This agent isn't in the lists any more.";
    assert!(ui.bottom().contains(expected), "{}", ui.bottom());
    assert_eq!(ui.lines()[0], before);

    tell_of_pr(&mut ui, 7);
    ui.keys("gm");
    let expected = "It isn't in the lists yet.";
    assert!(ui.bottom().contains(expected), "{}", ui.bottom());
}

#[test]
fn text_from_outside_cannot_reach_the_terminal() {
    let mut ui = Ui::real();
    tell(&mut ui, "a\u{1b}[31m\u{202e}b: a pipeline failed", None);
    let bottom = ui.bottom();
    assert!(!bottom.contains(['\u{1b}', '\u{202e}']), "{bottom:?}");
}

#[test]
fn news_of_another_account_go_with_it() {
    let mut ui = Ui::real();
    tell_of_agent(&mut ui);
    let account = JiraAccount {
        site: "https://other.example".into(),
        email: "sam@other.example".into(),
        board: BoardId::Jira(7),
    };
    let next = Snapshot {
        account: Some(account),
        ..real_snapshot()
    };
    ui.app.on_message(ToUi::Snapshot(Box::new(next)));
    assert!(!ui.shows("asks you"), "{}", ui.text());
    ui.keys("gm");
    assert!(ui.bottom().contains("There is no news to open."));
}

#[test]
fn the_menu_opens_the_news_that_was_there_before_it() {
    let mut ui = Ui::real();
    tell_of_pr(&mut ui, 85);
    tell(&mut ui, "api: a pipeline failed", Some(branch()));
    key_later(&mut ui, KeyCode::Char(' '));
    for letter in "open the last news".chars() {
        key_later(&mut ui, KeyCode::Char(letter));
    }
    // The other one waits until the menu is closed.
    assert!(ui.bottom().contains("a pipeline failed"), "{}", ui.bottom());
    key_later(&mut ui, ENTER);
    assert!(ui.shows("Review"), "{}", ui.text());
    assert!(ui.bottom().contains("a pipeline failed"), "{}", ui.bottom());
}

#[test]
fn the_menu_says_that_there_is_no_news() {
    let mut ui = Ui::real();
    ui.key(KeyCode::Char(' '));
    ui.keys("last news");
    assert!(ui.shows("there is no news"), "{}", ui.text());
    ui.key(ESC);
    tell_of_pr(&mut ui, 85);
    ui.key(KeyCode::Char(' '));
    ui.keys("last news");
    assert!(!ui.shows("there is no news"), "{}", ui.text());
}
