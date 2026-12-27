//! What the user hears on the desktop about GitHub.

use tokio::sync::mpsc::{Receiver, UnboundedReceiver, channel, unbounded_channel};

use super::super::github::{of_demo, tell};
use super::*;
use crate::config::{Play, Tone};
use crate::domain::fixtures::{at, jonas, pr, remark};
use crate::domain::{Pr, Repo, Sha};
use crate::engine::notify::Message;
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

async fn messages(office: &Office) -> Receiver<Message> {
    messages_and_sounds(office).await.0
}

async fn messages_and_sounds(office: &Office) -> (Receiver<Message>, UnboundedReceiver<Play>) {
    let (send, messages) = channel(1);
    let (play, sounds) = unbounded_channel();
    let engine = office.t.engine.clone();
    tokio::spawn(async move { engine.run_notifications(send, play).await });
    tokio::task::yield_now().await;
    (messages, sounds)
}

async fn others_run() {
    for _ in 0..100 {
        tokio::task::yield_now().await;
    }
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
        messages.recv().await.map(|message| message.text).as_deref(),
        Some("pay#9002: a colleague commented")
    );
    let next = tokio::time::timeout(FOREVER, messages.recv()).await;
    assert!(next.is_err(), "{next:?}");
}

#[tokio::test(start_paused = true)]
async fn a_change_of_the_settings_counts_for_the_next_message() {
    let office = Office::open(Plan::default()).await;
    let mut messages = messages(&office).await;
    let mut data = commented(&office, 9001, later()).await;
    for (number, settings, is_told) in [
        (9001, "", true),
        (9002, "[notifications]\ncomments = false", false),
        (9003, "", true),
    ] {
        office.set(Ok(settings));
        if number != 9001 {
            let new = commented(&office, number, later()).await.prs.pop();
            data.prs.extend(new);
        }
        tell(&office.t, data.clone());
        office.t.engine.sync().await;
        let told = tokio::time::timeout(FOREVER, messages.recv()).await;
        let expected = is_told.then(|| format!("pay#{number}: a colleague commented"));
        let text = told.ok().flatten().map(|message| message.text);
        assert_eq!(text, expected);
    }
}

/// The second one waits for the desktop while the user turns them off.
#[tokio::test(start_paused = true)]
async fn what_waits_for_a_slow_desktop_follows_the_newest_settings() {
    let office = Office::open(Plan::default()).await;
    let mut messages = messages(&office).await;
    let mut data = commented(&office, 9001, later()).await;
    let second = commented(&office, 9002, later()).await.prs.pop();
    data.prs.extend(second);
    tell(&office.t, data);
    office.t.engine.sync().await;
    others_run().await;
    let is_first_there = async {
        while messages.is_empty() {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    };
    let in_time = tokio::time::timeout(FOREVER, is_first_there).await;
    in_time.expect("a message");
    others_run().await;

    office.set(Ok("[notifications]\ncomments = false"));

    assert!(messages.recv().await.is_some());
    let told = tokio::time::timeout(FOREVER, messages.recv()).await;
    assert!(told.is_err(), "{told:?}");
}

/// Or the desktop makes its own sound for the second one.
#[tokio::test(start_paused = true)]
async fn all_messages_of_one_sound_keep_the_desktop_silent() {
    let office = Office::open(Plan::default()).await;
    let (mut messages, mut sounds) = messages_and_sounds(&office).await;
    let mut data = commented(&office, 9001, later()).await;
    let second = commented(&office, 9002, later()).await.prs.pop();
    data.prs.extend(second);
    office.set(Ok("[notifications]\nsounds = true"));
    tell(&office.t, data);

    office.t.engine.sync().await;

    for _ in 0..2 {
        let message = messages.recv().await.expect("a message");
        assert!(message.has_our_sounds, "{message:?}");
    }
    let sound = sounds.try_recv().map(|play| play.tone);
    assert_eq!(sound, Ok(Tone::NeedsMe));
    assert!(sounds.try_recv().is_err());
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
    let mut both = before;
    both.prs
        .extend(commented(&office, 9002, later()).await.prs.pop());
    tell(&office.t, both.clone());
    office.t.engine.sync().await;
    others_run().await;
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
    others_run().await;

    // The user has answered.
    let answered = both.prs.last_mut().expect("the new one");
    answered.remarks = Some(Vec::new());
    tell(&office.t, both);
    office.t.engine.sync().await;
    release.send(()).expect("a thread");
    holding.join().expect("no panic");

    let told = tokio::time::timeout(FOREVER, messages.recv()).await;
    assert!(told.is_err(), "{told:?}");
}
