//! An agent writes the description of its pull request anew if nothing else is wrong.

use serde_json::{Value, json};

use super::fix_tests::{WRONG_WORDS, about_words};
use super::review_tests::*;
use super::*;

const NEW: &str = "Refunds are refused for now.";

/// The writer calls the first comments fixed. `summary` is what it says about its change now.
pub fn rewords_all(summary: Option<&str>, count: u8) -> Turn {
    let fixed = |number| json!({ "number": number, "how": "fixed", "reason": null });
    let answers: Vec<Value> = (1..=count).map(fixed).collect();
    let mut answer = json!({ "cannot": null, "answers": answers });
    if let Some(summary) = summary {
        answer["pull_request"] =
            json!({ "title": "Take cards", "summary": summary, "sections": [] });
    }
    Turn::answers(answer)
}

fn rewords(summary: &str) -> Turn {
    rewords_all(Some(summary), 1)
}

fn finds(findings: &Value) -> Turn {
    review("met", findings, &json!([]))
}

fn finds_wrong_words() -> Turn {
    finds(&json!([about_words("No refunds")]))
}

fn body(stage: &Stage) -> String {
    stage.world.truth().prs[0].body.clone()
}

fn count(stage: &Stage, id: WorkId, step: Step) -> usize {
    let steps = stage.steps(id).into_iter();
    let is_one = |line: &StepLine| {
        matches!(&line.part, StepPart::Began(record)
            if record.step == step && record.attempt == 1)
    };
    steps.filter(is_one).count()
}

#[tokio::test(start_paused = true)]
async fn wrong_words_are_written_anew_and_reviewed_once_more() {
    let turns = [finds_wrong_words(), rewords(NEW), says("gone")];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;

    assert!(body(&stage).contains(NEW), "{}", body(&stage));
    let jobs = jobs(&stage);
    assert_eq!(jobs.len(), 5);
    let again = &jobs[4].data;
    let texts = |number: usize| jobs[number].data["pull_request"]["description"].to_string();
    assert!(!texts(2).contains(NEW) && texts(4).contains(NEW));
    // No commit has fixed it, so the reviewer looks for itself.
    assert_eq!(again["earlier"][0]["state"], "open");
    // The files are the same, so nothing else runs once more.
    assert_eq!(again["commit"], jobs[2].data["commit"]);
    assert_eq!(count(&stage, id, Step::Push), 1);
    assert_eq!(count(&stage, id, Step::Test), 1);

    let page = stage.works.page(id).await.expect("a page");
    let mut fixes = page.steps.iter().filter(|line| line.step == Step::Fix);
    let how = fixes.next().and_then(|line| line.end.as_ref());
    let found = HowEnded::Found("new words for the description".into());
    assert!(how.map(|end| &end.how) == Some(&found));
}

#[tokio::test(start_paused = true)]
async fn whoever_writes_new_words_may_only_read_and_knows_the_old_ones() {
    let turns = [finds_wrong_words(), rewords(NEW), says("gone")];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;

    let jobs = jobs(&stage);
    let job = &jobs[3];

    assert_eq!(job.rights, Rights::Read);
    assert_eq!(job.conversation.id, jobs[1].conversation.id);
    assert_eq!(job.data["comments"][0]["text"], "No refunds");
    let texts = &job.data["pull_request"];
    assert_eq!(texts["title"], "PAY-1 Pay by card");
    let old = texts["description"].as_str().expect("a description");
    assert!(old.contains("found 1 point: 1 open"), "{old}");
    let words = &job.instructions;
    for part in [
        "change none of them",
        "- `pull_request`: the title",
        "- `summary`",
    ] {
        assert!(words.contains(part), "{part} is missing:\n{words}");
    }
    for part in ["Never weaken a check", "earlier try"] {
        assert!(!words.contains(part), "{part} is in:\n{words}");
    }
}

/// Otherwise two agents that don't agree would cost money without an end.
#[tokio::test(start_paused = true)]
async fn an_agent_writes_the_words_of_a_commit_anew_only_once() {
    let turns = [
        finds_wrong_words(),
        rewords(NEW),
        says("still_there"),
        says("still_there"),
    ];
    let (stage, id) = office(turns).await;
    assert_eq!(stage.until_held(id).await.to_string(), WRONG_WORDS);
    assert_eq!(jobs(&stage).len(), 5);

    // Now it is up to the user.
    stage.wish(id, Wish::Go).await;
    assert_eq!(stage.until_held(id).await.to_string(), WRONG_WORDS);
    assert_eq!(jobs(&stage).len(), 6);
}

#[tokio::test(start_paused = true)]
async fn the_words_of_a_later_commit_can_be_written_anew_too() {
    let gone = |number| json!({ "number": number, "now": "gone", "line": null, "words": "Ok" });
    let finds_more = |more: Value, old| review("met", &json!([more]), &old);
    let turns = [
        finds_wrong_words(),
        rewords(NEW),
        finds_more(finding("It forgets yen", "high"), json!([gone(1)])),
        Turn::fixes("+yen"),
        finds_more(about_words("Yen is missing"), json!([gone(1), gone(2)])),
        rewords("Yen works too."),
        review("met", &json!([]), &json!([gone(1), gone(2), gone(3)])),
    ];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;
    assert!(body(&stage).contains("Yen works too."), "{}", body(&stage));
}

#[tokio::test(start_paused = true)]
async fn a_good_reason_against_wrong_words_reaches_the_reviewer() {
    let turns = [
        finds_wrong_words(),
        rejects("The story has none"),
        says("gone"),
    ];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;

    let earlier = &jobs(&stage)[4].data["earlier"][0];

    assert_eq!(earlier["state"], "rejected by the writer");
    assert_eq!(earlier["reason"], "The story has none");
    assert_eq!(jobs(&stage).len(), 5);
}

/// The reviewer would only find the same again.
#[tokio::test(start_paused = true)]
async fn the_same_words_again_are_not_reviewed() {
    let build = Turn {
        adds: "+form",
        ..rewords_all(Some(NEW), 0)
    };
    let turns = [Turn::plans(), build, finds_wrong_words(), rewords(NEW)];
    let stage = Stage::with_team(plan(), settings(), Some(Team::new(turns)));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");

    assert_eq!(stage.until_held(id).await.to_string(), WRONG_WORDS);

    assert_eq!(jobs(&stage).len(), 4);
    let state = &only_finding(&stage, id).state;
    assert_eq!(*state, crate::domain::review::FindingState::Open);
    // That agent has changed no file either.
    let steps = stage.steps(id);
    assert!(!crate::engine::works::build::has_begun(
        &steps,
        uuid::Uuid::nil()
    ));
}

#[tokio::test(start_paused = true)]
async fn new_words_for_a_small_finding_alone_are_not_reviewed() {
    let mut small = finding("A typo", "low");
    small["about"] = "not_described".into();
    let mut only_small = rewords_all(Some(NEW), 2);
    let answer = only_small.answer.as_mut().expect("an answer");
    answer["answers"].as_array_mut().expect("answers").remove(0);
    let turns = [
        finds(&json!([small, about_words("No refunds")])),
        only_small,
    ];
    let (stage, id) = office(turns).await;
    assert_eq!(stage.until_held(id).await.to_string(), WRONG_WORDS);
    assert_eq!(jobs(&stage).len(), 4);
}

/// They don't start a round by themselves, but this agent is there anyway.
#[tokio::test(start_paused = true)]
async fn small_findings_about_the_words_go_along() {
    let small = |about: &str| {
        let mut small = finding(about, "low");
        small["about"] = "not_described".into();
        small
    };
    let three = json!([
        finding("An odd name", "low"),
        small("A typo"),
        about_words("No refunds")
    ]);
    let gone = |number: u8| json!({ "number": number, "now": "gone", "line": null, "words": "Ok" });
    let all = json!([gone(1), gone(2), gone(3)]);
    let turns = [
        finds(&three),
        rewords_all(Some(NEW), 2),
        review("met", &json!([]), &all),
    ];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;

    let comments = jobs(&stage)[3].data["comments"].clone();

    let texts = comments.as_array().expect("comments").iter();
    let texts: Vec<_> = texts.map(|one| one["text"].clone()).collect();
    assert_eq!(texts, ["No refunds", "A typo"]);
}

/// A change of the files needs the whole way with tests and a push, and gets other words too.
#[tokio::test(start_paused = true)]
async fn wrong_words_beside_a_wrong_change_wait_for_it() {
    let two = json!([about_words("No refunds"), finding("It forgets yen", "high")]);
    let gone = |number| json!({ "number": number, "now": "gone", "line": null, "words": "Ok" });
    let all = json!([gone(1), gone(2)]);
    let turns = [
        finds(&two),
        Turn::fixes("+yen"),
        review("met", &json!([]), &all),
    ];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let job = &jobs(&stage)[3];
    assert_eq!(job.rights, Rights::Write);
    assert!(job.data["pull_request"].is_null());
}

/// What GitHub doesn't show can't be compared with the change.
#[tokio::test(start_paused = true)]
async fn no_agent_writes_new_words_without_the_old_ones() {
    let plan = Plan {
        shows_texts: Some(1),
        ..plan()
    };
    let (stage, id) = office_in(plan, [finds_wrong_words(), rewords(NEW)]).await;
    let hold = stage.until_held(id).await;
    assert!(
        hold.to_string().contains("GitHub doesn't show it"),
        "{hold}"
    );
    assert_eq!(jobs(&stage).len(), 3);
}

/// It could only read, so what is in the folder now comes from somebody else.
#[tokio::test(start_paused = true)]
async fn changes_after_new_words_are_not_the_agents() {
    let turns = [finds_wrong_words(), rewords(NEW), says("still_there")];
    let (stage, id) = office(turns).await;
    stage.until_held(id).await;

    let steps = stage.steps(id);
    let last = steps.last().expect("a step").step;

    assert!(!crate::engine::works::build::has_begun(&steps, last));
}
