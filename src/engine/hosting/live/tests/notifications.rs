//! Messages on the desktop about agents in terminals.

use std::time::Duration;

use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::time::timeout;
use uuid::Uuid;

use super::stage::*;
use crate::domain::{AgentAnswer, SessionState};
use crate::engine::sessions::tests::support::Looker;
use crate::protocol::Input;
use crate::terminal::KeyName;

/// Longer than the engine waits before it tells something.
const A_WHILE: Duration = Duration::from_secs(3);

fn messages(stage: &Stage) -> UnboundedReceiver<String> {
    let (send, receive) = unbounded_channel();
    let engine = stage.engine.clone();
    tokio::spawn(async move { engine.run_notifications(send).await });
    receive
}

async fn next(messages: &mut UnboundedReceiver<String>) -> Option<String> {
    timeout(Duration::from_secs(60), messages.recv())
        .await
        .expect("in time")
}

async fn stays_quiet(messages: &mut UnboundedReceiver<String>) -> bool {
    timeout(A_WHILE, messages.recv()).await.is_err()
}

fn looker(stage: &Stage, id: Uuid) -> Looker {
    let looker = Looker::of(stage.engine.terminals().clone(), id);
    let client = looker.client.clone();
    let opened = stage.engine.terminals().open(id, client, SIZE);
    opened.expect("should open");
    looker
}

#[tokio::test]
async fn an_agent_that_ends_is_told_until_the_engine_stops() {
    let stage = Stage::new().await;
    let mut messages = messages(&stage);
    // It takes the baseline before the agent is there.
    tokio::task::yield_now().await;
    stage.fake.now().script = "exit 3".into();

    stage.start().await;

    let text = next(&mut messages).await;
    assert_eq!(text.as_deref(), Some("PAY-155: claude failed"));
    stage.stop().await;
    assert_eq!(next(&mut messages).await, None);
}

#[tokio::test]
async fn whoever_types_in_the_agent_hears_nothing() {
    let stage = Stage::new().await;
    let mut messages = messages(&stage);
    tokio::task::yield_now().await;
    let id = stage.start().await;
    let looker = looker(&stage, id);
    looker.send(Input::Focus(true)).await.expect("should send");

    looker.press(KeyName::Enter).await;
    stage
        .until_session(id, |x| x.state == SessionState::Finished)
        .await;

    assert!(stays_quiet(&mut messages).await);
}

#[tokio::test]
async fn whoever_looks_at_something_else_hears_it() {
    let stage = Stage::new().await;
    let mut messages = messages(&stage);
    tokio::task::yield_now().await;
    let id = stage.start().await;
    let looker = looker(&stage, id);
    for has_focus in [true, false] {
        let input = Input::Focus(has_focus);
        looker.send(input).await.expect("should send");
    }

    looker.press(KeyName::Enter).await;

    let text = next(&mut messages).await;
    assert_eq!(text.as_deref(), Some("PAY-155: claude has finished"));
}

#[tokio::test]
async fn one_setting_turns_the_messages_off_and_on() {
    let stage = Stage::new().await;
    let on = stage.settings.lock().expect("no panic").clone();
    let set = |text: String| *stage.settings.lock().expect("no panic") = text;
    let mut messages = messages(&stage);
    tokio::task::yield_now().await;
    stage.fake.now().script = "exit 0".into();
    // Before it was read once, nobody knows what the user wants.
    for quiet in [
        format!("{on}\nbroken"),
        format!("notifications = false\n{on}"),
    ] {
        set(on.clone());
        let offer = stage.seen().await;
        let started = stage.begin_with(offer).await;
        assert!(matches!(started, AgentAnswer::Started(_)), "{started:?}");
        set(quiet);
        assert!(stays_quiet(&mut messages).await);
    }
    set(on);
    stage.start().await;
    let text = next(&mut messages).await;
    assert_eq!(text.as_deref(), Some("PAY-155: claude has finished"));
}
