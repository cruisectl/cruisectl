//! What the reviewer still finds after all rounds, and the user leaves as it is.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use cruisectl::domain::review::FindingState;
use cruisectl::domain::work::{AskedPoint, Hold, Need, Unsettled, UserWish, WorkPage};
use jiff::{SignedDuration, Timestamp};

use super::detail_support::{ago, show};
use super::settling::*;
use super::support::*;
use super::works_support::*;

fn used_up(ids: &[&str]) -> Hold {
    Hold::Needs(Need::RoundsUsed(ids.iter().map(|id| finding(id)).collect()))
}

/// Without what a writer has said about it, since nobody has settled it.
fn left(id: &str, words: &str) -> AskedPoint {
    let mut left = point(id, words);
    left.reason = None;
    if let Some(finding) = &mut left.finding {
        finding.state = FindingState::Open;
    }
    left
}

fn left_page(all: Vec<AskedPoint>) -> WorkPage {
    page(9, Unsettled::Left(dispute(all)))
}

/// A work whose rounds are used up, with the page open where the user leaves the rest.
fn leaving(all: Vec<AskedPoint>) -> Ui {
    let ids: Vec<_> = all.iter().map(|one| one.point.clone()).collect();
    let page = left_page(all);
    let hold = Hold::Needs(Need::RoundsUsed(ids));
    let mut ui = open_work(asking(hold), page.clone());
    ui.size = (80, 24);
    assert_eq!(asked_for(&ui.keys("O")), []);
    tell_page(&mut ui, Ok(page));
    ui
}

/// With all of it on the screen, so that it can go out.
pub fn form() -> Ui {
    let mut ui = leaving(vec![left("f1", "It rounds down")]);
    ui.size = (80, 60);
    ui
}

/// One answer is enough, and it says what it is about.
#[test]
fn all_that_is_left_can_be_called_good_enough_at_once() {
    let mut ui = leaving(vec![left("f1", "It rounds down"), left("f2", "A typo")]);
    ui.size = (80, 60);
    for text in [
        "Good enough as it is? PAY-155",
        "│ It rounds down",
        "│ A typo",
        "Others can read your reason in the pull request.",
        "Good enough for now",
    ] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }

    let (_, request) = asked_once(&ui.ctrl('s'));

    let reason = "Good enough for now".into();
    assert_eq!(request, told(9, UserWish::LeaveRest(reason)));
}

/// The reviewer has never seen the app, so it must not stand behind what that has shown.
#[test]
fn each_finding_that_is_left_names_the_agent_that_has_found_it() {
    let text_of = |all: Vec<AskedPoint>| {
        let mut ui = leaving(all);
        ui.size = (120, 80);
        ui.text()
    };
    let (reviewer, trier) = ("The reviewer", "The agent that tried the app");

    let both = text_of(vec![left("f1", "It rounds down"), point_of_the_app()]);
    let parts = [
        "The reviewer (opencode) has found this",
        "│ It rounds down",
        "The agent that tried the app (codex) has found this",
        "│ It is paid twice",
        "The agent that tried the app (codex) tried this:",
        "The reviewer (opencode) looked at this:",
    ];
    let mut rest = &both[..];
    for part in parts {
        let at = rest.find(part);
        let at = at.unwrap_or_else(|| panic!("{part} isn't there or too early\n{both}"));
        rest = &rest[at + part.len()..];
    }

    let mut other = point_of_the_app();
    other.point = finding("trial/2");
    let app = text_of(vec![point_of_the_app(), other]);
    // The list belongs to the trial, so it would only be longer to read with each finding.
    assert_eq!(app.matches("tried this:").count(), 1, "{app}");
    assert!(app.contains(trier) && !app.contains(reviewer), "{app}");
    let code = text_of(vec![left("f1", "It rounds down")]);
    assert!(code.contains(reviewer) && !code.contains(trier), "{code}");

    let mut lost = point_of_the_app();
    (lost.finding, lost.trial) = (None, None);
    let lost = text_of(vec![lost]);
    let words = "What the agent that tried the app has found can't be read any more.";
    assert!(lost.contains(words), "{lost}");
}

/// Some terminals keep `Ctrl+s` for themselves.
#[test]
fn the_last_row_sends_it_too() {
    let mut ui = leaving(vec![left("f1", "It rounds down")]);
    ui.size = (80, 60);
    ui.text();
    assert_eq!(asked_for(&ui.key(KeyCode::Tab)), []);
    assert!(ui.shows("Enter Send"), "{}", ui.text());
    let (_, request) = asked_once(&ui.key(KeyCode::Enter));
    let reason = "Good enough for now".into();
    assert_eq!(request, told(9, UserWish::LeaveRest(reason)));
}

#[test]
fn the_reason_can_be_another_one() {
    let mut ui = leaving(vec![left("f1", "It rounds down")]);
    ui.size = (80, 60);
    ui.text();
    ui.keys(", we fix it in May");
    let (_, request) = asked_once(&ui.ctrl('s'));
    let reason = "Good enough for now, we fix it in May".into();
    assert_eq!(request, told(9, UserWish::LeaveRest(reason)));
}

/// It stands in the pull request, where the rest of it would be missing.
#[test]
fn a_reason_that_is_empty_or_too_long_is_not_sent() {
    let mut ui = form();
    ui.text();
    ui.ctrl('u');
    for nothing in ["", " ", "?!"] {
        ui.keys(nothing);
        assert_eq!(asked_for(&ui.ctrl('s')), [], "{nothing:?}");
        assert!(ui.shows("Write why this is fine."), "{}", ui.text());
    }
    ui.ctrl('u');
    ui.app.on_paste(&"x".repeat(301));
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    assert!(ui.shows("at most 300 characters"), "{}", ui.text());
    ui.key(BACKSPACE);
    assert_eq!(asked_for(&ui.ctrl('s')).len(), 1);
}

#[test]
fn nobody_leaves_what_they_have_not_read_to_the_end() {
    let long = "It rounds down for amounts above one hundred. ".repeat(40);
    let mut ui = leaving(vec![left("f1", &long), left("f2", "The last one")]);
    ui.text();
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    assert!(ui.shows("Read it to the end first."), "{}", ui.text());
    for _ in 0..8 {
        ui.key(KeyCode::PageDown);
        ui.text();
    }
    assert!(ui.shows("The last one"), "{}", ui.text());
    assert_eq!(asked_for(&ui.ctrl('s')).len(), 1);
}

fn after(milliseconds: i64) -> Timestamp {
    now() + SignedDuration::from_millis(milliseconds)
}

/// Words come some seconds after the form has opened, and once more with another question.
#[test]
fn words_that_have_just_come_can_not_be_sent_away_unread() {
    let page_of = |since, id, words| page(since, Unsettled::Left(dispute(vec![left(id, words)])));
    let first = || {
        let page = page_of(9, "f1", "It rounds down");
        let mut ui = open_work(asking(used_up(&["f1"])), page.clone());
        ui.size = (80, 60);
        ui.keys("O");
        (ui, page)
    };
    let other = || {
        let mut ui = form();
        ui.text();
        let mut s = asking(used_up(&["f2"]));
        works_in(&mut s)[0].since = ago(3);
        show(&mut ui, s);
        (ui, page_of(3, "f2", "It loses money"))
    };
    let ctrl_s = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
    for key in [ctrl_s, KeyCode::Enter.into()] {
        for is_first in [true, false] {
            let (mut ui, page) = if is_first { first() } else { other() };
            ui.key(KeyCode::Tab);
            ui.buffer_at(after(5_000));
            assert_eq!(asked_for(&ui.app.on_key(key, after(6_000))), []);
            tell_page(&mut ui, Ok(page));
            ui.buffer_at(after(10_000));
            let early = ui.app.on_key(key, after(10_010));
            assert_eq!(asked_for(&early), [], "{key:?}\n{}", ui.text());
            let later = ui.app.on_key(key, after(11_000));
            assert_eq!(asked_for(&later).len(), 1, "{key:?}\n{}", ui.text());
        }
    }
}

/// A yes to the old findings must not count for new ones.
#[test]
fn another_question_has_to_be_read_before_anything_is_sent() {
    let mut ui = leaving(vec![left("f1", "It rounds down")]);
    ui.size = (80, 60);
    ui.text();
    let mut s = asking(used_up(&["f2"]));
    works_in(&mut s)[0].since = ago(3);
    show(&mut ui, s);
    assert!(!ui.shows("It rounds down"), "{}", ui.text());
    assert!(
        ui.shows("The question is another one now."),
        "{}",
        ui.text()
    );
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    assert!(ui.shows("Wait until all of it is here."), "{}", ui.text());
}

#[test]
fn what_nobody_asks_any_more_can_not_be_left() {
    let mut ui = leaving(vec![left("f1", "It rounds down")]);
    ui.size = (80, 60);
    ui.text();
    show(&mut ui, one(|x| x.since = ago(3)));
    assert!(ui.shows("This isn't asked any more"), "{}", ui.text());
    assert_eq!(asked_for(&ui.ctrl('s')), []);
}

/// Before that, the reviewer and the agent have not done what they can.
#[test]
fn only_what_is_left_after_all_rounds_can_be_good_enough() {
    let mut ui = open_work(asking(asks_about_tests()), red_page());
    assert_eq!(asked_for(&ui.keys("O")), []);
    assert!(!ui.shows("Good enough as it is?"), "{}", ui.text());
    assert!(ui.shows("call good enough"), "{}", ui.text());
}

/// Findings about the title or the description have a page of their own.
#[test]
fn the_words_of_the_pull_request_are_settled_first() {
    let mut s = asking(used_up(&["f1"]));
    works_in(&mut s)[0].wrong_words = vec![finding("f2")];
    let mut ui = open_work(s, red_page());
    assert_eq!(asked_for(&ui.keys("O")), []);
    let why = "Decide first about the title and the description.";
    assert!(ui.shows(why), "{}", ui.text());
}

/// Who doesn't know the key finds it among the answers.
#[test]
fn the_question_names_good_enough_as_an_answer() {
    let ui = open_work(asking(used_up(&["f1"])), left_page(vec![left("f1", "It")]));
    assert!(ui.shows("Call it good enough"), "{}", ui.text());
}
