//! A story from its plan to its commit, with the words that real agents get.

use serde_json::{Value, json};

use super::*;
use crate::agent::live::{HIDDEN_BESIDE, HIDDEN_WORDS};
use crate::ai::{Choice, Program};
use crate::domain::weakened::{ControlFile, Controls};
use crate::domain::work::{OutOfMemory, OwnWords};
use crate::domain::{Linked, StoryKey, samples};
use crate::engine::works::words::{cannot, limits_of};

/// The message of a commit for the story of the tests.
fn plan() -> Plan {
    Plan {
        message: Some("PAY-1 Pay by card".into()),
        ..Plan::default()
    }
}

async fn office(plan: Plan, turns: impl IntoIterator<Item = Turn>) -> (Stage, WorkId) {
    let stage = Stage::with_team(plan, settings(), Some(Team::new(turns)));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    (stage, id)
}

fn team(stage: &Stage) -> &Team {
    stage.team.as_ref().expect("a team")
}

fn jobs(stage: &Stage) -> Vec<StepJob> {
    team(stage).jobs()
}

/// What our tests said last, as it is saved.
fn tests(stage: &Stage, id: WorkId) -> Value {
    let store = stage.store.lock().expect("the store");
    let mut notes = store.notes(NoteKind::Proof, id).expect("load").items;
    notes.retain(|note| note.id == "tests");
    assert_eq!(notes.len(), 1);
    assert_eq!((notes[0].id.as_str(), notes[0].version), ("tests", 1));
    notes[0].json.clone()
}

fn commits(stage: &Stage) -> usize {
    stage.world.truth().folders["feat/pay-1"].commits.len()
}

fn assert_nothing_is_out(stage: &Stage) {
    let truth = stage.world.truth();
    assert_eq!(truth.deeds, Vec::<String>::new());
    assert_eq!(truth.prs, []);
}

fn gave_up(words: &str) -> Hold {
    Hold::Needs(Need::GaveUp(words.into()))
}

#[tokio::test(start_paused = true)]
async fn a_story_goes_from_its_plan_to_a_draft_on_github() {
    let (stage, id) = office(plan(), [Turn::plans(), Turn::builds("+form")]).await;

    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;

    assert_eq!(stage.world.truth().deeds, ["push start+form", "Open"]);
    let jobs = jobs(&stage);
    assert_eq!(jobs.len(), 2);
    let (plan, build) = (&jobs[0], &jobs[1]);
    assert_eq!((plan.rights, build.rights), (Rights::Read, Rights::Write));
    assert_eq!(plan.conversation.id, build.conversation.id);
    assert!(!plan.conversation.is_started && build.conversation.is_started);
    for job in &jobs {
        assert_eq!(job.data["story"]["title"], "Pay by card");
        assert_eq!(job.data["story"]["criteria"], json!(["Visa works"]));
        assert_eq!(job.data["test_command"], "just test");
        assert_eq!(job.limits.turns, 50);
        assert_eq!(job.limits.time, Duration::from_secs(60 * 60));
        assert_eq!(job.limits.quiet, Duration::from_secs(10 * 60));
        assert_eq!(job.limits.dollars, Some(20.0));
        assert_eq!(job.choice.program, Program::Claude);
    }
    assert_eq!(plan.data.get("plan"), None);
    let expected = "Steps\n1. Add a form\n2. Send it\n\nTests\n- The form pays\n\n\
        Risks\n- The service can be slow";
    assert_eq!(build.data["plan"], expected);
}

#[tokio::test(start_paused = true)]
async fn the_rules_are_in_the_words_of_each_step() {
    let (stage, id) = office(plan(), [Turn::plans(), Turn::builds("+form")]).await;
    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;

    let jobs = jobs(&stage);

    let (plan, build) = (&jobs[0].instructions, &jobs[1].instructions);
    for (job, rules) in [
        (plan, &["only read", "`cannot`", "`steps`", "`guide`"][..]),
        (
            build,
            &[
                "Never change, skip or delete a test to make it pass",
                "Never weaken a check",
                "may have no Unix sockets",
                "Don't commit",
                "don't use `git stash`",
                "write no file for it",
                "`cannot`",
                "`plan`",
                "`guide`",
            ],
        ),
    ] {
        for rule in rules {
            assert!(job.contains(rule), "{rule} is missing in:\n{job}");
        }
        // Text of others is only in the data.
        assert!(!job.contains("Pay by card"), "{job}");
    }
    for job in &jobs {
        let shape = job.shape.as_ref().expect("a shape");
        assert!(shape["properties"].get("cannot").is_some());
        assert_eq!(shape["additionalProperties"], false);
    }
}

#[tokio::test(start_paused = true)]
async fn cannot_is_a_question_not_a_pr() {
    let cannot =
        |why: &str| Turn::answers(json!({ "steps": [], "tests": [], "risks": [], "cannot": why }));
    let (stage, id) = office(plan(), [cannot("Which \u{202e}cards?\u{1b}")]).await;
    assert_eq!(stage.until_held(id).await, gave_up("Which cards?"));
    assert_nothing_is_out(&stage);

    let half = Turn {
        adds: "+half",
        ..Turn::answers(json!({ "cannot": "The service has no such call." }))
    };
    let (stage, id) = office(plan(), [Turn::plans(), half]).await;
    let hold = stage.until_held(id).await;
    assert_eq!(hold, gave_up("The service has no such call."));
    assert_nothing_is_out(&stage);
    assert_eq!(commits(&stage), 1);
}

#[test]
fn a_question_is_only_cut_if_it_is_too_long() {
    let asked = |length| cannot(&json!({ "cannot": "é".repeat(length) }));
    assert_eq!(asked(4_000), Some("é".repeat(4_000)));
    assert_eq!(asked(4_001), Some("é".repeat(4_000) + "…"));
}

/// The answer of the user reaches the agent, in the same conversation.
#[tokio::test(start_paused = true)]
async fn the_agent_hears_what_the_user_answers() {
    let asks = Turn::answers(json!({ "steps": [], "tests": [], "risks": [], "cannot": "Which?" }));
    let turns = [asks, Turn::plans(), Turn::builds("+form")];
    let (stage, id) = office(plan(), turns).await;
    stage.until_held(id).await;

    stage.wish(id, Wish::SendBack("Only Visa".into())).await;
    stage
        .until(id, "pushed", |state| state.saved.work.pushed.is_some())
        .await;

    let jobs = jobs(&stage);
    assert_eq!(jobs[0].data.get("orders"), None);
    for job in &jobs[1..] {
        assert_eq!(job.data["orders"], json!(["Only Visa"]));
        assert!(job.instructions.contains("`orders`"));
        assert_eq!(job.conversation.id, jobs[0].conversation.id);
    }
    assert_eq!(stage.work(id).open, []);
}

/// It would build what the user has ruled out, and nobody would know why.
#[tokio::test(start_paused = true)]
async fn an_agent_hears_that_the_words_of_the_user_are_lost() {
    let turns = [Turn::plans(), Turn::builds("+form")];
    let stage = Stage::with_team(plan(), settings(), Some(Team::new(turns)));
    stage.start().await;
    let mut new = new_work(1);
    new.beside.are_words_lost = true;
    let id = stage.works.add(new).await.expect("add");
    stage
        .until(id, "pushed", |state| state.saved.work.pushed.is_some())
        .await;

    let jobs = jobs(&stage);
    assert_eq!(jobs.len(), 2);
    for job in &jobs {
        let what = "what the user told you with the story, which can't be read any more";
        assert_eq!(job.data["left_out"], json!([what]));
        assert!(job.data.get("first_orders").is_none());
    }
}

/// They come from the user, unlike the story.
#[tokio::test(start_paused = true)]
async fn the_plan_and_the_build_get_what_the_user_told_at_the_start() {
    let asks = Turn::answers(json!({ "steps": [], "tests": [], "risks": [], "cannot": "Which?" }));
    let turns = [asks, Turn::plans(), Turn::builds("+form")];
    let team = Team::new(turns);
    let mut stage = Stage::with_team(plan(), settings(), Some(team.clone()));
    stage.start().await;
    let mut new = new_work(1);
    new.beside.words = Some(samples::own_words());
    let id = stage.works.add(new).await.expect("add");
    stage.until_held(id).await;
    stage.restart().await;
    stage
        .wish(id, Wish::SendBack("Mastercard too".into()))
        .await;
    stage
        .until(id, "pushed", |state| state.saved.work.pushed.is_some())
        .await;

    let jobs = jobs(&stage);
    assert_eq!(jobs.len(), 3);
    for job in &jobs {
        assert_eq!(
            job.data["first_orders"],
            json!("Only Visa for now.\nNo new form.")
        );
        let words = job.instructions.as_str();
        let first = words.find("- `first_orders`: what the user who gave you the story");
        let first = first.expect("an explanation");
        // Our own instructions want the whole story.
        assert!(words.contains("leave out or change a part of the story"));
        // What came later counts more.
        assert!(words.find("- `orders`").is_none_or(|later| first < later));
        // The words themselves are only data.
        assert!(!words.contains("Visa"), "{words}");
    }
    assert_eq!(jobs[1].data["orders"], json!(["Mastercard too"]));

    // What the check finds counts for the next work on this story too.
    let checks = team.check_jobs();
    assert_eq!(checks.len(), 1);
    let told = format!("{} {}", checks[0].instructions, checks[0].data);
    assert!(!told.contains("first_orders") && !told.contains("Visa for now"));
}

#[tokio::test(start_paused = true)]
async fn an_agent_hears_nothing_of_words_that_nobody_wrote() {
    let (stage, id) = office(plan(), [Turn::plans(), Turn::builds("+form")]).await;
    stage
        .until(id, "pushed", |state| state.saved.work.pushed.is_some())
        .await;
    let jobs = jobs(&stage);
    assert_eq!(jobs.len(), 2);
    for job in jobs {
        assert_eq!(job.data.get("first_orders"), None);
        assert!(!job.instructions.contains("first_orders"));
    }
}

#[tokio::test(start_paused = true)]
async fn an_unchanged_build_is_sent_on_once() {
    let turns = [Turn::plans(), Turn::builds(""), Turn::builds("")];
    let (stage, id) = office(plan(), turns).await;

    let hold = stage.until_held(id).await;

    assert_eq!(hold, Hold::Needs(Need::NoChange));
    let jobs = jobs(&stage);
    assert_eq!(jobs.len(), 3);
    assert_eq!(jobs[1].conversation.id, jobs[2].conversation.id);
    assert!(jobs[2].conversation.is_started);
    assert!(jobs[2].instructions.contains("changed no files"));
    assert!(jobs[2].instructions.contains("say what you need"));

    assert_nothing_is_out(&stage);
    assert_eq!(commits(&stage), 1);
}

/// Otherwise it starts the same program once more, and pays for it once more.
#[tokio::test(start_paused = true)]
async fn the_next_agent_hears_that_the_memory_ran_out() {
    for full in [None, Some(OutOfMemory::Shared)] {
        let plan = Plan {
            tests_want: Some("+repair".into()),
            agents_out_of_memory: full,
            ..plan()
        };
        let turns = ["+a", "+b", "+c"].map(Turn::builds);
        let turns = [Turn::plans()].into_iter().chain(turns);
        let (stage, id) = office(plan, turns).await;

        stage.until_held(id).await;

        let jobs = jobs(&stage);
        // Whoever plans starts no programs.
        let (first, others) = jobs.split_at(2);
        for job in first {
            assert_eq!(job.data.get("memory_ran_out"), None);
        }
        for job in others {
            let is_told = job.instructions.contains("`memory_ran_out`");
            assert_eq!(is_told, full.is_some());
            assert_eq!(job.data.get("memory_ran_out").is_some(), full.is_some());
        }
    }
}

#[tokio::test(start_paused = true)]
async fn red_tests_are_never_committed() {
    let plan = Plan {
        tests_want: Some("+repair".into()),
        ..plan()
    };
    let turns = [
        Turn::plans(),
        Turn::builds("+a"),
        Turn::builds("+b"),
        Turn::builds("+c"),
    ];
    let (stage, id) = office(plan, turns).await;

    let hold = stage.until_held(id).await;

    assert_eq!(hold, Hold::Needs(Need::TestsRed));
    assert_nothing_is_out(&stage);
    assert_eq!(commits(&stage), 1);
    let jobs = jobs(&stage);
    assert_eq!(jobs[1].data.get("failed_tests"), None);
    for job in &jobs[2..] {
        assert_eq!(job.conversation.id, jobs[0].conversation.id);
        assert!(job.conversation.is_started);
        assert_eq!(
            job.data["failed_tests"],
            json!({
                "command": "just test",
                "is_setup": false,
                "how": "It ended with the code 101",
                "output": "the form is missing",
                "blocked": ["It wanted to reach example.com"],
            })
        );
        assert!(job.instructions.contains("`failed_tests`"));
    }
    let saved = tests(&stage, id);
    assert_eq!(saved["tree"], "start+a+b+c");
    assert_eq!(saved["passed"], false);
}

#[tokio::test(start_paused = true)]
async fn repaired_tests_are_committed_with_what_they_said() {
    let plan = Plan {
        tests_want: Some("+repair".into()),
        ..plan()
    };
    let turns = [
        Turn::plans(),
        Turn::builds("+form"),
        Turn::builds("+repair"),
    ];
    let (stage, id) = office(plan, turns).await;

    stage
        .until(id, "pushed", |state| state.saved.work.pushed.is_some())
        .await;

    let saved = tests(&stage, id);
    assert_eq!(saved["tree"], "start+form+repair");
    assert_eq!(saved["command"], "just test");
    assert_eq!(saved["passed"], true);
    assert_eq!(saved["code"], 0);
    let test = |name: &str| json!({ "form": "Cargo", "name": name, "end": "Passed" });
    assert_eq!(saved["tests"], json!([test("pays"), test("refunds")]));
    assert_eq!(saved["output"], "2 passed");
}

#[tokio::test(start_paused = true)]
async fn without_a_test_command_it_says_so() {
    let plan = Plan {
        has_no_tests: true,
        ..plan()
    };
    let (stage, id) = office(plan, [Turn::plans(), Turn::builds("+form")]).await;
    team(&stage)
        .means
        .lock()
        .expect("means")
        .as_mut()
        .expect("means")
        .test = None;

    stage
        .until(id, "pushed", |state| state.saved.work.pushed.is_some())
        .await;

    let saved = tests(&stage, id);
    assert_eq!(saved["command"], Value::Null);
    assert_eq!(saved["passed"], Value::Null, "nobody has tested anything");
    for job in jobs(&stage) {
        assert_eq!(job.data["test_command"], Value::Null);
        assert!(job.instructions.contains("no command for tests"));
    }
}

/// Only the first run of the agent has cost something so far.
#[tokio::test(start_paused = true)]
async fn an_agent_gets_only_the_money_that_is_left() {
    let costs = Turn {
        micro_dollars: Some(12_500_000),
        ..Turn::plans()
    };
    let (stage, id) = office(plan(), [costs, Turn::builds("+form")]).await;
    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;

    let dollars: Vec<_> = jobs(&stage).iter().map(|job| job.limits.dollars).collect();
    assert_eq!(dollars, [Some(20.0), Some(7.5)]);
}

/// It says nothing before a part of the answer is done, and a slow computer needs long.
#[test]
fn a_slow_local_model_is_not_stalled_after_ten_minutes() {
    let quiet = |program, model: Option<&str>, minutes: u64| {
        let means = Means {
            choice: Choice {
                program,
                model: model.map(Into::into),
                ..crate::agent::samples::job().choice
            },
            rules: LoopRules {
                step_seconds: minutes * 60,
                ..LoopRules::default()
            },
            turns: 50,
            test: None,
            hides_key: false,
        };
        let limits = limits_of(&means, &failed_check().0).expect("there is time");
        limits.quiet.as_secs() / 60
    };
    let here = Some("ollama/qwen3:8b");
    assert_eq!(quiet(Program::OpenCode, here, 60), 45);
    assert_eq!(quiet(Program::OpenCode, here, 30), 30);
    // As before with a service.
    assert_eq!(quiet(Program::OpenCode, Some("openai/gpt-5"), 60), 10);
    assert_eq!(quiet(Program::Claude, here, 60), 10);
    assert_eq!(quiet(Program::Claude, None, 60), 10);
}

#[tokio::test(start_paused = true)]
async fn an_agent_gets_only_the_time_that_is_left() {
    let (stage, id) = office(plan(), [Turn::plans(), Turn::builds("+form")]).await;
    change_rules(&stage, |rules| rules.seconds = 2 * LONG.as_secs() + 50);
    until_pushed(&stage, id).await;

    let limits: Vec<_> = jobs(&stage).into_iter().map(|job| job.limits).collect();
    let left = Duration::from_secs(50);
    // The check was the first of three. Making the folder has taken a moment too.
    assert!(limits[0].time > LONG && limits[0].time <= LONG + left);
    assert!(!limits[1].time.is_zero() && limits[1].time <= left);
    assert_eq!(limits[1].quiet, limits[1].time);
}

#[tokio::test(start_paused = true)]
async fn without_time_no_agent_begins() {
    assert_nothing_is_left("time", |rules| rules.seconds = 10).await;
}

#[tokio::test(start_paused = true)]
async fn without_money_no_agent_begins() {
    assert_nothing_is_left("money", |rules| rules.micro_dollars = 1_000_000).await;
}

/// After the plan, the user leaves no more than it has used. A zero could mean to an agent
/// that there is no limit.
async fn assert_nothing_is_left(what: &str, change: fn(&mut LoopRules)) {
    let costs = Turn {
        micro_dollars: Some(1_000_000),
        ..Turn::plans()
    };
    let (stage, id) = office(plan(), [costs]).await;
    stage.until_step(id, Step::Plan).await;
    sleep(Duration::from_secs(5)).await;
    // The engine still has the old settings for a while.
    change_rules(&stage, change);

    let hold = stage.until_held(id).await;

    let why = format!("The settings leave no {what} for this work. Allow it more there");
    let step = Step::Build;
    assert_eq!(hold, Hold::Needs(Need::StepFailed { step, why }));
    assert_eq!(jobs(&stage).len(), 1);
}

fn change_rules(stage: &Stage, change: impl FnOnce(&mut LoopRules)) {
    let mut means = team(stage).means.lock().expect("means");
    change(&mut means.as_mut().expect("means").rules);
}

/// Anybody can write into a story, and GitHub would start no checks then.
#[tokio::test(start_paused = true)]
async fn a_title_can_not_keep_the_checks_from_running() {
    let plan = Plan {
        message: Some("PAY-1 Pay (Skip CI) by card".into()),
        ..plan()
    };
    let (stage, id) = office(plan, [Turn::plans(), Turn::builds("+form")]).await;
    team(&stage).change_story(|story| story.title = "Pay [Skip CI]\n by card".into());

    stage
        .until(id, "pushed", |state| state.saved.work.pushed.is_some())
        .await;
}

/// Neither can it close an issue once the commit is on the main branch.
#[tokio::test(start_paused = true)]
async fn a_title_can_not_close_an_issue() {
    let plan = Plan {
        message: Some("PAY-1 Pay by card, fixes shop/pay# 12".into()),
        ..plan()
    };
    let (stage, id) = office(plan, [Turn::plans(), Turn::builds("+form")]).await;
    team(&stage).change_story(|story| story.title = "Pay by card, fixes shop/pay#12".into());

    until_pushed(&stage, id).await;
}

#[tokio::test(start_paused = true)]
async fn agents_get_the_guide_and_hear_what_is_missing_of_it() {
    let guide = Guide {
        files: vec![
            ("AGENTS.md".into(), "Use tabs.".into()),
            ("CLAUDE.md".into(), "ä".repeat(100_000)),
        ],
        left_out: vec!["OTHER.md, since it is no text".into()],
    };
    let plan = Plan { guide, ..plan() };
    let (stage, id) = office(plan, [Turn::plans(), Turn::builds("+form")]).await;
    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;

    let jobs = jobs(&stage);
    assert_eq!(jobs.len(), 2);
    for job in jobs {
        let guide = &job.data["guide"];
        assert_eq!(
            guide[0],
            json!({ "file": "AGENTS.md", "text": "Use tabs." })
        );
        let long = guide[1]["text"].as_str().expect("a text");
        assert_eq!(long.len(), 64 * 1024);
        let left_out = [
            "OTHER.md, since it is no text",
            "the end of CLAUDE.md, which is too long",
        ];
        assert_eq!(job.data["left_out"], json!(left_out));
    }
}

#[tokio::test(start_paused = true)]
async fn a_story_changed_meanwhile_is_told() {
    let plan = Plan {
        tests_want: Some("+repair".into()),
        ..plan()
    };
    let turns = [
        Turn::plans(),
        Turn::builds("+form"),
        Turn::builds("+repair"),
    ];
    let (stage, id) = office(plan, turns).await;
    stage.until_step(id, Step::Build).await;
    assert_eq!(stage.saved(id).beside.told.expect("told").changed, None);

    team(&stage).change_story(|story| story.criteria.push("Amex works".into()));
    stage
        .until(id, "pushed", |state| state.saved.work.pushed.is_some())
        .await;

    let has_changed = |job: &StepJob| job.instructions.contains("has changed since");
    let jobs = jobs(&stage);
    assert_eq!(
        jobs.iter().map(has_changed).collect::<Vec<_>>(),
        [false, false, true]
    );
    let criteria = &jobs[2].data["story"]["criteria"];
    assert_eq!(*criteria, json!(["Visa works", "Amex works"]));
    // For the user.
    assert!(stage.saved(id).beside.told.expect("told").changed.is_some());
}

/// Whether one job after the other has these words.
fn told(stage: &Stage, words: &str) -> Vec<bool> {
    let jobs = jobs(stage).into_iter();
    jobs.map(|job| job.instructions.contains(words)).collect()
}

async fn until_pushed(stage: &Stage, id: WorkId) {
    stage
        .until(id, "pushed", |state| state.saved.work.pushed.is_some())
        .await;
}

/// Changes the story after the agent of this step has read it.
async fn change_during(stage: &Stage, id: WorkId, step: Step) {
    stage.until_step(id, step).await;
    sleep(Duration::from_secs(5)).await;
    team(stage).change_story(|story| story.criteria = vec!["Amex works".into()]);
}

/// It would lead the agent away from the story again and again.
#[tokio::test(start_paused = true)]
async fn an_old_plan_is_called_old_in_each_step() {
    let plan = Plan {
        tests_want: Some("+repair".into()),
        ..plan()
    };
    let turns = [
        Turn::plans(),
        Turn::builds("+form"),
        Turn::builds("+repair"),
    ];
    let (stage, id) = office(plan, turns).await;

    change_during(&stage, id, Step::Plan).await;
    until_pushed(&stage, id).await;

    let is_old = "`plan`: the plan for the story as it was before its last change";
    assert_eq!(told(&stage, is_old), [false, true, true]);
    assert_eq!(told(&stage, "has changed since"), [false, true, false]);
}

/// All others may have ended before the agent read a word.
#[tokio::test(start_paused = true)]
async fn a_change_is_told_until_an_agent_has_answered() {
    let limit = StepEnd::UsageLimit {
        until: Some(fixtures::at(1_000_500)),
    };
    for end in [limit, StepEnd::Stopped] {
        let turns = [Turn::plans(), Turn::ends(end), Turn::builds("+form")];
        let (stage, id) = office(plan(), turns).await;

        change_during(&stage, id, Step::Plan).await;
        until_pushed(&stage, id).await;

        assert_eq!(told(&stage, "has changed since"), [false, true, true]);
    }
}

/// Only the reviewer would notice it otherwise, and it waits for no answer from Jira.
#[tokio::test(start_paused = true)]
async fn a_change_during_the_last_build_is_noticed_before_the_push() {
    for is_silent in [false, true] {
        let (stage, id) = office(plan(), [Turn::plans(), Turn::builds("+form")]).await;

        change_during(&stage, id, Step::Build).await;
        team(&stage).is_silent.store(is_silent, Ordering::Relaxed);
        let start = Instant::now();
        until_pushed(&stage, id).await;

        assert!(start.elapsed() < Duration::from_secs(5 * 60));
        let told = stage.saved(id).beside.told.expect("told");
        assert_eq!(told.changed.is_some(), !is_silent);
        // The agent has read only the old one, and the next one has to hear of it.
        let old = crate::domain::Fingerprint::of_details(&story());
        assert!(told.print.has_same_text(&old));
    }
}

/// What a build has left when it was cut off is still there.
#[tokio::test(start_paused = true)]
async fn after_an_earlier_build_the_agent_looks_at_the_folder_first() {
    let turns = [Turn::plans(), Turn::builds("+half"), Turn::builds("+form")];
    let (mut stage, id) = office(plan(), turns).await;
    stage.until_step(id, Step::Build).await;
    sleep(Duration::from_secs(5)).await;

    stage.restart().await;
    until_pushed(&stage, id).await;

    let look = "can already have files from an earlier try";
    assert_eq!(told(&stage, look), [false, false, true]);
}

/// Such a repair costs a build each time, and can do harm.
#[tokio::test(start_paused = true)]
async fn an_agent_repairs_no_tests_that_can_not_run() {
    let plan = Plan {
        tests_want: Some("+repair".into()),
        ..plan()
    };
    let asks = "The tests need example.com. Allow it in the settings.";
    let turns = [
        Turn::plans(),
        Turn::builds("+form"),
        Turn::answers(json!({ "cannot": asks })),
    ];
    let (stage, id) = office(plan, turns).await;

    assert_eq!(stage.until_held(id).await, gave_up(asks));

    let job = &jobs(&stage)[2];
    for words in ["`blocked`", "change nothing for it", "`cannot`"] {
        assert!(job.instructions.contains(words), "{}", job.instructions);
    }
}

/// By then the user has allowed the server or installed the program. An agent would get
/// the old result and ask the same again, for money.
#[tokio::test(start_paused = true)]
async fn after_the_user_has_settled_it_the_tests_run_before_another_agent() {
    let asks = || Turn::answers(json!({ "cannot": "Allow example.com" }));
    let (builds, plans) = (Turn::builds, Turn::plans);
    for turns in [
        vec![plans(), builds("+form"), asks()],
        vec![plans(), builds("+form"), builds("+b"), builds("+c")],
    ] {
        let paid = turns.len();
        let (stage, id) = office(never_green(), turns).await;
        stage.until_held(id).await;
        stage.world.truth().plan.tests_want = None;

        stage.wish(id, Wish::Go).await;
        stage
            .until(id, "pushed", |state| state.saved.work.pushed.is_some())
            .await;

        assert_eq!(jobs(&stage).len(), paid);
    }
}

#[tokio::test(start_paused = true)]
async fn the_next_agent_gets_the_result_of_the_new_run() {
    let asks = || Turn::answers(json!({ "cannot": "Allow example.com" }));
    let turns = [Turn::plans(), Turn::builds("+form"), asks(), asks()];
    let (stage, id) = office(never_green(), turns).await;
    stage.until_held(id).await;
    stage.world.truth().plan.blocked = Some("example.org".into());

    stage.wish(id, Wish::Go).await;
    stage
        .until(id, "asked again", |_| jobs(&stage).len() == 4)
        .await;

    let jobs = jobs(&stage);
    for (job, server) in [(&jobs[2], "example.com"), (&jobs[3], "example.org")] {
        let blocked = json!([format!("It wanted to reach {server}")]);
        assert_eq!(job.data["failed_tests"]["blocked"], blocked);
    }
}

fn never_green() -> Plan {
    Plan {
        tests_want: Some("+never".into()),
        ..plan()
    }
}

/// An agent that never read the story can't have missed a change.
#[tokio::test(start_paused = true)]
async fn an_agent_that_failed_has_read_no_story() {
    let failed = StepEnd::Failed {
        why: "it could not start".into(),
        again: true,
    };
    let (stage, id) = office(plan(), [Turn::ends(failed)]).await;
    stage.until_step(id, Step::Plan).await;
    let is_second = |state: &WorkState| state.saved.work.counts.failed == 1;
    stage.until(id, "failed once", is_second).await;

    assert_eq!(stage.saved(id).beside.told, None);
}

#[tokio::test(start_paused = true)]
async fn an_answer_without_its_form_is_another_try() {
    let odd = [
        Turn::ends(StepEnd::Done(Yield::Nothing)),
        Turn::answers(json!({ "steps": [], "tests": [], "risks": [], "cannot": null })),
        Turn::plans(),
    ];
    let turns = odd.into_iter().chain([Turn::builds("+form")]);
    let (stage, id) = office(plan(), turns).await;

    stage
        .until(id, "pushed", |state| state.saved.work.pushed.is_some())
        .await;

    assert_eq!(jobs(&stage).len(), 4);
}

/// Everything the agent has to know is told again.
#[tokio::test(start_paused = true)]
async fn a_new_conversation_gets_the_plan_too() {
    let lost = Turn {
        is_lost: true,
        ..Turn::ends(StepEnd::Failed {
            why: "it knows no such conversation".into(),
            again: false,
        })
    };
    let turns = [Turn::plans(), lost, Turn::builds("+form")];
    let (stage, id) = office(plan(), turns).await;
    stage
        .until(id, "pushed", |state| state.saved.work.pushed.is_some())
        .await;

    let jobs = jobs(&stage);
    assert!(jobs[1].conversation.is_started && !jobs[2].conversation.is_started);
    assert_eq!(jobs[1].data, jobs[2].data);
    assert!(
        jobs[2].data["plan"]
            .as_str()
            .is_some_and(|plan| plan.contains("Add a form"))
    );
}

/// The first run cost nothing, but that says nothing about the second.
#[tokio::test(start_paused = true)]
async fn a_new_conversation_without_a_price_is_a_question_too() {
    let failed = || StepEnd::Failed {
        why: "it is gone".into(),
        again: true,
    };
    let lost = Turn {
        is_lost: true,
        ..Turn::ends(failed())
    };
    let crash = Turn {
        is_unpriced: true,
        ..Turn::ends(failed())
    };
    let (stage, id) = office(plan(), [Turn::plans(), lost, crash]).await;

    stage.until_held(id).await;

    let need = Need::PriceUnknown {
        step: Step::Build,
        why: "it is gone".into(),
        is_limited: false,
    };
    assert_eq!(stage.work(id).hold, Some(Hold::Needs(need)));
    assert_eq!(jobs(&stage).len(), 3);
}

/// Otherwise nobody could count what the next run in the conversation costs.
#[tokio::test(start_paused = true)]
async fn an_agent_that_did_not_start_leaves_the_price_known() {
    let costs = |turn, micro_dollars| Turn {
        micro_dollars: Some(micro_dollars),
        ..turn
    };
    let not_started = Turn {
        has_no_start: true,
        ..Turn::ends(StepEnd::Failed {
            why: "it could not start".into(),
            again: true,
        })
    };
    let turns = [
        costs(Turn::plans(), 100),
        not_started,
        costs(Turn::builds("+form"), 250),
    ];
    let (stage, id) = office(plan(), turns).await;

    until_pushed(&stage, id).await;

    let spent = stage.work(id).spent;
    assert_eq!(
        (spent.micro_dollars, spent.is_price_complete),
        (Some(250), true)
    );
}

/// Nothing that is missing looks as if it had never been there.
#[tokio::test(start_paused = true)]
async fn an_agent_hears_that_the_plan_or_the_tests_can_not_be_read() {
    let plan = Plan {
        tests_want: Some("+repair".into()),
        ..plan()
    };
    let turns = [
        Turn::plans(),
        Turn::builds("+a"),
        Turn::builds("+b"),
        Turn::builds("+c"),
    ];
    let (stage, id) = office(plan, turns).await;
    stage.until_held(id).await;
    let (without_steps, mut record) = failed_check();
    record.step = Step::Build;
    record.before.told.clear();
    let tests = "what the last run of the tests said, which can't be read any more";
    for damage in [
        "UPDATE proofs SET json = json_set(json, '$.version', 9)",
        "UPDATE proofs SET json = json_set(json, '$.version', 1, '$.json.at', 9)",
        "UPDATE proofs SET json = 'x'",
    ] {
        stage.damage(damage);
        let told = stage.words().job(&stage.saved(id), &record).await;
        let data = told.expect("a job").job.data;
        assert_eq!(data["left_out"], json!([tests]), "{damage}");
        assert_eq!(data.get("failed_tests"), None);
    }

    let told = stage.words().job(&without_steps, &record).await;
    let data = told.expect("a job").job.data;
    let steps = "the plan, which can't be read any more";
    assert_eq!(data["left_out"], json!([steps]));
}

#[tokio::test(start_paused = true)]
async fn without_the_story_or_the_settings_no_agent_begins() {
    let failure = Failure {
        why: "Your settings don't allow claude in shop/pay".into(),
        again: false,
    };
    let steps = [Step::Readiness, Step::Plan];
    for (step, is_story) in steps
        .into_iter()
        .flat_map(|step| [(step, true), (step, false)])
    {
        let (stage, id) = office(plan(), []).await;
        if step == Step::Plan {
            during_the_check(&stage, id).await;
        }
        if is_story {
            *team(&stage).story.lock().expect("a story") = Err(failure.clone());
        } else {
            *team(&stage).means.lock().expect("means") = Err(failure.clone());
        }

        let hold = stage.until_held(id).await;

        let why = failure.why.clone();
        assert_eq!(hold, Hold::Needs(Need::StepFailed { step, why }));
        assert_eq!(jobs(&stage).len(), 0);
        assert_eq!(stage.world.truth().places, 0);
    }
}

/// Jira can be away for minutes, and the user can want the folder.
#[tokio::test(start_paused = true)]
async fn a_work_that_waits_for_its_story_can_be_stopped() {
    for step in [Step::Readiness, Step::Plan] {
        let (stage, id) = office(plan(), []).await;
        if step == Step::Plan {
            during_the_check(&stage, id).await;
        }
        team(&stage).is_silent.store(true, Ordering::Relaxed);
        stage.until_step(id, step).await;
        sleep(Duration::from_secs(5)).await;

        stage.wish(id, Wish::Pause).await;
        stage.until(id, "quiet", |state| !state.is_busy).await;

        let work = stage.work(id);
        assert_eq!((work.phase, work.counts.failed), (Phase::Doing(step), 0));
    }
}

/// The agent that checks the story has read it by then.
async fn during_the_check(stage: &Stage, id: WorkId) {
    stage.until_step(id, Step::Readiness).await;
    sleep(SHORT).await;
}

/// Never change this text: rows like it are in the databases of users.
const OLD_TEST_RUN: &str = r#"{
    "tree": "t1", "command": "just test", "passed": false, "is_time_up": false, "code": 101,
    "output": "the form is missing", "names": ["refunds"], "blocked": ["example.com"],
    "is_memory_open": false, "at": "1970-01-01T00:00:01Z"
}"#;

#[test]
fn a_test_run_that_an_older_version_has_saved_can_be_read() {
    let note = |json: &str| Note {
        id: "tests".into(),
        version: 1,
        json: serde_json::from_str(json).expect("JSON"),
    };
    let saved = |note| Loaded {
        items: vec![note],
        problems: Vec::new(),
    };

    let failure = super::super::test_run::failure(&saved(note(OLD_TEST_RUN)));

    let expected = json!({
        "command": "just test",
        "is_setup": false,
        "how": "It ended with the code 101",
        "output": "the form is missing",
        "blocked": ["example.com"],
    });
    assert_eq!(failure, Ok(Some(expected)));
}

#[tokio::test(start_paused = true)]
async fn before_there_is_a_pull_request_no_agent_can_do_anything_about_its_points() {
    let words = office(plan(), []).await.0.words();
    let (saved, mut record) = failed_check();
    record.step = Step::Build;
    let told = words.job(&saved, &record).await.map(drop);
    let why = "This version of cruisectl can't do that yet".into();
    assert_eq!(told, Err(Failure { why, again: false }.into()));

    record.step = Step::Fix;
    record.before.told = vec![Open::Undo {
        id: OrderId(1),
        check: WeakId("w1".into()),
    }];
    let told = words.job(&saved, &record).await.expect("a job").job;
    assert!(told.instructions.contains("Put every check back"));
    assert_eq!(told.data["base"], "abc");
}

/// Jira can take minutes, and until then the user can change their mind.
#[tokio::test(start_paused = true)]
async fn a_program_that_is_forbidden_while_the_story_is_read_never_starts() {
    let slow = Duration::from_secs(120);
    for (step, before) in [(Step::Plan, 0), (Step::Build, 1)] {
        let turns = [Turn::plans(), Turn::builds("+form")];
        let (stage, id) = office(plan(), turns).await;
        let team = team(&stage);
        if step == Step::Build {
            stage.until_step(id, Step::Plan).await;
            sleep(LONG / 2).await;
        }
        *team.story_takes.lock().expect("a time") = slow;
        stage.until_step(id, step).await;
        sleep(slow / 2).await;
        let why = "Your settings don't allow it any more";
        *team.means.lock().expect("means") = Err(Failure {
            why: why.into(),
            again: false,
        });

        let text = stage.until_held(id).await.to_string();

        assert!(text.contains(why), "{text}");
        assert_eq!(jobs(&stage).len(), before, "{step:?} has begun");
    }
}

/// Git can take minutes for the folder, and until then the user can change their mind.
#[tokio::test(start_paused = true)]
async fn a_program_that_is_forbidden_while_its_folder_gets_ready_never_starts() {
    let steps = [Step::Readiness, Step::Plan, Step::Build];
    for (before, step) in steps.into_iter().enumerate() {
        let turns = [Turn::plans(), Turn::builds("+form")];
        let (stage, id) = office(plan(), turns).await;
        let team = stage.team.as_ref().expect("a team");
        let why = "Your settings don't allow it any more".to_string();
        let forbidden = Failure {
            why: why.clone(),
            again: false,
        };
        team.change_at_place(&stage.world, (before + 1, false), Err(forbidden));

        let hold = stage.until_held(id).await;

        assert_eq!(hold, Hold::Needs(Need::StepFailed { step, why }));
        let begun = team.check_jobs().len() + jobs(&stage).len();
        assert_eq!(begun, before, "{step:?} has begun");
        assert_eq!(stage.world.truth().places, 0, "it is given back");
    }
}

/// The engine closes while a slow disk reads the settings once more.
#[tokio::test(start_paused = true)]
async fn a_stop_during_the_last_look_is_seen_at_once_and_costs_no_try() {
    for (number, step) in [(1, Step::Readiness), (2, Step::Plan)] {
        let (stage, id) = office(plan(), [Turn::plans(), Turn::builds("+form")]).await;
        let team = stage.team.clone().expect("a team");
        let mut left = number;
        stage.world.truth().at_place = Some(Box::new(move |_| {
            left -= 1;
            if left == 0 {
                *team.means_take.lock().expect("a time") = Duration::from_secs(14);
                *team.means.lock().expect("means") = Err(Failure {
                    why: "Your settings can't be read".into(),
                    again: true,
                });
            }
        }));
        let is_there = |state: &WorkState| {
            let open = state.saved.work.step.as_ref();
            open.is_some_and(|record| record.step == step) && stage.world.truth().places == 1
        };
        stage.until_soon(id, is_there).await;

        let began = Instant::now();
        stage.works.close().await;

        assert!(began.elapsed() < Duration::from_secs(1), "{step:?}");
        let work = stage.work(id);
        assert_eq!((work.counts.failed, &work.hold), (0, &None), "{step:?}");
        let record = work.step.expect("a step");
        assert_eq!((record.step, record.is_stopped), (step, true));
        assert_eq!(stage.world.truth().places, 0, "it is given back");
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_gets_the_model_and_the_limits_of_now() {
    for number in [1, 2] {
        let (stage, id) = office(plan(), [Turn::plans(), Turn::builds("+form")]).await;
        let team = stage.team.as_ref().expect("a team");
        let mut next = team.means.lock().expect("means").clone().expect("means");
        next.choice.model = Some("small".into());
        next.turns = 7;
        next.rules.step_seconds = 300;
        next.rules.micro_dollars = 8_000_000;
        team.change_at_place(&stage.world, (number, false), Ok(next));

        stage.until_step(id, Step::Build).await;

        let is_check = number == 1;
        let of = if is_check {
            team.check_jobs()
        } else {
            jobs(&stage)
        };
        let StepJob { choice, limits, .. } = &of[0];
        assert_eq!(choice.model.as_deref(), Some("small"));
        // A check gets a quarter of the money.
        let dollars = if is_check { 2.0 } else { 8.0 };
        let time = Duration::from_secs(300);
        let expected = StepLimits {
            time,
            quiet: time,
            turns: 7,
            dollars: Some(dollars),
        };
        assert_eq!(*limits, expected);
    }
}

fn weak(id: &str, words: &str) -> WeakChange {
    WeakChange::Check(Weakened {
        id: WeakId(id.into()),
        kind: WeakKind::TestGone,
        path: "tests/pay.rs".into(),
        line: Some(3),
        is_old_line: false,
        was: "fn it_pays()".into(),
        now: String::new(),
        words: words.into(),
    })
}

fn settings_of_checks(id: &str, more: usize) -> WeakChange {
    WeakChange::Controls(Controls {
        id: WeakId(id.into()),
        files: vec![ControlFile {
            path: "ci.yml".into(),
            old_path: Some("old.yml".into()),
            named_by: None,
            words: vec!["It runs less.".into(), "It has another name.".into()],
            lines: Vec::new(),
            hidden_old: 0,
            hidden_new: 0,
        }],
        more,
    })
}

/// The job of an agent that has to undo these, after an inspection has found `seen`.
async fn undoes(seen: Option<Vec<WeakChange>>, ids: &[&str]) -> StepJob {
    let words = office(plan(), []).await.0.words();
    let (mut saved, mut record) = failed_check();
    let not_agreed = |change| SeenChange {
        change,
        agreed: None,
    };
    saved.beside.weakened = seen.map(|seen| seen.into_iter().map(not_agreed).collect());
    let orders = ids.iter().zip(1..).map(|(id, number)| Open::Undo {
        id: OrderId(number),
        check: WeakId((*id).into()),
    });
    record.before.told = orders.collect();
    words.job(&saved, &record).await.expect("a job").job
}

fn lacks_some(job: &StepJob) -> bool {
    let left_out = job.data["left_out"].as_array().expect("a list");
    left_out.contains(&json!("some of the checks that the user wants back"))
}

/// One that the user has accepted stays as it is.
#[tokio::test(start_paused = true)]
async fn an_agent_hears_which_checks_to_put_back() {
    let seen = vec![
        weak("w1", "The test it_pays is gone."),
        weak("w2", "The test it_refunds is gone."),
        settings_of_checks("w3", 0),
    ];

    let job = undoes(Some(seen), &["w1", "w3", "w1"]).await;

    let expected = json!([
        {
            "file": "tests/pay.rs",
            "line": 3,
            "what": "The test it_pays is gone.",
            "was": "fn it_pays()",
            "now": "",
        },
        {
            "file": "ci.yml",
            "old_file": "old.yml",
            "what": "It runs less. It has another name.",
        },
    ]);
    assert_eq!(job.data["undo"], expected);
    assert_eq!(job.data["base"], "abc");
    assert!(!lacks_some(&job));
    assert!(job.instructions.contains("Put each check in `undo` back"));
    assert!(!job.instructions.contains("Put every check back"));
}

/// The agent has these lines in its folder too, and could write the mark into it.
#[tokio::test(start_paused = true)]
async fn a_check_to_put_back_is_told_as_it_is() {
    let words = format!("The test with {} is gone.", samples::token());

    let job = undoes(Some(vec![weak("w1", &words)]), &["w1"]).await;

    assert_eq!(job.data["undo"][0]["what"], json!(words));
}

#[tokio::test(start_paused = true)]
async fn where_not_all_checks_are_known_the_agent_compares_all() {
    let known = || weak("w1", "The test it_pays is gone.");
    let names: Vec<String> = (0..101).map(|number| format!("w{number}")).collect();
    let many = names.iter().map(|name| weak(name, "It is gone.")).collect();
    let many_ids: Vec<&str> = names.iter().map(String::as_str).collect();
    for (seen, ids, has_some) in [
        (None, &["w1"][..], false),
        (Some(vec![known()]), &["w1", "w2"], true),
        (Some(vec![settings_of_checks("w1", 2)]), &["w1"], true),
        (Some(many), &many_ids, true),
    ] {
        let job = undoes(seen, ids).await;
        assert_eq!(job.data.get("undo").is_some(), has_some);
        assert!(lacks_some(&job));
        assert!(job.instructions.contains("Put every check back"));
    }
}

pub(super) fn failed_check() -> (SavedWork, StepRecord) {
    let check = Open::Check {
        name: "build".into(),
        run: Some(1),
        job: Some(1),
    };
    let new = new_work(1);
    let id = WorkId(Uuid::from_u128(1));
    let mut work = Work::new(id, new.story, new.repo, new.branch, fixtures::at(1));
    work.base = Some(Sha("abc".into()));
    work.pushed = Some(Sha("def".into()));
    let record = StepRecord {
        id: Uuid::from_u128(2),
        step: Step::Fix,
        attempt: 1,
        before: Before {
            conversation: Some(Conversation {
                id: Uuid::from_u128(3),
                is_started: true,
            }),
            told: vec![check],
            ..Before::default()
        },
        began: fixtures::at(1),
        is_left: false,
        is_stopped: false,
        is_counted: false,
        is_gone: false,
        is_lost: false,
        why: None,
    };
    let beside = new.beside;
    (SavedWork { work, beside }, record)
}

/// Nobody can tell where a key without its last line ends.
#[tokio::test(start_paused = true)]
async fn whoever_builds_hears_that_the_plan_lacks_words() {
    let begin = samples::key_edge("BEGIN");
    let mut plans = Turn::plans();
    plans.answer.as_mut().expect("a plan")["steps"] =
        json!([format!("Refuse a file without {begin}"), "Refund yen"]);
    let (stage, id) = office(plan(), [plans, Turn::builds("+form")]).await;
    until_pushed(&stage, id).await;

    let job = &jobs(&stage)[1];

    let plan = job.data["plan"].as_str().expect("a plan");
    assert!(plan.contains("without (hidden)") && !plan.contains("Refund yen"));
    assert_eq!(job.data["left_out"], json!([HIDDEN_BESIDE]));
}

/// An agent would never write it into a file then.
#[tokio::test(start_paused = true)]
async fn a_mark_that_somebody_wrote_stands_for_no_secret() {
    let guide = Guide {
        files: vec![(
            "AGENTS.md".into(),
            "Write `(hidden)` for a blank field.".into(),
        )],
        left_out: Vec::new(),
    };
    let plan = Plan {
        guide,
        message: Some("PAY-1 Show (hidden) in the form".into()),
        ..plan()
    };
    let team = Team::new([Turn::plans(), Turn::builds("+form")]);
    team.change_story(|story| story.title = "Show (hidden) in the form".into());
    let stage = Stage::with_team(plan, settings(), Some(team));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    until_pushed(&stage, id).await;

    for job in jobs(&stage) {
        assert!(!job.instructions.contains(HIDDEN_WORDS));
    }
}

/// The user has been asked before, and an agent can need it.
#[tokio::test(start_paused = true)]
async fn what_the_user_wrote_reaches_the_agent_as_it_is() {
    let words = format!("Try it with {}", samples::token());
    let cannot = json!({ "steps": [], "tests": [], "risks": [], "cannot": "Which cards?" });
    let turns = [Turn::answers(cannot), Turn::plans(), Turn::builds("+form")];
    let stage = Stage::with_team(plan(), settings(), Some(Team::new(turns)));
    stage.start().await;
    let mut new = new_work(1);
    new.beside.words = OwnWords::of(&words).expect("not too long");
    let id = stage.works.add(new).await.expect("add");
    stage.until_held(id).await;
    stage.wish(id, Wish::SendBack(words.clone())).await;
    until_pushed(&stage, id).await;

    let jobs = jobs(&stage);
    assert_eq!(jobs[0].data["first_orders"], json!(words));
    assert_eq!(jobs[1].data["orders"], json!([words]));
    assert!(!jobs[1].instructions.contains(HIDDEN_WORDS));
}

/// Another try reads the story again.
#[tokio::test(start_paused = true)]
async fn an_agent_does_not_start_with_a_title_that_is_forbidden_meanwhile() {
    let title = "Rotate the keys";
    for forbids in [false, true] {
        let team = Team::new([Turn::plans(), Turn::builds("+form")]);
        team.change_story(|story| {
            story.links = vec![Linked {
                relation: "blocks".into(),
                key: StoryKey("OPS-7".into()),
                title: title.into(),
                status: "Done".into(),
            }];
        });
        team.forbids_titles.store(forbids, Ordering::Relaxed);
        let stage = Stage::with_team(plan(), settings(), Some(team.clone()));
        stage.start().await;
        let id = stage.works.add(new_work(1)).await.expect("add");

        stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;

        let jobs = [team.check_jobs(), team.jobs()].concat();
        assert_eq!(jobs.len(), 3);
        for job in jobs {
            let text = job.data.to_string();
            assert!(text.contains("OPS-7"), "{text}");
            assert_eq!(text.contains(title), !forbids, "{text}");
            assert_eq!(job.beside.len(), usize::from(!forbids));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_lost_follow_up_asks_before_starting_another_conversation() {
    let lost = Turn {
        is_lost: true,
        has_no_start: true,
        ..Turn::ends(StepEnd::Failed {
            why: "The conversation is gone".into(),
            again: true,
        })
    };
    let turns = [Turn::plans(), Turn::builds(""), lost, Turn::builds("+form")];
    let (stage, id) = office(plan(), turns).await;
    assert!(matches!(
        stage.until_held(id).await,
        Hold::Needs(Need::StepFailed {
            step: Step::Build,
            ..
        })
    ));
    let before = jobs(&stage);
    assert_eq!(before.len(), 3);
    assert_eq!(before[1].conversation.id, before[2].conversation.id);

    stage.wish(id, Wish::Go).await;
    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;
    let after = jobs(&stage);
    assert!(!after[3].conversation.is_started);
    assert_ne!(after[3].conversation.id, before[2].conversation.id);
    assert!(
        !after[3]
            .instructions
            .contains("Your last attempt changed no files")
    );
}
