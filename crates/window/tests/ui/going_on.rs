//! Going on with an agent that has ended, and what the user hears before one is stopped.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent};
use cruisectl::domain::{
    AgentAnswer, AgentRequest, How, OpenWork, Session, SessionState, Shell, Snapshot,
};
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use insta::assert_snapshot;
use uuid::Uuid;

use super::starting::{answer, asked};
use super::support::*;

const OLD: Uuid = Uuid::from_u128(1);
const NEW: Uuid = Uuid::from_u128(2);
const LOOKING: &str = "Looking whether its work is committed and pushed...";

fn agent(id: Uuid, state: SessionState) -> Session {
    let first = snapshot().sessions.remove(0);
    Session {
        id,
        can_resume: state.is_over(),
        state,
        ..first
    }
}

fn only(sessions: Vec<Session>) -> Snapshot {
    Snapshot {
        sessions,
        ..snapshot()
    }
}

fn agents(snapshot: Snapshot) -> Ui {
    let mut ui = Ui::showing(snapshot);
    ui.size = (100, 30);
    ui.command(":agents");
    ui
}

fn ended() -> SessionState {
    SessionState::Ended(How::EngineStopped)
}

fn running() -> SessionState {
    SessionState::Running { quiet_since: None }
}

fn show(ui: &mut Ui, snapshot: Snapshot) {
    ui.app.on_message(ToUi::Snapshot(Box::new(snapshot)));
}

fn hints(ui: &Ui) -> String {
    ui.hints()
}

/// The number of the question to the engine about going on.
#[track_caller]
fn goes_on(ui: &mut Ui) -> u64 {
    let (ask, request) = asked(&ui.keys("r"));
    assert_eq!(request, AgentRequest::Resume(OLD));
    ask
}

fn terminal_is_open(ui: &mut Ui, session: Uuid) -> bool {
    ui.buffer();
    let told = ui.app.on_tick(now());
    let opens =
        |x: &Effect| matches!(x, Effect::Send(ToEngine::Open { session: s, .. }) if *s == session);
    told.iter().any(opens)
}

#[test]
fn a_key_goes_on_with_an_agent_and_opens_its_terminal() {
    let mut ui = agents(only(vec![agent(OLD, ended())]));
    assert!(hints(&ui).contains("r Go on"), "{}", ui.text());
    let ask = goes_on(&mut ui);
    assert!(ui.shows("Going on with it. This can take a moment."));

    // Not a second time while the engine is at it.
    assert_eq!(ui.keys("r"), []);
    assert!(ui.shows("It is about to go on already."), "{}", ui.text());

    show(
        &mut ui,
        only(vec![
            Session {
                can_resume: false,
                ..agent(OLD, ended())
            },
            agent(NEW, running()),
        ]),
    );
    answer(&mut ui, ask, AgentAnswer::Started(NEW));
    assert!(terminal_is_open(&mut ui, NEW), "{}", ui.text());
    // What is still on its way from the keyboard was meant for something else.
    assert!(ui.shows("i Type"), "{}", ui.text());
    assert!(!ui.shows("TYPING"), "{}", ui.text());
}

/// That can take hours, and nothing else shows it.
#[test]
fn the_user_hears_how_long_the_setup_can_take() {
    let mut ui = agents(only(vec![agent(OLD, ended())]));
    let ask = goes_on(&mut ui);
    answer(&mut ui, ask, AgentAnswer::SetsUp { minutes: 15 });
    assert!(
        ui.shows("The setup may run again first, for up to 15 min."),
        "{}",
        ui.text()
    );
    assert_eq!(ui.keys("r"), [], "it is on its way");
    let effects = ui.app.on_tick(now());
    let sent = effects.iter().filter_map(|effect| match effect {
        Effect::Send(ToEngine::Agent { ask, request, .. }) => Some((*ask, (**request).clone())),
        _ => None,
    });
    let sent: Vec<_> = sent.collect();
    let after = AgentRequest::ResumeAfterSetup {
        session: OLD,
        minutes: 15,
    };
    let [(second, request)] = &sent[..] else {
        panic!("{sent:?}");
    };
    assert_eq!(*request, after);
    assert_eq!(ui.keys("r"), []);

    show(
        &mut ui,
        only(vec![agent(OLD, ended()), agent(NEW, running())]),
    );
    answer(&mut ui, *second, AgentAnswer::Started(NEW));
    assert!(terminal_is_open(&mut ui, NEW), "{}", ui.text());
}

#[test]
fn an_agent_that_waited_for_its_setup_does_not_go_on_without_the_engine() {
    let mut ui = agents(only(vec![agent(OLD, ended())]));
    let ask = goes_on(&mut ui);
    answer(&mut ui, ask, AgentAnswer::SetsUp { minutes: 15 });
    ui.app.on_message(ToUi::Bye);
    let effects = ui.app.on_tick(now());
    let asks = |effect: &Effect| matches!(effect, Effect::Send(ToEngine::Agent { .. }));
    assert!(!effects.iter().any(asks), "{effects:?}");
    ui.size = (160, 30);
    let text = "The engine is gone, so the agent doesn't go on. Try again in a moment.";
    assert!(ui.shows(text), "{}", ui.text());
}

/// Also with little room, where the last hints don't fit.
#[test]
fn a_terminal_that_has_ended_says_how_to_go_on() {
    for size in [(80, 24), (100, 30), (160, 45)] {
        let mut ui = agents(only(vec![agent(OLD, running())]));
        ui.size = size;
        ui.key(KeyCode::Enter);
        ui.buffer();
        ui.app.on_tick(now());
        assert!(!hints(&ui).contains("Go on"), "{}", ui.text());
        ui.app.on_message(ToUi::SessionEnded { session: OLD });
        show(&mut ui, only(vec![agent(OLD, ended())]));
        assert!(hints(&ui).contains("r Go on"), "{}", ui.text());
        goes_on(&mut ui);
    }
}

/// Another agent needs a login at the same time.
#[test]
fn a_terminal_does_not_open_behind_a_question() {
    let other = Uuid::from_u128(9);
    let mut ui = agents(only(vec![agent(OLD, ended()), agent(other, ended())]));
    let ask = goes_on(&mut ui);
    ui.keys("j");
    let (second, request) = asked(&ui.keys("r"));
    assert_eq!(request, AgentRequest::Resume(other));
    ui.keys("k");
    let needs = AgentAnswer::NeedsLogin {
        why: "Log in again.".into(),
        command: "claude".into(),
        notes: Vec::new(),
    };
    answer(&mut ui, second, needs);
    answer(&mut ui, ask, AgentAnswer::Started(NEW));
    assert!(!terminal_is_open(&mut ui, NEW), "{}", ui.text());
    assert!(ui.shows("Log in again."), "{}", ui.text());
}

#[test]
fn the_hint_can_be_clicked() {
    let mut ui = agents(only(vec![agent(OLD, ended())]));
    let (_, request) = asked(&ui.click("Go on"));
    assert_eq!(request, AgentRequest::Resume(OLD));
}

/// Whoever is elsewhere by then stays there.
#[test]
fn an_agent_that_goes_on_takes_nobody_away_from_what_they_do() {
    type Leave = fn(&mut Ui);
    let leaves: [(Leave, bool); 4] = [
        (|ui| drop(ui.command(":board")), true),
        (|ui| drop(ui.keys("j")), true),
        // They cover the message.
        (|ui| drop(ui.keys("?")), false),
        (|ui| drop(ui.keys("/pay")), false),
    ];
    for (leave, is_told) in leaves {
        let others = vec![agent(OLD, ended()), agent(Uuid::from_u128(9), ended())];
        let mut ui = agents(only(others));
        let ask = goes_on(&mut ui);
        leave(&mut ui);
        answer(&mut ui, ask, AgentAnswer::Started(NEW));
        assert!(!terminal_is_open(&mut ui, NEW), "{}", ui.text());
        let text = "The agent goes on with PAY-151. It's in :agents.";
        assert!(ui.shows(text) || !is_told, "{}", ui.text());
    }
}

#[test]
fn what_can_not_go_on_says_why() {
    let shell = Shell {
        id: OLD,
        folder: "/work/api".into(),
        state: SessionState::Finished,
        since: now(),
        notes: Vec::new(),
    };
    let with_shell = Snapshot {
        shells: vec![shell],
        ..only(Vec::new())
    };
    let of_another_kind = Session {
        can_resume: false,
        ..agent(OLD, ended())
    };
    for (snapshot, why) in [
        (only(Vec::new()), "There is nothing to go on with."),
        (with_shell, "A shell can't go on. Open a new one instead."),
        (only(vec![agent(OLD, running())]), "This still runs."),
        (only(vec![of_another_kind]), "This session can't go on."),
    ] {
        let mut ui = agents(snapshot);
        assert!(!hints(&ui).contains("Go on"), "{}", ui.text());
        assert_eq!(ui.keys("r"), []);
        assert!(ui.shows(why), "{}", ui.text());
    }
}

#[test]
fn why_an_agent_does_not_go_on_is_said() {
    let mut ui = agents(only(vec![agent(OLD, ended())]));
    let ask = goes_on(&mut ui);
    answer(
        &mut ui,
        ask,
        AgentAnswer::Failed("The disk is full.".into()),
    );
    let text = "No agent has started for PAY-151. The disk is full.";
    assert!(ui.shows(text), "{}", ui.text());
    // And it can be tried again.
    goes_on(&mut ui);
}

#[test]
fn without_an_answer_it_is_unclear_whether_it_goes_on() {
    let mut ui = agents(only(vec![agent(OLD, ended())]));
    goes_on(&mut ui);
    ui.app.on_disconnect();
    let text = "It's unclear whether an agent has started for PAY-151.";
    assert!(ui.shows(text), "{}", ui.text());
}

#[test]
fn a_missing_login_comes_with_the_command_for_it() {
    let mut ui = agents(only(vec![agent(OLD, ended())]));
    let ask = goes_on(&mut ui);
    let command = "CLAUDE_CONFIG_DIR=/data/claude claude";
    let needs = AgentAnswer::NeedsLogin {
        why: "Claude Code has no login for agents.".into(),
        command: command.into(),
        notes: vec!["Some files are missing.".into()],
    };
    answer(&mut ui, ask, needs);
    assert_snapshot!("going_on_login", ui.text());
    assert_eq!(ui.keys("y"), [Effect::Copy(command.into())]);
    assert!(ui.shows("Copied the command."), "{}", ui.text());
}

/// The question is there at once, with the number of the look.
#[track_caller]
fn asks_to_stop(ui: &mut Ui) -> u64 {
    let (ask, request) = asked(&ui.keys("x"));
    assert_eq!(request, AgentRequest::OpenWork(OLD));
    assert!(ui.shows(LOOKING), "{}", ui.text());
    ask
}

fn stop() -> Effect {
    Effect::Send(ToEngine::StopSession { session: OLD })
}

#[test]
fn before_a_stop_the_user_sees_what_is_not_saved() {
    let open = |files, commits, has_more| {
        AgentAnswer::OpenWork(OpenWork {
            files,
            commits,
            has_more,
            has_repos: false,
        })
    };
    let with_repos = |files| {
        AgentAnswer::OpenWork(OpenWork {
            files,
            has_repos: true,
            ..OpenWork::default()
        })
    };
    let stays = "This stays in its work folder.";
    let more = "It also has commits on other branches or in a stash.";
    let all = "Nothing is left to commit or push.";
    let repos = "It has further worktrees or submodules.";
    let nobody = "Nobody knows whether its work is committed and pushed.";
    let cases: [(_, &[&str], &[&str]); 8] = [
        (
            open(0, 0, false),
            &[all, "Files that Git", "ignores don't count."],
            &[stays, "Not committed", "Not pushed", more, repos],
        ),
        (with_repos(0), &[repos], &[all, stays, more]),
        (
            with_repos(2),
            &["Not committed: 2 changes.", stays, repos],
            &[all, more],
        ),
        (
            open(1, 1, false),
            &["Not committed: 1 change.", "Not pushed: 1 commit.", stays],
            &[all, more],
        ),
        (
            open(3, 0, false),
            &["Not committed: 3 changes.", stays],
            &["Not pushed", all, more],
        ),
        (
            open(0, 2, false),
            &["Not pushed: 2 commits.", stays],
            &["Not committed", all, more],
        ),
        (
            open(0, 0, true),
            &[more, stays],
            &[all, "Not committed", "Not pushed"],
        ),
        (
            AgentAnswer::Failed("The look took too long.".into()),
            &[nobody, "The look took too long."],
            &[all, stays],
        ),
    ];
    for (said, shown, hidden) in cases {
        let mut ui = agents(only(vec![agent(OLD, running())]));
        let ask = asks_to_stop(&mut ui);
        answer(&mut ui, ask, said);
        for part in shown {
            assert!(ui.shows(part), "{part} in {}", ui.text());
        }
        for part in hidden.iter().chain([&LOOKING]) {
            assert!(!ui.shows(part), "{part} in {}", ui.text());
        }
        assert_eq!(ui.keys("y"), [stop()]);
    }
}

#[test]
fn the_question_before_a_stop_looks_like_this() {
    let mut ui = agents(only(vec![agent(OLD, running())]));
    ui.size = (80, 24);
    let ask = asks_to_stop(&mut ui);
    // What it says about this key belongs to the words before the answer.
    ui.keys("x");
    assert!(ui.shows("! Press n, y or Enter."), "{}", ui.text());
    let open = OpenWork {
        files: 3,
        commits: 2,
        has_more: true,
        has_repos: true,
    };
    answer(&mut ui, ask, AgentAnswer::OpenWork(open));
    assert_snapshot!("going_on_stop", ui.text());
}

/// Whoever is in a hurry doesn't have to wait for the look.
#[test]
fn an_agent_can_be_stopped_before_the_look_is_over() {
    let mut ui = agents(only(vec![agent(OLD, running())]));
    let ask = asks_to_stop(&mut ui);
    assert_eq!(ui.keys("y"), [stop()]);
    // Too late, and about nothing that is open.
    let before = ui.text();
    answer(&mut ui, ask, AgentAnswer::Failed("Too late.".into()));
    assert_eq!(ui.text(), before);
}

/// With a long reason, not all of it fits on the screen.
#[test]
fn a_yes_waits_until_the_end_of_the_text_was_on_the_screen() {
    let mut ui = agents(only(vec![agent(OLD, running())]));
    ui.size = (80, 24);
    let ask = asks_to_stop(&mut ui);
    let why = format!("{}The end.", "A long reason. ".repeat(80));
    answer(&mut ui, ask, AgentAnswer::Failed(why));
    assert_eq!(ui.keys("y"), []);
    assert!(!ui.shows("The end."), "{}", ui.text());
    for _ in 0..40 {
        ui.keys("j");
    }
    assert!(ui.shows("The end."), "{}", ui.text());
    assert_eq!(ui.keys("y"), [stop()]);
}

#[test]
fn texts_from_outside_are_cleaned() {
    const BAD: &str = "\u{1b}[31m\u{202e}b\u{e0061}ad";
    let is_clean = |ui: &Ui| {
        let text = ui.text();
        assert!(text.contains("bad"), "{text}");
        assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text:?}");
    };
    let mut ui = agents(only(vec![agent(OLD, running())]));
    let ask = asks_to_stop(&mut ui);
    answer(&mut ui, ask, AgentAnswer::Failed(BAD.into()));
    is_clean(&ui);

    let parts = [[BAD, "", ""], ["", BAD, ""], ["", "", BAD]];
    for [why, command, note] in parts {
        let mut ui = agents(only(vec![agent(OLD, ended())]));
        let ask = goes_on(&mut ui);
        let needs = AgentAnswer::NeedsLogin {
            why: why.into(),
            command: command.into(),
            notes: vec![note.into()],
        };
        answer(&mut ui, ask, needs);
        is_clean(&ui);
    }
}

/// The key was meant for what stood there before.
#[test]
fn a_key_on_its_way_does_not_answer_what_nobody_has_read() {
    let mut ui = agents(only(vec![agent(OLD, running())]));
    let ask = asks_to_stop(&mut ui);
    let open = OpenWork {
        files: 1,
        ..OpenWork::default()
    };
    answer(&mut ui, ask, AgentAnswer::OpenWork(open));
    assert_eq!(ui.blind_key(KeyCode::Char('y')), []);
    ui.buffer();
    assert_eq!(ui.key_after(100, KeyCode::Char('y')), []);
    assert!(ui.shows("Not committed: 1 change."), "{}", ui.text());
    assert_eq!(ui.keys("y"), [stop()]);
}

/// They have read the first text for a while, but not the new one.
#[test]
fn a_key_right_after_a_late_answer_does_not_count_either() {
    let mut ui = agents(only(vec![agent(OLD, running())]));
    let ask = asks_to_stop(&mut ui);
    assert_eq!(ui.key_after(5000, KeyCode::Char('j')), []);
    let open = OpenWork {
        files: 1,
        ..OpenWork::default()
    };
    answer(&mut ui, ask, AgentAnswer::OpenWork(open));
    let later = now() + Duration::from_secs(5);
    ui.buffer_at(later);
    let yes = |ui: &mut Ui, after| {
        let key = KeyEvent::from(KeyCode::Char('y'));
        ui.app.on_key(key, later + Duration::from_millis(after))
    };
    assert_eq!(yes(&mut ui, 100), []);
    assert_eq!(yes(&mut ui, 1000), [stop()]);
}

#[test]
fn only_the_look_that_was_asked_for_counts() {
    let mut ui = agents(only(vec![agent(OLD, running())]));
    let first = asks_to_stop(&mut ui);
    ui.keys("n");
    let second = asks_to_stop(&mut ui);
    answer(&mut ui, first, AgentAnswer::Failed("Too old.".into()));
    assert!(ui.shows(LOOKING), "{}", ui.text());
    answer(&mut ui, second, AgentAnswer::OpenWork(OpenWork::default()));
    assert!(ui.shows("Nothing is left to commit or push."));
}

#[test]
fn without_the_engine_nothing_is_asked() {
    let mut ui = agents(only(vec![agent(OLD, running())]));
    ui.app.on_disconnect();
    assert_eq!(ui.keys("x"), []);
    assert!(!ui.shows("Please confirm"), "{}", ui.text());

    // With the question open, nobody could stop anything either.
    let mut ui = agents(only(vec![agent(OLD, running())]));
    let ask = asks_to_stop(&mut ui);
    ui.app.on_disconnect();
    assert!(!ui.shows("Please confirm"), "{}", ui.text());
    answer(&mut ui, ask, AgentAnswer::Failed("Too late.".into()));
    assert!(!ui.shows("Too late."), "{}", ui.text());
}

#[test]
fn the_question_goes_when_the_agent_ends_by_itself() {
    let mut ui = agents(only(vec![agent(OLD, running())]));
    asks_to_stop(&mut ui);
    show(&mut ui, only(vec![agent(OLD, running())]));
    assert!(ui.shows(LOOKING), "it still runs");
    show(&mut ui, only(vec![agent(OLD, SessionState::Finished)]));
    assert!(!ui.shows("Please confirm"), "{}", ui.text());
    assert!(ui.shows("has ended."), "{}", ui.text());
}
