//! A program can take seconds to say who gets the texts. If somebody else logs in just then, the
//! AI gets nothing of the login before.

use tokio::task::JoinHandle;

use super::hints::failed;
use super::*;
use crate::domain::samples::account_on_github;
use crate::domain::{AiRequest, StoryKey};

const RUN: Uuid = Uuid::from_u128(33);
const NOTHING_SENT: &str = "The login changed meanwhile, so nothing was sent. Ask again.";

/// The user has agreed to this.
async fn author_of(purpose: &str) -> Author {
    let a = author_with("").await;
    a.agree_to(purpose);
    a
}

fn someone_else_logs_in(a: &Author) {
    a.w.t.engine.lock().whose.account = Some(account_on_github());
}

/// The first look takes five seconds and the second one five more. The other login comes while
/// the program answers for the second time, after the story was read.
async fn sends_nothing(a: &Author, task: JoinHandle<StoryAnswer>, words: &str) {
    wait_ms(7000).await;
    assert!(a.sent().is_empty() && !task.is_finished());
    someone_else_logs_in(a);

    let why = failed(task.await.expect("no panic"));

    assert_eq!(why, words);
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn no_story_to_improve_is_sent_after_another_login() {
    let a = author_of("Improve").await;
    a.ai.check_for(5);
    let request = StoryRequest::Ai(AiRequest::Improve {
        id: RUN,
        story: StoryKey("PAY-142".into()),
        note: None,
        agreed: None,
    });
    let (engine, me) = (a.w.t.engine.clone(), a.w.t.me);
    let task = tokio::spawn(async move { engine.story(me, None, request).await });

    sends_nothing(&a, task, NOTHING_SENT).await;
}

#[tokio::test(start_paused = true)]
async fn no_story_to_check_is_sent_after_another_login() {
    let a = author_of("Check").await;
    a.ai.check_for(5);
    let task = a.begin(AiRequest::Check {
        id: RUN,
        story: StoryKey("PAY-155".into()),
        agreed: None,
    });

    let words = "The login changed meanwhile, so this story wasn't sent to an AI. Check it again.";
    sends_nothing(&a, task, words).await;
}

fn look_for_ideas() -> AiRequest {
    AiRequest::Suggest {
        id: RUN,
        epic: None,
        agreed: None,
    }
}

#[tokio::test(start_paused = true)]
async fn no_backlog_is_sent_after_another_login() {
    let a = author().await;
    a.ai.check_for(5);
    let task = a.begin(look_for_ideas());

    sends_nothing(&a, task, NOTHING_SENT).await;
}

/// Two stories go along to show the style, and Jira can be slow with them.
#[tokio::test(start_paused = true)]
async fn no_backlog_is_sent_if_the_login_changes_while_its_examples_are_read() {
    let a = author().await;
    let first = a.w.t.now().stories[0].key.clone();
    *a.w.t.fake.slow.lock().expect("lock") = Some((first, Duration::from_secs(5)));
    let task = a.begin(look_for_ideas());
    wait_ms(2000).await;
    assert!(a.sent().is_empty() && !task.is_finished());
    someone_else_logs_in(&a);

    let why = failed(task.await.expect("no panic"));

    assert_eq!(why, NOTHING_SENT);
    assert!(a.sent().is_empty());
}
