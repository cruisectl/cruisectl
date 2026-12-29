//! The user says how a criterion of a story gets checked, from the tab Overview.

use cruisectl::domain::agreed::{Agreed, Left, Way, read_checks, unanswered};
use cruisectl::domain::proof::{CheckBy, CriterionId, SeenCheck, SeenProof};
use cruisectl::domain::work::{Hold, Need, Phase, Step, UserWish, WorkRequest, WorkView};
use cruisectl::domain::{Snapshot, StoryKey, Subject};
use cruisectl::protocol::{ActionOutcome, ToUi};
use cruisectl::ui::app::Effect;
use serde_json::{Value, json};

use super::proofs::{a_look, a_run, a_test, overview_of, page, planned, proof};
use super::support::*;
use super::works_support::{asked_for, asked_once, id, one, works_in};

const CRITERION: &str = "Refunds work";
const OTHER: &str = "The customer gets a mail";

/// The cursor is on the first criterion, which has this check.
pub fn at_criterion(s: Snapshot, check: Option<SeenCheck>) -> Ui {
    let with = |x: &mut SeenProof| (x.check, x.opens) = (check, None);
    let criteria = vec![proof(CRITERION, with), proof(OTHER, |_| {})];
    let mut ui = overview_of(s, Ok(page(criteria)));
    ui.click(CRITERION);
    ui
}

/// The user is asked about the check of each of these criteria, since no agent has read it.
fn asked_about(checks: &[(&str, Value)]) -> Snapshot {
    let criteria: Vec<String> = checks.iter().map(|(text, _)| (*text).into()).collect();
    let list = Agreed::of(&criteria);
    let numbered = (1..).zip(checks);
    let checks: Vec<Value> = numbered
        .map(|(number, (_, check))| json!({ "number": number, "check": check }))
        .collect();
    let answers = read_checks(&json!(checks), &list).expect("checks");
    let list = list.with(&answers);
    let list = list.clone().with(&unanswered(&list, Left::Reading));
    one(|work| work.hold = Some(Hold::Needs(Need::ChecksOpen(list))))
}

fn json_test() -> Value {
    json!({ "kind": "test", "what": "Visa pays", "path": "tests/pay.rs" })
}

fn json_run() -> Value {
    json!({ "kind": "run", "what": "End to end", "path": null })
}

/// One letter more, in front of this text in its field.
fn write_before(ui: &mut Ui, text: &str) {
    ui.click(text);
    ui.keys("x");
}

/// The check that these effects set, for the first criterion.
fn set(effects: &[Effect]) -> (u64, Way) {
    let (ask, request) = asked_once(effects);
    let WorkRequest::Tell { work, seen, what } = request else {
        panic!("{request:?}");
    };
    let UserWish::SetCheck { criterion, way } = what else {
        panic!("{what:?}");
    };
    let expected = (id(1), now(), CriterionId::of(CRITERION));
    assert_eq!((work, seen, criterion), expected);
    (ask, way)
}

#[test]
fn a_criterion_without_a_check_gets_one_of_the_user() {
    let mut ui = at_criterion(one(|_| {}), Some(SeenCheck::Open));
    assert!(ui.hints().contains("E Change check"), "{}", ui.text());

    ui.keys("E");
    assert!(ui.shows("Change how this criterion gets checked"));
    for text in [CRITERION, "Write it here."] {
        assert!(ui.shows(text), "{}", ui.text());
    }
    // Without a word there is nothing to go by.
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    assert!(ui.shows("Say first how to check it."), "{}", ui.text());
    ui.keys("Half of it goes back");

    let (_, way) = set(&ui.ctrl('s'));
    assert_eq!(
        way,
        Way::test("Half of it goes back", None).expect("a check")
    );
}

#[test]
fn the_form_begins_with_the_check_that_is_there() {
    let check = planned(a_test(Some("src/refund.rs")), CheckBy::Agents, None);
    let mut ui = at_criterion(one(|_| {}), Some(check));
    ui.keys("E");
    for text in ["Half of a payment goes back", "src/refund.rs"] {
        assert!(ui.shows(text), "{}", ui.text());
    }
    let (_, way) = set(&ui.ctrl('s'));
    let same = Way::test("Half of a payment goes back", Some("src/refund.rs"));
    assert_eq!(way, same.expect("a check"));

    for (way, same) in [
        (a_run(), Way::run("End to end")),
        (a_look(), Way::look("The mail in the inbox")),
    ] {
        let mut ui = at_criterion(one(|_| {}), Some(planned(way, CheckBy::Agents, None)));
        ui.keys("E");
        assert_eq!(set(&ui.ctrl('s')).1, same.expect("a check"));
    }
}

#[test]
fn the_form_begins_with_the_check_that_the_user_is_asked_about() {
    for (check, same) in [
        (json_test(), Way::test("Visa pays", Some("tests/pay.rs"))),
        (json_run(), Way::run("End to end")),
    ] {
        let s = asked_about(&[(OTHER, json_test()), (CRITERION, check)]);
        let mut ui = at_criterion(s, Some(SeenCheck::Open));
        ui.keys("E");
        assert_eq!(set(&ui.ctrl('s')).1, same.expect("a check"));
    }
}

#[test]
fn the_form_says_if_saving_it_starts_the_build() {
    let (this, other) = ((CRITERION, json_test()), (OTHER, json_run()));
    for (s, starts) in [
        (asked_about(std::slice::from_ref(&this)), true),
        (asked_about(&[this, other.clone()]), false),
        (asked_about(&[other]), false),
        (one(|_| {}), false),
    ] {
        let mut ui = at_criterion(s, Some(SeenCheck::Open));
        ui.keys("E");
        assert!(ui.shows("Change how this criterion"), "{}", ui.text());
        assert_eq!(ui.shows("starts the build"), starts, "{}", ui.text());
    }
}

#[test]
fn the_form_says_if_an_agent_at_work_does_not_hear_of_it() {
    for (step, is_missed) in [
        (Some(Step::Build), true),
        (Some(Step::Review), true),
        (Some(Step::Test), false),
        (None, false),
    ] {
        let mut ui = at_criterion(one(|work| work.step = step), Some(SeenCheck::Open));
        ui.keys("E");
        assert!(ui.shows("Change how this criterion"), "{}", ui.text());
        let says = ui.shows("doesn't hear of it");
        assert_eq!(says, is_missed, "{step:?}\n{}", ui.text());
    }
}

/// The words of others have a bar in front, also where they go on in the next row.
#[test]
fn each_row_of_a_long_criterion_has_the_bar() {
    let form = |times| {
        let long = "refunds ".repeat(times);
        let criteria = vec![proof(long.trim(), |x| x.opens = None)];
        let mut ui = overview_of(one(|_| {}), Ok(page(criteria)));
        ui.click("refunds refunds");
        ui.keys("E");
        assert!(ui.shows("Change how this criterion"), "{}", ui.text());
        let lines = ui.lines().into_iter();
        let rows: Vec<String> = lines.filter(|line| line.contains("refunds")).collect();
        for row in &rows {
            assert!(row.trim_start().starts_with("│ refunds"), "{}", ui.text());
        }
        rows
    };
    assert_eq!(form(20).len(), 3);
    let cut = form(100);
    assert_eq!(cut.len(), 4);
    assert!(cut[3].trim_end().ends_with('…'), "{cut:?}");
}

#[test]
fn a_reason_not_to_save_goes_away_with_the_next_key() {
    let mut ui = at_criterion(one(|_| {}), Some(SeenCheck::Open));
    ui.keys("E");
    ui.app.on_paste(&"x".repeat(2_001));
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    let why = "A check has at most 2,000 characters. Make it shorter.";
    assert!(ui.shows(why), "{}", ui.text());

    ui.key(BACKSPACE);
    assert!(!ui.shows(why), "{}", ui.text());
    set(&ui.ctrl('s'));
}

/// Only a test has a file.
#[test]
fn another_kind_of_check_keeps_what_was_written() {
    let check = planned(a_test(Some("src/refund.rs")), CheckBy::Agents, None);
    let of_test = || at_criterion(one(|_| {}), Some(check.clone()));
    let mut ui = of_test();
    ui.keys("E");
    ui.click("a run");
    assert!(!ui.shows("src/refund.rs"), "{}", ui.text());
    let (_, way) = set(&ui.ctrl('s'));
    let run = Way::run("Half of a payment goes back");
    assert_eq!(way, run.expect("a check"));

    let mut ui = of_test();
    ui.keys("E");
    write_before(&mut ui, "src/refund.rs");
    ui.click("a run");
    ui.click("a look");
    ui.click("a test");
    assert!(ui.shows("xsrc/refund.rs"), "{}", ui.text());
}

#[test]
fn what_the_user_wrote_is_only_thrown_away_after_a_yes() {
    let check = planned(a_test(Some("src/refund.rs")), CheckBy::Agents, None);
    for (field, asks) in [
        (None, false),
        (Some("Half of a payment"), true),
        (Some("src/refund.rs"), true),
    ] {
        let mut ui = at_criterion(one(|_| {}), Some(check.clone()));
        ui.keys("E");
        if let Some(field) = field {
            write_before(&mut ui, field);
        }
        ui.key(ESC);
        assert_eq!(
            ui.shows("Throw away what you wrote?"),
            asks,
            "{field:?}\n{}",
            ui.text()
        );
    }
}

/// What the open view asks now, one after the other. Nobody knows an answer.
fn questions(ui: &mut Ui) -> Vec<Subject> {
    let mut asked = Vec::new();
    while asked.len() < 5
        && let Some((ask, at)) = ui.looks_for(now())
    {
        asked.push(at.clone());
        let answer = Err("Nobody knows.".into());
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
    asked
}

#[test]
fn the_new_check_is_read_as_soon_as_it_is_kept() {
    let check = planned(a_run(), CheckBy::Agents, None);
    let mut ui = at_criterion(one(|_| {}), Some(check));
    let proofs = Subject::Proofs(id(1));
    assert!(
        !questions(&mut ui).contains(&proofs),
        "it has just been read"
    );
    ui.keys("E");
    ui.keys("x");
    let (ask, _) = set(&ui.ctrl('s'));
    ui.app
        .on_message(outcome(ask, ActionOutcome::Done("Kept.".into())));

    assert!(!ui.shows("Change how this criterion"), "{}", ui.text());
    assert!(questions(&mut ui).contains(&proofs));
}

#[test]
fn nobody_changes_the_checks_of_a_work_that_has_ended() {
    let mut s = one(|work| work.phase = Phase::Merged);
    // Another one still goes on.
    let other = WorkView {
        id: id(2),
        story: StoryKey("PAY-142".into()),
        ..one(|_| {}).works.expect("works").remove(0)
    };
    works_in(&mut s).insert(0, other);
    let mut ui = at_criterion(s, None);
    assert!(!ui.hints().contains("Change check"), "{}", ui.text());

    assert_eq!(ui.keys("E"), []);
    assert!(!ui.shows("Change how this criterion"), "{}", ui.text());
    assert!(ui.shows("has ended"), "{}", ui.text());
}

#[test]
fn whoever_is_at_no_criterion_hears_where_to_go() {
    let go = "Go to a criterion";
    for (s, is_named) in [
        (one(|_| {}), true),
        (one(|work| work.phase = Phase::Merged), false),
    ] {
        let mut ui = at_criterion(s, Some(SeenCheck::Open));
        ui.keys("gg");
        assert!(!ui.hints().contains("Change check"), "{}", ui.text());
        ui.keys("E");
        assert_eq!(ui.shows(go), is_named, "{}", ui.text());
        assert_eq!(ui.shows("Go to a comment"), !is_named, "{}", ui.text());

        // An answer is only for comments.
        ui.keys("C");
        assert!(ui.shows("Go to a comment"), "{}", ui.text());

        // Nothing but a comment is there.
        ui.keys("2");
        ui.keys("E");
        assert!(!ui.shows(go), "{}", ui.text());
    }

    let mut ui = overview_of(one(|_| {}), Ok(page(Vec::new())));
    ui.keys("E");
    assert!(!ui.shows(go), "{}", ui.text());
}

#[test]
fn the_details_of_a_criterion_lead_to_its_check_too() {
    let mut ui = at_criterion(one(|_| {}), Some(SeenCheck::Missing));
    ui.click("This criterion has no agreed check.");
    ui.keys("E");
    assert!(ui.shows("Change how this criterion"), "{}", ui.text());
}
