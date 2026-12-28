//! An agent tidies up a repo, without a story of anybody.

use serde_json::{Value, json};

use super::form_tests::find;
use super::*;
use crate::domain::OwnTaskKind;
use crate::domain::tidy_up::{NoTidyUp, RefusedTidyUp, TidyChange, TidyTopic};
use crate::engine::works::plan::{Checks, order};
use crate::engine::works::tidy_up::{self, tidy_up_task};

const TOPIC: &str = "Sums that are there twice";
const WHY: &str = "Each sum is there once.";

fn finds_nothing() -> Turn {
    Turn::answers(json!({
        "steps": [], "tests": [], "risks": [], "checks": [], "nothing": WHY, "cannot": null,
    }))
}

fn finds_a_place() -> Turn {
    let mut turn = Turn::plans_with(json!([
        agreed_tests::look(1, "The sums"),
        agreed_tests::look(2, "The form"),
        agreed_tests::look(3, "The tests"),
    ]));
    turn.answer.as_mut().expect("an answer")["nothing"] = Value::Null;
    turn
}

/// A work of this kind, or the usual story.
async fn office(
    kind: Option<OwnTaskKind>,
    turns: impl IntoIterator<Item = Turn>,
) -> (Stage, Arc<Team>, WorkId) {
    let team = Team::new(turns);
    let mut new = new_work(1);
    let mut message = "PAY-1 Pay by card".into();
    if let Some(kind) = kind {
        new.story = kind.key(Uuid::from_u128(1));
        let topic = TidyTopic::of(TOPIC).expect("a topic");
        let task = tidy_up_task(&topic).expect("a task");
        team.change_story(|story| *story = task.details(&new.story));
        message = format!("{} {}", new.story, task.title());
        new.beside.own_task = Some(Box::new(task));
    }
    let plan = draft_tests::with_message(&message);
    let stage = Stage::with_team(plan, settings(), Some(team.clone()));
    stage.start().await;
    let id = stage.works.add(new).await.expect("add");
    (stage, team, id)
}

fn builds() -> Vec<Turn> {
    vec![finds_a_place(), Turn::builds("+form")]
}

/// The same, and then another one takes something back.
fn takes_less() -> Vec<Turn> {
    let less = Turn::builds("+less");
    builds().into_iter().chain([less]).collect()
}

/// A review that says that all criteria of a tidy-up are met.
fn finds_no_mistake() -> Turn {
    let mut turn = review_tests::finds_nothing();
    let criteria = &mut turn.answer.as_mut().expect("an answer")["criteria"];
    let of = |number: usize| {
        let mut one = criteria[0].clone();
        one["number"] = number.into();
        one
    };
    *criteria = (1..=3).map(of).collect();
    turn
}

/// With these looks at the change, the last one first.
async fn judged(
    tidied: Vec<TidyChange>,
    kind: OwnTaskKind,
    turns: Vec<Turn>,
) -> (Stage, Arc<Team>, WorkId) {
    let (stage, team, id) = office(Some(kind), []).await;
    stage.world.truth().plan.tidied = tidied;
    team.add_turns(turns);
    (stage, team, id)
}

/// Once it is clean, the user wants something else, and that is pushed too.
async fn send_back(stage: &Stage, id: WorkId) {
    stage.until_phase(id, Phase::Clean).await;
    let wish = Wish::SendBack("Look at the sums".into());
    stage.wish(id, wish).await;
    let is_fixed = |state: &WorkState| state.saved.work.pushed != state.saved.work.reviewed;
    stage.until(id, "pushed again", is_fixed).await;
}

async fn until_opened(stage: &Stage, id: WorkId) {
    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;
}

#[test]
fn the_task_names_the_topic_of_the_user() {
    let longest = "ä".repeat(TidyTopic::MOST);
    for topic in [TOPIC, &longest] {
        let topic = TidyTopic::of(topic).expect("a topic");
        let task = tidy_up_task(&topic).expect("a task");
        assert!(task.title().contains(topic.as_str()));
        let key = OwnTaskKind::TidyUp.key(Uuid::from_u128(1));
        assert_eq!(task.details(&key).criteria.len(), 3);
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_looks_for_one_place_or_none() {
    let turns = [finds_a_place(), Turn::builds("+form")];
    let (stage, team, id) = office(Some(OwnTaskKind::TidyUp), turns).await;
    until_opened(&stage, id).await;

    let jobs = team.jobs();
    let title = jobs[0].data["story"]["title"].as_str().expect("a title");
    assert!(title.contains(TOPIC), "{title}");
    assert!(jobs[0].instructions.contains("- `nothing`: "));
    let shape = jobs[0].shape.as_ref().expect("a shape");
    assert!(shape["properties"].get("nothing").is_some());
    let shape = jobs[1].shape.as_ref().expect("a shape");
    assert!(shape["properties"].get("nothing").is_none());
    // Whoever plans and whoever builds has to know what is thrown away later.
    for job in &jobs[..2] {
        for rule in ["200 lines", "10 files", "behave as before", "dependencies"] {
            assert!(job.instructions.contains(rule), "{rule}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn if_nothing_is_worth_it_the_work_is_over() {
    let (stage, team, id) = office(Some(OwnTaskKind::TidyUp), [finds_nothing()]).await;
    stage.until_phase(id, Phase::Dropped).await;

    assert_eq!(team.jobs().len(), 1);
    assert_eq!(stage.work(id).pr, None);
    let said = StepResult::Said(StepEnd::Done(Yield::NothingToTidy(WHY.into())));
    let is_there = stage
        .steps(id)
        .into_iter()
        .any(|line| matches!(line.part, StepPart::Ended { result, .. } if result == said));
    assert!(is_there);
}

/// The words are only for tidying up: a story asks for something new.
#[tokio::test(start_paused = true)]
async fn an_agent_with_a_story_or_a_rule_hears_nothing_of_it() {
    for kind in [None, Some(OwnTaskKind::Rule)] {
        let turns = [finds_nothing(), finds_nothing(), finds_nothing()];
        let (stage, team, id) = office(kind, turns).await;
        // It should have given a plan.
        let hold = stage.until_held(id).await;
        let is_failed = matches!(
            hold,
            Hold::Needs(Need::StepFailed {
                step: Step::Plan,
                ..
            })
        );
        assert!(is_failed, "{hold:?}");
        for job in team.jobs() {
            assert!(!job.instructions.contains("`nothing`"));
            assert!(!job.instructions.contains("200 lines"));
            let shape = job.shape.expect("a shape");
            assert!(shape["properties"].get("nothing").is_none());
        }
    }
}

#[test]
fn a_fix_of_a_tidy_up_stays_small_too() {
    let task = tidy_up::change("Fix it.");
    assert!(task.starts_with("Fix it."));
    assert!(task.contains("200 lines"));
}

#[test]
fn what_opencode_says_about_a_tidy_up_is_read() {
    for checks in [Checks::NotAsked, Checks::Whole] {
        let (_, shape) = tidy_up::plan(order(checks));
        let mut answer = json!({
            "steps": [], "tests": [], "risks": [], "nothing": WHY, "cannot": null,
        });
        if checks == Checks::Whole {
            answer["checks"] = json!([]);
        }
        assert_eq!(find(&answer, &shape).as_ref(), Some(&answer));
        assert_eq!(tidy_up::nothing(&answer).as_deref(), Some(WHY));
        answer["nothing"] = Value::Null;
        assert_eq!(find(&answer, &shape).as_ref(), Some(&answer));
        answer["nothing"] = json!(1);
        assert_eq!(find(&answer, &shape), None);
        answer.as_object_mut().expect("parts").remove("nothing");
        assert_eq!(find(&answer, &shape), None);
    }
}

#[test]
fn an_agent_that_asks_or_says_no_word_has_not_found_nothing() {
    let said = |nothing: Value, cannot: Value| {
        tidy_up::nothing(&json!({ "nothing": nothing, "cannot": cannot }))
    };
    assert_eq!(said(json!(" \n"), Value::Null), None);
    assert_eq!(said(json!("\u{200b}"), Value::Null), None);
    assert_eq!(said(json!(1), Value::Null), None);
    assert_eq!(said(json!(WHY), json!("Which sums?")), None);
    assert_eq!(said(json!(WHY), json!(" ")).as_deref(), Some(WHY));
    let long = said(json!("ä".repeat(9_000)), Value::Null).expect("words");
    assert_eq!(long.chars().count(), 1_001);
    assert!(long.ends_with('…'));
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_has_tidied_too_much_takes_less() {
    let looks = vec![TidyChange::Small, TidyChange::TooLarge];
    let (stage, team, id) = judged(looks, OwnTaskKind::TidyUp, takes_less()).await;
    until_opened(&stage, id).await;

    let jobs = team.jobs();
    let less = "is too large";
    assert!(!jobs[1].instructions.contains(less));
    assert!(jobs[2].instructions.contains(less));
    assert!(!jobs[2].instructions.contains("go on from there"));

    // What comes later is about something else.
    team.add_turns([finds_no_mistake(), Turn::fixes("+sums")]);
    send_back(&stage, id).await;
    let jobs = team.jobs();
    assert_eq!(jobs.len(), 5);
    assert!(!jobs[4].instructions.contains(less));
}

#[tokio::test(start_paused = true)]
async fn a_tidy_up_that_stays_too_large_is_never_pushed() {
    let looks = vec![TidyChange::TooLarge, TidyChange::TooLarge];
    let (stage, team, id) = judged(looks, OwnTaskKind::TidyUp, takes_less()).await;
    stage.until_phase(id, Phase::Dropped).await;
    assert_eq!(team.jobs().len(), 3);
    assert_eq!(stage.work(id).pushed, None);
}

#[tokio::test(start_paused = true)]
async fn a_changed_test_is_no_tidy_up() {
    let refused = TidyChange::Refused(RefusedTidyUp {
        why: NoTidyUp::Test,
        path: "tests/\u{1b}pay.rs".into(),
    });
    for (look, why) in [
        (
            refused,
            "a test that was there is changed or gone: tests/pay.rs",
        ),
        (TidyChange::Nothing, "nothing is changed any more"),
    ] {
        let (stage, _, id) = judged(vec![look], OwnTaskKind::TidyUp, builds()).await;
        stage.until_phase(id, Phase::Dropped).await;
        assert_eq!(stage.work(id).pushed, None);
        let said = StepResult::Said(StepEnd::Done(Yield::NoTidyUp(why.into())));
        let steps = stage.steps(id).into_iter();
        let mut ends = steps.filter_map(|line| match line.part {
            StepPart::Ended { result, .. } => Some(result),
            StepPart::Began(_) => None,
        });
        assert!(ends.any(|end| end == said));
    }
}

/// A rule can need a new test or another setting, and that is what the user has said yes to.
#[tokio::test(start_paused = true)]
async fn only_a_tidy_up_before_its_first_push_is_judged() {
    let (stage, _, id) = judged(Vec::new(), OwnTaskKind::Rule, builds()).await;
    until_opened(&stage, id).await;
    assert_eq!(stage.world.truth().judged_tidy_ups, 0);

    let (stage, team, id) = judged(Vec::new(), OwnTaskKind::TidyUp, builds()).await;
    team.add_turns([finds_no_mistake(), Turn::fixes("+sums")]);
    send_back(&stage, id).await;
    assert_eq!(stage.world.truth().judged_tidy_ups, 1);
}
