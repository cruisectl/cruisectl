//! What the user hears on the desktop about GitHub.

use tokio::sync::mpsc::channel;

use super::super::github::{of_demo, tell};
use super::*;
use crate::domain::fixtures::{at, jonas, pr, remark};
use crate::domain::{Pr, Repo, Sha};

#[tokio::test(start_paused = true)]
async fn a_new_comment_is_told_and_an_old_one_is_not() {
    let office = Office::open(Plan::default()).await;
    let (send, mut messages) = channel(1);
    let engine = office.t.engine.clone();
    tokio::spawn(async move { engine.run_notifications(send).await });
    tokio::task::yield_now().await;
    let mut data = of_demo(&office.t).await;
    let me = data.me.clone().expect("a login");
    data.repos.push(Repo {
        knows_prs: true,
        ..crate::domain::samples::repo()
    });
    let later = Timestamp::now().as_second() + 60;
    for (number, second) in [(9001, 1), (9002, later)] {
        data.prs.push(Pr {
            author: me.clone(),
            remarks: Some(vec![remark(jonas(), second)]),
            updated: at(second),
            head: Sha(number.to_string()),
            ..pr(number)
        });
    }
    tell(&office.t, data);

    office.t.engine.sync().await;

    assert_eq!(
        messages.recv().await.as_deref(),
        Some("pay#9002: a colleague commented")
    );
    let next = tokio::time::timeout(FOREVER, messages.recv()).await;
    assert!(next.is_err(), "{next:?}");
}
