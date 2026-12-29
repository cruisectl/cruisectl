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
