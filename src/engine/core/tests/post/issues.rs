//! Comments on issues. What the user reads about them names GitHub.

use std::time::Duration;

use super::super::create::drafts;
use super::super::fake::{failing, reading_after};
use super::super::login::Two;
use super::super::noted::run_sql;
use super::super::open_store;
use super::*;
use crate::domain::samples::{account, account_on_github};
use crate::domain::{LogEntry, PostRequest, StoryKey};
use crate::engine::{Desk, Engine};
use crate::ports::{AccountNow, PortError};

fn names_github(text: &str, start: &str) {
    assert!(text.starts_with(start), "{text}");
    assert!(!text.contains("Jira"), "{text}");
}

/// With an answer that got lost.
async fn lost_one(w: &Writer) -> Window {
    w.t.fake.on_post(lost(0));
    let mut window = w.start(STORY, PostKind::Comment).await.typed("Done");
    let reason = why(w.send_it(&mut window).await);
    names_github(&reason, "GitHub's answer got lost, so it's unclear whether");
    window
}

#[tokio::test(start_paused = true)]
async fn a_lost_comment_is_looked_for_on_github() {
    let w = writer_of_issues().await;
    let mut window = lost_one(&w).await;
    assert_eq!(w.t.now().log[0].result, "GitHub's answer got lost");

    let early = why(w.send(&mut window, None).await);
    let too_early = "GitHub's answer got lost, and it's too early";
    names_github(&early, too_early);
    let open = w.open(window.page.id).await;
    names_github(&open.page.form.notes[0], too_early);
    let (question, _) = loss(w.ask(window.drop_it()).await);
    names_github(&question, "GitHub may have this already.");

    wait_ms(61_000).await;
    let mut open = w.open(window.page.id).await;
    names_github(&open.page.form.notes[0], "GitHub doesn't show this");
    let (question, _) = w.question(&mut open).await;
    names_github(&question, "An earlier try didn't show up on GitHub.");
}

#[tokio::test(start_paused = true)]
async fn a_look_that_finds_or_fails_names_github() {
    let w = writer_of_issues().await;
    w.t.fake.on_post(lost(1));
    let mut window = w.start(STORY, PostKind::Comment).await.typed("Done");
    w.send_it(&mut window).await;
    let found = why_or_done(w.send(&mut window, None).await);
    names_github(&found, "GitHub's answer got lost, but PAY-142 has");
    assert_eq!(w.t.now().log[0].result, "ok, GitHub has it");

    let window = lost_one(&w).await;
    let gone = PortError::Refused("The issue is gone.".into());
    w.t.fake.on_find_post(failing(gone));
    wait_ms(3_600_000).await;
    let open = w.open(window.page.id).await;
    let start = "cruisectl can't find out whether GitHub has this.";
    names_github(&open.page.form.notes[0], start);
}

#[tokio::test(start_paused = true)]
async fn one_on_its_way_and_one_that_is_gone_name_github() {
    let w = writer_of_issues().await;
    let mut window = w.start(STORY, PostKind::Comment).await.typed("Done");
    let (_, agree) = w.question(&mut window).await;
    w.t.fake.on_post(reading_after(5));
    let request = PostRequest::Send {
        post: window.post(&[]),
        agreed: Some(agree),
    };
    let (engine, account) = (w.t.engine.clone(), w.account.clone());
    let sent = tokio::spawn(async move { engine.post(account, request).await });
    while w.count("post") == 0 {
        wait_ms(10).await;
    }

    let open = || PostRequest::Open { id: window.page.id };
    let on_its_way = why(w.ask(open()).await);
    names_github(&on_its_way, "This is on its way to GitHub.");
    assert_eq!(sent.await.expect("no panic"), done(SENT));
    let gone = why(w.ask(open()).await);
    names_github(&gone, "This isn't here any more. GitHub has it, or");
}

#[tokio::test(start_paused = true)]
async fn a_comment_that_somebody_deleted_was_deleted_on_github() {
    let w = writer_of_issues().await;
    let answer = PostKind::Reply("23".into());
    let mut window = w.start(TALK, answer).await.typed("Thanks!");
    w.keep(&mut window).await;
    w.t.fake.on_open_post(|open| open.is_gone = true);
    let open = w.open(window.page.id).await;
    let start = "The comment that you answer was deleted on GitHub. Yours can";
    names_github(&open.page.form.notes[0], start);

    let request = PostRequest::Start {
        key: StoryKey("PAY-133".into()),
        kind: PostKind::Comment,
    };
    let start = "This comment was deleted on GitHub.";
    names_github(&why(w.ask(request).await), start);

    let id = window.page.id;
    {
        let mut entries = w.t.engine.lock();
        let entry = entries.posts.find_mut(id, &w.account).expect("a draft");
        entry.draft.knows_readers = false;
    }
    let open = w.open(id).await;
    let start = "cruisectl couldn't ask GitHub about it: The comment that you answer was \
                 deleted on GitHub, and";
    names_github(&open.page.form.notes[0], start);
}

#[tokio::test(start_paused = true)]
async fn an_edit_shows_what_is_on_github_now() {
    let w = writer_of_issues().await;
    let edit = PostKind::Edit(MINE.into());
    let mut window = w.start(TALK, edit).await.typed("No, never.");

    // The demo changes the comment before the first one arrives.
    let (both, _) = question(w.send_it(&mut window).await);

    let start = "This comment changed on GitHub since you opened it.\nOn GitHub now:\n";
    names_github(&both, start);
}

#[tokio::test(start_paused = true)]
async fn what_was_not_sent_was_not_sent_to_github() {
    let w = writer_of_issues().await;
    let mut window = w.start(STORY, PostKind::Comment).await.typed("Done");
    let (_, agree) = w.question(&mut window).await;
    run_sql(&w.t, "ALTER TABLE action_log RENAME TO gone");
    let unlogged = why(w.send(&mut window, Some(agree)).await);
    let start = "The action log couldn't be saved, so this wasn't sent to GitHub.";
    names_github(&unlogged, start);

    w.t.fake.on_fetch(failing(PortError::Offline));
    w.t.engine.sync().await;
    let offline = why(w.send(&mut window, None).await);
    names_github(&offline, "You're offline, so nothing was sent.");

    w.t.engine.lock().whose.account = Some(account());
    let other = why(w.send(&mut window, None).await);
    names_github(
        &other,
        "This wasn't sent to GitHub, because the account changed.",
    );
}

#[tokio::test(start_paused = true)]
async fn a_page_that_does_not_open_names_github() {
    let w = writer_of_issues().await;
    let start = || PostRequest::Start {
        key: StoryKey(STORY.into()),
        kind: PostKind::Comment,
    };
    *w.t.fake.opening_takes.lock().expect("lock") = Duration::from_secs(3_600);
    let silent = why(w.ask(start()).await);
    names_github(
        &silent,
        "The form didn't open. GitHub didn't answer in time.",
    );

    let two = Two::of(account_on_github()).await;
    let desk = Desk::new(drafts(&two.t.dir), None);
    two.t.engine.keep_drafts(desk).await;
    two.edit_settings();
    let other = two.t.engine.post(w.account.clone(), start());
    let other = why(other.await);
    let text = "The form didn't open. This wasn't sent to GitHub, because the account changed.";
    names_github(&other, text);
}

/// The settings can name the other service by the next start.
#[tokio::test(start_paused = true)]
async fn after_a_crash_the_log_names_the_service_that_got_the_comment() {
    let services = [
        (account(), LogEntry::UNKNOWN),
        (account_on_github(), LogEntry::UNKNOWN_ON_GITHUB),
    ];
    for (first, expected) in &services {
        for (next, _) in &services {
            let Two { t, switch, .. } = Two::of(first.clone()).await;
            let account = Some(first.clone());
            let w = Writer { t, account };
            w.begin().await;
            let mut window = w.start(STORY, PostKind::Comment).await.typed("Done");
            let (_, agree) = w.question(&mut window).await;
            w.t.fake.on_post(reading_after(3_600_000));
            let request = PostRequest::Send {
                post: window.post(&[]),
                agreed: Some(agree),
            };
            let (engine, account) = (w.t.engine.clone(), w.account.clone());
            let sent = tokio::spawn(async move { engine.post(account, request).await });
            while w.count("post") == 0 {
                wait_ms(10).await;
            }
            w.t.engine.give_up_running();

            switch.to(AccountNow::Known(next.clone()), &w.t.fake);
            let engine = Engine::new(switch.ports(), open_store(&w.t.dir), false);

            let log = engine.subscribe().borrow().log.clone();
            let results: Vec<_> = log.iter().map(|line| &*line.result).collect();
            assert_eq!(results, [*expected], "{} then {}", first.site, next.site);
            sent.abort();
        }
    }
}

fn why_or_done(answer: PostAnswer) -> String {
    match answer {
        PostAnswer::Done(text) => text,
        other => why(other),
    }
}

#[tokio::test(start_paused = true)]
async fn a_comment_says_why_its_form_does_not_open() {
    for (w, service) in [
        (writer().await, "Jira"),
        (writer_of_issues().await, "GitHub"),
    ] {
        w.t.fake.fail_forms(true);
        let key = StoryKey(STORY.into());
        let kind = PostKind::Comment;
        let why = format!(
            "The form needs {service}, but you're offline. Check your connection and try again."
        );
        let answer = w.ask(PostRequest::Start { key, kind }).await;
        assert_eq!(answer, PostAnswer::Failed(why));
    }
}
