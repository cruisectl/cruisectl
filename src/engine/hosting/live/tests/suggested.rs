//! The setup that a repo suggests, from the form to the settings.

use std::time::{Duration, Instant};

use super::prepared::run;
use super::stage::*;
use crate::agent::live::NotOpened;
use crate::config::Prepare;
use crate::domain::work::{HandOver, WorkRequest};
use crate::domain::{
    AgentAnswer, AgentOffer, AgentStart, DevContainer, Preparing, RepoRoot, SetupAnswer, SetupIdea,
    SuggestedSetup,
};
use crate::engine::hosting::folders::{NotOpen, NotReady};
use crate::engine::works::Prepared;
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
    assert!(matches!(answer, AgentAnswer::Changed(_)), "{answer:?}");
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
            prepare: Preparing {
                setup: Some(command.into()),
                ..offer.repos[0].prepare.clone()
            },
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

/// Then no work has it, but the settings do.
#[tokio::test]
async fn after_a_handover_that_failed_the_user_knows_that_the_setup_is_saved() {
    let mut stage = Stage::new().await;
    stage.run().await;
    suggests(&stage, &["package-lock.json"]);
    let start = agreed(&stage.look().await);
    let order = HandOver {
        prepare: start.prepare,
        setup: start.setup,
        ..stage.handing_over(&start.branch)
    };
    // It takes no new works any more.
    stage.engine.close_works().await;

    let request = WorkRequest::Start(Box::new(order));
    let ActionOutcome::Failed(why) = stage.engine.work(request).await else {
        panic!("no new works");
    };

    assert!(settings(&stage).contains("setup = \"npm ci\"\n"), "{why}");
    assert!(why.contains("the setup of the repo now"), "{why}");
}

/// Whatever ends it in the middle, a newer command of the repo is shown again.
#[tokio::test]
async fn a_yes_that_was_cut_off_hides_no_newer_command() {
    for has_one in [false, true] {
        for fails in [SaveFails::Before, SaveFails::After] {
            let mut stage = Stage::new().await;
            if has_one {
                suggests_command(&stage, "make deps");
                runs(&stage, agreed(&stage.look().await)).await;
            }
            suggests_command(&stage, "make more");
            let offer = stage.look().await;
            stage.fake.now().save_fails = Some(fails);
            let answer = stage.begin_with(agreed(&offer)).await;
            assert!(matches!(answer, AgentAnswer::Failed(_)), "{answer:?}");
            stage.fake.now().save_fails = None;
            stage.next_engine().await;

            let case = format!("{has_one} {fails:?}");
            let expected = (fails == SaveFails::Before).then_some("make more");
            assert_eq!(command(&stage).await.as_deref(), expected, "{case}");
            suggests_command(&stage, "make all");
            let found = command(&stage).await;
            assert_eq!(found.as_deref(), Some("make all"), "{case}");
            runs(&stage, agreed(&stage.look().await)).await;
            assert_eq!(command(&stage).await, None, "{case}");
        }
    }
}

/// Once the new one is there, the one before is a setup like any other.
#[tokio::test]
async fn an_old_command_that_the_user_writes_again_is_their_own() {
    let stage = Stage::new().await;
    for command in ["make deps", "make more"] {
        suggests_command(&stage, command);
        runs(&stage, agreed(&stage.look().await)).await;
    }
    set(&stage, "setup = \"make deps\"\n");
    assert_eq!(idea(&stage).await, None);
}

#[tokio::test]
async fn without_a_note_about_the_yes_the_settings_stay() {
    let stage = Stage::new().await;
    suggests(&stage, &["package-lock.json"]);
    let offer = stage.look().await;
    let file = rusqlite::Connection::open(stage.dir.path().join("data.db")).expect("open");
    let full = "CREATE TRIGGER full BEFORE INSERT ON cache WHEN NEW.kind = 'setup_answer'
        BEGIN SELECT RAISE(FAIL, 'full'); END";
    file.execute_batch(full).expect("a trigger");

    let answer = stage.begin_with(agreed(&offer)).await;

    let AgentAnswer::Failed(why) = answer else {
        panic!("{answer:?}");
    };
    assert!(why.contains("your settings stay as they were"), "{why}");
    assert_eq!(settings(&stage), of_repo(""));
    assert!(!stage.fake.has_job());
}

/// "Nothing has started" is true then for the settings too.
#[tokio::test]
async fn a_start_that_is_refused_leaves_the_settings_alone() {
    let mut stage = Stage::new().await;
    stage.run().await;
    suggests(&stage, &["package-lock.json"]);
    let start = agreed(&stage.look().await);
    let order = HandOver {
        prepare: start.prepare.clone(),
        setup: start.setup.clone(),
        ..stage.handing_over(&start.branch)
    };
    let others = [
        HandOver {
            asks_copilot: true,
            ..order.clone()
        },
        HandOver {
            branch: "feat/other".into(),
            ..order
        },
    ];
    for order in others {
        let refused = stage.engine.work(WorkRequest::Start(Box::new(order))).await;
        assert!(matches!(refused, ActionOutcome::Failed(_)), "{refused:?}");
        assert_eq!(settings(&stage), of_repo(""));
    }

    let other = AgentStart {
        task: "Another text".into(),
        ..start.clone()
    };
    let answer = stage.begin_with(other).await;
    assert!(matches!(answer, AgentAnswer::Changed(_)), "{answer:?}");
    assert_eq!(settings(&stage), of_repo(""));

    stage.fake.now().opens = Err(NotOpen::NeedsFresh {
        why: "Its Git folder changed.".into(),
        instead: "Look at it.".into(),
    });
    let answer = stage.begin_with(start.clone()).await;
    assert!(
        matches!(answer, AgentAnswer::NeedsFresh { .. }),
        "{answer:?}"
    );
    assert_eq!(settings(&stage), of_repo(""));

    stage.fake.now().opens = Ok(());
    runs(&stage, start).await;
    assert!(settings(&stage).contains("setup = \"npm ci\"\n"));
}

/// Then it stays in the settings, and the user hears that. The same yes goes on with it.
#[tokio::test]
async fn after_a_failed_setup_the_user_knows_that_it_is_saved() {
    let stage = Stage::new().await;
    suggests(&stage, &["package-lock.json"]);
    let start = agreed(&stage.look().await);
    let failed = NotReady::Failed(failure("The setup can't run"));
    stage.fake.now().not_ready = Some(failed);

    let answer = stage.begin_with(start.clone()).await;

    let AgentAnswer::Failed(why) = answer else {
        panic!("{answer:?}");
    };
    assert!(
        why.contains("Your settings have the setup of the repo now"),
        "{why}"
    );
    assert!(settings(&stage).contains("setup = \"npm ci\"\n"));
    stage.fake.now().not_ready = None;
    // The usual one: a command that ends with an error.
    stage.fake.now().prepared = Some(Ok(Prepared::Failed {
        run: run(1),
        left: None,
    }));
    let answer = stage.begin_with(start.clone()).await;
    let AgentAnswer::NotPrepared { notes, .. } = answer else {
        panic!("{answer:?}");
    };
    let is_said = |note: &String| note.contains("the setup of the repo now");
    assert!(notes.iter().any(is_said), "{notes:?}");
    stage.fake.now().prepared = Some(Ok(Prepared::Nothing));
    // The same after anything else that comes later.
    stage.fake.now().login_opens = Err(NotOpened::NeedsLogin {
        why: "Log in first.".into(),
        command: "claude".into(),
    });
    let answer = stage.begin_with(start.clone()).await;
    let AgentAnswer::NeedsLogin { notes, .. } = answer else {
        panic!("{answer:?}");
    };
    assert!(notes.iter().any(is_said), "{notes:?}");
    stage.fake.now().login_opens = Ok(());
    runs(&stage, start).await;
}

/// Nothing new and nobody could look aren't the same.
#[tokio::test]
async fn with_a_command_that_was_taken_over_nobody_misses_what_could_not_be_read() {
    let stage = Stage::new().await;
    suggests_command(&stage, "make deps");
    runs(&stage, agreed(&stage.look().await)).await;
    assert_eq!(idea(&stage).await, None);

    suggests_command(&stage, "make \u{2800}");
    let found = idea(&stage).await;
    assert!(matches!(found, Some(SetupIdea::Unfit { .. })), "{found:?}");
    stage.fake.now().root = Some(Err(PortError::Offline));
    let found = idea(&stage).await;
    assert!(matches!(found, Some(SetupIdea::Unread(_))), "{found:?}");

    // A setup of their own stays without any of this.
    set(&stage, "setup = \"make\"\n");
    assert_eq!(idea(&stage).await, None);
}

#[tokio::test]
async fn the_form_knows_whether_a_setup_can_load_something() {
    let stage = Stage::new().await;
    assert!(!stage.look().await.repos[0].has_servers);
    set(&stage, "package_servers = [\"registry.npmjs.org\"]\n");
    assert!(stage.look().await.repos[0].has_servers);
}
