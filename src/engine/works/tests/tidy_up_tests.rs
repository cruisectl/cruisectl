//! An agent tidies up a repo, without a story of anybody.

use serde_json::{Value, json};

use super::form_tests::find;
use super::*;
use crate::domain::OwnTaskKind;
use crate::domain::agreed::Agreed;
use crate::domain::pr_text::code_without_secrets;
use crate::domain::samples::token;
use crate::domain::tidy_up::{NoTidyUp, RefusedTidyUp, TidyChange, TidyTopic};
use crate::domain::work::TakeLess;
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
    office_about(kind, TOPIC, turns).await
}

async fn office_about(
    kind: Option<OwnTaskKind>,
    topic: &str,
    turns: impl IntoIterator<Item = Turn>,
) -> (Stage, Arc<Team>, WorkId) {
    let team = Team::new(turns);
    let mut new = new_work(1);
    let mut message = "PAY-1 Pay by card".into();
    if let Some(kind) = kind {
        new.story = kind.key(Uuid::from_u128(1));
        let topic = TidyTopic::of(topic).expect("a topic");
        let task = tidy_up_task(&topic).expect("a task");
        team.change_story(|story| *story = task.details(&new.story));
        message = code_without_secrets(&format!("{} {}", new.story, task.title()));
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
async fn what_looks_like_a_login_in_a_topic_reaches_no_agent() {
    let topic = format!("Sums with {}", token());
    let (stage, team, id) = office_about(Some(OwnTaskKind::TidyUp), &topic, builds()).await;
    until_opened(&stage, id).await;

    for job in team.jobs() {
        let data = job.data.to_string();
        assert!(!data.contains("ghp_"), "{data}");
        assert_eq!(
            job.data["story"]["title"],
            "Tidy up one place: Sums with (hidden)"
        );
    }
}

/// Its criteria are always the same, and no test can show that it is only one place. The words of
/// a second agent about that would be a question, and then the work would be dropped.
#[tokio::test(start_paused = true)]
async fn nobody_settles_how_to_check_a_tidy_up() {
    for (kind, readers) in [(OwnTaskKind::TidyUp, 0), (OwnTaskKind::Rule, 1)] {
        let (stage, team, id) = office(Some(kind), builds()).await;
        until_opened(&stage, id).await;

        assert_eq!(team.judge_jobs().len(), readers, "{kind:?}");
        let is_asked = team.jobs()[0].instructions.contains("- `checks`: ");
        assert_eq!(is_asked, readers == 1, "{kind:?}");
    }
}

/// So its rules can say that new tests aren't needed, since none of them can be a planned one.
#[tokio::test(start_paused = true)]
async fn no_agent_of_a_tidy_up_hears_of_planned_checks() {
    let turns = builds().into_iter().chain([finds_no_mistake()]);
    let (stage, team, id) = office(Some(OwnTaskKind::TidyUp), turns).await;
    stage.until_phase(id, Phase::Clean).await;

    let jobs = team.jobs();
    assert_eq!(jobs.len(), 3, "a plan, a build and a review");
    for job in jobs {
        for part in ["agreed", "planned"] {
            assert!(job.data.get(part).is_none(), "{part}");
        }
    }
}

/// Nobody is ever asked about these checks, so none of them is still open.
#[tokio::test(start_paused = true)]
async fn the_proofs_of_a_tidy_up_name_no_open_check() {
    for (kind, has_open) in [(OwnTaskKind::TidyUp, false), (OwnTaskKind::Rule, true)] {
        let (stage, _team, id) = office(Some(kind), builds()).await;
        until_opened(&stage, id).await;
        let topic = TidyTopic::of(TOPIC).expect("a topic");
        let task = tidy_up_task(&topic).expect("a task");
        let criteria = task.details(&stage.work(id).story).criteria;
        agreed_tests::save(&stage, id, agreed_tests::note_of(&Agreed::of(&criteria)));

        let around = proof_tests::around(&stage, id, Vec::new());
        let page = proof_tests::page(&stage, id, around).await;
        let criteria = page.criteria.expect("criteria");
        assert_eq!(criteria.len(), 3);
        let checks = criteria.iter().filter(|proof| proof.check.is_some());
        assert_eq!(checks.count() == 3, has_open, "{kind:?}");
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
    for is_dropped in [true, false] {
        let task = tidy_up::change("Fix it.", is_dropped);
        assert!(task.starts_with("Fix it."));
        assert!(task.contains("200 lines"));
        // Once people can see it, they decide.
        assert_eq!(task.contains("thrown away"), is_dropped);
        // The user has the last word, not these rules.
        assert!(task.contains("counts more than these rules"));
    }
}

#[test]
fn what_opencode_says_about_a_tidy_up_is_read() {
    for checks in [Checks::NotAsked, Checks::Whole] {
        let (_, shape) = tidy_up::plan(order(checks), true);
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
        // A missing part that may be null counts as null.
        answer.as_object_mut().expect("parts").remove("nothing");
        let found = find(&answer, &shape).expect("an answer");
        assert_eq!(found["nothing"], Value::Null);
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
    // Some write a word where nothing should be.
    let both = json!({ "steps": ["Join the sums"], "nothing": "None", "cannot": null });
    assert_eq!(tidy_up::nothing(&both), None);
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
    // It has nothing else to do.
    assert!(!jobs[2].instructions.contains("Build the whole story"));
    assert!(jobs[2].instructions.contains("don't use `git stash`"));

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

/// Some programs write a word where nothing should be. A whole plan counts more.
#[tokio::test(start_paused = true)]
async fn a_plan_counts_more_than_a_word_beside_it() {
    let mut plan = finds_a_place();
    plan.answer.as_mut().expect("an answer")["nothing"] = json!("null");
    let turns = [plan, Turn::builds("+form")];
    let (stage, _, id) = office(Some(OwnTaskKind::TidyUp), turns).await;
    until_opened(&stage, id).await;
}

#[tokio::test(start_paused = true)]
async fn whoever_repairs_red_tests_does_not_hear_of_a_large_change_again() {
    let looks = vec![TidyChange::Small, TidyChange::TooLarge];
    // It takes back what the tests need.
    let less = Turn {
        removes: "+form",
        ..Turn::builds("+less")
    };
    let mut turns = builds();
    turns.extend([less, Turn::builds("+form")]);
    let (stage, team, id) = office(Some(OwnTaskKind::TidyUp), []).await;
    stage.world.truth().plan.tidied = looks;
    stage.world.truth().plan.tests_want = Some("+form".into());
    team.add_turns(turns);
    until_opened(&stage, id).await;

    let jobs = team.jobs();
    assert_eq!(jobs.len(), 4);
    assert!(jobs[2].instructions.contains("is too large"));
    let red = &jobs[3].instructions;
    assert!(!red.contains("is too large"), "{red}");
    // What the one before has left can be half done.
    assert!(red.contains("go on from there") && red.contains("200 lines"));
}

/// Nobody has looked at its size.
#[tokio::test(start_paused = true)]
async fn a_story_never_hears_that_it_is_too_large() {
    let builds = ["+a", "+b", "+c", "+green"].map(Turn::builds);
    let team = Team::new([Turn::plans()].into_iter().chain(builds));
    let mut plan = draft_tests::with_message("PAY-1 Pay by card");
    plan.tests_want = Some("+green".into());
    let mut stage = Stage::with_team(plan, settings(), Some(team.clone()));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    assert_eq!(stage.until_held(id).await, Hold::Needs(Need::TestsRed));
    stage.kill();
    stage.damage("UPDATE works SET work = json_set(work, '$.counts', 'lost')");
    let _ = stage.works.start().await;
    stage.until_held(id).await;

    let order = Wish::SendBack("Look at the sums".into());
    stage.wish(id, order).await;
    until_opened(&stage, id).await;

    let jobs = team.jobs();
    assert_eq!(jobs.len(), 5);
    for job in jobs {
        assert!(!job.instructions.contains("too large"));
    }
}

#[tokio::test(start_paused = true)]
async fn an_order_is_not_only_to_take_something_back() {
    let looks = vec![TidyChange::Small, TidyChange::TooLarge];
    let (stage, team, id) = judged(looks, OwnTaskKind::TidyUp, builds()).await;
    let is_due = |state: &WorkState| state.saved.work.tidying.less == TakeLess::Due;
    stage.until(id, "less", is_due).await;
    stage.wish(id, Wish::Pause).await;
    team.add_turns([Turn::builds("+sums")]);
    let before = team.jobs().len();

    let order = Wish::SendBack("Join all sums".into());
    stage.wish(id, order).await;
    until_opened(&stage, id).await;

    let job = team.jobs().into_iter().skip(before).last();
    let job = job.expect("a build");
    assert_eq!(job.data["orders"], serde_json::json!(["Join all sums"]));
    assert!(job.instructions.contains("Build the whole story"));
    assert!(!job.instructions.contains("Take back the parts"));
}

/// The user knows better what they want than a rule about size.
#[tokio::test(start_paused = true)]
async fn what_the_user_wants_all_the_same_is_pushed() {
    let looks = vec![TidyChange::TooLarge];
    let (stage, team, id) = judged(looks, OwnTaskKind::TidyUp, vec![finds_a_place()]).await;
    stage.until_phase(id, Phase::Doing(Step::Build)).await;
    stage.wish(id, Wish::Pause).await;
    let order = Wish::SendBack("Join all sums".into());
    stage.wish(id, order).await;
    team.add_turns([Turn::builds("+form"), Turn::builds("+sums")]);

    let why = "the change is too large".into();
    assert_eq!(stage.until_held(id).await, Hold::Needs(Need::NoTidyUp(why)));
    let said = team.jobs().last().expect("a build").instructions.clone();
    assert!(!said.contains("thrown away"), "{said}");
    stage.wish(id, Wish::Go).await;
    until_opened(&stage, id).await;

    assert_eq!(stage.world.truth().judged_tidy_ups, 1);
}
