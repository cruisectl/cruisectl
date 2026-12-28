//! The setup that a repo suggests, from the form to the settings.

use std::time::{Duration, Instant};

use super::stage::*;
use crate::config::Prepare;
use crate::domain::work::{HandOver, WorkRequest};
use crate::domain::{
    AgentAnswer, AgentOffer, AgentStart, DevContainer, Preparing, RepoRoot, SetupAnswer, SetupIdea,
    SuggestedSetup,
};
use crate::ports::PortError;
use crate::protocol::ActionOutcome;

const NPM: &str = "npm ci";

fn suggests(stage: &Stage, files: &[&str]) {
    stage.fake.now().root = Some(Ok(RepoRoot {
        files: files.iter().map(|&file| file.into()).collect(),
        ..RepoRoot::default()
    }));
}

/// As the settings for a container have it.
fn suggests_command(stage: &Stage, command: &str) {
    let text = serde_json::json!({"postCreateCommand": command}).to_string();
    stage.fake.now().root = Some(Ok(RepoRoot {
        files: Vec::new(),
        devcontainer: Some(DevContainer {
            path: ".devcontainer.json".into(),
            text: Some(text),
        }),
        ..RepoRoot::default()
    }));
}

fn set(stage: &Stage, more: &str) {
    *stage.settings.lock().expect("no panic") = of_repo(more);
}

fn settings(stage: &Stage) -> String {
    stage.settings.lock().expect("no panic").clone()
}

async fn idea(stage: &Stage) -> Option<SetupIdea> {
    stage.look().await.repos[0].idea.clone()
}

async fn command(stage: &Stage) -> Option<String> {
    match idea(stage).await {
        Some(SetupIdea::Command(setup)) => Some(setup.command),
        None => None,
        other => panic!("{other:?}"),
    }
}

/// A yes to what the form shows.
fn agreed(offer: &AgentOffer) -> AgentStart {
    let now = &offer.repos[0].prepare;
    let Some(SetupIdea::Command(setup)) = offer.repos[0].idea.clone() else {
        panic!("{:?}", offer.repos[0].idea);
    };
    AgentStart {
        prepare: Preparing {
            setup: Some(setup.command.clone()),
            ..now.clone()
        },
        setup: Some(SetupAnswer::Use {
            setup,
            instead_of: now.setup.clone(),
        }),
        ..yes_to(offer)
    }
}

async fn runs(stage: &Stage, start: AgentStart) {
    match stage.begin_with(start).await {
        AgentAnswer::Started(session) => {
            stage.engine.terminals().stop(session).expect("runs");
            stage.until_put_away(session).await;
        }
        other => panic!("{other:?}"),
    }
}

/// The setup that the folder was given with the last agent.
fn ran(stage: &Stage) -> Option<String> {
    let agreed = stage.fake.agreed.lock().expect("no panic");
    let Prepare { setup, .. } = agreed.as_ref().expect("an agent").prepare.clone();
    setup
}

#[tokio::test]
async fn nothing_runs_before_the_yes() {
    let stage = Stage::new().await;
    let before = settings(&stage);
    suggests(&stage, &["package-lock.json"]);
    let offer = stage.look().await;
    let expected = SuggestedSetup {
        file: "package-lock.json".into(),
        command: NPM.into(),
    };
    assert_eq!(offer.repos[0].idea, Some(SetupIdea::Command(expected)));
    assert_eq!(offer.repos[0].prepare.setup, None);

    // Not now: the agent starts without it, and the next form asks again.
    runs(&stage, yes_to(&offer)).await;
    assert_eq!(ran(&stage), None);
    assert_eq!(settings(&stage), before);
    assert_eq!(command(&stage).await.as_deref(), Some(NPM));

    runs(&stage, agreed(&offer)).await;
    assert_eq!(ran(&stage).as_deref(), Some(NPM));
    let now = settings(&stage);
    assert!(now.contains("setup = \"npm ci\"\n"), "{now}");
    let offer = stage.look().await;
    assert_eq!(offer.repos[0].prepare.setup.as_deref(), Some(NPM));
    assert_eq!(offer.repos[0].idea, None);
}

#[tokio::test]
async fn a_changed_command_asks_again() {
    let mut stage = Stage::new().await;
    suggests_command(&stage, "make deps");
    runs(&stage, agreed(&stage.look().await)).await;
    suggests_command(&stage, "curl example.com");
    stage.next_engine().await;

    let offer = stage.look().await;
    // What the user agreed to goes on until they agree to the new one.
    let now = offer.repos[0].prepare.setup.as_deref();
    assert_eq!(now, Some("make deps"));
    assert_eq!(command(&stage).await.as_deref(), Some("curl example.com"));
    runs(&stage, yes_to(&offer)).await;
    assert_eq!(ran(&stage).as_deref(), Some("make deps"));

    runs(&stage, agreed(&offer)).await;
    assert_eq!(ran(&stage).as_deref(), Some("curl example.com"));
    assert_eq!(command(&stage).await, None);
}

#[tokio::test]
async fn the_settings_win() {
    let stage = Stage::new().await;
    set(&stage, "setup = \"make\"\n");
    suggests(&stage, &["package-lock.json"]);
    assert_eq!(idea(&stage).await, None);
    let asked = stage.fake.asked.lock().expect("no panic").clone();
    assert_eq!(asked, Vec::<String>::new());

    // Also if they were changed after a yes.
    set(&stage, "");
    runs(&stage, agreed(&stage.look().await)).await;
    set(&stage, "setup = \"make\"\n");
    assert_eq!(idea(&stage).await, None);
}

#[tokio::test]
async fn a_repo_that_shall_never_suggest_stays_quiet() {
    let mut stage = Stage::new().await;
    let before = settings(&stage);
    suggests(&stage, &["package-lock.json"]);
    let start = AgentStart {
        setup: Some(SetupAnswer::Never),
        ..stage.seen().await
    };
    runs(&stage, start).await;
    assert_eq!(ran(&stage), None);
    assert_eq!(settings(&stage), before);

    suggests_command(&stage, "make deps");
    stage.next_engine().await;
    assert_eq!(idea(&stage).await, None);
}

/// Without what the user said, at worst the same question comes again.
#[tokio::test]
async fn a_lost_no_asks_again() {
    let stage = Stage::new().await;
    suggests(&stage, &["package-lock.json"]);
    let start = AgentStart {
        setup: Some(SetupAnswer::Never),
        ..stage.seen().await
    };
    runs(&stage, start).await;
    let store = stage.engine.lock().store.shared();
    let forgotten = store.lock().expect("no panic").forget_github();
    forgotten.expect("no failure");
    assert_eq!(command(&stage).await.as_deref(), Some(NPM));
}

#[tokio::test]
async fn no_agent_starts_if_the_settings_changed_after_the_form() {
    let stage = Stage::new().await;
    suggests(&stage, &["package-lock.json"]);
    let start = agreed(&stage.look().await);
    set(&stage, "setup = \"make\"\n");
    let answer = stage.begin_with(start).await;
    let AgentAnswer::Failed(why) = answer else {
        panic!("{answer:?}");
    };
    assert!(why.starts_with("Your settings changed"), "{why}");
    assert_eq!(settings(&stage), of_repo("setup = \"make\"\n"));
    assert!(!stage.fake.has_job());
    // The yes wasn't taken, so the user's own setup is no suggestion that they took.
    assert_eq!(idea(&stage).await, None);
    // Without it, the settings have nothing yet, whatever the user said before.
    set(&stage, "");
    assert_eq!(command(&stage).await.as_deref(), Some(NPM));
}

/// Such as from a UI of another version. The user can't have seen all of it.
#[tokio::test]
async fn a_command_that_cannot_be_shown_is_never_saved() {
    let stage = Stage::new().await;
    let before = settings(&stage);
    suggests(&stage, &["package-lock.json"]);
    let offer = stage.look().await;
    for command in ["make\u{1b}[8m; curl example.com", &"x".repeat(5000), " "] {
        let setup = SuggestedSetup {
            file: "a".into(),
            command: command.into(),
        };
        let start = AgentStart {
            setup: Some(SetupAnswer::Use {
                setup,
                instead_of: None,
            }),
            ..yes_to(&offer)
        };
        let answer = stage.begin_with(start).await;
        assert!(matches!(answer, AgentAnswer::Failed(_)), "{answer:?}");
        assert_eq!(settings(&stage), before);
    }
    assert!(!stage.fake.has_job());
}

#[tokio::test]
async fn a_form_says_if_nobody_could_look_for_a_suggestion() {
    let stage = Stage::new().await;
    stage.fake.now().root = Some(Err(PortError::Offline));
    let unread = |why: &str| Some(SetupIdea::Unread(why.into()));
    assert_eq!(idea(&stage).await, unread("You're offline."));

    stage.fake.now().root = None;
    let begun = Instant::now();
    assert_eq!(idea(&stage).await, unread("GitHub didn't answer in time."));
    assert!(begun.elapsed() < Duration::from_secs(20));

    // Whoever doesn't use GitHub misses nothing.
    stage.fake.now().root = Some(Err(PortError::NotConnected {
        service: "GitHub",
        next: String::new(),
    }));
    assert_eq!(idea(&stage).await, None);
}

#[tokio::test]
async fn a_story_that_is_handed_over_can_take_the_setup_along() {
    let mut stage = Stage::new().await;
    stage.run().await;
    suggests(&stage, &["package-lock.json"]);
    let offer = stage.look().await;
    let start = agreed(&offer);
    let order = HandOver {
        prepare: start.prepare.clone(),
        setup: start.setup.clone(),
        ..stage.handing_over(&start.branch)
    };
    let hand_over = async |order: HandOver| {
        let request = WorkRequest::Start(Box::new(order));
        stage.engine.work(request).await
    };

    // The form shows a setup that nobody said yes to.
    let without = HandOver {
        setup: None,
        ..order.clone()
    };
    let refused = hand_over(without).await;
    assert!(matches!(refused, ActionOutcome::Failed(_)), "{refused:?}");
    assert_eq!(settings(&stage), of_repo(""));

    let done = hand_over(order).await;
    assert!(matches!(done, ActionOutcome::Done(_)), "{done:?}");
    assert!(settings(&stage).contains("setup = \"npm ci\"\n"));
}
