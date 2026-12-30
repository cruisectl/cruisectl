//! The user says how a criterion gets checked, whatever the agents say.

use serde_json::json;

use super::agreed_tests::{
    AMEX, VISA, YEN, by_user, list, look, note, office, save, texts, until_built,
};
use super::proof_tests::{around, page, with_test};
use super::*;
use crate::domain::agreed::{State, Way};
use crate::domain::proof::{CheckBy, CriterionId, Fit, SeenCheck};

async fn set(stage: &Stage, id: WorkId, criterion: &str, what: &str) -> Result<(), String> {
    let way = Way::look(what).expect("a check");
    let criterion = CriterionId::of(criterion);
    stage.works.set_check(id, criterion, way).await
}

fn plans() -> Turn {
    Turn::plans_with(json!([look(1, "The form"), look(2, "The list")]))
}

/// The user is asked about both, since no agent has said how to check them.
async fn asked(turns: impl IntoIterator<Item = Turn>) -> (Stage, Arc<Team>, WorkId) {
    let none = || Turn::plans_with(json!([]));
    let turns = [none(), none()].into_iter().chain(turns);
    let (stage, team, id) = office(&[VISA, AMEX], turns).await;
    let hold = stage.until_held(id).await;
    assert!(matches!(hold, Hold::Needs(Need::ChecksOpen(_))), "{hold:?}");
    (stage, team, id)
}

#[tokio::test(start_paused = true)]
async fn a_question_about_the_checks_can_be_answered_one_by_one() {
    let (stage, team, id) = asked([Turn::builds("+form")]).await;

    set(&stage, id, VISA, "Mine").await.expect("set");
    assert!(stage.work(id).hold.is_some(), "one is still open");
    set(&stage, id, AMEX, "Mine too").await.expect("set");
    until_built(&stage, id).await;

    let build = team.jobs().pop().expect("a build");
    let check = |what: &str| json!({ "kind": "look", "what": what, "path": null });
    let agreed = json!([
        { "criterion": VISA, "check": check("Mine") },
        { "criterion": AMEX, "check": check("Mine too") },
    ]);
    assert_eq!(build.data["agreed"], agreed);
    assert_eq!(team.judge_jobs().len(), 0, "nobody discusses them");
}

/// The rest of the question stays as it is for whoever goes on.
#[tokio::test(start_paused = true)]
async fn going_on_leaves_the_check_that_the_user_has_set() {
    let (stage, _, id) = asked([Turn::builds("+form")]).await;
    set(&stage, id, VISA, "Mine").await.expect("set");
    stage.wish(id, Wish::Go).await;
    until_built(&stage, id).await;

    let states = list(&stage, id).into_iter().map(|(_, state)| state);
    assert!(states.eq([by_user("Mine"), State::Without]));
}

/// No agent is asked about it any more, and its answer about the others counts.
#[tokio::test(start_paused = true)]
async fn a_check_from_before_the_plan_stays() {
    let plan = Turn::plans_with(json!([look(2, "The list")]));
    let (stage, team, id) = office(&[VISA, AMEX], [plan, Turn::builds("+form")]).await;
    set(&stage, id, VISA, "Mine").await.expect("set");
    until_built(&stage, id).await;

    let criteria = json!([{ "number": 2, "text": AMEX }]);
    assert_eq!(team.jobs()[0].data["criteria"], criteria);
    let checks = team.judge_jobs()[0].data["checks"].clone();
    assert_eq!(checks.as_array().map(Vec::len), Some(1));
    assert_eq!(list(&stage, id)[0].1, by_user("Mine"));
}

/// Neither the plan nor the reader knows of it, and both end after it.
#[tokio::test(start_paused = true)]
async fn a_check_from_the_time_of_a_step_stays() {
    for step in [Step::Plan, Step::Agree] {
        let (stage, _, id) = office(&[VISA, AMEX], [plans(), Turn::builds("+form")]).await;
        stage.until_step(id, step).await;
        set(&stage, id, AMEX, "Mine").await.expect("set");
        assert_eq!(stage.work(id).step.map(|it| it.step), Some(step));
        until_built(&stage, id).await;

        assert_eq!(list(&stage, id)[1].1, by_user("Mine"), "{step:?}");
    }
}

/// Nothing is under way that has to know it at once.
#[tokio::test(start_paused = true)]
async fn a_check_can_change_after_the_build() {
    let (stage, team, id) = office(&[VISA, AMEX], [plans(), Turn::builds("+form")]).await;
    until_built(&stage, id).await;
    let jobs = team.jobs().len();
    set(&stage, id, AMEX, "Mine").await.expect("set");

    assert_eq!(list(&stage, id)[1].1, by_user("Mine"));
    assert_eq!(team.jobs().len(), jobs);
    assert_eq!(stage.work(id).hold, None);
}

fn by(check: Option<&SeenCheck>) -> Option<CheckBy> {
    match check {
        Some(SeenCheck::Planned { by, .. }) => Some(*by),
        _ => None,
    }
}

/// How the proof of each criterion compares with its check now.
async fn fits(stage: &Stage, id: WorkId) -> Vec<Option<Fit>> {
    let page = page(stage, id, around(stage, id, Vec::new())).await;
    let criteria = page.criteria.expect("criteria").into_iter();
    let fits = criteria.map(|proof| {
        assert!(proof.holds(), "it is a proof all the same: {proof:?}");
        match proof.check {
            Some(SeenCheck::Planned { fit, .. }) => fit,
            other => panic!("{other:?}"),
        }
    });
    fits.collect()
}

/// Two criteria whose planned test the reviewer names, in the file that was planned.
async fn with_reviewer() -> (Stage, Arc<Team>, WorkId) {
    let check = |number: u8| {
        let check = json!({ "kind": "test", "what": "Visa is taken", "path": "src/pay.rs" });
        json!({ "number": number, "check": check })
    };
    let answer = |number: u8| {
        let proof = json!({ "kind": "test", "path": "src/pay.rs", "line": null, "name": "pays" });
        json!({ "number": number, "answer": "met", "words": "It takes one", "proof": proof })
    };
    let review = Turn::answers(json!({
        "criteria": [answer(1), answer(2)],
        "description": "fits",
        "findings": [],
        "earlier": [],
        "checked": ["The form"],
    }));
    let plan = Turn::plans_with(json!([check(1), check(2)]));
    let team = Team::new([plan, Turn::builds("+form"), review]);
    team.change_story(|story| story.criteria = texts(&[VISA, AMEX]));
    let stage = Stage::with_team(with_test(), settings(), Some(team.clone()));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    (stage, team, id)
}

/// The words are stricter now, and nobody has read the test for them.
async fn set_stricter(stage: &Stage, id: WorkId) {
    let way = Way::test("A blocked card is refused", Some("src/pay.rs"));
    let criterion = CriterionId::of(AMEX);
    let set = stage.works.set_check(id, criterion, way.expect("a check"));
    set.await.expect("set");
}

#[tokio::test(start_paused = true)]
async fn a_proof_from_before_a_check_is_not_compared_with_it() {
    let (stage, _, id) = with_reviewer().await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(fits(&stage, id).await, [Some(Fit::Fits); 2]);

    set_stricter(&stage, id).await;

    let expected = [Some(Fit::Fits), Some(Fit::NotCompared)];
    assert_eq!(fits(&stage, id).await, expected);
}

/// The reviewer has the old check by then, and ends after the new one.
#[tokio::test(start_paused = true)]
async fn a_check_from_the_time_of_a_review_is_not_compared_either() {
    let (stage, team, id) = with_reviewer().await;
    stage.until_soon(id, |_| team.jobs().len() == 3).await;
    assert_eq!(
        team.jobs()[2].data["planned"].as_array().map(Vec::len),
        Some(2)
    );
    set_stricter(&stage, id).await;
    assert_ne!(stage.work(id).phase, Phase::Clean, "the review still runs");
    stage.until_phase(id, Phase::Clean).await;

    let expected = [Some(Fit::Fits), Some(Fit::NotCompared)];
    assert_eq!(fits(&stage, id).await, expected);
}

/// The user was needed once, however many checks they set.
#[tokio::test(start_paused = true)]
async fn each_check_that_the_user_sets_is_part_of_the_same_stop() {
    let (stage, _, id) = asked([Turn::builds("+form")]).await;
    for (criterion, what) in [(VISA, "Mine"), (VISA, "Better"), (AMEX, "Mine too")] {
        set(&stage, id, criterion, what).await.expect("set");
        let stops = stage.record(id).expect("a record").stops;
        let kinds: Vec<StopKind> = stops.iter().map(|stop| stop.kind).collect();
        assert_eq!(kinds, [StopKind::ChecksNotAgreed], "{criterion} {what}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_criterion_that_is_gone_from_jira_is_no_longer_asked_about() {
    let (stage, team, id) = asked([Turn::builds("+form")]).await;
    team.change_story(|story| story.criteria = texts(&[VISA]));
    set(&stage, id, VISA, "Mine").await.expect("set");
    until_built(&stage, id).await;

    assert_eq!(list(&stage, id), [(VISA.into(), by_user("Mine"))]);
}

/// Nobody was asked for the others, so they aren't missing.
#[tokio::test(start_paused = true)]
async fn a_story_without_planned_checks_can_get_one_from_the_user() {
    let team = Team::new([Turn::plans(), Turn::builds("+form")]);
    team.change_story(|story| story.criteria = texts(&[VISA, AMEX]));
    let plan = super::draft_tests::with_message("PAY-1 Pay by card");
    let stage = Stage::with_team(plan, settings(), Some(team.clone()));
    stage.start().await;
    let mut new = new_work(1);
    new.beside.skips_checks = true;
    let id = stage.works.add(new).await.expect("add");
    set(&stage, id, AMEX, "Mine").await.expect("set");
    until_built(&stage, id).await;

    let jobs = team.jobs();
    assert!(jobs[0].data.get("criteria").is_none());
    let checks = &jobs[1].data["agreed"];
    assert_eq!(checks[0]["check"], json!(null));
    assert_eq!(checks[1]["check"]["what"], "Mine");
    let page = page(&stage, id, around(&stage, id, Vec::new())).await;
    let criteria = page.criteria.expect("criteria");
    assert_eq!(criteria[0].check, None);
    assert_eq!(by(criteria[1].check.as_ref()), Some(CheckBy::User));
}

#[tokio::test(start_paused = true)]
async fn a_check_for_a_criterion_that_is_gone_changes_nothing() {
    let (stage, _, id) = asked([]).await;
    let before = note(&stage, id);
    let why = set(&stage, id, YEN, "Mine").await.expect_err("it is gone");

    assert_eq!(
        why,
        "The story doesn't have this criterion any more, so nothing was changed. Look at the \
         story again."
    );
    assert_eq!(note(&stage, id), before);
}

/// It can hold what the user has decided with a newer version.
#[tokio::test(start_paused = true)]
async fn a_list_that_nobody_can_read_is_not_replaced() {
    let (stage, _, id) = asked([]).await;
    let newer = Note {
        version: 2,
        ..note(&stage, id).expect("a list")
    };
    save(&stage, id, newer.clone());
    let why = set(&stage, id, VISA, "Mine").await.expect_err("unread");

    assert_eq!(
        why,
        "This version can't read how the criteria will be checked, so nothing was changed. \
         Update cruisectl first."
    );
    assert_eq!(note(&stage, id), Some(newer));
}

#[tokio::test(start_paused = true)]
async fn nobody_sets_a_check_once_the_work_is_over() {
    let (stage, _, id) = asked([]).await;
    let before = note(&stage, id);
    stage.wish(id, Wish::Drop).await;
    stage.until_phase(id, Phase::Dropped).await;

    let result = set(&stage, id, VISA, "Mine").await;
    assert_eq!(result, Err(super::super::drive::NOTHING_CHANGED.into()));
    assert_eq!(note(&stage, id), before);
}
