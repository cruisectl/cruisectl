//! What somebody sees who opens a work.

use super::folders::readied;
use super::*;
use crate::engine::works::drive::Outcome;
use crate::engine::works::entries::with_secrets;
use crate::engine::works::page::how_ended;

const TESTS_BLOCKED: &str = "It wanted to reach example.com";

async fn office(plan: Plan, turns: impl IntoIterator<Item = Turn>) -> (Stage, WorkId) {
    let stage = Stage::with_team(plan, settings(), Some(Team::new(turns)));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    (stage, id)
}

fn plan() -> Plan {
    Plan {
        message: Some("PAY-1 Pay by card".into()),
        ..Plan::default()
    }
}

async fn page(stage: &Stage, id: WorkId) -> WorkPage {
    stage.works.page(id).await.expect("a page")
}

fn red() -> Plan {
    Plan {
        tests_want: Some("+repair".into()),
        ..plan()
    }
}

fn four_turns() -> [Turn; 4] {
    [
        Turn::plans(),
        Turn::builds("+a"),
        Turn::builds("+b"),
        Turn::builds("+c"),
    ]
}

/// The steps with how they ended.
fn steps(page: &WorkPage) -> Vec<(Step, String)> {
    let how = |step: &PastStep| match step.end.as_ref().map(|end| &end.how) {
        None => "open".into(),
        Some(HowEnded::Done) => "done".into(),
        Some(HowEnded::Found(text) | HowEnded::Failed(text)) => text.clone(),
        Some(HowEnded::Unknown) => "unknown".into(),
    };
    page.steps
        .iter()
        .map(|step| (step.step, how(step)))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_work_shows_its_steps_its_plan_and_its_story() {
    let (stage, id) = office(plan(), [Turn::plans(), Turn::builds("+form")]).await;
    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;

    let page = page(&stage, id).await;

    assert_eq!(page.title.as_deref(), Some("Pay by card"));
    assert_eq!(page.story_changed, None);
    assert_eq!(page.unread, Vec::<String>::new());
    // A push is looked for first, which is no step for the user.
    let seen = steps(&page);
    let done = |step| (step, "done".to_owned());
    assert_eq!(
        seen[..9],
        [
            Step::Folder,
            Step::Prepare,
            Step::Readiness,
            Step::Plan,
            Step::Build,
            Step::Test,
            Step::Commit,
            Step::Inspect,
            Step::Push
        ]
        .map(done)
    );
    assert_eq!(seen[9], done(Step::Open));
    // It can't be done yet, and the question to the user says so.
    assert_eq!(seen[10].0, Step::AskCopilot);
    assert_eq!(seen.len(), 11);
    let plan = page.plan.expect("a plan");
    assert!(plan.text.starts_with("Steps\n1. Add a form\n2. Send it"));
    assert!(!plan.is_old);
    let tests = page.tests.expect("tests");
    assert_eq!(tests.command.as_deref(), Some("just test"));
    assert_eq!(tests.how, TestsEnd::Passed);
}

#[tokio::test(start_paused = true)]
async fn a_work_shows_what_the_user_told_its_agent() {
    let stage = Stage::new(Plan::default(), settings());
    stage.start().await;
    let mut new = new_work(1);
    new.beside.words = Some(crate::domain::samples::own_words());
    let id = stage.works.add(new).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;

    let words = page(&stage, id).await.words;

    assert_eq!(words.as_deref(), Some("Only Visa for now.\nNo new form."));
}

/// Without that, it would look as if they had told it nothing.
#[tokio::test(start_paused = true)]
async fn a_work_says_that_the_words_for_its_agent_are_lost() {
    let stage = Stage::new(Plan::default(), settings());
    stage.start().await;
    let mut new = new_work(1);
    new.beside.are_words_lost = true;
    let id = stage.works.add(new).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;

    let page = page(&stage, id).await;

    assert_eq!(page.words, None);
    let why = "What you told the agent when you handed the story over can't be read any more, so \
         no agent gets it.";
    assert_eq!(page.unread, [why]);
}

/// Somebody else could have written into the database.
#[tokio::test(start_paused = true)]
async fn what_a_work_shows_of_the_words_can_not_control_the_terminal() {
    let stage = Stage::new(Plan::default(), settings());
    stage.start().await;
    let mut new = new_work(1);
    let words = serde_json::json!("Only \u{1b}[31m\u{202e}Visa\nNo form");
    new.beside.words = Some(serde_json::from_value(words).expect("words"));
    let id = stage.works.add(new).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;

    let words = page(&stage, id).await.words;

    assert_eq!(words.as_deref(), Some("Only [31mVisa\nNo form"));
}

/// Nobody is asked about it, so it is shown nowhere else.
#[tokio::test(start_paused = true)]
async fn a_word_about_the_description_is_on_the_page() {
    let plan = Plan {
        has_busy_colleague: true,
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    stage.until_phase(ids[0], Phase::Clean).await;

    let page = page(&stage, ids[0]).await;

    let mut steps = page.steps.iter();
    let describe = steps.find(|step| step.step == Step::Describe);
    let how = &describe
        .and_then(|step| step.end.as_ref())
        .expect("an end")
        .how;
    let HowEnded::Found(words) = how else {
        panic!("it looks as if nothing had been");
    };
    assert!(words.contains("that change would be gone"), "{words}");
}

/// The question itself has no room for it, and without it nobody knows what to allow.
#[tokio::test(start_paused = true)]
async fn red_tests_show_what_was_blocked_and_how_they_ended() {
    let (stage, id) = office(red(), four_turns()).await;
    assert_eq!(stage.until_held(id).await, Hold::Needs(Need::TestsRed));

    let page = page(&stage, id).await;

    let tests = page.tests.as_ref().expect("tests");
    assert_eq!(tests.how, TestsEnd::Code(101));
    assert_eq!(tests.blocked, [TESTS_BLOCKED]);
    assert!(!tests.output.is_empty());
    let red = steps(&page)
        .into_iter()
        .filter(|(step, _)| *step == Step::Test);
    let red: Vec<_> = red.map(|(_, how)| how).collect();
    assert_eq!(red, ["the tests failed"; 3]);
}

fn setup(code: i32) -> TestRun {
    TestRun {
        command: "npm ci".into(),
        is_setup: true,
        end: TestEnd {
            how: TestStop::Ended,
            code: Some(code),
            output: "no such package".into(),
            tests: Vec::new(),
            is_whole: true,
            is_memory_open: false,
            blocked: vec!["It wanted to reach packages.example.com".into()],
        },
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_setup_is_a_question_with_its_output_and_no_agent_starts() {
    let lost = "All changes in total.rs are gone.";
    let failed = Readied {
        lost: Some(lost.into()),
        notes: vec!["Not copied: .env.".into()],
        ..readied(Cut::Done(Prepared::Failed {
            run: setup(1),
            left: Some("The setup changed a.rs".into()),
        }))
    };
    let plan = Plan {
        setup: Some(Ok(failed)),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;

    let hold = stage.until_held(ids[0]).await;

    let step = Step::Prepare;
    let why = format!(
        "your setup failed with exit code 1. The setup changed a.rs. {lost} Not copied: .env"
    );
    assert_eq!(hold, Hold::Needs(Need::StepFailed { step, why }));
    assert_eq!(stage.world.truth().setups, 1);
    assert_eq!(stage.world.truth().told_of_lost, 1);
    let page = page(&stage, ids[0]).await;
    let seen: Vec<Step> = page.steps.iter().map(|step| step.step).collect();
    assert_eq!(seen, [Step::Folder, Step::Prepare]);
    let run = page.setup.expect("the setup");
    assert_eq!(run.command.as_deref(), Some("npm ci"));
    assert_eq!(run.how, TestsEnd::Code(1));
    assert_eq!(run.output, "no such package");
    assert_eq!(run.blocked, setup(1).end.blocked);
    assert_eq!(page.tests, None);

    // Its next run counts, whatever this one was.
    stage.world.truth().plan.setup = Some(Ok(readied(Cut::Done(Prepared::Now(setup(0))))));
    stage.wish(ids[0], Wish::Go).await;
    stage.until_phase(ids[0], Phase::Clean).await;
    assert_eq!(stage.world.truth().setups, 2);
    assert_eq!(stage.world.truth().told_of_lost, 1);
    let page = self::page(&stage, ids[0]).await;
    assert_eq!(page.setup.expect("the setup").how, TestsEnd::Passed);
    assert_eq!(
        page.tests.expect("tests").command.as_deref(),
        Some("just test")
    );
}

/// Nobody is asked, but it stays with the work.
#[tokio::test(start_paused = true)]
async fn what_the_user_should_know_after_a_setup_is_in_the_list_of_steps() {
    let prepared = Readied {
        lost: Some("All changes in total.rs are gone.".into()),
        notes: vec!["Not copied: .env.".into()],
        ..readied(Cut::Done(Prepared::Already))
    };
    let plan = Plan {
        setup: Some(Ok(prepared)),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;

    stage.until_phase(ids[0], Phase::Clean).await;

    let page = page(&stage, ids[0]).await;
    let step = page.steps.iter().find(|step| step.step == Step::Prepare);
    let end = step.and_then(|step| step.end.as_ref()).expect("its end");
    let HowEnded::Found(said) = &end.how else {
        panic!("it says nothing");
    };
    assert_eq!(said, "All changes in total.rs are gone. Not copied: .env.");
    assert_eq!(stage.world.truth().told_of_lost, 1);
}

/// Until then, nobody may have read it.
#[tokio::test(start_paused = true)]
async fn lost_changes_are_said_until_the_user_is_asked() {
    for (again, told) in [(true, 0), (false, 1)] {
        let failure = Failure {
            why: "The disk is full".into(),
            again,
        };
        let plan = Plan {
            setup: Some(Ok(Readied {
                how: Err(failure),
                lost: Some("All changes in total.rs are gone.".into()),
                notes: Vec::new(),
                new_secrets: Vec::new(),
            })),
            ..Plan::default()
        };
        let (stage, ids) = Stage::with(plan, settings(), 1).await;
        let hold = stage.until_held(ids[0]).await;
        let Hold::Needs(Need::StepFailed { why, .. }) = hold else {
            panic!("{hold:?}");
        };
        assert_eq!(why, "The disk is full. All changes in total.rs are gone");
        assert_eq!(stage.world.truth().told_of_lost, told);
    }
}

/// The question can stand there for long, and nobody is asked the same twice.
#[tokio::test(start_paused = true)]
async fn whoever_goes_on_after_the_question_about_a_secret_has_said_yes() {
    let why = "This may hold secrets by now, so nothing was copied: plain.log";
    let asks = Readied {
        how: Err(Failure {
            why: why.into(),
            again: false,
        }),
        new_secrets: vec!["plain.log".into()],
        ..readied(Cut::Done(Prepared::Nothing))
    };
    let plan = Plan {
        setup: Some(Ok(asks)),
        ..Plan::default()
    };
    let mut stage = Stage::with_team(plan, settings(), None);
    stage.start().await;
    let mut new = new_work(1);
    new.beside.known_secrets = vec![".env.test".into()];
    let id = stage.works.add(new).await.expect("add");

    let hold = stage.until_held(id).await;

    let (step, why) = (Step::Prepare, why.into());
    assert_eq!(hold, Hold::Needs(Need::StepFailed { step, why }));
    assert_eq!(stage.world.truth().known_secrets, [".env.test"]);
    stage.kill();
    stage.restart().await;
    stage.world.truth().plan.setup = Some(Ok(readied(Cut::Done(Prepared::Already))));
    stage.wish(id, Wish::Go).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(stage.world.truth().setups, 2);
    let known = [".env.test", "plain.log"];
    assert_eq!(stage.world.truth().known_secrets, known);
}

/// Such as after a takeover that came first.
#[test]
fn a_secret_that_nobody_was_asked_about_stays_unknown() {
    let outcome = |new_secrets: &[&str]| Outcome {
        new_secrets: new_secrets.iter().map(ToString::to_string).collect(),
        ..Event::User(Wish::Pause).into()
    };
    let known = |hold: Hold| {
        let work = Work {
            hold: Some(hold),
            ..Work::new(
                WorkId(Uuid::nil()),
                fixtures::key("PAY-1"),
                "r".into(),
                "b".into(),
                fixtures::at(1),
            )
        };
        let beside = Beside::default();
        let beside = with_secrets(beside, Some(&outcome(&["a.log", "b.log"])), &work);
        let beside = with_secrets(beside, Some(&outcome(&["b.log"])), &work);
        beside.known_secrets
    };
    let asks = Need::StepFailed {
        step: Step::Prepare,
        why: "why".into(),
    };
    assert_eq!(known(Hold::TakenOver), Vec::<String>::new());
    assert_eq!(known(Hold::Paused), Vec::<String>::new());
    assert_eq!(known(Hold::Needs(asks)), ["a.log", "b.log"]);
}

/// It says itself whether another try may help.
#[tokio::test(start_paused = true)]
async fn a_full_disk_before_the_setup_is_tried_again() {
    let why = "The disk is nearly full, so the setup was stopped";
    for (again, setups) in [(true, 3), (false, 1)] {
        let failure = Failure {
            why: why.into(),
            again,
        };
        let plan = Plan {
            setup: Some(Err(failure)),
            ..Plan::default()
        };
        let (stage, ids) = Stage::with(plan, settings(), 1).await;
        stage.until_held(ids[0]).await;
        assert_eq!(stage.world.truth().setups, setups);
        assert_eq!(page(&stage, ids[0]).await.setup, None);
    }
}

#[tokio::test(start_paused = true)]
async fn a_setup_that_took_too_long_names_its_setting() {
    let mut run = setup(1);
    run.end.how = TestStop::TimeUp;
    run.end.code = None;
    let plan = Plan {
        setup: Some(Ok(readied(Cut::Done(Prepared::Failed { run, left: None })))),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;

    let hold = stage.until_held(ids[0]).await;

    let why = "your setup took too long. If it needs more time, raise \"setup_minutes\" in your \
         settings";
    let (step, why) = (Step::Prepare, why.into());
    assert_eq!(hold, Hold::Needs(Need::StepFailed { step, why }));
}

/// The code can be fine, and an agent that looks for a mistake in it costs money.
#[tokio::test(start_paused = true)]
async fn tests_without_enough_memory_are_a_question_and_start_no_agent() {
    let full = OutOfMemory::Own {
        most_mb: 16 * 1024,
        can_grow: true,
    };
    let plan = Plan {
        tests_out_of_memory: Some(full),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    let id = ids[0];

    let hold = stage.until_held(id).await;

    let Hold::Needs(Need::StepFailed { step, why }) = hold else {
        panic!("another question: {hold:?}");
    };
    assert_eq!(step, Step::Test);
    assert_eq!(
        why,
        "the memory ran out during your tests, so nobody knows whether the code is fine. They may \
         take 16 GB of memory. If your computer has more to give, raise \"memory_gb\" for this \
         repo in your settings. If the code itself takes too much, tell the agent"
    );
    let work = stage.work(id);
    assert_eq!((work.counts.red, work.round), (0, 0));
    let first = page(&stage, id).await;
    assert_eq!(first.tests.expect("tests").how, TestsEnd::OutOfMemory(full));

    // The same step runs again, and the work goes on as if nothing had been.
    stage.world.truth().plan.tests_out_of_memory = None;
    stage.wish(id, Wish::Go).await;
    stage.until_phase(id, Phase::Clean).await;
    let after = page(&stage, id).await;
    assert_eq!(after.tests.as_ref().expect("tests").how, TestsEnd::Passed);
    let ran = |wanted| {
        steps(&after)
            .iter()
            .filter(|(step, _)| *step == wanted)
            .count()
    };
    assert_eq!((ran(Step::Test), ran(Step::Fix)), (2, 0));
}

#[tokio::test(start_paused = true)]
async fn an_agent_without_enough_memory_goes_on_and_the_user_can_see_it() {
    let plan = Plan {
        agents_out_of_memory: Some(OutOfMemory::Shared),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;

    stage.until_phase(ids[0], Phase::Clean).await;

    let run = stage.saved(ids[0]).beside.last_run.expect("a run");
    assert_eq!(run.out_of_memory, Some(OutOfMemory::Shared));
}

#[tokio::test(start_paused = true)]
async fn a_setup_without_enough_memory_names_the_setting() {
    let mut run = setup(1);
    run.end.how = TestStop::OutOfMemory(OutOfMemory::Own {
        most_mb: 2048,
        can_grow: true,
    });
    run.end.code = None;
    let plan = Plan {
        setup: Some(Ok(readied(Cut::Done(Prepared::Failed { run, left: None })))),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;

    let hold = stage.until_held(ids[0]).await;

    let Hold::Needs(Need::StepFailed { step, why }) = hold else {
        panic!("another question: {hold:?}");
    };
    assert_eq!(step, Step::Prepare);
    assert!(
        why.starts_with("the memory ran out during your setup"),
        "{why}"
    );
    assert!(
        why.contains("It may take 2 GB") && why.contains("\"memory_gb\""),
        "{why}"
    );
}

#[tokio::test(start_paused = true)]
async fn tests_that_took_too_long_say_so() {
    let (stage, id) = office(red(), four_turns()).await;
    stage.until_held(id).await;
    stage.damage(r#"UPDATE proofs SET json = replace(json, '_time_up":false', '_time_up":true')"#);

    let page = page(&stage, id).await;

    assert_eq!(page.tests.expect("tests").how, TestsEnd::TimeUp);
}

#[tokio::test(start_paused = true)]
async fn a_step_that_runs_has_no_end_yet() {
    let (stage, id) = office(plan(), [Turn::plans()]).await;
    stage.until_step(id, Step::Plan).await;

    let page = page(&stage, id).await;

    let seen = steps(&page);
    assert_eq!(seen.last(), Some(&(Step::Plan, "open".into())));
    assert_eq!((page.plan.is_none(), page.tests.is_none()), (true, true));
}

#[tokio::test(start_paused = true)]
async fn a_plan_from_before_the_last_change_of_the_story_is_old() {
    let (stage, id) = office(plan(), [Turn::plans(), Turn::builds("+form")]).await;
    stage.until_step(id, Step::Build).await;
    let team = stage.team.as_ref().expect("a team");
    team.change_story(|story| story.title = "Pay by bill".into());
    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;

    let page = page(&stage, id).await;

    assert!(page.story_changed.is_some());
    assert!(page.plan.expect("a plan").is_old);
}

/// Otherwise it would look as if there had been nothing.
#[tokio::test(start_paused = true)]
async fn what_cannot_be_read_is_named() {
    let (stage, id) = office(red(), four_turns()).await;
    stage.until_held(id).await;
    stage.damage("UPDATE proofs SET json = '{\"id\":\"tests\",\"version\":9,\"json\":{}}'");
    stage.damage(
        "INSERT INTO work_steps (work, step, part, json)
         SELECT work, '00000001-0000-4000-8000-000000000000', part, '?'
         FROM work_steps WHERE seq = 1",
    );

    let page = page(&stage, id).await;

    assert!(page.tests.is_none());
    assert_eq!(
        page.unread,
        [
            "Could not read 1 entry about a step, so it was skipped.",
            "What the last run of the tests said can't be read any more.",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn nobody_opens_a_work_that_is_gone() {
    let (stage, _) = office(plan(), []).await;

    let gone = stage.works.page(WorkId(Uuid::nil())).await;

    assert_eq!(gone, Err("This work isn't there any more.".into()));
}

/// A name from outside could move the cursor or hide what it says.
#[tokio::test(start_paused = true)]
async fn the_texts_of_a_page_are_safe_to_show() {
    let plan = Plan {
        blocked: Some("evil\u{1b}[2J.com".into()),
        ..red()
    };
    let (stage, id) = office(plan, four_turns()).await;
    stage.until_held(id).await;
    stage.damage(
        r"INSERT INTO work_steps (work, step, part, json)
          SELECT work, '00000001-0000-4000-8000-000000000000', part,
              json_set(replace(json, 'Add a form', 'Add\u001b[2J'),
                  '$.step', '00000001-0000-4000-8000-000000000000')
          FROM work_steps WHERE json LIKE '%Add a form%'",
    );

    let page = page(&stage, id).await;

    let plan = &page.plan.as_ref().expect("a plan").text;
    assert!(plan.contains("[2J"), "{plan}");
    let json = serde_json::to_string(&page).expect("json");
    assert!(!json.contains("\\u001b"), "{json}");
}

/// A work that fails again and again must not become too large to show.
#[tokio::test(start_paused = true)]
async fn only_the_newest_steps_of_a_long_work_are_shown() {
    let (stage, id) = office(red(), four_turns()).await;
    stage.until_held(id).await;
    stage.damage(
        "WITH RECURSIVE many(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM many WHERE n < 300)
         INSERT INTO work_steps (work, step, part, json)
         SELECT work, printf('%08d-0000-4000-8000-000000000000', n), part,
             json_set(json, '$.step', printf('%08d-0000-4000-8000-000000000000', n))
         FROM work_steps, many WHERE seq = 1",
    );
    let all = {
        let store = stage.store.lock().expect("the store");
        let lines = store.work_steps(id).expect("load").items;
        let began = |line: &&StepLine| matches!(line.part, StepPart::Began(_));
        lines.iter().filter(began).count()
    };

    let page = page(&stage, id).await;

    assert_eq!(page.steps.len(), 100);
    assert_eq!(page.earlier, all - 100);
}

#[tokio::test(start_paused = true)]
async fn a_page_names_the_work_folder() {
    let (stage, id) = office(red(), four_turns()).await;
    stage.until_held(id).await;
    let seen = page(&stage, id).await;
    assert_eq!(
        (seen.folder.as_deref(), seen.is_folder_unread),
        (Some("work/feat/pay-1"), false)
    );
    assert_eq!(seen.unread, Vec::<String>::new());
}

/// It must neither look as if there was none, nor hold up the rest of the page.
#[tokio::test(start_paused = true)]
async fn a_folder_that_nobody_can_look_for_is_not_called_gone() {
    for (time, why) in [
        (Duration::ZERO, "Nobody could look for its work folder: "),
        (Duration::from_secs(9 * 60), "the disk takes too long."),
    ] {
        let plan = Plan {
            hides_folder_for: Some(time),
            ..red()
        };
        let (stage, id) = office(plan, four_turns()).await;
        stage.until_held(id).await;
        let seen = page(&stage, id).await;
        assert_eq!((seen.folder, seen.is_folder_unread), (None, true));
        assert!(seen.unread[0].contains(why), "{:?}", seen.unread);
        assert!(seen.tests.is_some());
    }
}

#[test]
fn what_a_step_said_is_only_cut_if_it_is_too_long() {
    let ends: [fn(String) -> StepResult; 5] = [
        |why| StepResult::Said(StepEnd::Failed { why, again: false }),
        |words| StepResult::Seen(Yield::Noted(words)),
        |why| StepResult::Seen(Yield::NotJudged(why)),
        |why| StepResult::Seen(Yield::NothingToTidy(why)),
        |why| StepResult::Seen(Yield::NoTidyUp(why)),
    ];
    for (at, end) in ends.into_iter().enumerate() {
        let shown = |count| match how_ended(end("ä".repeat(count))) {
            HowEnded::Failed(text) | HowEnded::Found(text) => text,
            _ => panic!("{at} says nothing"),
        };
        let whole = "ä".repeat(4_000);
        assert!(shown(4_000).ends_with(&whole), "{at}");
        assert!(shown(4_001).ends_with(&format!("{whole}…")), "{at}");
    }
}

/// An agent can write as much as it likes.
#[tokio::test(start_paused = true)]
async fn of_a_long_plan_the_start_is_shown() {
    let (stage, id) = office(plan(), [Turn::plans(), Turn::builds("+form")]).await;
    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;
    stage.damage(
        "INSERT INTO work_steps (work, step, part, json)
         SELECT work, '00000001-0000-4000-8000-000000000000', part,
             json_set(replace(json, 'Add a form', 'Add ' || printf('%.*c', 99000, 'x')),
                 '$.step', '00000001-0000-4000-8000-000000000000')
         FROM work_steps WHERE json LIKE '%Add a form%'",
    );
    let text = page(&stage, id).await.plan.expect("a plan").text;
    assert!(text.starts_with("Steps\n1. Add xxx"), "{}", &text[..40]);
    assert_eq!(text.chars().count(), 64 * 1024 + 1);
    assert!(text.ends_with('…'));
}

/// What went wrong is at the end.
#[tokio::test(start_paused = true)]
async fn of_a_long_output_the_end_is_shown() {
    let (stage, id) = office(red(), four_turns()).await;
    stage.until_held(id).await;
    stage.damage(
        "UPDATE proofs SET json =
         replace(json, 'the form is missing', printf('%.*c', 99000, 'x') || 'the end')",
    );
    let output = page(&stage, id).await.tests.expect("tests").output;
    assert!(output.ends_with("xthe end"), "{} bytes", output.len());
    assert_eq!(output.len(), 64 * 1024);
}

/// "Done" would sound as if the story was fine.
#[test]
fn a_check_of_the_story_says_how_it_ended() {
    let judged = |readiness: Readiness| Yield::Judged(readiness.into());
    let why = || "Nobody says who pays.".into();
    let found = |text: &str| HowEnded::Found(text.into());
    for (what, expected) in [
        (judged(Readiness::Ready), HowEnded::Done),
        (
            judged(Readiness::Unclear(why())),
            found("the story isn't clear enough"),
        ),
        (
            judged(Readiness::TooBig(why())),
            found("the story is too big"),
        ),
        (judged(Readiness::Unknown), HowEnded::Unknown),
        (
            Yield::NotJudged("no \u{1b}answer".into()),
            HowEnded::Failed("no answer".into()),
        ),
        (
            Yield::NothingToTidy("Each file\u{1b} is short".into()),
            found("nothing is worth a change: Each file is short"),
        ),
        (
            Yield::TooMuchTidied,
            found("the change is too large for tidying up"),
        ),
        (
            Yield::NoTidyUp("a test\u{1b} is changed: a.rs".into()),
            found("a test is changed: a.rs"),
        ),
        (
            Yield::Outdated,
            found("the story has changed since its check"),
        ),
    ] {
        let how = how_ended(StepResult::Said(StepEnd::Done(what.clone())));
        assert!(how == expected, "{what:?}");
    }
}
