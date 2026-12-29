//! A change that is too big becomes several pull requests, which begin by themselves.

use serde_json::json;

use super::*;
use crate::agent::StepJob;
use crate::domain::work::OwnWords;
use crate::store::{PartTask, PlannedPart, SplitPlan};

use super::review_tests::jobs;

const TITLES: [&str; 3] = ["The form", "The card", "Yen"];

fn plan_for(whole: Sha) -> SplitPlan {
    let part = |(at, title): (usize, &&str)| PlannedPart {
        title: (*title).into(),
        words: format!("Why {title} stands here."),
        criteria: vec![format!("{title} works")],
        files: vec![format!("part{}.rs", at + 1), "shared.rs".into()],
    };
    SplitPlan {
        whole,
        parts: TITLES.iter().enumerate().map(part).collect(),
    }
}

/// A clean work of this story, and how it could be split.
async fn finished(plan: Plan) -> (Stage, WorkId, SplitPlan) {
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    stage.until_phase(ids[0], Phase::Clean).await;
    let whole = stage.work(ids[0]).pushed.expect("a push");
    (stage, ids[0], plan_for(whole))
}

async fn split() -> (Stage, WorkId) {
    split_in(Plan::default()).await
}

async fn split_in(plan: Plan) -> (Stage, WorkId) {
    let (stage, first, plan) = finished(plan).await;
    stage.works.split(first, plan).await.expect("a split");
    (stage, first)
}

fn is_part(state: &WorkState, number: u8) -> bool {
    let part = state.saved.work.part;
    part.is_some_and(|part| part.number == number)
}

/// Waits until this part has begun by itself.
async fn part_of(stage: &Stage, number: u8) -> WorkId {
    let find = || {
        let states = stage.works.states();
        let its = states.iter().find(|state| is_part(state, number));
        its.map(|state| state.saved.work.id)
    };
    let mut changed = stage.works.changed();
    let wait = async {
        loop {
            if let Some(id) = find() {
                return id;
            }
            changed.changed().await.expect("an engine");
        }
    };
    let limit = Duration::from_secs(24 * 60 * 60);
    let found = tokio::time::timeout(limit, wait).await;
    found.unwrap_or_else(|_| panic!("part {number} never began"))
}

fn merge(stage: &Stage, id: WorkId) {
    let pr = stage.work(id).pr.expect("a pull request");
    let mut truth = stage.world.truth();
    let its = truth.prs.iter_mut().find(|its| its.id == pr);
    its.expect("it is on GitHub").state = State::Merged(fixtures::at(1));
}

fn count_parts(stage: &Stage) -> usize {
    let states = stage.works.states();
    let parts = states
        .iter()
        .filter(|state| state.saved.work.part.is_some());
    parts.count()
}

#[tokio::test(start_paused = true)]
async fn each_part_begins_by_itself_once_the_one_before_is_merged() {
    let (stage, first) = split().await;
    for number in [1, 2] {
        let id = part_of(&stage, number).await;
        stage.until_phase(id, Phase::Clean).await;
        assert_eq!(count_parts(&stage), usize::from(number), "one by one");
        let work = stage.work(id);
        assert_eq!(work.branch, format!("feat/pay-1-part-{number}"));
        let expected = PartOf {
            split: first,
            number,
            of: 3,
        };
        assert_eq!(work.part, Some(expected));
        merge(&stage, id);
        stage.until_phase(id, Phase::Merged).await;
    }

    stage.until_phase(first, Phase::Clean).await;
    sleep(Duration::from_secs(60 * 60)).await;
    assert_eq!(count_parts(&stage), 2, "the rest is the last part");
    let states = stage.work(first).parts.into_iter().map(|part| part.state);
    assert_eq!(states.collect::<Vec<_>>(), [PartState::Merged; 2]);
}

/// It begins with what the whole change has, and not from scratch.
#[tokio::test(start_paused = true)]
async fn a_part_has_its_own_files_of_the_whole_change() {
    let (stage, first) = split().await;
    let id = part_of(&stage, 1).await;
    stage.until_phase(id, Phase::Clean).await;

    let whole = stage.work(first).pushed.expect("a push");
    let truth = stage.world.truth();
    assert!(truth.deeds.contains(&format!("part of {}", whole.0)));
    let pushed = truth.remote.get("feat/pay-1-part-1").expect("a branch");
    let begin = "start+part1.rs+shared.rs";
    assert!(pushed.files.starts_with(begin), "{}", pushed.files);
}

/// The user has said all that once, for the whole story.
#[tokio::test(start_paused = true)]
async fn a_part_belongs_to_the_same_user_and_agent() {
    let stage = Stage::new(Plan::default(), settings());
    stage.start().await;
    let beside = Beside {
        words: OwnWords::of("Keep it small.").expect("short"),
        are_words_lost: true,
        only_here: true,
        skips_checks: true,
        known_secrets: vec![".env".into()],
        kind: Some("Bug".into()),
        ..new_work(1).beside
    };
    let new = NewWork {
        beside: beside.clone(),
        ..new_work(1)
    };
    let first = stage.works.add(new).await.expect("a work");
    stage.until_phase(first, Phase::Clean).await;
    let plan = plan_for(stage.work(first).pushed.expect("a push"));
    stage
        .works
        .split(first, plan.clone())
        .await
        .expect("a split");

    let id = part_of(&stage, 1).await;

    let its = stage.saved(id).beside;
    let expected = Beside {
        part: plan.task(1).map(Box::new),
        ..beside
    };
    let first_words = Beside {
        told: None,
        prices: Vec::new(),
        last_run: None,
        ..its
    };
    assert_eq!(first_words, expected);
    assert_eq!(stage.saved(first).beside.split, Some(Box::new(plan)));
}

/// Something else could be split than what the user has seen, or into nothing.
#[tokio::test(start_paused = true)]
async fn a_split_that_does_not_fit_changes_nothing() {
    let (stage, first, plan) = finished(Plan::default()).await;
    let before = stage.saved(first);
    let of_another_commit = plan_for(Sha("another".into()));
    let error = stage.works.split(first, of_another_commit).await;
    assert_eq!(error, Err(MOVED_ON.into()));

    let mut one = plan.clone();
    one.parts.truncate(1);
    let mut without_files = plan.clone();
    without_files.parts[1].files.clear();
    for plan in [one, without_files] {
        let error = stage.works.split(first, plan).await;
        let expected = "Every part but the last needs a file, and there have to be at least two. \
            Nothing was changed.";
        assert_eq!(error, Err(expected.into()));
    }
    let nobody = stage.works.split(WorkId(Uuid::nil()), plan.clone()).await;
    assert_eq!(nobody, Err(GONE.into()));
    assert_eq!(stage.saved(first), before);

    // What is left of it can also be a part without a known file.
    let mut last = plan.clone();
    last.parts[2].files.clear();
    stage.works.split(first, last).await.expect("a split");
    part_of(&stage, 1).await;
    let twice = stage.works.split(first, plan).await;
    assert_eq!(twice, Err(NOTHING_CHANGED.into()));
}

#[tokio::test(start_paused = true)]
async fn a_paused_split_begins_no_part() {
    let (stage, first) = split().await;
    let id = part_of(&stage, 1).await;
    stage.until_phase(id, Phase::Clean).await;
    stage.wish(first, Wish::Pause).await;
    merge(&stage, id);
    stage.until_phase(id, Phase::Merged).await;
    sleep(Duration::from_secs(60 * 60)).await;
    assert_eq!(count_parts(&stage), 1);

    stage.wish(first, Wish::Go).await;

    part_of(&stage, 2).await;
}

/// It would wait for ever, and nobody would know why.
#[tokio::test(start_paused = true)]
async fn a_part_that_can_not_begin_is_named_at_the_split_work() {
    let (stage, first, plan) = finished(Plan::default()).await;
    let other = NewWork {
        branch: "feat/pay-1-part-1".into(),
        ..new_work(2)
    };
    let other = stage.works.add(other).await.expect("another work");
    stage.works.split(first, plan).await.expect("a split");

    let says = |state: &WorkState| state.trouble.clone().unwrap_or_default();
    let is_named = |state: &WorkState| {
        says(state).contains("PAY-2 already works on the branch feat/pay-1-part-1")
    };
    stage.until(first, "named", is_named).await;
    assert!(says(&stage.state(first)).starts_with("Part 1 of 3 can't begin. "));
    // Also a while later.
    sleep(Duration::from_secs(60 * 60)).await;
    stage.until(first, "still named", is_named).await;
    assert_eq!(count_parts(&stage), 0);

    stage.wish(other, Wish::Drop).await;

    part_of(&stage, 1).await;
    let is_fine = |state: &WorkState| state.trouble.is_none();
    stage.until(first, "fine again", is_fine).await;
}

#[tokio::test(start_paused = true)]
async fn a_split_that_nobody_can_read_is_named() {
    for damage in [
        "json_set(beside, '$.split', 5)",
        "json_remove(beside, '$.split')",
        "json_set(beside, '$.split.parts', json('[]'))",
    ] {
        let (mut stage, first) = split().await;
        let id = part_of(&stage, 1).await;
        stage.until_phase(id, Phase::Clean).await;
        stage.works.close().await;
        stage.damage(&format!(
            "UPDATE works SET beside = {damage} WHERE json_extract(work, '$.parts') IS NOT NULL"
        ));
        stage.kill();
        stage.works.start().await.expect("start");
        merge(&stage, id);
        stage.until_phase(id, Phase::Merged).await;

        let expected = "Part 2 of 3 can't begin. Nobody knows any more what belongs to it. Drop \
            this work, and its pull request stays as it is on GitHub.";
        let is_named = |state: &WorkState| state.trouble.as_deref() == Some(expected);
        stage.until(first, damage, is_named).await;
        assert_eq!(count_parts(&stage), 1);
    }
}

/// The engine can end at any time after the user has said yes.
#[tokio::test(start_paused = true)]
async fn a_part_begins_also_after_a_restart() {
    let (mut stage, _) = split().await;
    stage.restart().await;
    let id = part_of(&stage, 1).await;
    stage.restart().await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(count_parts(&stage), 1);
}

/// They finish what is under way, and people wait for them.
#[tokio::test(start_paused = true)]
async fn a_part_comes_before_stories_that_have_not_begun() {
    let settings = Settings {
        limits: LoopLimits {
            agents: 0,
            ..LoopLimits::default()
        },
        ..settings()
    };
    let (stage, first, plan) = finished(Plan::default()).await;
    stage.works.set_settings(settings);
    let others = [
        stage.works.add(new_work(2)).await.expect("a work"),
        stage.works.add(new_work(3)).await.expect("a work"),
    ];
    stage.works.split(first, plan).await.expect("a split");

    let id = part_of(&stage, 1).await;

    let queue = [id, others[0], others[1]];
    stage
        .until(id, "first", |_| stage.works.queue() == queue)
        .await;
}

fn build_job(stage: &Stage) -> StepJob {
    let its = jobs(stage).into_iter();
    let mut its = its.filter(|job| job.data.get("part").is_some());
    its.next().expect("an agent for the part")
}

/// The same with agents. The first part has the only criterion of the story.
async fn split_with_agents(plan: Plan, builds: Turn) -> (Stage, WorkId) {
    let (stage, first) = super::proof_tests::clean(plan).await;
    let team = stage.team.as_ref().expect("a team");
    team.add_turns([builds, super::review_tests::finds_nothing()]);
    let mut plan = plan_for(stage.work(first).pushed.expect("a push"));
    plan.parts[0].criteria = super::team::story().criteria;
    stage.works.split(first, plan).await.expect("a split");
    (stage, first)
}

/// Marks in a file are easy to miss, and a file that no commit takes would just not be there.
#[tokio::test(start_paused = true)]
async fn an_agent_hears_what_was_hard_to_take_over() {
    for dies in [false, true] {
        let plan = Plan {
            dies_after_part: dies,
            conflicts_of_part: vec!["shared.rs".into()],
            missing_in_part: vec!["part1.rs".into()],
            ..super::proof_tests::with_test()
        };
        let (mut stage, first) = split_with_agents(plan, Turn::builds("+less")).await;
        let id = part_of(&stage, 1).await;
        if dies {
            stage.until_step(id, Step::Folder).await;
            sleep(Duration::from_secs(60)).await;
            // The next engine finds the folder and doesn't make it again.
            stage.world.truth().plan.dies_after_part = false;
            stage.restart().await;
        }
        stage.until_phase(id, Phase::Clean).await;

        let told = &build_job(&stage).data["part"];
        assert_eq!(told["conflicts"], json!(["shared.rs"]), "{dies}");
        assert_eq!(told["missing"], json!(["part1.rs"]), "{dies}");
        let its = stage.saved(id).beside.part.expect("its task");
        let expected = PartTask {
            conflicts: vec!["shared.rs".into()],
            missing: vec!["part1.rs".into()],
            ..stage
                .saved(first)
                .beside
                .split
                .expect("a plan")
                .task(1)
                .expect("a part")
        };
        assert_eq!(*its, expected);
    }
}

/// Its files are there already, so there may be nothing left to do.
#[tokio::test(start_paused = true)]
async fn a_part_goes_on_if_its_agent_has_nothing_to_change() {
    let (stage, _) = split_with_agents(super::proof_tests::with_test(), Turn::builds("")).await;
    let id = part_of(&stage, 1).await;
    stage.until_phase(id, Phase::Clean).await;
    let truth = stage.world.truth();
    let pushed = truth.remote.get("feat/pay-1-part-1").expect("a branch");
    assert_eq!(pushed.files, "start+part1.rs+shared.rs");
}

/// Goes on with it as the user would, until all of it is one work again.
async fn until_whole(stage: &Stage, first: WorkId, plan: &SplitPlan) {
    if stage.work(first).parts.is_empty() {
        let split = stage.works.split(first, plan.clone()).await;
        split.expect("a split");
    }
    let id = part_of(stage, 1).await;
    until_clean(stage, id).await;
    if stage.work(id).phase == Phase::Clean {
        merge(stage, id);
    }
    stage.until_phase(id, Phase::Merged).await;
    let has_heard = |state: &WorkState| state.saved.work.parts[0].state == PartState::Merged;
    stage.until(first, "aware of the merge", has_heard).await;
    until_clean(stage, first).await;
}

/// Only the user can say that a request to Copilot isn't on its way.
async fn until_clean(stage: &Stage, id: WorkId) {
    let is_over = |state: &WorkState| {
        let work = &state.saved.work;
        matches!(work.phase, Phase::Clean | Phase::Merged) && !work.is_split()
            || work.asks_about_copilot()
    };
    stage.until(id, "clean", is_over).await;
    if stage.work(id).asks_about_copilot() {
        stage.wish(id, Wish::AskCopilot).await;
        stage.until_phase(id, Phase::Clean).await;
    }
}

/// What is there at the end if the engine dies after so many points, and how many there were.
async fn run(death: Option<usize>) -> (String, usize) {
    let (mut stage, first, mut plan) = finished(Plan::default()).await;
    plan.parts.truncate(2);
    let begin = stage.world.points();
    stage.world.die_at(death.map(|after| begin + after));
    loop {
        let is_done = tokio::select! {
            () = until_whole(&stage, first, &plan) => true,
            () = stage.world.died.notified() => false,
        };
        if is_done {
            break;
        }
        stage.world.die_at(None);
        stage.restart().await;
    }
    let points = stage.world.points() - begin;
    let phases = stage.works.states().into_iter();
    let phases = phases.map(|state| (state.saved.work.branch, state.saved.work.phase));
    let phases: BTreeMap<_, _> = phases.collect();
    let truth = stage.world.truth();
    let files = truth.folders.iter();
    let files: BTreeMap<_, _> = files.map(|(name, folder)| (name, &folder.files)).collect();
    let rest = (phases, files, &truth.remote, &truth.prs, &truth.deeds);
    (format!("{rest:#?}"), points)
}

#[tokio::test(start_paused = true)]
async fn a_crash_at_any_point_of_a_split_ends_the_same() {
    let (expected, points) = run(None).await;
    assert!(points > 60, "only {points} points");
    for point in 1..=points {
        let (rest, _) = run(Some(point)).await;
        assert_eq!(rest, expected, "after a crash at point {point}");
    }
}
