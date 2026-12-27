//! What the user hears on the desktop about GitHub.

use tokio::sync::mpsc::{Receiver, channel};

use super::super::github::{of_demo, tell};
use super::*;
use crate::domain::fixtures::{at, jonas, pr, remark};
use crate::domain::{Pr, Repo, Sha};
use crate::ports::GitHubData;

/// What GitHub says once a colleague has commented at this second.
async fn commented(office: &Office, number: u32, second: i64) -> GitHubData {
    let mut data = of_demo(&office.t).await;
    data.repos.push(Repo {
        knows_prs: true,
        ..crate::domain::samples::repo()
    });
    data.prs.push(Pr {
        author: data.me.clone().expect("a login"),
        remarks: Some(vec![remark(jonas(), second)]),
        updated: at(second),
        head: Sha(number.to_string()),
        ..pr(number)
    });
    data
}

async fn messages(office: &Office) -> Receiver<String> {
    let (send, messages) = channel(1);
    let engine = office.t.engine.clone();
    tokio::spawn(async move { engine.run_notifications(send).await });
    tokio::task::yield_now().await;
    messages
}

fn later() -> i64 {
    Timestamp::now().as_second() + 60
}

#[tokio::test(start_paused = true)]
async fn a_new_comment_is_told_and_an_old_one_is_not() {
    let office = Office::open(Plan::default()).await;
    let mut messages = messages(&office).await;
    let mut data = commented(&office, 9001, 1).await;
    data.prs
        .extend(commented(&office, 9002, later()).await.prs.pop());
    tell(&office.t, data);

    office.t.engine.sync().await;

    assert_eq!(
        messages.recv().await.as_deref(),
        Some("pay#9002: a colleague commented")
    );
    let next = tokio::time::timeout(FOREVER, messages.recv()).await;
    assert!(next.is_err(), "{next:?}");
}

/// They can lie on a slow disk.
#[tokio::test(start_paused = true)]
async fn what_is_over_once_the_settings_are_read_is_not_told() {
    let office = Office::open(Plan::default()).await;
    let mut messages = messages(&office).await;
    let before = commented(&office, 9001, later()).await;
    tell(&office.t, before.clone());
    office.t.engine.sync().await;
    // From now on, it is known that the user wants to hear of it.
    assert!(messages.recv().await.is_some());
    let mut both = before.clone();
    both.prs
        .extend(commented(&office, 9002, later()).await.prs.pop());
    tell(&office.t, both);
    office.t.engine.sync().await;
    let (is_held, settings) = (std::sync::mpsc::channel(), office.settings.clone());
    let (release, released) = std::sync::mpsc::channel::<()>();
    let holding = std::thread::spawn(move || {
        let held = settings.lock().expect("no panic");
        is_held.0.send(()).expect("a test");
        released.recv().expect("a test");
        drop(held);
    });
    is_held.1.recv().expect("a thread");
    // It is due now, and the settings are asked for.
    tokio::time::advance(Duration::from_secs(5)).await;
    for _ in 0..100 {
        tokio::task::yield_now().await;
    }

    tell(&office.t, before);
    office.t.engine.sync().await;
    release.send(()).expect("a thread");
    holding.join().expect("no panic");

    let told = tokio::time::timeout(FOREVER, messages.recv()).await;
    assert!(told.is_err(), "{told:?}");
}
