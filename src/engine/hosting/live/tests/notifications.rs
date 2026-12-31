//! Messages on the desktop about agents in terminals.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use jiff::{ToSpan, ZonedDateTime};
use tokio::sync::broadcast;
use tokio::sync::mpsc::{Receiver, UnboundedReceiver, channel, unbounded_channel};
use tokio::time::timeout;
use uuid::Uuid;

use super::stage::*;
use crate::config::{Play, Tone};
use crate::domain::{AgentAnswer, Caller, Cause, Reason, SessionState};
use crate::engine::notify::{Desktop, Message, Speaker, WindowNews};
use crate::engine::sessions::tests::support::Looker;
use crate::protocol::Input;
use crate::terminal::KeyName;

/// Longer than the engine waits before it tells something.
const A_WHILE: Duration = Duration::from_secs(3);

fn messages(stage: &Stage) -> Receiver<Message> {
    messages_and_sounds(stage).0
}

fn messages_and_sounds(stage: &Stage) -> (Receiver<Message>, UnboundedReceiver<Play>) {
    let (send, receive) = channel(1);
    let (play, sounds) = unbounded_channel();
    let engine = stage.engine.clone();
    tokio::spawn(async move { engine.run_notifications(send, play).await });
    (receive, sounds)
}

async fn next(messages: &mut Receiver<Message>) -> Option<String> {
    let next = timeout(Duration::from_secs(60), messages.recv()).await;
    next.expect("in time").map(|message| message.text)
}

async fn stays_quiet(messages: &mut Receiver<Message>) -> bool {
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
async fn the_settings_turn_messages_off_and_on() {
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
        format!("{on}\n[notifications]\nfinished = false"),
    ] {
        set(on.clone());
        let offer = stage.seen().await;
        let started = stage.begin_with(offer).await;
        assert!(matches!(started, AgentAnswer::Started(_)), "{started:?}");
        set(quiet);
        assert!(stays_quiet(&mut messages).await);
    }
    set(format!("{on}\n[notifications]\nfailed = false"));
    stage.start().await;
    let text = next(&mut messages).await;
    assert_eq!(text.as_deref(), Some("PAY-155: claude has finished"));
}

#[tokio::test]
async fn nothing_is_told_in_the_quiet_hours_and_not_afterwards_either() {
    let stage = Stage::new().await;
    let on = stage.settings.lock().expect("no panic").clone();
    // In hours from now.
    let quiet = |from: i64, to: i64| {
        let at = |hours: i64| {
            (ZonedDateTime::now() + hours.hours())
                .strftime("%H:%M")
                .to_string()
        };
        let (from, to) = (at(from), at(to));
        let settings = format!("{on}\n[notifications]\nsounds = true\nquiet = \"{from}-{to}\"");
        *stage.settings.lock().expect("no panic") = settings;
    };
    let (mut messages, mut sounds) = messages_and_sounds(&stage);
    tokio::task::yield_now().await;
    stage.fake.now().script = "exit 0".into();
    quiet(-1, 1);
    let offer = stage.seen().await;
    let started = stage.begin_with(offer).await;
    assert!(matches!(started, AgentAnswer::Started(_)), "{started:?}");
    assert!(stays_quiet(&mut messages).await);

    quiet(1, 2);

    assert!(stays_quiet(&mut messages).await);
    assert!(sounds.try_recv().is_err());
    stage.fake.now().script = "exit 3".into();
    let offer = stage.seen().await;
    let started = stage.begin_with(offer).await;
    assert!(matches!(started, AgentAnswer::Started(_)), "{started:?}");
    let text = next(&mut messages).await;
    assert_eq!(text.as_deref(), Some("PAY-155: claude failed"));
}

#[tokio::test]
async fn nothing_is_told_while_the_user_has_muted_it() {
    let stage = Stage::new().await;
    let on = stage.settings.lock().expect("no panic").clone();
    let settings = format!("{on}\n[notifications]\nsounds = true");
    *stage.settings.lock().expect("no panic") = settings;
    let (mut messages, mut sounds) = messages_and_sounds(&stage);
    tokio::task::yield_now().await;
    stage.engine.mute(true);
    stage.fake.now().script = "exit 0".into();
    let offer = stage.seen().await;
    let started = stage.begin_with(offer).await;
    assert!(matches!(started, AgentAnswer::Started(_)), "{started:?}");
    assert!(stays_quiet(&mut messages).await);

    stage.engine.mute(false);

    assert!(stays_quiet(&mut messages).await);
    assert!(sounds.try_recv().is_err());
    stage.fake.now().script = "exit 3".into();
    let offer = stage.seen().await;
    let started = stage.begin_with(offer).await;
    assert!(matches!(started, AgentAnswer::Started(_)), "{started:?}");
    let text = next(&mut messages).await;
    assert_eq!(text.as_deref(), Some("PAY-155: claude failed"));
}

#[tokio::test]
async fn a_sound_is_made_only_for_whoever_wants_it() {
    let stage = Stage::new().await;
    let on = stage.settings.lock().expect("no panic").clone();
    let (mut messages, mut sounds) = messages_and_sounds(&stage);
    tokio::task::yield_now().await;
    stage.fake.now().script = "exit 0".into();
    let ours = Play {
        tone: Tone::Finished,
        own: None,
    };
    let of_user = Play {
        own: Some("/no/such/sound.oga".into()),
        ..ours.clone()
    };
    for (more, expected) in [
        ("", None),
        ("[notifications]\nsounds = true", Some(ours)),
        ("[notifications.sounds]\nfinished = false", None),
        (
            "[notifications.sounds]\nfinished = \"/no/such/sound.oga\"",
            Some(of_user),
        ),
    ] {
        *stage.settings.lock().expect("no panic") = format!("{on}\n{more}");
        let offer = stage.seen().await;
        let started = stage.begin_with(offer).await;
        assert!(matches!(started, AgentAnswer::Started(_)), "{started:?}");

        let message = timeout(Duration::from_secs(60), messages.recv()).await;

        let message = message.expect("in time").expect("a message");
        assert_eq!(message.has_our_sounds, !more.is_empty(), "{more}");
        assert_eq!(sounds.try_recv().ok(), expected, "{more}");
    }
}

#[tokio::test]
async fn a_desktop_that_is_slow_gets_no_old_message() {
    let stage = Stage::new().await;
    let (send, mut messages) = channel(1);
    let before = Message {
        text: "before".into(),
        has_our_sounds: false,
    };
    send.send(before).await.expect("room");
    let engine = stage.engine.clone();
    let (play, _) = unbounded_channel();
    tokio::spawn(async move { engine.run_notifications(send, play).await });
    tokio::task::yield_now().await;
    stage.fake.now().script = "exit 3".into();
    let id = stage.start().await;
    stage
        .until_session(id, |x| matches!(x.state, SessionState::Failed(_)))
        .await;
    tokio::time::sleep(A_WHILE).await;
    // The user has seen it by now, and starts another one.
    stage.fake.now().script = "read -r x".into();
    stage.start().await;

    assert_eq!(next(&mut messages).await.as_deref(), Some("before"));

    assert!(stays_quiet(&mut messages).await);
}

#[tokio::test]
async fn a_need_gets_to_the_program_of_the_desktop_until_the_engine_stops() {
    let stage = Stage::new().await;
    let folder = tempfile::tempdir().expect("temp dir");
    let name = if cfg!(target_os = "macos") {
        "osascript"
    } else {
        "notify-send"
    };
    let (program, shown) = (folder.path().join(name), folder.path().join("shown"));
    let script = format!("#!/bin/sh\nprintf '%s\\n' \"$@\" >>'{}'\n", shown.display());
    fs::write(&program, script).expect("write");
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("chmod");
    let path = folder.path().as_os_str().to_owned();
    let variable = |name: &str| (name == "PATH").then(|| path.clone());
    let (desktop, speaker) = (Desktop::of_system(variable), Speaker::of_system(variable));
    let engine = stage.engine.clone();
    let telling = tokio::spawn(async move { engine.tell_desktop(&desktop, &speaker).await });
    tokio::task::yield_now().await;
    stage.fake.now().script = "exit 3".into();

    stage.start().await;

    let text = "PAY-155: claude failed\n";
    let is_shown = async {
        while !fs::read_to_string(&shown).is_ok_and(|shown| shown.ends_with(text)) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let in_time = Duration::from_secs(60);
    timeout(in_time, is_shown).await.expect("a message");
    stage.stop().await;
    let ended = timeout(in_time, telling).await;
    ended.expect("it ends with the engine").expect("no panic");
}

/// What the open windows hear, and the task that tells them.
fn in_windows(stage: &Stage) -> (broadcast::Receiver<WindowNews>, tokio::task::JoinHandle<()>) {
    let news = stage.engine.news().subscribe();
    let engine = stage.engine.clone();
    (
        news,
        tokio::spawn(async move { engine.tell_windows().await }),
    )
}

async fn next_in_window(news: &mut broadcast::Receiver<WindowNews>) -> WindowNews {
    let next = timeout(Duration::from_secs(60), news.recv()).await;
    next.expect("in time").expect("the engine is there")
}

#[tokio::test]
async fn windows_hear_also_in_quiet_hours_who_calls_until_the_engine_stops() {
    let stage = Stage::new().await;
    let now = ZonedDateTime::now();
    let [from, to] = [-1, 1].map(|hours| now.checked_add(hours.hours()).expect("a time"));
    let quiet = format!(
        "\n[notifications]\nquiet = \"{}-{}\"\n",
        from.strftime("%H:%M"),
        to.strftime("%H:%M")
    );
    stage.settings.lock().expect("no panic").push_str(&quiet);
    let (mut news, telling) = in_windows(&stage);
    let mut desktop = messages(&stage);
    tokio::task::yield_now().await;
    stage.fake.now().script = "exit 3".into();

    let id = stage.start().await;

    let expected = WindowNews {
        text: "PAY-155: claude failed".into(),
        account: stage.engine.subscribe().borrow().account.clone(),
        cause: Some(Cause {
            from: Caller::Session(id),
            why: Reason::Failed,
        }),
    };
    assert_eq!(next_in_window(&mut news).await, expected);
    assert!(stays_quiet(&mut desktop).await);
    stage.stop().await;
    let ended = timeout(Duration::from_secs(60), telling).await;
    ended.expect("it ends with the engine").expect("no panic");
}

#[tokio::test]
async fn windows_hear_nothing_that_is_muted_or_turned_off() {
    for how in ["muted", "off"] {
        let stage = Stage::new().await;
        if how == "muted" {
            stage.engine.mute(true);
        } else {
            let off = "\n[notifications]\nfailed = false\n";
            stage.settings.lock().expect("no panic").push_str(off);
        }
        let (mut news, _telling) = in_windows(&stage);
        tokio::task::yield_now().await;
        stage.fake.now().script = "exit 3".into();

        let id = stage.start().await;
        stage
            .until_session(id, |x| matches!(x.state, SessionState::Failed(_)))
            .await;

        let heard = timeout(A_WHILE, news.recv()).await;
        assert!(heard.is_err(), "{how}: {heard:?}");
    }
}
