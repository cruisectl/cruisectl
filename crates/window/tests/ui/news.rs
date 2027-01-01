//! What the engine tells by itself, and the way there.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent};
use cruisectl::domain::*;
use cruisectl::protocol::{Signal, ToUi};
use uuid::Uuid;

use super::detail_support::{REPO, pr_id, pr_in, session_in, with};
use super::support::*;

// So much calls the user in the data of the demo.
pub const AGENT: &str = "PAY-142: claude has finished";
pub const COMMENT: &str = "PAY-139: a colleague commented";
pub const REVIEW: &str = "PAY-129: your review is wanted";
pub const RED: &str = "billing-api: a pipeline failed";
/// Only with [`failing`].
pub const RED_PR: &str = "PAY-139: a pipeline failed";
/// Only with [`asking`].
const ASKS: &str = "PAY-142: claude asks you";

/// This long after the first look, the user had time to read.
pub const LATER: u64 = 4;

pub fn cause(text: &str) -> Cause {
    let (from, why) = match text {
        AGENT => (Caller::Session(session()), Reason::Finished),
        ASKS => (Caller::Session(session()), Reason::Asks),
        COMMENT => (Caller::Pr(pr_id(85)), Reason::Comment),
        REVIEW => (Caller::Pr(pr_id(91)), Reason::YourReview),
        RED => (Caller::DefaultBranch(REPO.into()), Reason::Pipeline),
        RED_PR => (Caller::Pr(pr_id(85)), Reason::Pipeline),
        other => panic!("nobody says {other:?}"),
    };
    Cause { from, why }
}

pub fn tell(ui: &mut Ui, text: &str) {
    let account = snapshot().account;
    tell_of(ui, text, account, Some(cause(text)));
}

pub fn tell_of(ui: &mut Ui, text: &str, account: Option<JiraAccount>, cause: Option<Cause>) {
    let text = text.into();
    let account = account.map(Box::new);
    ui.app.on_message(ToUi::News {
        text,
        account,
        cause,
    });
}

/// The agent whose work is done.
pub fn session() -> Uuid {
    session_in(&mut snapshot(), 142).id
}

/// The checks of a pull request of the user fail too.
pub fn failing() -> Snapshot {
    with(|s| {
        let head = pr_in(s, 85).head.clone();
        let own = s.runs.iter_mut().filter(|run| run.head == head);
        own.for_each(|run| run.state = RunState::Failed);
    })
}

fn asking() -> Snapshot {
    with(|s| session_in(s, 142).state = SessionState::Waiting(Why::asks("Which one?")))
}

pub fn receive(ui: &mut Ui, snapshot: Snapshot) {
    ui.app.on_message(ToUi::Snapshot(Box::new(snapshot)));
}

/// So many seconds after the first look.
pub fn after(seconds: u64) -> jiff::Timestamp {
    now() + Duration::from_secs(seconds)
}

/// Presses a key after the user had time to read.
pub fn key_later(ui: &mut Ui, code: KeyCode) {
    ui.buffer();
    ui.app.on_key(KeyEvent::from(code), after(LATER));
}

#[track_caller]
pub fn says(ui: &Ui, text: &str) {
    assert!(ui.bottom().contains(text), "{text:?} in\n{}", ui.text());
}

#[track_caller]
pub fn is_silent(ui: &Ui) {
    let bottom = ui.bottom();
    let news = [AGENT, COMMENT, REVIEW, RED, RED_PR, ASKS, "things"];
    assert!(!news.iter().any(|x| bottom.contains(x)), "{bottom}");
}

#[test]
fn news_say_how_to_open_what_they_are_about() {
    let mut ui = Ui::real();
    tell(&mut ui, AGENT);
    let expected = " PAY-142: claude has finished. Press gm to open it.";
    assert_eq!(ui.bottom(), expected);

    ui.keys("gm");

    is_silent(&ui);
    let told = ui.app.on_tick(now());
    let opened = format!("{told:?}");
    assert!(opened.contains(&session().to_string()), "{opened}");
}

#[test]
fn a_click_on_the_news_opens_it_too() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    ui.click("a colleague commented");
    assert!(ui.shows("Reviewers"), "{}", ui.text());
    is_silent(&ui);
}

#[test]
fn news_stay_while_the_user_types_and_go_with_a_key_after_a_while() {
    let mut ui = Ui::real();
    tell(&mut ui, AGENT);
    ui.keys("jjkk");
    says(&ui, AGENT);

    key_later(&mut ui, KeyCode::Char('j'));
    is_silent(&ui);
}

#[test]
fn news_that_are_gone_can_still_be_opened() {
    let mut ui = Ui::real();
    ui.keys("gm");
    says(&ui, "There is no news to open.");

    tell(&mut ui, COMMENT);
    key_later(&mut ui, KeyCode::Char('j'));
    ui.keys("gm");
    assert!(ui.shows("Reviewers"), "{}", ui.text());

    ui.command(":board");
    assert!(!ui.shows("Reviewers"), "{}", ui.text());
    ui.keys("gm");
    assert!(ui.shows("Reviewers"), "{}", ui.text());
}

#[test]
fn the_keys_open_the_news_that_was_there_when_the_first_one_was_pressed() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    tell(&mut ui, RED);
    says(&ui, "(1 more)");

    key_later(&mut ui, KeyCode::Char('g'));
    says(&ui, RED);
    key_later(&mut ui, KeyCode::Char('m'));

    assert!(ui.shows("Reviewers"), "{}", ui.text());
    says(&ui, RED);
    ui.keys("gm");
    assert!(ui.shows("Nightly e2e"), "{}", ui.text());
}

#[test]
fn many_news_become_one_that_leads_to_the_first_list() {
    let mut ui = Ui::real();
    ui.command(":board");
    for text in [AGENT, COMMENT, REVIEW] {
        tell(&mut ui, text);
    }
    says(&ui, "(2 more)");
    tell(&mut ui, RED);
    let expected = " More than 3 things need you. Press gm to see them.";
    assert_eq!(ui.bottom(), expected);

    ui.keys("gm");
    assert!(ui.shows("Needs you"), "{}", ui.text());
}

#[test]
fn newer_news_of_the_same_agent_take_the_place_of_older_ones() {
    let mut ui = Ui::real();
    tell(&mut ui, AGENT);
    ui.buffer();
    ui.app.on_message(ToUi::Snapshot(Box::new(asking())));
    tell(&mut ui, ASKS);
    let expected = " PAY-142: claude asks you. Press gm to open it.";
    assert_eq!(ui.bottom(), expected);
}

#[test]
fn news_never_cover_the_answer_to_what_the_user_did() {
    let mut ui = Ui::real();
    ui.keys("u");
    let answer = ui.bottom();
    assert!(!answer.trim().is_empty());
    tell(&mut ui, AGENT);
    assert_eq!(ui.bottom(), answer);

    // It has its full time after that.
    key_later(&mut ui, KeyCode::Char('j'));
    says(&ui, AGENT);
    ui.keys("j");
    says(&ui, AGENT);

    // Also if it was there before.
    ui.keys("u");
    assert_eq!(ui.bottom(), answer);
    key_later(&mut ui, KeyCode::Char('j'));
    says(&ui, AGENT);
}

#[test]
fn what_the_user_has_before_them_is_no_news() {
    let mut ui = Ui::real();
    tell(&mut ui, AGENT);
    ui.keys("gm");
    tell(&mut ui, AGENT);
    is_silent(&ui);

    // In another window, they don't see it.
    ui.app.on_focus(false);
    tell(&mut ui, AGENT);
    says(&ui, AGENT);
    ui.app.on_focus(true);
    ui.app.on_tick(now());
    is_silent(&ui);
}

#[test]
fn an_open_pull_request_is_no_news_but_another_tab_of_its_story_is() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    ui.keys("gm");
    tell(&mut ui, COMMENT);
    is_silent(&ui);

    ui.keys("1");
    tell(&mut ui, COMMENT);
    says(&ui, COMMENT);
}

#[test]
fn the_pipelines_are_no_news_for_whoever_looks_at_them() {
    let mut ui = Ui::real();
    ui.command(":pipelines");
    tell(&mut ui, RED);
    is_silent(&ui);
    ui.keys("?");
    tell(&mut ui, RED);
    says(&ui, RED);
    ui.keys("gm");
    assert!(ui.shows("Nightly e2e"), "{}", ui.text());

    // A story covers them.
    tell(&mut ui, COMMENT);
    ui.keys("gm");
    tell(&mut ui, RED);
    says(&ui, RED);
}

#[test]
fn an_agent_does_not_say_the_same_twice() {
    for (from, stays) in [(142, false), (151, true)] {
        let mut ui = Ui::real();
        let session = session_in(&mut snapshot(), from).id;
        let text = "I need you";
        let signal = Signal::Attention(text.into());
        ui.app.on_message(ToUi::Signal { session, signal });
        ui.app.on_tick(now());

        tell(&mut ui, AGENT);
        says(&ui, AGENT);
        key_later(&mut ui, KeyCode::Char('j'));
        assert_eq!(ui.shows(text), stays, "{}", ui.text());
    }
}

#[test]
fn what_is_gone_is_said_and_nothing_opens() {
    let gone = with(|s| {
        s.sessions.clear();
        s.prs.clear();
    });
    for (text, expected) in [
        (AGENT, "This agent isn't in the lists any more."),
        (COMMENT, "This pull request isn't in the lists any more."),
    ] {
        let mut ui = Ui::real();
        tell(&mut ui, text);
        key_later(&mut ui, KeyCode::Char('j'));
        receive(&mut ui, gone.clone());
        let before = ui.lines()[4].clone();
        ui.keys("gm");
        says(&ui, expected);
        assert_eq!(ui.lines()[4], before);
    }
}

#[test]
fn text_from_outside_cannot_reach_the_terminal() {
    let mut ui = Ui::real();
    let text = "a\u{1b}[31m\u{202e}b: a pipeline failed";
    tell_of(&mut ui, text, snapshot().account, Some(cause(RED)));
    let bottom = ui.bottom();
    assert!(bottom.contains("a pipeline failed"), "{bottom:?}");
    assert!(!bottom.contains(['\u{1b}', '\u{202e}']), "{bottom:?}");
}

#[test]
fn news_of_another_account_go_with_it() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    let account = JiraAccount {
        site: "https://other.example".into(),
        email: "sam@other.example".into(),
        board: BoardId::Jira(7),
    };
    let next = Snapshot {
        account: Some(account.clone()),
        ..real_snapshot()
    };
    receive(&mut ui, next);
    is_silent(&ui);
    ui.keys("gm");
    says(&ui, "There is no news to open.");
    ui.keys("j");

    // The connection was behind.
    tell(&mut ui, COMMENT);
    is_silent(&ui);
    tell_of(&mut ui, COMMENT, Some(account), Some(cause(COMMENT)));
    says(&ui, COMMENT);
}

#[test]
fn the_menu_opens_the_news_that_was_there_before_it() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    tell(&mut ui, RED);
    key_later(&mut ui, KeyCode::Char(' '));
    for letter in "open the last news".chars() {
        key_later(&mut ui, KeyCode::Char(letter));
    }
    // The other one waits until the menu is closed.
    says(&ui, RED);
    key_later(&mut ui, ENTER);
    assert!(ui.shows("Reviewers"), "{}", ui.text());
    says(&ui, RED);
}

#[test]
fn the_menu_says_that_there_is_no_news() {
    let mut ui = Ui::real();
    ui.key(KeyCode::Char(' '));
    ui.keys("last news");
    assert!(ui.shows("there is no news"), "{}", ui.text());
    ui.key(ESC);
    tell(&mut ui, COMMENT);
    ui.key(KeyCode::Char(' '));
    ui.keys("last news");
    assert!(!ui.shows("there is no news"), "{}", ui.text());
}
