//! What the user says about an answer that was refused for its form.

use serde_json::json;

use super::fix_tests::about_words;
use super::review_tests::{finds_nothing, jobs, office, review, says};
use super::reword_tests::rewords_all;
use super::try_tests::{self, all_works, with_app};
use super::*;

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
    for bad in [refused, || Turn::answers(json!({ "all": "fine" }))] {
        let turns = [finds_nothing(), bad(), bad(), bad(), all_works()];
        let (stage, id) = try_tests::office(with_app(AppPlan::Starts), turns).await;
        stage.until_held(id).await;

        tell(&stage, id, GUIDANCE).await;
        stage.until_phase(id, Phase::Clean).await;

        assert_eq!(guided(&stage)[5..], [false, true]);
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
    assert_eq!(stage.saved(id).work.answer_retry, None);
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

    assert_eq!(jobs(&stage)[8].data["orders"], json!(["Use a list"]));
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
    let why = "Claude Code: The agent gave no answer in the form that it was asked for";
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
    let text = format!("Our customer in Berne writes {key} in every single form.");
    let turns = [refused(), refused(), refused(), finds_nothing()];
    let (stage, id) = office(turns).await;
    stage.until_held(id).await;
    tell(&stage, id, &text).await;
    stage.until_phase(id, Phase::Clean).await;

    let job = &jobs(&stage)[5];
    let told = job.data["answer_guidance"][0].as_str().expect("a text");
    assert!(!told.contains("a1B2"), "{told}");
    let known = stage.saved(id).beside.told.expect("a story").texts;
    assert!(
        known.iter().any(|known| told.contains(known.as_str())),
        "{known:?}"
    );
}
