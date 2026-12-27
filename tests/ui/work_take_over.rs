//! The user has the work of an agent wait, goes on with it by hand, and gives it back.

use std::path::PathBuf;

use crossterm::event::KeyCode;
use cruisectl::domain::work::{Hold, Phase, Step, UserWish, WorkPage, WorkRequest, WorkView};
use cruisectl::domain::{Snapshot, StoryKey};
use cruisectl::protocol::ToEngine;
use cruisectl::ui::app::Effect;

use super::detail_support::*;
use super::support::*;
use super::works_support::*;

const FOLDER: &str = "/home/alex/work/feat-PAY-155";

fn told(what: UserWish) -> WorkRequest {
    WorkRequest::Tell {
        work: id(1),
        seen: ago(9),
        what,
    }
}

fn work(change: impl FnOnce(&mut WorkView)) -> Snapshot {
    one(|x| {
        x.since = ago(9);
        change(x);
    })
}

fn held(hold: Hold) -> Snapshot {
    work(|x| x.hold = Some(hold))
}

fn opened(s: Snapshot) -> Ui {
    let mut ui = open_work(s, red_page());
    ui.size = (120, 60);
    ui
}

/// The list of works, with the cursor on the only one.
fn listed(s: Snapshot) -> Ui {
    let mut ui = Ui::showing(s);
    ui.size = (120, 30);
    ui.command(":queue");
    ui
}

fn shell_in(effects: &[Effect]) -> Option<PathBuf> {
    effects.iter().find_map(|effect| match effect {
        Effect::Send(ToEngine::StartShell { folder, .. }) => Some(folder.clone()),
        _ => None,
    })
}

/// `a` takes it back, so nobody has to say yes first.
#[test]
fn a_work_is_paused_at_once() {
    for open in [opened, listed] {
        let mut ui = open(work(|_| {}));
        assert!(hints(&ui).contains("P Pause"), "{}", hints(&ui));
        let (_, request) = asked_once(&ui.keys("P"));
        assert_eq!(request, told(UserWish::Pause));

        let mut ui = open(work(|_| {}));
        let (_, request) = asked_once(&ui.click("P Pause"));
        assert_eq!(request, told(UserWish::Pause));
    }
}

#[test]
fn a_work_that_waits_to_begin_can_be_paused_too() {
    let mut ui = listed(work(|x| x.phase = Phase::Queued));
    let (_, request) = asked_once(&ui.keys("P"));
    assert_eq!(request, told(UserWish::Pause));
}

#[test]
fn where_nothing_can_be_paused_the_key_says_why() {
    let cases = [
        (held(Hold::Paused), "It is paused already. a lets it go on."),
        (held(Hold::TakenOver), "You have taken over."),
        (held(asks_about_tests()), "It waits for you already."),
        (work(|x| x.phase = Phase::Clean), "Nothing runs here"),
        (work(|x| x.phase = Phase::WithTeam), "Nothing runs here"),
        (work(|x| x.phase = Phase::Merged), "This work is over."),
    ];
    for (s, why) in cases {
        for open in [opened, listed] {
            let mut ui = open(s.clone());
            assert!(!hints(&ui).contains("P Pause"), "{}", hints(&ui));
            assert_eq!(asked_for(&ui.keys("P")), [], "{why}");
            assert!(ui.bottom().contains(why), "{why}\n{}", ui.text());
        }
    }
}

#[test]
fn a_work_is_taken_over_only_after_a_yes() {
    let mut ui = opened(work(|x| x.step = Some(Step::Build)));
    assert!(hints(&ui).contains("t Take over"), "{}", hints(&ui));
    assert_eq!(asked_for(&ui.click("t Take over")), []);
    let text = question(&ui);
    for part in [
        "Take over PAY-155 in shop/billing-api?",
        "The step that runs is cut short. What it has changed so far stays in the work folder.",
        "The agent does nothing more here until you hand it back.",
        &format!("The work folder is {FOLDER}"),
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    assert_eq!(asked_for(&ui.keys("n")), []);
    ui.keys("t");
    let (_, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(UserWish::TakeOver));
}

/// These agents may only read.
#[test]
fn a_step_that_changes_no_file_leaves_nothing_there() {
    let mut ui = opened(work(|x| x.step = Some(Step::Review)));
    ui.keys("t");
    let text = question(&ui);
    assert!(text.contains("The step that runs is cut short."), "{text}");
    assert!(!text.contains("changed so far"), "{text}");
}

/// Nothing is cut short then.
#[test]
fn a_question_can_be_answered_by_taking_over() {
    let mut ui = opened(held(asks_about_tests()));
    ui.keys("t");
    let text = question(&ui);
    assert!(!text.contains("cut short"), "{text}");
    let (_, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(UserWish::TakeOver));
}

/// The list doesn't look for the folder, and a page can lack it.
#[test]
fn a_work_folder_that_nobody_has_seen_is_not_called_gone() {
    let mut ui = listed(work(|_| {}));
    ui.keys("t");
    let text = question(&ui);
    assert!(
        text.contains("Its page says where the work folder is."),
        "{text}"
    );

    let unread = WorkPage {
        is_folder_unread: true,
        ..WorkPage::default()
    };
    for (page, says) in [
        (unread, "Nobody could look for its work folder."),
        (WorkPage::default(), "It has no work folder."),
    ] {
        let mut ui = open_work(work(|_| {}), page);
        ui.keys("t");
        let text = question(&ui);
        assert!(text.contains(says), "{says}\n{text}");
    }
}

#[test]
fn where_nothing_can_be_taken_over_the_key_says_why() {
    let cases = [
        (work(|x| x.phase = Phase::Queued), "There is no work folder"),
        (
            work(|x| x.phase = Phase::Doing(Step::Folder)),
            "There is no work folder",
        ),
        (work(|x| x.phase = Phase::Merged), "This work is over."),
        (work(|x| x.phase = Phase::Dropped), "This work is over."),
    ];
    for (s, why) in cases {
        for open in [opened, listed] {
            let mut ui = open(s.clone());
            assert!(!hints(&ui).contains("Take over"), "{}", hints(&ui));
            assert_eq!(asked_for(&ui.keys("t")), [], "{why}");
            assert!(!ui.shows("Please confirm"), "{why}\n{}", ui.text());
            assert!(ui.bottom().contains(why), "{why}\n{}", ui.text());
        }
    }
}

#[test]
fn what_was_taken_over_is_handed_back_after_a_yes() {
    for open in [opened, listed] {
        let mut ui = open(held(Hold::TakenOver));
        assert!(hints(&ui).contains("t Hand back"), "{}", hints(&ui));
        assert_eq!(asked_for(&ui.click("t Hand back")), []);
        let text = question(&ui);
        for part in [
            "Hand PAY-155 in shop/billing-api back?",
            "tests and commits all that is in the work folder now",
            "up to the push and the reviews",
            "The agent doesn't go on with its plan.",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        let (_, request) = asked_once(&ui.keys("y"));
        assert_eq!(request, told(UserWish::HandBack));
    }
}

/// Whoever is told to hand it back has to know how.
#[test]
fn the_keys_for_the_agent_name_the_way_back() {
    for key in ["a", "C", "P"] {
        let mut ui = opened(held(Hold::TakenOver));
        assert_eq!(asked_for(&ui.keys(key)), []);
        assert!(
            ui.bottom().contains("t hands it back to the agent."),
            "{key}\n{}",
            ui.text()
        );
    }
}

/// The agent may still write its last file.
#[test]
fn it_says_so_until_the_last_step_has_left_the_folder() {
    let ending = |step| {
        work(|x| {
            x.hold = Some(Hold::TakenOver);
            x.step = step;
        })
    };
    let still = "Its last step is still ending. Wait with your changes until this line is gone.";
    let mut ui = opened(ending(Some(Step::Build)));
    assert!(ui.shows(still), "{}", ui.text());
    assert_eq!(shell_in(&ui.keys("S")), None);
    assert!(ui.bottom().contains("still ending"), "{}", ui.text());
    let ui = opened(ending(None));
    assert!(!ui.shows("still ending"), "{}", ui.text());
}

#[test]
fn a_shell_opens_in_the_folder_that_was_taken_over() {
    let mut ui = opened(held(Hold::TakenOver));
    assert!(hints(&ui).contains("S Shell there"), "{}", hints(&ui));
    assert_eq!(shell_in(&ui.keys("S")), Some(FOLDER.into()));
    // An agent works there otherwise.
    for s in [work(|_| {}), held(Hold::Paused)] {
        let mut ui = opened(s);
        assert!(!hints(&ui).contains("S Shell"), "{}", hints(&ui));
        assert_ne!(shell_in(&ui.keys("S")), Some(FOLDER.into()));
    }
}

/// Without this, a key would be for the work above it.
#[test]
fn at_the_terminals_below_a_work_the_keys_do_nothing() {
    let mut s = work(|_| {});
    let mut session = real_snapshot().sessions[0].clone();
    session.story = StoryKey("PAY-155".into());
    session.repo = "shop/billing-api".into();
    s.sessions = vec![session];
    let mut ui = opened(s);
    ui.keys("G");
    for key in ["P", "t"] {
        assert_eq!(asked_for(&ui.keys(key)), []);
        assert!(!ui.shows("Please confirm"), "{key}\n{}", ui.text());
        ui.key(KeyCode::Esc);
        ui.keys("3G");
    }
}

#[test]
fn elsewhere_the_keys_say_where_to_use_them() {
    for key in ["P", "t"] {
        let mut ui = Ui::demo();
        ui.command(":board");
        assert_eq!(asked_for(&ui.keys(key)), []);
        let text = "Use this on the work of an agent, in :queue.";
        assert!(ui.bottom().contains(text), "{key}\n{}", ui.text());
    }
}

/// Whoever answers in the list has to open the work first.
#[test]
fn a_narrow_list_still_shows_how_to_open_a_work() {
    let mut ui = listed(held(asks_about_tests()));
    ui.size = (80, 24);
    assert!(hints(&ui).contains("Enter Open"), "{}", hints(&ui));
}

#[test]
fn how_a_work_with_the_user_looks() {
    for (width, height) in [(80, 24), (160, 45)] {
        let mut ui = opened(held(Hold::TakenOver));
        ui.size = (width, height);
        insta::assert_snapshot!(format!("taken_over_{width}x{height}"), ui.text());
        ui.keys("t");
        insta::assert_snapshot!(format!("hand_back_{width}x{height}"), ui.text());
    }
    let mut ui = opened(work(|x| x.step = Some(Step::Build)));
    ui.size = (80, 24);
    ui.keys("t");
    insta::assert_snapshot!("take_over_80x24", ui.text());
}
