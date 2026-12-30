//! What looks like a login reaches no agent, whatever part of its job it is in.

use serde_json::{Value, json};

use super::super::words::Briefing;
use super::agree_tests::{changes, judges, keeps, office_with, replies};
use super::agreed_tests::look;
use super::fix_tests::remarked;
use super::review_tests::{finds_nothing, says};
use super::try_tests::{all_works, with_app};
use super::*;
use crate::agent::live::{HIDDEN_BESIDE, HIDDEN_WORDS};
use crate::domain::pr_text::{Gaps, KnownLogins};
use crate::domain::samples::{key_edge, token};
use crate::domain::work::{FixOrder, LOST_PART, OwnWords};
use crate::domain::{Block, Span};
use crate::secrets::Secret;

/// Each of these parts has the mark in at least one of the jobs, and no part of any has the
/// login.
#[track_caller]
fn assert_hidden(jobs: &[StepJob], parts: &[&str]) {
    for part in parts {
        let mut told = jobs.iter().filter_map(|job| job.data.get(*part));
        assert!(
            told.any(|part| part.to_string().contains("(hidden)")),
            "{part}"
        );
    }
    for job in jobs {
        let data = job.data.to_string();
        assert!(!data.contains("ghp_"), "{data}");
        let is_told = job.instructions.contains(HIDDEN_WORDS);
        assert_eq!(is_told, data.contains("(hidden)"), "{data}");
    }
}

fn with_token(text: &str) -> String {
    format!("{text} {}", token())
}

/// What each agent gets that writes a story or checks its plan. `with` puts a login into the
/// words that they say about the checks.
async fn jobs_about_checks(
    with: fn(&str) -> String,
    known: Vec<Secret>,
) -> (Vec<StepJob>, Vec<StepJob>) {
    let look = |number, text: &str| look(number, &with(text));
    let short = with("Too short with");
    let answers = json!([changes(1, &with("The receipt")), keeps(2, "It is long."),]);
    let turns = [
        Turn::plans_with(json!([look(1, "The form"), look(2, "The list")])),
        replies(&answers),
        Turn::plans_with(json!([look(2, "The page")])),
        Turn::builds("+form"),
        finds_nothing(),
    ];
    let judge = judges(&[Some(&short), Some(&short)]);
    let (stage, team, id) = office_with([judge], turns).await;
    team.hidden.add(known);
    stage.until_held(id).await;
    stage.wish(id, Wish::SendBack("Look there".into())).await;
    stage.until_step(id, Step::Review).await;
    stage.until(id, "read", |_| team.jobs().len() == 5).await;
    (team.jobs(), team.judge_jobs())
}

#[tokio::test(start_paused = true)]
async fn what_looks_like_a_login_is_hidden_in_the_checks() {
    let (jobs, judged) = jobs_about_checks(with_token, Vec::new()).await;
    assert_hidden(&judged, &["checks"]);
    assert_hidden(&jobs, &["objections", "criteria", "agreed", "planned"]);
    // Each text of them, since one alone would show nothing about the others.
    let hidden = |value: &Value| assert!(value.to_string().contains("(hidden)"), "{value}");
    hidden(&jobs[1].data["objections"][0]["check"]);
    hidden(&jobs[1].data["objections"][0]["objection"]);
    hidden(&jobs[2].data["criteria"][0]["check_before"]);
    hidden(&jobs[2].data["criteria"][0]["objection"]);
    hidden(&jobs[4].data["planned"][0]["check"]);
    hidden(&jobs[4].data["planned"][0]["objection"]);
}

#[tokio::test(start_paused = true)]
async fn what_looks_like_a_login_is_hidden_in_all_else() {
    let why = with_token("Nobody pays with");
    let heading = with_token("Tried with");
    let section = json!({ "heading": heading, "text": with_token("It takes") });
    let said = json!({ "title": "Take cards", "summary": "It pays.", "sections": [section] });
    let mut plans = Turn::plans();
    plans.answer.as_mut().expect("a plan")["steps"][0] = with_token("Send").into();
    let builds = Turn {
        adds: "+form",
        ..Turn::answers(json!({ "cannot": null, "pull_request": said }))
    };
    let answers = json!([{ "number": 1, "how": "rejected", "reason": why }]);
    let rejects = Turn {
        adds: "+fix",
        ..Turn::answers(json!({ "cannot": null, "answers": answers }))
    };
    let turns = [
        plans,
        Turn::builds("+a"),
        builds,
        finds_nothing(),
        rejects,
        says("still_there"),
    ];
    let plan = Plan {
        tests_want: Some("+form".into()),
        blocked: Some(with_token("a server of")),
        test_command: Some(with_token("just test")),
        template: Some(format!("## {heading}\n")),
        guide: Guide {
            files: Vec::new(),
            left_out: vec![with_token("OTHER.md of")],
        },
        ..remarked(&with_token("Never log"))
    };
    let team = Team::new(turns);
    let command = Some(with_token("just test"));
    team.means
        .lock()
        .expect("means")
        .as_mut()
        .expect("means")
        .test = command;
    let stage = Stage::with_team(
        Plan {
            message: Some("PAY-1 Pay by card".into()),
            ..plan
        },
        settings(),
        Some(team.clone()),
    );
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_step(id, Step::Review).await;
    stage.world.truth().prs[0].title = with_token("Pay with");
    stage.until_held(id).await;

    let jobs = team.jobs();
    assert_eq!(jobs.len(), 6);
    let parts = [
        "plan",
        "failed_tests",
        "test_command",
        "template_headings",
        "template_words",
        "comments",
        "tests",
        "pull_request",
        "earlier",
        "left_out",
    ];
    assert_hidden(&jobs, &parts);
    let title = &jobs[5].data["pull_request"]["title"];
    assert_eq!(title, "Pay with (hidden)");
    let earlier = &jobs[5].data["earlier"][0];
    assert_eq!(earlier["words"], "Never log (hidden)");
    assert_eq!(earlier["reason"], "Nobody pays with (hidden)");
}

/// Nobody can tell where a key without its last line ends.
#[tokio::test(start_paused = true)]
async fn who_repairs_hears_that_a_comment_lacks_words() {
    let comment = format!("Never log {}\nIt also forgets yen.", key_edge("BEGIN"));
    let turns = [
        Turn::plans(),
        Turn::builds("+a"),
        finds_nothing(),
        Turn::builds("+fix"),
    ];
    let team = Team::new(turns);
    let stage = Stage::with_team(remarked(&comment), settings(), Some(team.clone()));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_step(id, Step::Fix).await;
    stage.until(id, "read", |_| team.jobs().len() == 4).await;

    let job = &team.jobs()[3];

    assert_eq!(job.data["comments"][0]["text"], "Never log (hidden)");
    assert_eq!(job.data["left_out"], json!([HIDDEN_BESIDE]));
    assert!(job.instructions.contains(HIDDEN_WORDS));
}

/// The agent has the file. With the mark, it would look for a line that isn't there.
#[test]
fn only_the_lines_that_a_merge_has_lost_stay_as_they_are() {
    let parts = [LOST_PART, "another"].map(|name| (name.into(), token().into()));
    let order = FixOrder {
        data: parts.into_iter().collect(),
        explains: String::new(),
        task: String::new(),
        asked: Vec::new(),
        not_told: Vec::new(),
        gaps: Gaps::default(),
    };
    let mut briefing = Briefing::new("", &KnownLogins::none());
    briefing.add_order(&order);

    let (_, data) = briefing.end("");

    assert_eq!(data, json!({ LOST_PART: token(), "another": "(hidden)" }));
}

/// Of no form that anybody could tell.
const KNOWN: &str = "hunter22-of-mine";

fn with_known(text: &str) -> String {
    format!("{text} {KNOWN} here")
}

fn known_to(team: &Team) {
    team.hidden.add(vec![Secret::new(KNOWN)]);
}

/// No job has the login or a half of it, and each that has a mark also has the words for it.
#[track_caller]
fn assert_no_known(jobs: &[StepJob]) {
    for job in jobs {
        let data = job.data.to_string();
        assert!(
            !data.contains("hunter22") && !data.contains("of-mine"),
            "{data}"
        );
        assert!(job.instructions.contains(HIDDEN_WORDS), "{data}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_login_that_cruisectl_knows_is_hidden_in_the_story_and_the_plan() {
    let mut plans = Turn::plans();
    plans.answer.as_mut().expect("a plan")["steps"][0] = with_known("Send").into();
    let team = Team::new([plans, Turn::builds("+form"), finds_nothing()]);
    known_to(&team);
    // A long line is split within the login.
    let far = "x".repeat(290);
    let description = format!("{far}={KNOWN} is wrong");
    team.change_story(move |story| {
        story.title = with_known("Pay with");
        story.criteria = vec![with_known("Visa works with")];
        story.description = vec![Block::Paragraph(vec![Span {
            text: description,
            ..Span::default()
        }])];
        story.links[0].title = with_known("Invoice with");
    });
    let plan = Plan {
        message: Some("PAY-1 Pay with *** here".into()),
        ..Plan::default()
    };
    let stage = Stage::with_team(plan, settings(), Some(team.clone()));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until(id, "read", |_| team.jobs().len() == 3).await;

    let jobs = team.jobs();
    assert_no_known(&jobs);
    for job in &jobs {
        let story = &job.data["story"];
        assert_eq!(story["title"], "Pay with (hidden) here");
        assert_eq!(story["criteria"], json!(["Visa works with (hidden) here"]));
        assert_eq!(story["links"][0]["title"], "Invoice with (hidden) here");
        assert!(story["description"].to_string().contains("(hidden)"));
    }
    let plan = jobs[1].data["plan"].as_str().expect("a plan");
    assert!(plan.contains("Send (hidden) here"), "{plan}");
}

/// Such as in the text of a check, which each agent after that gets.
#[tokio::test(start_paused = true)]
async fn a_login_that_cruisectl_knows_is_hidden_in_the_checks() {
    let (jobs, judged) = jobs_about_checks(with_known, vec![Secret::new(KNOWN)]).await;

    // The first one gets no words about the checks yet.
    assert_no_known(&jobs[1..]);
    assert_no_known(&judged);
}

#[tokio::test(start_paused = true)]
async fn a_login_that_cruisectl_knows_reaches_nobody_who_tries_the_app() {
    let turns = [Turn::plans(), Turn::builds("+form"), finds_nothing()];
    let team = Team::new(turns.into_iter().chain([all_works()]));
    known_to(&team);
    *team.has_app.lock().expect("settings") = Ok(true);
    team.change_story(|story| {
        story.title = with_known("Pay with");
        story.criteria = vec![with_known("Visa works with")];
    });
    let plan = Plan {
        message: Some("PAY-1 Pay with *** here".into()),
        ..with_app(AppPlan::Starts)
    };
    let stage = Stage::with_team(plan, settings(), Some(team.clone()));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until(id, "tried", |_| team.jobs().len() == 4).await;

    let jobs = team.jobs();
    assert_no_known(&jobs);
    assert_eq!(jobs[3].rights, Rights::Try);
    let criterion = &jobs[3].data["criteria"][0]["text"];
    assert_eq!(criterion, "Visa works with (hidden) here");
}

/// Nobody asks the user about it: the form doesn't know that it is one.
#[tokio::test(start_paused = true)]
async fn a_login_that_cruisectl_knows_is_hidden_in_what_the_user_wrote() {
    let cannot = json!({ "steps": [], "tests": [], "risks": [], "cannot": "Which cards?" });
    let team = Team::new([
        Turn::answers(cannot),
        Turn::plans(),
        Turn::builds("+form"),
        finds_nothing(),
    ]);
    known_to(&team);
    let stage = Stage::with_team(Plan::default(), settings(), Some(team.clone()));
    stage.start().await;
    let mut new = new_work(1);
    let first = format!("{}\nNot {}", with_known("Try it with"), token());
    new.beside.words = OwnWords::of(&first).expect("not too long");
    let id = stage.works.add(new).await.expect("add");
    stage.until_held(id).await;
    let order = with_known("Mastercard with");
    stage.wish(id, Wish::SendBack(order)).await;
    stage.until(id, "built", |_| team.jobs().len() == 3).await;

    let jobs = team.jobs();
    assert_no_known(&jobs);
    // What only looks like one stays: the user has said yes to that.
    let first = format!("Try it with (hidden) here\nNot {}", token());
    assert_eq!(jobs[0].data["first_orders"], json!(first));
    let orders = json!(["Mastercard with (hidden) here"]);
    assert_eq!(jobs[1].data["orders"], orders);
    assert_eq!(jobs[2].data["orders"], orders);
}

/// Else a sentence of the pull request with the mark isn't taken for one of the user or of
/// the story.
#[tokio::test(start_paused = true)]
async fn the_private_texts_have_the_same_marks_as_the_job() {
    let team = Team::new([Turn::plans(), Turn::builds("+form")]);
    known_to(&team);
    team.change_story(|story| {
        story.criteria = vec![with_known("Contoso pays each month with")];
        story.links[0].title = with_known("Invoices for Contoso come with");
    });
    let stage = Stage::with_team(Plan::default(), settings(), Some(team.clone()));
    stage.start().await;
    let mut new = new_work(1);
    let words = with_known("Fabrikam pays only once with");
    new.beside.words = OwnWords::of(&words).expect("not too long");
    let id = stage.works.add(new).await.expect("add");
    stage.until(id, "built", |_| team.jobs().len() == 2).await;

    let told = stage
        .saved(id)
        .beside
        .told
        .expect("what the agent was told");

    for text in [
        "Contoso pays each month with (hidden) here",
        "Invoices for Contoso come with (hidden) here",
        "Fabrikam pays only once with (hidden) here",
    ] {
        assert!(
            told.texts.iter().any(|told| told == text),
            "{:?}",
            told.texts
        );
    }
}
