//! How far a step is, for whoever looks at it.

use super::*;
use crate::domain::work::{Act, Deed, Running, Step};

async fn until_told(office: &Office, step: Step) -> Running {
    let look = async {
        loop {
            let now = office.works().first().and_then(|work| work.running);
            if let Some(now) = now.filter(|now| now.step == step && now.heard.is_some()) {
                return now;
            }
            sleep(Duration::from_millis(100)).await;
        }
    };
    let found = tokio::time::timeout(FOREVER, look).await;
    found.unwrap_or_else(|_| panic!("never told: {:?}", office.works()[0].step))
}

fn endless() -> Plan {
    Plan {
        is_endless: true,
        ..Plan::default()
    }
}

/// All of it is sent to every window, and is saved. An agent tells something all the time.
#[tokio::test(start_paused = true)]
async fn a_running_step_is_shown_without_a_new_snapshot() {
    let office = Office::open(endless()).await;
    office.begin().await;
    let is_checking = |work: &WorkView| work.step == Some(Step::Readiness);
    office.until_work("checking", is_checking).await;
    let before = office.t.now().revision;

    let running = until_told(&office, Step::Readiness).await;

    assert_eq!(running.agent.act, Some(Act::Does(Deed::Run)));
    assert_eq!(office.t.now().revision, before);
    // The next look at all works changes nothing either.
    sleep(MINUTE * 10).await;
    assert_eq!(office.t.now().revision, before);
    assert_eq!(office.works()[0].running, Some(running));
}

/// Every window draws all of it anew, and nobody can read that fast.
#[tokio::test(start_paused = true)]
async fn an_agent_that_tells_a_lot_is_shown_every_two_seconds() {
    let plan = Plan {
        is_chatty: true,
        ..endless()
    };
    let office = Office::open(plan).await;
    office.begin().await;
    until_told(&office, Step::Readiness).await;
    let mut news = office.t.engine.subscribe_running();
    let mut seen = 0;

    let counting = async {
        while news.changed().await.is_ok() {
            seen += 1;
        }
    };
    let _ = tokio::time::timeout(MINUTE, counting).await;

    assert!((25..=31).contains(&seen), "{seen}");
}

/// Both come on their own, and the settings can take a moment in between.
#[tokio::test(start_paused = true)]
async fn a_step_whose_news_came_before_it_is_shown_too() {
    let plan = Plan {
        push_takes: Some(MINUTE * 60),
        ..Plan::default()
    };
    let office = Office::open(plan).await;
    office.begin().await;
    let is_pushing = |work: &WorkView| work.step == Some(Step::Push);
    office.until_work("pushing", is_pushing).await;
    sleep(MINUTE).await;
    let running = office.works()[0].running;
    assert_eq!(running.map(|running| running.step), Some(Step::Push));
    // The view of the step before was still the last one.
    office.t.engine.change(|state| {
        let work = &mut state.works.as_mut().expect("works")[0];
        (work.step, work.running) = (None, None);
    });

    sleep(MINUTE * 5).await;

    let work = &office.works()[0];
    assert_eq!((work.step, work.running), (Some(Step::Push), running));
}

/// The limit of the step stands still then, so the time beside it has to do the same.
#[tokio::test(start_paused = true)]
async fn a_clock_that_goes_on_alone_makes_no_step_longer() {
    for slept in [8 * 3600, -3600] {
        let office = Office::open(endless()).await;
        office.begin().await;
        until_told(&office, Step::Readiness).await;
        sleep(MINUTE * 10).await;

        office.world.sleeps(slept);
        sleep(MINUTE).await;

        let running = office.works()[0].running.expect("it runs");
        let now = office.world.time();
        for then in [Some(running.began), running.heard] {
            let minutes = now.duration_since(then.expect("it was heard")).as_mins();
            assert_eq!(minutes, 11, "{slept}: {running:?}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_step_that_has_ended_is_gone_from_the_work() {
    let office = Office::open(endless()).await;
    let work = office.begin().await;
    until_told(&office, Step::Readiness).await;

    office.tell(work, UserWish::Pause).await;

    let work = office
        .until_work("paused", |work| work.step.is_none())
        .await;
    assert_eq!(work.running, None);
}
