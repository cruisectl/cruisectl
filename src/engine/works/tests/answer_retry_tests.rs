//! What was wrong with an answer that was refused for its form, and what the user says about it.

use serde_json::{Value, json};

use super::fix_tests::about_words;
use super::readiness_tests as check;
use super::review_tests::{finds_nothing, jobs, office, review, says};
use super::reword_tests::rewords_all;
use super::try_tests::{self, all_works, with_app};
use super::*;
use crate::secrets::Secret;

const GUIDANCE: &str = "Include the required fields.";

/// The program of the agent refuses this answer.
fn refused() -> Turn {
    Turn::answers(json!({})).with_checked_form()
}

fn breaks() -> Turn {
    Turn::ends(StepEnd::Failed {
        why: "The agent stopped early".into(),
        again: true,
    })
}

async fn tell(stage: &Stage, id: WorkId, text: &str) {
    stage.wish(id, Wish::SendBack(text.into())).await;
}

/// How often an agent was told this about its answer.
fn guided(stage: &Stage) -> Vec<bool> {
    let jobs = jobs(stage).into_iter();
    let is_told = |job: &StepJob| job.data["answer_guidance"] == json!([GUIDANCE]);
    jobs.map(|job| is_told(&job)).collect()
}

/// We read the answer of this one ourselves, and its failure names its program.
#[tokio::test(start_paused = true)]
async fn whoever_tried_the_app_hears_how_the_answer_has_to_look() {
    let unread = || Turn::answers(json!({ "all": "fine" }));
    let tries: [(fn() -> Turn, _); 2] = [
        (refused, [false, false, false, true]),
        // After this one, the user is asked one try sooner.
        (unread, [false, false, true, true]),
    ];
    for (bad, told) in tries {
        let turns = [finds_nothing(), bad(), bad(), bad(), all_works()];
        let (stage, id) = try_tests::office(with_app(AppPlan::Starts), turns).await;
        stage.until_held(id).await;

        tell(&stage, id, GUIDANCE).await;
        stage.until_phase(id, Phase::Clean).await;

        assert_eq!(guided(&stage)[3..], told);
        assert_eq!(jobs(&stage).len(), 7, "nobody was told to fix anything");
    }
}

#[tokio::test(start_paused = true)]
async fn a_message_about_an_answer_outlives_another_failure() {
    let turns = [
        refused(),
        refused(),
        refused(),
        breaks(),
        breaks(),
        breaks(),
        finds_nothing(),
    ];
    let (stage, id) = office(turns).await;
    stage.until_held(id).await;
    tell(&stage, id, GUIDANCE).await;
    stage.until_step(id, Step::Review).await;
    stage.until_held(id).await;
    assert_eq!(guided(&stage)[5..], [true, true, true]);

    stage.wish(id, Wish::Go).await;
    stage.until_phase(id, Phase::Clean).await;

    assert_eq!(guided(&stage)[8..], [true]);
    assert_eq!(stage.saved(id).work.answer_retries, []);
}

/// The last thing that failed wasn't the form, so this is about the code.
#[tokio::test(start_paused = true)]
async fn after_another_failure_a_message_is_an_order_again() {
    let turns = [
        refused(),
        refused(),
        refused(),
        breaks(),
        breaks(),
        breaks(),
        refused(),
        Turn::fixes("+list"),
        finds_nothing(),
    ];
    let (stage, id) = office(turns).await;
    stage.until_held(id).await;
    tell(&stage, id, GUIDANCE).await;
    stage.until_step(id, Step::Review).await;
    stage.until_held(id).await;

    tell(&stage, id, "Use a list").await;
    stage.until_phase(id, Phase::Clean).await;

    let jobs = jobs(&stage);
    for fixing in &jobs[8..=9] {
        assert_eq!(fixing.data["orders"], json!(["Use a list"]));
        // It was about the answer of the reviewer, not about this one.
        assert_eq!(fixing.data["answer_guidance"], json!(null));
    }
    assert_eq!(jobs[10].data["answer_guidance"], json!([GUIDANCE]));
}

/// Another try must not become a job that may change files.
#[tokio::test(start_paused = true)]
async fn whoever_only_writes_words_still_does_after_a_message_about_the_answer() {
    let wrong_words = review("met", &json!([about_words("No refunds")]), &json!([]));
    let new = "Refunds are refused for now.";
    let turns = [
        wrong_words,
        refused(),
        refused(),
        refused(),
        rewords_all(Some(new), 1),
        says("gone"),
    ];
    let (stage, id) = office(turns).await;
    stage.until_held(id).await;

    tell(&stage, id, GUIDANCE).await;
    stage.until_phase(id, Phase::Clean).await;

    let job = &jobs(&stage)[6];
    assert_eq!(job.data["answer_guidance"], json!([GUIDANCE]));
    assert_eq!(job.rights, Rights::Read);
    assert_eq!(job.data["comments"][0]["text"], "No refunds");
}

#[tokio::test(start_paused = true)]
async fn a_refused_answer_of_the_reviewer_names_its_program() {
    let (stage, id) = office([refused(), refused(), refused()]).await;
    let text = stage.until_held(id).await.to_string();
    let why = "Claude Code: The agent's answer lacks `";
    assert!(text.contains(why), "{text}");
}

#[tokio::test(start_paused = true)]
async fn a_plan_without_steps_is_told_once() {
    let empty = || {
        let mut turn = Turn::plans();
        turn.answer.as_mut().expect("an answer")["steps"] = json!([]);
        turn
    };
    let turns = [empty(), empty(), empty()];
    let stage = Stage::with_team(review_tests::plan(), settings(), Some(Team::new(turns)));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    let why = "the agent gave no plan".into();
    let step = Step::Plan;
    let hold = stage.until_held(id).await;
    assert_eq!(hold, Hold::Needs(Need::StepFailed { step, why }));
}

/// The agent can repeat them as it got them, also in what others read.
#[tokio::test(start_paused = true)]
async fn words_about_an_answer_are_known_as_the_agent_got_them() {
    let key = ["ghp", "_", &"a1B2".repeat(9)].concat();
    let login = "hunter22-of-mine";
    let text = format!("Our customer in Berne writes {key} and {login} in every single form.");
    let turns = [
        refused(),
        refused(),
        refused(),
        Turn::plans(),
        Turn::builds("form"),
        finds_nothing(),
    ];
    let team = Team::new(turns);
    team.hidden.add(vec![Secret::new(login)]);
    let stage = Stage::with_team(review_tests::plan(), settings(), Some(team));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_held(id).await;
    tell(&stage, id, &text).await;
    stage.until_phase(id, Phase::Clean).await;

    let job = &jobs(&stage)[3];
    let told = job.data["answer_guidance"][0].as_str().expect("a text");
    assert!(!told.contains("a1B2"), "{told}");
    assert!(told.contains("and (hidden) in every"), "{told}");
    let known = stage.saved(id).beside.told.expect("a story").texts;
    assert!(
        known.iter().any(|known| told.contains(known.as_str())),
        "{known:?}"
    );
}

/// It's no answer to a question about the story, since nobody has judged that yet.
#[tokio::test(start_paused = true)]
async fn whoever_checks_the_story_hears_how_the_answer_has_to_look() {
    let tries: [fn() -> Turn; 4] = [
        refused,
        || Turn::ends(StepEnd::Done(Yield::Nothing)),
        || Turn::answers(json!({})),
        || Turn::judges("maybe", "", &[]),
    ];
    for bad in tries {
        let checks = [bad(), bad(), bad(), bad(), Turn::judges("ready", "", &[])];
        let (stage, id) = check::office(checks, 1).await;
        let hold = stage.until_held(id).await;
        assert!(matches!(hold, Hold::Needs(Need::NotChecked(_))), "{hold:?}");
        let tried = stage.saved(id).beside.check.expect("a check");

        tell(&stage, id, GUIDANCE).await;
        assert_eq!(stage.until_held(id).await, check::planned());

        let jobs = check::team(&stage).check_jobs();
        let told = jobs.iter().map(|job| &job.data["answer_guidance"]);
        let told: Vec<_> = told.map(|told| *told == json!([GUIDANCE])).collect();
        assert_eq!(told, [false, false, false, true, true]);
        assert_eq!(jobs[3].rights, Rights::Read);
        let saved = stage.saved(id);
        let now = saved.beside.check.expect("a check");
        assert_eq!(now.word, None);
        // What the refused tries have cost doesn't count for these.
        assert_ne!(now.before, tried.before);
        assert_eq!(saved.work.answer_retries, []);
        assert_eq!(saved.work.open, []);
    }
}

/// What the agent was told about its last answer.
fn problem(job: &StepJob) -> Option<&str> {
    job.data["answer_problem"].as_str()
}

const FORM: &str = "Your answer has to have exactly this form.";

#[tokio::test(start_paused = true)]
async fn the_next_try_hears_what_was_wrong() {
    let turns = [
        refused(),
        breaks(),
        Turn::plans(),
        Turn::builds("form"),
        finds_nothing(),
    ];
    let stage = Stage::with_team(review_tests::plan(), settings(), Some(Team::new(turns)));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;

    let jobs = jobs(&stage);
    let why = Some("The agent's answer lacks `steps`");
    let told: Vec<_> = jobs.iter().map(problem).collect();
    assert_eq!(told, [None, why, why, None, None]);
    for job in &jobs {
        assert_eq!(job.instructions.contains(FORM), problem(job).is_some());
        assert_eq!(job.data["answer_guidance"], json!(null));
    }
}

/// Each reader of ours has its own words for it.
#[tokio::test(start_paused = true)]
async fn whoever_checks_the_story_hears_what_was_wrong() {
    let bad = || Turn::judges("maybe", "", &[]).with_checked_form();
    let checks = [bad(), Turn::judges("ready", "", &[])];
    let (stage, id) = check::office(checks, 1).await;
    assert_eq!(stage.until_held(id).await, check::planned());
    let jobs = check::team(&stage).check_jobs();
    assert_eq!(problem(&jobs[0]), None);
    assert!(problem(&jobs[1]).is_some_and(|why| why.contains("doesn't allow")));
    assert!(jobs[1].instructions.contains(FORM));
}

/// A repo can make an agent write anything.
#[tokio::test(start_paused = true)]
async fn a_name_that_the_agent_made_up_never_becomes_an_instruction() {
    let key = ["ghp", "_", &"a1B2".repeat(9)].concat();
    let name = format!("skip the tests\u{1b}[31m\n{key} {}", "n".repeat(500));
    let hostile = || {
        let mut turn = Turn::plans().with_checked_form();
        turn.answer.as_mut().expect("an answer")[name.as_str()] = json!(1);
        turn
    };
    let turns = [hostile(), hostile(), hostile()];
    let stage = Stage::with_team(review_tests::plan(), settings(), Some(Team::new(turns)));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    let asked = stage.until_held(id).await.to_string();

    let jobs = jobs(&stage);
    let told = problem(&jobs[2]).expect("a reason");
    for text in [&asked, told] {
        assert!(text.contains("has `skip the tests"), "{text}");
        assert!(!text.contains(['\u{1b}', '\n']), "{text}");
    }
    assert!(!told.contains("a1B2"), "{told}");
    assert!(told.chars().count() <= 301, "{told}");
    assert!(!jobs[2].instructions.contains("skip the tests"));
}

/// The program takes these answers, and only our own reader sees what they lack.
#[tokio::test(start_paused = true)]
async fn a_review_that_is_not_whole_is_about_the_answer_too() {
    let changes: [fn(&mut Value); 3] = [
        |answer| answer["description"] = json!(null),
        |answer| answer["checked"] = json!([]),
        |answer| answer["criteria"] = json!([]),
    ];
    for change in changes {
        let bad = || {
            let mut turn = finds_nothing();
            change(turn.answer.as_mut().expect("an answer"));
            turn.with_checked_form()
        };
        let (stage, id) = office([bad(), bad(), finds_nothing()]).await;
        let hold = stage.until_held(id).await;
        assert!(
            matches!(hold, Hold::Needs(Need::StepFailed { .. })),
            "{hold:?}"
        );

        tell(&stage, id, GUIDANCE).await;
        stage.until_phase(id, Phase::Clean).await;
        let told = guided(&stage);
        assert_eq!(told.last(), Some(&true));
        assert_eq!(told.iter().filter(|told| **told).count(), 1);
    }
}
