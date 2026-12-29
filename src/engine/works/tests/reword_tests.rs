//! An agent writes the description of its pull request anew if nothing else is wrong.

use serde_json::{Value, json};

use super::fix_tests::{WRONG_WORDS, about_words};
use super::review_tests::*;
use super::*;
use crate::domain::samples;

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

pub fn body(stage: &Stage) -> String {
    stage.world.truth().prs[0].body.clone()
}

pub fn count(stage: &Stage, id: WorkId, step: Step) -> usize {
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

/// They go out in the same way as the first ones. What is on GitHub can't be taken back.
#[tokio::test(start_paused = true)]
async fn new_words_never_bring_the_login_of_an_agent_to_github() {
    const VALUE: &str = "xmade-up-value-0123456789";
    for way in [
        VALUE.to_string(),
        VALUE.replace("made", "**made**"),
        VALUE.replace("made", "&#109;ade"),
        VALUE.replace("made", "ma\u{200b}de"),
    ] {
        let words = rewords(&format!("Refunds need {way} for now."));
        let turns = [finds_wrong_words(), words, says("gone")];
        let plan = Plan {
            agents_login: Some(VALUE),
            ..plan()
        };
        let (stage, id) = office_in(plan, turns).await;
        stage.until_phase(id, Phase::Clean).await;

        let body = body(&stage);
        let is_sent = ["Refunds need", "left its words out"].map(|text| body.contains(text));
        assert!(is_sent.contains(&true), "{way}: {body}");
        let letters: String = body.chars().filter(|c| c.is_alphanumeric()).collect();
        assert!(!letters.contains("xmadeupvalue0123456789"), "{way}: {body}");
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

pub async fn rests(stage: &Stage, id: WorkId) {
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(3 * 3600) {
        let work = stage.work(id);
        if work.hold.is_some() || work.phase == Phase::Clean {
            return;
        }
        sleep(SHORT).await;
    }
    panic!("it never comes to rest");
}

/// Somebody changes our own part of the description on GitHub.
pub fn edit_ours(stage: &Stage) {
    let mut truth = stage.world.truth();
    truth.plan.has_editors = true;
    let pr = &mut truth.prs[0];
    let old = pr.part.clone().expect("our part");
    let new = old.replace("The tests passed", "Mine. The tests passed");
    assert_ne!(new, old);
    pr.body = pr.body.replace(&old, &new);
    pr.part = Some(new);
    pr.is_edited = true;
}

fn answers_words(summary: &str, how: &str, reason: Option<&str>) -> Turn {
    Turn::answers(json!({
        "cannot": null,
        "answers": [{ "number": 1, "how": how, "reason": reason }],
        "pull_request": { "title": "Take cards", "summary": summary, "sections": [] },
    }))
}

async fn built_with(summary: &str, turns: impl IntoIterator<Item = Turn>) -> (Stage, WorkId) {
    let build = Turn {
        adds: "+form",
        ..rewords_all(Some(summary), 0)
    };
    let turns = [Turn::plans(), build].into_iter().chain(turns);
    let stage = Stage::with_team(plan(), settings(), Some(Team::new(turns)));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    (stage, id)
}

/// The new words can never arrive, so neither the agent nor the review is worth its price.
#[tokio::test(start_paused = true)]
async fn no_agent_starts_for_a_part_that_a_person_has_changed() {
    let turns = [finds_wrong_words(), rewords(NEW), says("still_there")];
    let (stage, id) = office(turns).await;
    stage.until_step(id, Step::Review).await;
    edit_ours(&stage);
    rests(&stage, id).await;
    assert!(!body(&stage).contains(NEW));
    assert_eq!(jobs(&stage).len(), 3);
}

/// The user has sent it to the team while the agent wrote, so the text stays as it was.
#[tokio::test(start_paused = true)]
async fn words_that_did_not_arrive_are_not_reviewed() {
    let turns = [finds_wrong_words(), rewords(NEW), says("still_there")];
    let (stage, id) = office(turns).await;
    stage.until_step(id, Step::Fix).await;
    stage.world.truth().plan.is_sent = true;
    sleep(Duration::from_secs(3600)).await;
    assert!(!body(&stage).contains(NEW));
    assert_eq!(jobs(&stage).len(), 4);
}

/// The user has done what the agent asked for, and only a reviewer can look at that.
#[tokio::test(start_paused = true)]
async fn a_no_of_the_agent_is_a_question_about_the_words() {
    let cannot = || Turn::answers(json!({ "cannot": "Only you can change the title." }));
    let turns = [finds_wrong_words(), cannot(), cannot()];
    let (stage, id) = office(turns).await;
    stage.until_held(id).await;
    let wrong = stage.work(id).wrong_words();
    stage.world.truth().prs[0].title = "Corrected".into();
    stage.wish(id, Wish::Go).await;
    while jobs(&stage).len() < 5 {
        sleep(SHORT).await;
    }
    let is_review = !jobs(&stage)[4].data["changes"].is_null();
    assert_eq!((wrong.len(), is_review), (1, true));
}

#[tokio::test(start_paused = true)]
async fn the_question_about_the_words_has_the_reason_of_the_agent() {
    let why = "Only you can change the title.";
    let cannot = Turn::answers(json!({ "cannot": why }));
    let (stage, id) = office([finds_wrong_words(), cannot]).await;
    let hold = stage.until_held(id).await;
    let whole = hold.unsaid().concat();
    assert!(
        whole.contains("Correct it on GitHub") && whole.contains(why),
        "{whole}"
    );
    // What to do stands in the part that is always shown.
    assert!(
        hold.to_string().contains("leave the finding for a reason"),
        "{hold}"
    );
    let page = stage.works.page(id).await.expect("a page");
    let is_told = |line: &PastStep| match line.end.as_ref().map(|end| &end.how) {
        Some(HowEnded::Found(text)) => text.contains(why),
        _ => false,
    };
    assert!(page.steps.iter().any(is_told));
}

/// The reviewer agrees that the words are right, and they are gone.
#[tokio::test(start_paused = true)]
async fn a_rejection_keeps_the_words() {
    let against = answers_words("", "rejected", Some("The story has none"));
    let turns = [finds_wrong_words(), against, says("gone")];
    let (stage, id) = built_with("Cards work now.", turns).await;
    stage.until_step(id, Step::Fix).await;
    assert!(body(&stage).contains("Cards work now."));
    stage.until_phase(id, Phase::Clean).await;
    assert!(body(&stage).contains("Cards work now."));
}

/// With `x` the user has it fixed, but no agent hears of it.
#[tokio::test(start_paused = true)]
async fn what_the_user_wants_after_a_rejection_is_done() {
    let turns = [
        finds_wrong_words(),
        rejects("The story has none"),
        says("still_there"),
        rewords(NEW),
        says("gone"),
    ];
    let (stage, id) = office(turns).await;
    until_disputed(&stage, id).await;
    let wants = crate::domain::review::Decision::Wants;
    let decided = stage.works.decide(id, point(&stage, id), wants).await;
    assert_eq!(decided, Ok(()));
    rests(&stage, id).await;
    assert_eq!(stage.work(id).hold, None);
    assert!(body(&stage).contains(NEW));
}

#[tokio::test(start_paused = true)]
async fn what_the_user_wants_is_tried_only_once_more() {
    let turns = [
        finds_wrong_words(),
        rejects("The story has none"),
        says("still_there"),
        rejects("It is right"),
        says("still_there"),
        rejects("It is right"),
    ];
    let (stage, id) = office(turns).await;
    until_disputed(&stage, id).await;
    let wants = crate::domain::review::Decision::Wants;
    let decided = stage.works.decide(id, point(&stage, id), wants).await;
    assert_eq!(decided, Ok(()));
    stage.until_held(id).await;
    assert_eq!(jobs(&stage).len(), 6);
    // Now the reviewer looks at what the user has corrected, and no agent writes again.
    stage.wish(id, Wish::Go).await;
    sleep(SHORT).await;
    stage.until_held(id).await;
    assert_eq!(jobs(&stage).len(), 7);
}

/// Each "go on" of the user starts an agent for the same commit again.
#[tokio::test(start_paused = true)]
async fn an_agent_that_found_no_words_was_a_try_too() {
    let turns = [
        finds_wrong_words(),
        Turn::fixes(""),
        says("still_there"),
        Turn::fixes(""),
    ];
    let (stage, id) = office(turns).await;
    stage.until_held(id).await;
    stage.wish(id, Wish::Go).await;
    stage.until_held(id).await;
    assert_eq!(jobs(&stage).len(), 5);
}

/// It can neither run Git nor remember what it did.
#[tokio::test(start_paused = true)]
async fn an_agent_without_its_conversation_sees_the_change() {
    let lost = Turn {
        is_lost: true,
        ..rewords(NEW)
    };
    let turns = [finds_wrong_words(), lost, rewords(NEW), says("gone")];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let job = &jobs(&stage)[4];
    assert_eq!(
        (job.rights, job.conversation.is_started),
        (Rights::Read, false)
    );
    assert!(!job.data["changes"].is_null());
    assert!(
        job.instructions
            .contains("- `changes`: what your pull request changes")
    );
    // The first one knows what it did, and the change can be long.
    assert!(jobs(&stage)[3].data["changes"].is_null());
}

/// It has the files too.
#[tokio::test(start_paused = true)]
async fn an_agent_without_its_conversation_sees_the_change_as_it_is() {
    let adds = format!("+with {}", samples::token()).leak();
    let lost = Turn {
        is_lost: true,
        ..rewords(NEW)
    };
    let (builds, wrong) = (Turn::builds(adds), finds_wrong_words());
    let turns = [
        Turn::plans(),
        builds,
        wrong,
        lost,
        rewords(NEW),
        says("gone"),
    ];
    let stage = Stage::with_team(plan(), settings(), Some(Team::new(turns)));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;

    let changes = jobs(&stage)[4].data["changes"].to_string();

    assert!(changes.contains(&*adds), "{changes}");
}

#[tokio::test(start_paused = true)]
async fn the_reason_against_the_user_is_kept() {
    let turns = [
        finds_wrong_words(),
        rejects("The story has none"),
        says("still_there"),
        rejects("It is there already"),
    ];
    let (stage, id) = office(turns).await;
    until_disputed(&stage, id).await;
    let wants = crate::domain::review::Decision::Wants;
    let decided = stage.works.decide(id, point(&stage, id), wants).await;
    assert_eq!(decided, Ok(()));
    let hold = stage.until_held(id).await;
    assert!(
        hold.unsaid().concat().contains("It is there already"),
        "{hold}"
    );
    let steps = stage.steps(id);
    let is_told = |line: &StepLine| match &line.part {
        StepPart::Ended { result, .. } => json!(result).to_string().contains("already"),
        StepPart::Began(_) => false,
    };
    assert!(steps.iter().any(is_told));
}

#[tokio::test(start_paused = true)]
async fn the_step_does_not_claim_words_that_are_not_there() {
    let turns = [
        finds_wrong_words(),
        rejects("The story has none"),
        says("gone"),
    ];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let page = stage.works.page(id).await.expect("a page");
    let mut fixes = page.steps.iter().filter(|line| line.step == Step::Fix);
    let how = fixes.next().and_then(|line| line.end.as_ref());
    let claims = HowEnded::Found("new words for the description".into());
    assert!(how.map(|end| &end.how) != Some(&claims));
}

#[tokio::test(start_paused = true)]
async fn the_description_comes_without_logins() {
    let first = [Turn::plans(), Turn::builds("+form")];
    let then = [finds_wrong_words(), rewords(NEW), says("gone")];
    let team = Team::new(first.into_iter().chain(then));
    team.hidden
        .add(vec![crate::secrets::Secret::new("Hunter22")]);
    let stage = Stage::with_team(plan(), settings(), Some(team));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_step(id, Step::Review).await;
    stage.world.truth().prs[0]
        .body
        .insert_str(0, "Hunter22\n\n");
    stage.until_phase(id, Phase::Clean).await;
    let job = &jobs(&stage)[3];
    assert!(!job.data["pull_request"].to_string().contains("Hunter22"));
}

#[tokio::test(start_paused = true)]
async fn what_others_have_written_stays() {
    let turns = [finds_wrong_words(), rewords(NEW), says("gone")];
    let (stage, id) = office(turns).await;
    stage.until_step(id, Step::Fix).await;
    {
        let mut truth = stage.world.truth();
        truth.plan.has_editors = true;
        let pr = &mut truth.prs[0];
        pr.body = format!("- [x] Mine\n\n{}\n\nAfter it.", pr.body);
        pr.is_edited = true;
    }
    stage.until_phase(id, Phase::Clean).await;
    let now = body(&stage);
    assert!(now.starts_with("- [x] Mine\n\n") && now.ends_with("\n\nAfter it."));
    assert!(now.contains(NEW));
}

#[tokio::test(start_paused = true)]
async fn an_edit_of_our_part_is_never_written_over() {
    for at in [Step::Review, Step::Fix, Step::Describe] {
        let turns = [finds_wrong_words(), rewords(NEW), says("still_there")];
        let (stage, id) = office(turns).await;
        stage.until_step(id, at).await;
        edit_ours(&stage);
        let mine = body(&stage);
        rests(&stage, id).await;
        assert_eq!(body(&stage), mine);
    }
}

#[tokio::test(start_paused = true)]
async fn the_title_of_the_story_stays_private_in_new_words() {
    let plan = Plan {
        is_public: true,
        message: Some("Take cards".into()),
        ..plan()
    };
    let build = Turn {
        adds: "+form",
        ..rewords_all(Some("Cards work now."), 0)
    };
    let new = rewords("Pay by card works, but no refunds.");
    let turns = [Turn::plans(), build, finds_wrong_words(), new, says("gone")];
    let stage = Stage::with_team(plan, settings(), Some(Team::new(turns)));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;
    let now = body(&stage);
    assert!(
        !now.contains("Pay by card") && now.contains("but no refunds"),
        "{now}"
    );
}
