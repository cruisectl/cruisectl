//! What agents notice outside of their story, and what is kept of it.

use serde_json::{Value, json};

use super::folders::{COPY, LOGO};
use super::review_tests::{finds_nothing, finds_one, jobs, plan, says};
use super::*;
use crate::domain::BoardId;
use crate::domain::noticed::{NoticedFile, Origin};
use crate::domain::{FilePlace, JiraAccount};
use crate::secrets::Secret;

const PAY: &str = "src/pay.rs";
const WHAT: &str = "The refund rounds to whole francs";
const WHY: &str = "Customers get too little back.";
const TOKEN: &str = "hunter22hunter22";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn one(file: &str, what: &str) -> Value {
    json!({ "file": file, "line": 1, "what": what, "why": WHY })
}

impl Turn {
    /// The same, and it has noticed this.
    fn noticing(mut self, noticed: Value) -> Self {
        self.answer.as_mut().expect("an answer")["noticed"] = noticed;
        self
    }
}

fn builds() -> Turn {
    Turn::builds("+form")
}

async fn begin(plan: Plan, team: Arc<Team>) -> (Stage, WorkId) {
    let stage = Stage::with_team(plan, settings(), Some(team));
    stage.start().await;
    let mut new = new_work(1);
    new.beside.account = Some(JiraAccount {
        site: "Example.Atlassian.net".into(),
        email: "alex@example.com".into(),
        board: BoardId::Jira(7),
    });
    let id = stage.works.add(new).await.expect("add");
    (stage, id)
}

async fn office(turns: impl IntoIterator<Item = Turn>) -> (Stage, WorkId) {
    begin(plan(), Team::new(turns)).await
}

async fn until_opened(stage: &Stage, id: WorkId) {
    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;
}

/// The steps of agents, in their order.
fn steps(stage: &Stage, id: WorkId) -> Vec<(Step, Uuid)> {
    let steps = stage.steps(id).into_iter();
    let steps = steps.filter_map(|line| match line.part {
        StepPart::Began(record) if record.step.needs_agent() => Some((record.step, record.id)),
        _ => None,
    });
    steps.collect()
}

/// When a step began and when it ended.
fn times(stage: &Stage, id: WorkId, step: Uuid) -> (Timestamp, Timestamp) {
    let mut lines = stage.steps(id).into_iter().filter(|line| line.step == step);
    let began = lines.find_map(|line| match line.part {
        StepPart::Began(record) => Some(record.began),
        StepPart::Ended { .. } => None,
    });
    let ended = lines.find_map(|line| match line.part {
        StepPart::Ended { at, .. } => Some(at),
        StepPart::Began(_) => None,
    });
    (began.expect("a start"), ended.expect("an end"))
}

fn whats(noticed: &[Noticed]) -> Vec<&str> {
    noticed.iter().map(|one| one.what.as_str()).collect()
}

fn there(line: Option<u32>) -> NoticedFile {
    let path = PAY.into();
    NoticedFile::There(FilePlace { path, line })
}

#[tokio::test(start_paused = true)]
async fn each_agent_is_asked_what_it_has_noticed() {
    let turns = [
        Turn::plans(),
        builds(),
        finds_one(),
        Turn::fixes("+yen"),
        says("gone"),
    ];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;

    let jobs = jobs(&stage);
    assert_eq!(jobs.len(), 5);
    for job in &jobs {
        let words = &job.instructions;
        for rule in [
            "`noticed`: what you have seen outside of this story",
            "at most 5, the most important one first",
            "by its path from the root of the repo",
            "Never name a folder",
        ] {
            assert_eq!(words.matches(rule).count(), 1, "{rule}:\n{words}");
        }
        let shape = job.shape.as_ref().expect("a shape");
        assert!(shape["properties"].get("noticed").is_some(), "{shape}");
    }
    let team = stage.team.as_ref().expect("a team");
    let checks = team.check_jobs();
    let shape = checks[0].shape.as_ref().expect("a shape");
    assert!(shape["properties"].get("noticed").is_none());
}

#[tokio::test(start_paused = true)]
async fn what_each_agent_noticed_is_saved_with_where_it_comes_from() {
    let turns = [
        Turn::plans().noticing(json!([one(PAY, "A plan"), one("src/none.rs", "No file")])),
        builds().noticing(json!([one(PAY, "A build")])),
        finds_one().noticing(json!([one(PAY, "A review")])),
        Turn::fixes("+yen").noticing(json!([one(PAY, "A fix")])),
        says("gone").noticing(json!([])),
    ];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;

    let (noticed, gaps) = stage.noticed();

    let expected = ["A plan", "No file", "A build", "A review", "A fix"];
    assert_eq!(whats(&noticed), expected);
    assert_eq!(gaps, []);
    let steps: Vec<(Step, Uuid)> = steps(&stage, id)
        .into_iter()
        .filter(|(step, _)| *step != Step::Readiness)
        .collect();
    let of = [0, 0, 1, 2, 3].map(|nth: usize| steps[nth].1);
    let from: Vec<Uuid> = noticed.iter().map(|one| one.from.step).collect();
    assert_eq!(from, of);
    assert_eq!(noticed[1].file, NoticedFile::NotThere);
    assert_eq!(noticed[1].nth, 1);
    for one in [&noticed[0], &noticed[2], &noticed[3], &noticed[4]] {
        assert_eq!((&one.file, one.nth), (&there(Some(1)), 0));
        assert_eq!(one.why.as_ref().expect("a reason").as_str(), WHY);
    }
    let Origin {
        site,
        repo,
        story,
        step: _,
        at,
    } = &noticed[0].from;
    assert_eq!(site.as_deref(), Some("example.atlassian.net"));
    let work = stage.work(id);
    assert_eq!((repo, story), (&work.repo, &work.story));
    // Its files are looked up before the step ends.
    let (began, ended) = times(&stage, id, noticed[0].from.step);
    assert!(began < *at && *at <= ended);
}

/// The files that a build adds are in no commit yet, and they are its own.
#[tokio::test(start_paused = true)]
async fn a_line_that_the_commit_does_not_have_is_left_out() {
    let far = [PAY, LOGO].map(|path| {
        let mut far = one(path, WHAT);
        far["line"] = json!(4000);
        far
    });
    let (stage, id) = office([Turn::plans().noticing(json!(far)), builds()]).await;
    until_opened(&stage, id).await;

    let (noticed, _) = stage.noticed();
    assert_eq!(noticed[0].file, there(None));
    // Nobody can count the lines of what is no text.
    let logo = FilePlace {
        path: LOGO.into(),
        line: Some(4000),
    };
    assert_eq!(noticed[1].file, NoticedFile::There(logo));
}

/// An agent sees the whole path of its folder.
#[tokio::test(start_paused = true)]
async fn the_folder_of_the_agent_is_taken_off_a_path() {
    let work = "feat/pay-1";
    let review = finds_nothing().noticing(json!([
        one(&format!("{COPY}{work}/{PAY}"), "A review"),
        // Another folder that only begins like it.
        one(&format!("{COPY}{work}-2/{PAY}"), "Another"),
    ]));
    let turns = [
        Turn::plans().noticing(json!([one(&format!("{work}/{PAY}"), "A plan")])),
        builds(),
        review,
    ];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;

    let (noticed, _) = stage.noticed();
    let files: Vec<_> = noticed.iter().map(|one| &one.file).collect();
    let there = there(Some(1));
    assert_eq!(files, [&there, &there, &NoticedFile::NotThere]);
}

#[tokio::test(start_paused = true)]
async fn a_file_that_nobody_can_look_up_is_marked() {
    let plan = Plan {
        has_no_commits: true,
        ..plan()
    };
    let turns = [Turn::plans().noticing(json!([one(PAY, WHAT)])), builds()];
    let (stage, id) = begin(plan, Team::new(turns)).await;
    stage.until_step(id, Step::Build).await;

    let (noticed, _) = stage.noticed();
    let path = PAY.into();
    let place = FilePlace {
        path,
        line: Some(1),
    };
    assert_eq!(noticed[0].file, NoticedFile::Unread(place));
}

/// A cut could leave a part of it that nobody recognizes.
#[tokio::test(start_paused = true)]
async fn no_login_gets_into_what_is_saved() {
    let long = format!("{} {TOKEN}", "é".repeat(190));
    let mut with_why = one(&format!("src/{TOKEN}.rs"), &format!("It logs {TOKEN}"));
    with_why["why"] = format!("Everybody can read {TOKEN}").into();
    let team = Team::new([
        Turn::plans().noticing(json!([with_why, one(PAY, &long)])),
        builds(),
    ]);
    team.hidden.add(vec![Secret::new(TOKEN)]);
    let plan = Plan {
        has_no_commits: true,
        ..plan()
    };
    let (stage, id) = begin(plan, team).await;
    stage.until_step(id, Step::Build).await;

    let (noticed, _) = stage.noticed();

    let saved = serde_json::to_string(&noticed).expect("JSON");
    assert!(!saved.contains(&TOKEN[..4]), "{saved}");
    assert_eq!(noticed[0].what.as_str(), "It logs ***");
    let why = noticed[0].why.as_ref().expect("a reason");
    assert_eq!(why.as_str(), "Everybody can read ***");
    let place = noticed[0].file.place().expect("a place");
    assert_eq!(place.path, "src/***.rs");
}

/// What is saved is cleaned, and the path is put in order. Both can put a login together.
#[tokio::test(start_paused = true)]
async fn a_login_that_only_cleaning_puts_together_is_not_saved() {
    let signs = [
        "\u{200b}", "\u{7}", "\u{ad}", "\u{202e}", "\u{200d}", "\u{feff}",
    ];
    let split = signs.map(|sign| (TOKEN, format!("hunter22{sign}hunter22")));
    let slashes = ["abcd//efghijkl", "abcd/./efghijkl"].map(|path| ("abcd/efghijkl", path.into()));
    // The number at the end of a path is taken off.
    let number = ("hunter:22", "hunter:22".to_owned());
    for (login, given) in split.into_iter().chain(slashes).chain([number]) {
        let mut all = one(&format!("src/{given}"), &format!("It logs {given}"));
        all["why"] = format!("Everybody can read {given}").into();
        let team = Team::new([Turn::plans().noticing(json!([all])), builds()]);
        team.hidden.add(vec![Secret::new(login)]);
        let plan = Plan {
            has_no_commits: true,
            ..plan()
        };
        let (stage, id) = begin(plan, team).await;
        stage.until_step(id, Step::Build).await;

        let (noticed, _) = stage.noticed();

        let place = noticed[0].file.place().expect("a place");
        assert_eq!(place.path, "src/***", "{given:?}");
        // Slashes stay in a text, so it isn't the login there.
        if !given.contains('/') {
            assert_eq!(noticed[0].what.as_str(), "It logs ***", "{given:?}");
            let why = noticed[0].why.as_ref().expect("a reason");
            assert_eq!(why.as_str(), "Everybody can read ***", "{given:?}");
        }
    }
}

/// The first one is found, and Git hangs at the others.
fn hanging() -> (Plan, Turn) {
    let slow_files: Vec<String> = (1..5).map(|nth| format!("src/slow_{nth}.rs")).collect();
    let mut all = vec![one(PAY, "At once")];
    all.extend(slow_files.iter().map(|file| one(file, WHAT)));
    let plan = Plan {
        slow_files,
        ..plan()
    };
    (plan, Turn::plans().noticing(json!(all)))
}

fn assert_only_the_first_is_found(stage: &Stage) {
    let (noticed, gaps) = stage.noticed();
    assert_eq!((noticed.len(), gaps), (5, Vec::new()));
    assert_eq!(noticed[0].file, there(Some(1)));
    for one in &noticed[1..] {
        assert!(matches!(one.file, NoticedFile::Unread(_)), "{one:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_git_that_hangs_delays_an_answer_only_a_little() {
    let (plan, turn) = hanging();
    let (stage, id) = begin(plan, Team::new([turn, builds()])).await;
    stage.until_step(id, Step::Build).await;

    assert_only_the_first_is_found(&stage);
    let step = stage.noticed().0[0].from.step;
    let (began, ended) = times(&stage, id, step);
    let took = ended.duration_since(began).unsigned_abs();
    assert!(took < LONG + Duration::from_secs(20), "{took:?}");
}

/// Else the end of the engine could come first, and the next start would pay for the same answer
/// once more.
#[tokio::test(start_paused = true)]
async fn a_pause_and_the_end_of_the_engine_do_not_wait_for_the_files() {
    for is_end in [false, true] {
        let (plan, turn) = hanging();
        let (mut stage, id) = begin(plan, Team::new([turn, builds()])).await;
        stage.until_step(id, Step::Plan).await;
        sleep(LONG + SHORT * 5).await;
        assert_eq!(stage.noticed().0, [], "it still looks");
        let began = Instant::now();

        if is_end {
            stage.works.close().await;
        } else {
            stage.wish(id, Wish::Pause).await;
            stage.until(id, "quiet", |state| !state.is_busy).await;
        }

        let took = began.elapsed();
        assert!(took < SHORT, "{took:?}, {is_end}");
        assert_only_the_first_is_found(&stage);
        if is_end {
            stage.restart().await;
        } else {
            stage.wish(id, Wish::Go).await;
        }
        stage.until_step(id, Step::Build).await;
        let plans = steps(&stage, id).into_iter();
        assert_eq!(plans.filter(|(step, _)| *step == Step::Plan).count(), 1);
    }
}

/// A plan that names a place, and Git hangs at it.
fn hanging_at_a_place() -> (Plan, Turn) {
    let file = "src/slow.rs";
    let plan = Plan {
        slow_files: vec![file.into()],
        ..plan()
    };
    let places = json!([{ "file": file, "from": 1, "to": 1, "why": "x" }]);
    (plan, Turn::plans().finding(places))
}

#[tokio::test(start_paused = true)]
async fn a_git_that_hangs_at_a_place_delays_a_plan_only_a_little() {
    let (plan, turn) = hanging_at_a_place();
    let (stage, id) = begin(plan, Team::new([turn, builds()])).await;
    stage.until_step(id, Step::Build).await;

    assert_eq!(stage.world.truth().asked_texts.len(), 1);
    let mut steps = steps(&stage, id).into_iter();
    let (_, plan) = steps.find(|(step, _)| *step == Step::Plan).expect("a plan");
    let (began, ended) = times(&stage, id, plan);
    let took = ended.duration_since(began).unsigned_abs();
    assert!(took < LONG + Duration::from_secs(20), "{took:?}");
    assert_eq!(stage.saved(id).beside.found_places, None);
}

#[tokio::test(start_paused = true)]
async fn a_pause_and_the_end_of_the_engine_do_not_wait_for_the_places() {
    for is_end in [false, true] {
        let (plan, turn) = hanging_at_a_place();
        let (mut stage, id) = begin(plan, Team::new([turn, builds()])).await;
        stage.until_step(id, Step::Plan).await;
        sleep(LONG + SHORT * 5).await;
        assert_eq!(stage.world.truth().asked_texts.len(), 1, "it still looks");
        let began = Instant::now();

        if is_end {
            stage.works.close().await;
        } else {
            stage.wish(id, Wish::Pause).await;
            stage.until(id, "quiet", |state| !state.is_busy).await;
        }

        let took = began.elapsed();
        assert!(took < SHORT, "{took:?}, {is_end}");
        // The plan is worth more than its places, so it isn't made again.
        if is_end {
            stage.restart().await;
        } else {
            stage.wish(id, Wish::Go).await;
        }
        stage.until_step(id, Step::Build).await;
        let plans = steps(&stage, id).into_iter();
        assert_eq!(plans.filter(|(step, _)| *step == Step::Plan).count(), 1);
    }
}

/// A build is not repeated only because of what is beside it.
#[tokio::test(start_paused = true)]
async fn a_list_in_a_wrong_form_costs_no_step() {
    let odd = json!([{ "file": PAY }, one(PAY, WHAT), "a", { "what": WHAT, "more": 1 }]);
    for (list, count, gap) in [
        (Some(odd), 2, Some(Some(2))),
        (Some(json!("The refund rounds")), 0, Some(None)),
        (Some(json!({ "what": WHAT })), 0, Some(None)),
        (Some(Value::Null), 0, Some(None)),
        (None, 0, Some(None)),
        (Some(json!([])), 0, None),
    ] {
        let built = json!({
            "pull_request": { "title": "Add a form", "summary": "It has one.", "sections": [] },
            "cannot": null,
        });
        let turn = Turn {
            adds: "+form",
            ..Turn::answers(built)
        };
        let shown = format!("{list:?}");
        let turn = match list {
            Some(list) => turn.noticing(list),
            None => turn,
        };
        let plans = Turn::plans().noticing(json!([]));
        let (stage, id) = office([plans, turn.with_checked_form()]).await;
        until_opened(&stage, id).await;

        let (noticed, gaps) = stage.noticed();
        assert_eq!(noticed.len(), count, "{shown}");
        let left_out: Vec<_> = gaps.iter().map(|gap| gap.left_out).collect();
        assert_eq!(left_out, Vec::from_iter(gap), "{shown}");
        let build = steps(&stage, id).last().expect("a step").1;
        assert!(gaps.iter().all(|gap| gap.from.step == build), "{shown}");
    }
}

#[tokio::test(start_paused = true)]
async fn more_than_five_are_counted() {
    for (count, left_out) in [(5, None), (6, Some(1)), (8, Some(3))] {
        let many: Vec<Value> = (0..count)
            .map(|nth| one(PAY, &format!("Fault {nth}")))
            .collect();
        let (stage, id) = office([Turn::plans().noticing(json!(many)), builds()]).await;
        stage.until_step(id, Step::Build).await;

        let (noticed, gaps) = stage.noticed();
        assert_eq!(noticed.len(), 5, "{count}");
        let gaps: Vec<_> = gaps.iter().map(|gap| gap.left_out).collect();
        assert_eq!(gaps, Vec::from_iter(left_out.map(Some)), "{count}");
    }
}

/// Both are the only word about it that anybody gets.
#[tokio::test(start_paused = true)]
async fn an_agent_that_gives_up_or_answers_badly_has_noticed_something_too() {
    let stuck = json!({ "steps": [], "tests": [], "risks": [], "cannot": "Which cards?" });
    let bad = json!({ "steps": [], "tests": [], "risks": [], "cannot": null });
    let turns = [
        Turn::answers(bad).noticing(json!([one(PAY, "At a bad answer")])),
        Turn::answers(stuck).noticing(json!([one(PAY, "At a question")])),
    ];
    let (stage, id) = office(turns).await;
    stage.until_held(id).await;

    let (noticed, _) = stage.noticed();
    assert_eq!(whats(&noticed), ["At a bad answer", "At a question"]);
}

/// Then nobody has to be told that a list is missing: there is no answer at all.
#[tokio::test(start_paused = true)]
async fn an_agent_without_an_answer_has_no_gap() {
    let fails = || {
        Turn::ends(StepEnd::Failed {
            why: "it broke".into(),
            again: true,
        })
    };
    let (stage, id) = office([fails(), Turn::plans().noticing(json!([])), builds()]).await;
    stage.until_step(id, Step::Build).await;

    assert_eq!(stage.noticed(), (Vec::new(), Vec::new()));
}

/// Somebody else has made the repo and the story, and any of them can tell an agent what to say.
#[tokio::test(start_paused = true)]
async fn no_other_agent_hears_what_one_has_noticed() {
    let turns = [
        Turn::plans().noticing(json!([one(PAY, WHAT)])),
        builds().noticing(json!([one(PAY, WHAT)])),
        finds_one().noticing(json!([one(PAY, WHAT)])),
        Turn::fixes("+yen"),
        says("gone"),
    ];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;

    assert_eq!(stage.noticed().0.len(), 3);
    for job in jobs(&stage) {
        let all = format!("{}{}", job.instructions, job.data);
        assert!(!all.contains(WHAT), "{all}");
    }
    let truth = stage.world.truth();
    assert!(!truth.prs[0].body.contains(WHAT));
}

#[tokio::test(start_paused = true)]
async fn what_agents_noticed_outlives_the_work() {
    let turns = [
        Turn::plans().noticing(json!([one(PAY, WHAT)])),
        builds(),
        finds_nothing(),
    ];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;
    stage.world.truth().prs[0].state = State::Merged(fixtures::at(1));
    stage.until_phase(id, Phase::Merged).await;
    let before = stage.noticed();

    sleep(DAY * 31).await;

    assert_eq!(stage.works.states(), []);
    assert_eq!(whats(&before.0), [WHAT]);
    assert_eq!(stage.noticed(), before);
}

/// It is saved with the end of its step, so a full disk only delays it.
#[tokio::test(start_paused = true)]
async fn a_full_disk_loses_nothing_that_an_agent_noticed() {
    let turns = [Turn::plans().noticing(json!([one(PAY, WHAT)])), builds()];
    let (stage, id) = office(turns).await;
    stage.until_step(id, Step::Plan).await;
    stage.book.is_full.store(true, Ordering::Relaxed);
    sleep(LONG * 2).await;
    assert_eq!(stage.noticed().0, []);
    stage.book.is_full.store(false, Ordering::Relaxed);
    until_opened(&stage, id).await;

    assert_eq!(whats(&stage.noticed().0), [WHAT]);
}
