//! After an update, an engine of the version before can still run. Agents that work in it
//! go before the update.

use crossterm::event::KeyCode;
use cruisectl::domain::work::{Hold, Phase, Step, Waiting, Why, WorkView};
use cruisectl::domain::{ChecksUnderWay, SessionState, Shell, Snapshot, Unsaved, UnsavedStage};
use cruisectl::protocol::{PROTOCOL, ToUi};
use cruisectl::ui::app::Effect;
use uuid::Uuid;

use super::support::*;

const ASKS: &str = "Restart it?";
const WAITS: &str = "The engine is still version 0.0.9. The restart is offered once nothing runs.";
const BUILDS: Phase = Phase::Doing(Step::Build);

fn tell(ui: &mut Ui, snapshot: &Snapshot) {
    ui.app
        .on_message(ToUi::Snapshot(Box::new(snapshot.clone())));
}

/// Connected to an engine that the user has forgotten to stop.
fn after_an_update(snapshot: &Snapshot) -> Ui {
    let mut ui = Ui::fresh();
    ui.app.on_message(welcome(PROTOCOL, "0.0.9", 0));
    tell(&mut ui, snapshot);
    ui
}

fn idle() -> Snapshot {
    showing_works(quiet_snapshot(), &[])
}

fn working(phase: Phase, hold: Option<Hold>) -> Snapshot {
    showing_works(quiet_snapshot(), &[("PAY-151", phase, hold)])
}

/// The same with a change to its only work.
fn with_work(mut snapshot: Snapshot, change: impl Fn(&mut WorkView)) -> Snapshot {
    snapshot.works.iter_mut().flatten().for_each(change);
    snapshot
}

fn story_by_ai(stage: UnsavedStage) -> Snapshot {
    let story = Unsaved {
        id: Uuid::from_u128(7),
        project: "PAY".into(),
        kind: "Story".into(),
        title: "Pay later".into(),
        sprint: None,
        estimate: None,
        stage,
        is_on_disk: true,
        sought_until: None,
    };
    Snapshot {
        unsaved: vec![story],
        ..idle()
    }
}

#[test]
fn no_restart_is_offered_while_an_agent_works() {
    let shell = Shell {
        id: Uuid::from_u128(1),
        folder: "/work/api".into(),
        state: SessionState::Running { quiet_since: None },
        since: now(),
        notes: Vec::new(),
    };
    let is_stopping = |work: &mut WorkView| work.step = Some(Step::Build);
    let busy = [
        (
            "a session",
            Snapshot {
                works: Some(Vec::new()),
                ..real_snapshot()
            },
        ),
        (
            "a shell",
            Snapshot {
                shells: vec![shell],
                ..idle()
            },
        ),
        ("an agent by itself", working(BUILDS, None)),
        // It may still write until its program has ended.
        (
            "a paused one",
            with_work(working(BUILDS, Some(Hold::Paused)), is_stopping),
        ),
        (
            "a check of stories",
            Snapshot {
                checks: Some(ChecksUnderWay { done: 1, all: 3 }),
                ..idle()
            },
        ),
        (
            "an AI that writes a story",
            story_by_ai(UnsavedStage::AiWrites("claude".into())),
        ),
    ];
    for (what, busy) in busy {
        let mut ui = after_an_update(&busy);

        assert!(!ui.shows(ASKS), "{what}: {}", ui.text());
        assert_eq!(ui.bottom().trim(), WAITS, "{what}");
        ui.keys("j");
        tell(&mut ui, &busy);
        assert_eq!(ui.bottom(), "", "{what}: once is enough");
    }
}

#[test]
fn it_is_offered_once_the_last_one_has_ended() {
    let mut ui = after_an_update(&working(BUILDS, None));
    tell(&mut ui, &idle());

    assert!(
        ui.shows("The engine is version 0.0.9, but this is"),
        "{}",
        ui.text()
    );
    assert!(ui.shows(ASKS));
    assert_eq!(ui.bottom(), "", "the question says it all");
    assert_eq!(ui.keys("n"), []);
    assert!(ui.bottom().contains(":shutdown"), "{}", ui.bottom());

    // Not again and again.
    ui.keys("j");
    tell(&mut ui, &working(BUILDS, None));
    tell(&mut ui, &idle());
    assert!(!ui.shows(ASKS));
    assert_eq!(ui.bottom(), "");
}

/// None of these has a program that a restart would end.
#[test]
fn what_only_waits_does_not_hold_up_the_offer() {
    let for_limit = Waiting {
        why: Why::UsageLimit,
        since: now(),
        until: None,
    };
    let waiting = [
        ("for its turn", working(Phase::Queued, None)),
        ("for the user", working(BUILDS, Some(Hold::Paused))),
        ("for GitHub", working(Phase::Checking, None)),
        (
            "for a new limit",
            with_work(working(BUILDS, None), |work| work.wait = Some(for_limit)),
        ),
        (
            "after a failure",
            with_work(working(BUILDS, None), |work| {
                work.trouble = Some("No disk.".into())
            }),
        ),
        (
            "a story that AI wrote",
            story_by_ai(UnsavedStage::AiStopped("Look at it.".into())),
        ),
    ];
    for (what, waiting) in waiting {
        let mut ui = after_an_update(&waiting);
        assert!(ui.shows(ASKS), "{what}: {}", ui.text());
        assert_eq!(ui.keys("y"), [Effect::RestartEngine], "{what}");
    }
}

#[test]
fn without_a_snapshot_nothing_counts_as_idle() {
    // The data from before says that nothing runs, but that was another engine.
    let mut ui = after_an_update(&idle());
    ui.app.on_disconnect();
    ui.app.on_message(welcome(PROTOCOL, "0.0.8", 0));
    assert!(!ui.shows("0.0.8"), "{}", ui.text());

    // Nobody has read yet what agents do by themselves.
    let unread = Snapshot {
        works: None,
        ..quiet_snapshot()
    };
    tell(&mut ui, &unread);
    assert!(!ui.shows("0.0.8"), "{}", ui.text());

    tell(&mut ui, &idle());
    assert!(ui.shows("The engine is version 0.0.8"), "{}", ui.text());
}

#[test]
fn an_agent_that_began_after_the_question_is_not_interrupted() {
    let mut ui = after_an_update(&idle());
    assert!(ui.shows(ASKS));
    tell(&mut ui, &working(BUILDS, None));

    assert_eq!(ui.keys("y"), []);
    assert!(!ui.shows(ASKS), "{}", ui.text());
    assert_eq!(ui.bottom().trim(), WAITS);

    tell(&mut ui, &idle());
    assert!(ui.shows(ASKS), "{}", ui.text());
    assert_eq!(ui.keys("y"), [Effect::RestartEngine]);
}

#[test]
fn an_engine_of_this_version_offers_no_restart() {
    let ui = Ui::showing(idle());
    assert!(!ui.shows(ASKS), "{}", ui.text());
    assert_eq!(ui.bottom(), "");
}

#[test]
fn a_question_about_an_engine_that_is_gone_goes_too() {
    for protocol in [PROTOCOL, PROTOCOL + 1] {
        let mut ui = Ui::fresh();
        ui.app.on_message(welcome(protocol, "0.0.9", 0));
        if protocol == PROTOCOL {
            tell(&mut ui, &idle());
        }
        assert!(ui.shows(ASKS), "{}", ui.text());
        ui.app.on_disconnect();
        ui.app.on_message(same_version());

        assert!(!ui.shows(ASKS), "{}", ui.text());
    }
}

const MAY_WORK: &str = "Agents that work by themselves may be interrupted";

#[test]
fn with_another_protocol_enter_keeps_the_engine() {
    let mut ui = Ui::fresh();
    ui.app.on_message(welcome(PROTOCOL + 1, "0.0.9", 2));
    assert!(
        ui.shows("2 sessions are running and will end."),
        "{}",
        ui.text()
    );
    assert!(ui.shows(MAY_WORK), "{}", ui.text());
    assert!(ui.shows("Enter Keep it and quit"), "{}", ui.text());

    assert_eq!(ui.key(KeyCode::Enter), [Effect::Quit]);
}

/// A click does what the key does.
#[test]
fn the_engine_can_be_kept_with_the_mouse() {
    let mut ui = Ui::fresh();
    ui.app.on_message(welcome(PROTOCOL + 1, "0.0.9", 0));

    assert_eq!(ui.click("Keep it and quit"), [Effect::Quit]);
}

/// Its welcome counts only sessions.
#[test]
fn an_engine_with_another_protocol_never_counts_as_idle() {
    let mut ui = Ui::fresh();
    ui.app.on_message(welcome(PROTOCOL + 1, "0.0.9", 0));
    assert!(ui.shows(MAY_WORK), "{}", ui.text());
    ui.keys("n");

    assert_eq!(ui.keys("r"), []);
    assert!(ui.shows(MAY_WORK), "{}", ui.text());
    ui.keys("n");
    assert_eq!(ui.command(":shutdown"), []);
    assert!(ui.shows(MAY_WORK), "{}", ui.text());
}

/// Enter answers no other question.
#[test]
fn enter_does_not_quit_from_another_question() {
    let mut ui = after_an_update(&idle());
    assert!(!ui.shows("Keep it and quit"), "{}", ui.text());
    assert_eq!(ui.key(KeyCode::Enter), []);
    assert!(ui.shows(ASKS));
}
