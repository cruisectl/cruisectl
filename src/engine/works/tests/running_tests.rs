//! What is known of a step while it runs.

use super::agents::AT_WORK;
use super::*;
use crate::agent::News;
use crate::domain::work::{AgentNow, Running};

/// All steps of a work that were seen to run until it was done, each as it was seen last.
async fn seen(stage: &Stage, id: WorkId) -> Vec<Running> {
    let mut running = stage.works.running();
    let mut seen: Vec<Running> = Vec::new();
    let looking = async {
        while running.changed().await.is_ok() {
            for (of, now) in running.borrow_and_update().iter() {
                assert_eq!(*of, id);
                seen.retain(|known| known.began != now.began || known.step != now.step);
                seen.push(*now);
            }
        }
    };
    tokio::select! {
        () = looking => {}
        () = stage.until_phase(id, Phase::Clean) => {}
    }
    seen
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_works_is_seen() {
    let (stage, ids) = Stage::with(Plan::default(), settings(), 1).await;

    let seen = seen(&stage, ids[0]).await;

    let is_told = |running: &&Running| running.heard.is_some();
    let build = seen.iter().filter(is_told);
    let build = build.clone().find(|running| running.step == Step::Build);
    let build = build.expect("the agent told something");
    assert_eq!(build.limit, Some(LONG.as_secs()));
    assert_eq!(build.agent, AT_WORK);
    assert!(build.heard >= Some(build.began), "{build:?}");
}

#[tokio::test(start_paused = true)]
async fn a_step_without_an_agent_has_only_its_start() {
    let (stage, ids) = Stage::with(Plan::default(), settings(), 1).await;

    let seen = seen(&stage, ids[0]).await;

    let test = seen.iter().find(|running| running.step == Step::Test);
    let test = test.expect("the tests ran");
    assert_eq!((test.limit, test.heard), (None, None));
    assert_eq!(test.agent, AgentNow::default());
}

#[tokio::test(start_paused = true)]
async fn what_has_ended_does_not_run() {
    let plan = Plan {
        is_endless: true,
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    let id = ids[0];
    stage.until_step(id, Step::Readiness).await;
    sleep(SHORT).await;
    let running = stage.works.running().borrow().clone();
    assert_eq!(running.len(), 1);
    assert_eq!((running[0].0, running[0].1.step), (id, Step::Readiness));

    stage.wish(id, Wish::Pause).await;
    stage.until(id, "quiet", |state| !state.is_busy).await;

    assert_eq!(*stage.works.running().borrow(), []);
}

/// The first step runs, and its agent has told something.
async fn at_work(is_chatty: bool) -> Stage {
    let plan = Plan {
        is_endless: true,
        is_chatty,
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    stage.until_step(ids[0], Step::Readiness).await;
    sleep(SHORT).await;
    stage
}

/// The two never fit exactly, and all windows would hear of it each time.
#[tokio::test(start_paused = true)]
async fn a_clock_that_is_only_a_bit_off_is_no_news() {
    let stage = at_work(false).await;
    let running = stage.works.running();

    stage.world.sleeps(3);
    stage.works.follow_clock();
    assert!(!running.has_changed().expect("it runs"));

    stage.world.sleeps(3);
    stage.works.follow_clock();
    assert!(running.has_changed().expect("it runs"));
}

#[tokio::test(start_paused = true)]
async fn a_sign_right_after_a_sleep_is_not_from_the_future() {
    let stage = at_work(true).await;
    let mut running = stage.works.running();
    running.borrow_and_update();

    stage.world.sleeps(8 * 3600);
    running.changed().await.expect("it runs");
    stage.works.follow_clock();

    let now = stage.world.time();
    let its = running.borrow()[0].1;
    assert_eq!(
        its.heard.map(|heard| now.duration_since(heard).as_secs()),
        Some(0)
    );
    assert_eq!(now.duration_since(its.began).as_mins(), 0, "{its:?}");
}

#[tokio::test(start_paused = true)]
async fn what_we_count_ourselves_is_no_sign_of_the_agent() {
    let stage = at_work(false).await;
    let before = stage.works.running().borrow()[0];
    let counted = AgentNow {
        turns: Some(9),
        ..AT_WORK
    };
    sleep(LONG).await;

    stage.works.hub.agent_told(before.0, counted, News::Count);

    let now = stage.works.running().borrow()[0].1;
    assert_eq!((now.heard, now.agent), (before.1.heard, counted));
}
