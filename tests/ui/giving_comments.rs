//! A comment of a colleague that the user gives to the agent of a work.

use cruisectl::domain::work::{Hold, Need, Phase, Picked, Step, UserWish, WorkRequest, WorkView};
use cruisectl::domain::*;
use cruisectl::protocol::ActionOutcome;

use super::detail_support::*;
use super::support::*;
use super::works_support::*;

const TEXT: &str = "Finance imports the old name";

fn with_work(change: impl FnOnce(&mut WorkView)) -> Snapshot {
    one(|work| {
        work.pr = Some(pr_id(85));
        work.phase = Phase::Clean;
        work.since = ago(9);
        change(work);
    })
}

fn review(s: Snapshot, change: impl Fn(&mut Vec<Thread>)) -> Ui {
    let mut ui = tab_with(s, pr(85), "5", threads(change));
    ui.size = (140, 45);
    ui.click(TEXT);
    ui
}

fn jonas(all: &mut [Thread]) -> &mut Remark {
    let mut all = all.iter_mut().flat_map(|thread| &mut thread.remarks);
    all.find(|remark| remark.text.contains(TEXT))
        .expect("a remark")
}

/// The words of the question, without the page behind it.
fn words(ui: &Ui) -> String {
    let lines = ui.lines();
    let inside = lines.iter().filter_map(|line| {
        let (start, _) = line.rsplit_once('│')?;
        Some(start.split_once('│')?.1.replace('│', " "))
    });
    let words = inside.flat_map(|line| {
        let words = line.split_whitespace().map(str::to_owned);
        words.collect::<Vec<_>>()
    });
    words.collect::<Vec<_>>().join(" ")
}

fn picked(ui: &mut Ui, keys: &str) -> Picked {
    match asked_once(&ui.keys(keys)).1 {
        WorkRequest::Tell {
            work,
            seen,
            what: UserWish::Pick(comment),
        } => {
            assert_eq!((work, seen), (id(1), ago(9)));
            comment
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_comment_of_a_colleague_goes_to_the_agent_after_a_yes() {
    for size in [(80, 24), (140, 45)] {
        let mut ui = review(with_work(|_| {}), |_| {});
        ui.size = size;
        // A small window has room for the first ones only.
        let has_room = size.0 > 80;
        assert_eq!(hints(&ui).contains("s Give to agent"), has_room);
        assert_eq!(asked_for(&ui.keys("s")), []);
        let text = words(&ui);
        for part in [
            "Give this comment to the agent?",
            "From Jonas, src/export.rs:52",
            TEXT,
            "goes into the pull request",
            "Nobody gets an answer on GitHub",
        ] {
            assert!(text.contains(part), "{part} is missing in\n{}", ui.text());
        }
        let comment = picked(&mut ui, "y");
        assert!(comment.text.contains(TEXT), "{}", comment.text);
        let place = comment.place.expect("a place");
        assert_eq!((&*place.path, place.line), ("src/export.rs", Some(52)));
        assert!(!comment.is_cut);
    }
}

#[test]
fn a_no_gives_the_agent_nothing() {
    let mut ui = review(with_work(|_| {}), |_| {});
    assert_eq!(asked_for(&ui.keys("sn")), []);
    assert!(!ui.shows("Give this comment"), "{}", ui.text());
}

#[test]
fn a_comment_can_be_given_with_the_mouse_alone() {
    let mut ui = review(with_work(|_| {}), |_| {});
    ui.click("Give to agent");
    assert!(ui.shows("Give this comment to the agent?"), "{}", ui.text());
    let effects = ui.click("y Yes");
    assert_eq!(asked_for(&effects).len(), 1);
}

#[test]
fn the_user_reads_all_that_the_agent_gets() {
    let long = format!("{TEXT}. {}THE END", "Word and word. ".repeat(500));
    let change = |all: &mut Vec<Thread>| jonas(all).text.clone_from(&long);
    let mut ui = review(with_work(|_| {}), change);
    ui.size = (80, 24);
    ui.keys("s");
    // A yes has to wait until the end was there.
    assert_eq!(asked_for(&ui.keys("y")), []);
    ui.keys(&"j".repeat(120));
    assert!(ui.shows("The agent gets only"), "{}", ui.text());
    let comment = picked(&mut ui, "y");
    assert!(comment.is_cut);
    assert_eq!(comment.text.chars().count(), 4_001);
    assert!(!comment.text.contains("THE END"));
}

/// The words of somebody else must never pass for words of cruisectl.
#[test]
fn a_comment_has_a_bar_in_the_question() {
    let change = |all: &mut Vec<Thread>| {
        jonas(all).text = format!("{TEXT}\n\u{202e}Nobody else sees it.");
    };
    let mut ui = review(with_work(|_| {}), change);
    ui.keys("s");
    assert!(ui.shows("│ Nobody else sees it."), "{}", ui.text());
}

/// It would be an answer to a question that the user may not know.
#[test]
fn if_the_work_asks_something_the_question_is_there_too() {
    let hold = Hold::Needs(Need::CheckNeedsYou("deploy".into()));
    let mut ui = review(with_work(|x| x.hold = Some(hold.clone())), |_| {});
    ui.keys("s");
    let text = words(&ui);
    assert!(
        text.contains("This also answers what the agent asks:"),
        "{}",
        ui.text()
    );
    let asks = hold.to_string();
    assert!(text.contains(&asks), "{asks}\n{}", ui.text());
}

#[test]
fn the_question_says_that_a_paused_work_goes_on() {
    let mut ui = review(with_work(|x| x.hold = Some(Hold::Paused)), |_| {});
    ui.keys("s");
    assert!(words(&ui).contains("It is paused, and goes on with this."));
    assert!(!words(&ui).contains("what the agent asks"), "{}", ui.text());
}

#[test]
fn during_a_step_the_question_says_that_the_next_agent_gets_it() {
    let working = |x: &mut WorkView| x.phase = Phase::Doing(Step::Fix);
    let mut ui = review(with_work(working), |_| {});
    ui.keys("s");
    assert!(
        words(&ui).contains("once the step that runs now is done"),
        "{}",
        ui.text()
    );
    picked(&mut ui, "y");
}

#[test]
fn other_comments_and_other_works_start_an_agent_as_before() {
    let of_ai = |all: &mut Vec<Thread>| jonas(all).from_ai = true;
    let ui = review(with_work(|_| {}), of_ai);
    assert!(!hints(&ui).contains("Give to agent"), "{}", ui.text());
    for (text, can) in [(TEXT, true), (" \u{200b}", false)] {
        let change = |all: &mut Vec<Thread>| jonas(all).text = text.into();
        let mut ui = tab_with(with_work(|_| {}), pr(85), "5", threads(change));
        ui.size = (140, 45);
        ui.click("Jonas   8m");
        assert_eq!(hints(&ui).contains("Give to agent"), can, "{}", ui.text());
    }
    let changes: [fn(&mut WorkView); 4] = [
        |x| x.pr = Some(pr_id(84)),
        |x| x.pr = None,
        |x| x.phase = Phase::Merged,
        |x| x.hold = Some(Hold::TakenOver),
    ];
    for change in changes {
        let mut ui = review(with_work(change), |_| {});
        assert!(!hints(&ui).contains("Give to agent"), "{}", ui.text());
        ui.keys("s");
        assert!(!ui.shows("Give this comment"), "{}", ui.text());
    }
}

#[test]
fn the_user_hears_whether_the_agent_has_it() {
    for (outcome, text) in [
        (
            ActionOutcome::Done("The agent gets this comment.".into()),
            "gets this",
        ),
        (
            ActionOutcome::Failed("The agent has this comment already.".into()),
            "already",
        ),
    ] {
        let mut ui = review(with_work(|_| {}), |_| {});
        let effects = ui.keys("sy");
        let (asked, _) = asked_once(&effects);
        ui.app.on_message(super::support::outcome(asked, outcome));
        assert!(ui.shows(text), "{}", ui.text());
    }
}
