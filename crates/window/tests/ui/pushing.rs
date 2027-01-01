//! Pushing the branch of an agent that has ended. The user sees first what would go to GitHub.

use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use cruisectl::domain::weakened::WeakChange;
use cruisectl::domain::{
    AgentAnswer, AgentRequest, How, PushOrder, Session, SessionState, Sha, Shell, Snapshot, ToPush,
};
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use insta::assert_snapshot;
use uuid::Uuid;

use super::settling::{check, workflow};
use super::starting::{answer, asked};
use super::support::*;

const ID: Uuid = Uuid::from_u128(1);
const BRANCH: &str = "feat/PAY-1-pay-by-card";
const STEP: &str = "Push: cruisectl gets the newest commits from GitHub, since 14:03.";

fn session(state: SessionState) -> Session {
    let first = snapshot().sessions.remove(0);
    Session {
        id: ID,
        can_resume: state.is_over(),
        state,
        notes: Vec::new(),
        ..first
    }
}

fn ended() -> Session {
    session(SessionState::Ended(How::EngineStopped))
}

fn running() -> Session {
    session(SessionState::Running { quiet_since: None })
}

fn with(sessions: Vec<Session>) -> Snapshot {
    Snapshot {
        sessions,
        ..snapshot()
    }
}

fn agents(session: Session) -> Ui {
    let mut ui = Ui::showing(with(vec![session]));
    ui.size = (80, 24);
    ui.command(":agents");
    ui
}

fn facts(weakened: Vec<WeakChange>) -> ToPush {
    ToPush {
        repo: "acme/pay".into(),
        branch: BRANCH.into(),
        commit: Sha("a".repeat(40)),
        titles: vec!["feat: pay by card".into(), "test: pay by card".into()],
        commits: 2,
        files: 0,
        weakened,
        folder: "/works/pay".into(),
        is_again: false,
    }
}

fn to_push(facts: &ToPush) -> AgentAnswer {
    AgentAnswer::ToPush(Box::new(facts.clone()))
}

/// The page, with what the engine has found.
fn page(facts: &ToPush) -> Ui {
    let mut ui = agents(ended());
    let (ask, request) = asked(&ui.keys("p"));
    assert_eq!(request, AgentRequest::LookAtPush(ID));
    answer(&mut ui, ask, to_push(facts));
    ui
}

/// In a small window, the end of it is further down.
fn read(ui: &mut Ui) {
    for _ in 0..12 {
        ui.key(KeyCode::PageDown);
        ui.buffer();
    }
}

fn order(facts: &ToPush, reason: Option<&str>) -> AgentRequest {
    AgentRequest::Push(Box::new(PushOrder {
        session: ID,
        commit: facts.commit.clone(),
        weakened: facts.weak_ids(),
        is_again: facts.is_again,
        reason: reason.map(Into::into),
    }))
}

fn to_agents(effects: &[Effect]) -> usize {
    let is_one = |x: &&Effect| matches!(x, Effect::Send(ToEngine::Agent { .. }));
    effects.iter().filter(is_one).count()
}

#[test]
fn a_key_shows_what_a_push_would_send_and_only_a_yes_sends_it() {
    let facts = ToPush {
        files: 3,
        ..facts(Vec::new())
    };
    let mut ui = page(&facts);
    assert_snapshot!("push", ui.text());

    let (ask, request) = asked(&ui.keys("y"));
    assert_eq!(request, order(&facts, None));
    assert_eq!(to_agents(&ui.keys("y")), 0, "it is on its way");
    let pushed = AgentAnswer::Pushed {
        branch: BRANCH.into(),
        commits: 2,
    };
    answer(&mut ui, ask, pushed);
    assert!(
        ui.shows("Pushed 2 commits to feat/PAY-1-pay-by-card."),
        "{}",
        ui.text()
    );
    assert!(!ui.shows("feat: pay by card"), "{}", ui.text());
}

#[test]
fn after_a_lost_answer_the_page_says_first_what_another_push_can_bring_back() {
    let facts = ToPush {
        is_again: true,
        ..facts(Vec::new())
    };
    let mut ui = page(&facts);
    assert_snapshot!("push_again", ui.text());

    let (_, request) = asked(&ui.keys("y"));
    assert_eq!(request, order(&facts, None));
}

/// It can take minutes until the engine knows what there is.
#[test]
fn while_the_engine_looks_the_page_says_which_step_runs() {
    let mut ui = agents(ended());
    let (ask, _) = asked(&ui.keys("p"));
    assert!(ui.shows("Nothing is pushed yet."), "{}", ui.text());
    let session = Session {
        notes: vec!["Older.".into(), STEP.into()],
        ..ended()
    };
    let news = with(vec![session]);
    ui.app.on_message(ToUi::Snapshot(Box::new(news)));
    assert!(ui.shows(STEP), "{}", ui.text());
    assert_eq!(to_agents(&ui.keys("y")), 0, "nobody knows what it would be");

    // Whoever closes it wants nothing any more.
    ui.key(KeyCode::Esc);
    answer(&mut ui, ask, to_push(&facts(Vec::new())));
    assert!(!ui.shows("test: pay by card"), "{}", ui.text());
}

#[test]
fn weakened_checks_come_first_and_need_a_reason() {
    let facts = facts(vec![check("c1", "pays_in_yen")]);
    let mut ui = page(&facts);
    assert_snapshot!("push_weakened", ui.text());
    assert_eq!(to_agents(&ui.keys("y")), 0);

    read(&mut ui);
    ui.keys("a");
    for nothing in ["", "  ", "..."] {
        ui.keys(nothing);
        assert_eq!(to_agents(&ui.ctrl('s')), 0, "{nothing:?}");
    }
    assert!(ui.shows("Write why this is fine."), "{}", ui.text());
    assert!(
        ui.shows("Your reason stays on this computer"),
        "{}",
        ui.text()
    );
    ui.keys("y is not a key here");
    assert_snapshot!("push_reason", ui.text());
    let (_, request) = asked(&ui.ctrl('s'));
    assert_eq!(request, order(&facts, Some("...y is not a key here")));
}

/// Some terminals keep Ctrl+s for themselves.
#[test]
fn the_last_row_sends_the_reason_too() {
    let facts = facts(vec![check("c1", "pays_in_yen")]);
    let mut ui = page(&facts);
    read(&mut ui);
    ui.keys("aFine");
    ui.key(KeyCode::Tab);
    let (_, request) = asked(&ui.key(KeyCode::Enter));
    assert_eq!(request, order(&facts, Some("Fine")));
}

#[test]
fn a_reason_that_is_too_long_is_not_sent() {
    let mut ui = page(&facts(vec![check("c1", "pays_in_yen")]));
    read(&mut ui);
    ui.keys("a");
    ui.app.on_paste(&"a".repeat(301));
    assert_eq!(to_agents(&ui.ctrl('s')), 0);
    assert!(ui.shows("at most 300 characters"), "{}", ui.text());
    ui.key(KeyCode::Backspace);
    assert_eq!(to_agents(&ui.ctrl('s')), 1);
}

/// Otherwise the last of many would never have been on the screen.
#[test]
fn all_of_it_has_to_be_read_before_a_yes() {
    let many = ToPush {
        titles: (0..20)
            .map(|number| format!("feat: part {number}"))
            .collect(),
        commits: 26,
        ..facts(Vec::new())
    };
    for (facts, key) in [
        (many, "y"),
        (facts(vec![check("c1", "one"), workflow(40)]), "a"),
    ] {
        let mut ui = page(&facts);
        let push = |ui: &mut Ui| match key {
            "a" => {
                ui.keys("a");
                ui.app.on_paste("Fine");
                ui.ctrl('s')
            }
            _ => ui.keys("y"),
        };
        assert_eq!(to_agents(&push(&mut ui)), 0, "{}", ui.text());
        assert!(ui.shows("Read it to the end first."), "{}", ui.text());
        read(&mut ui);
        if key == "y" {
            assert!(ui.shows("And 6 more."), "{}", ui.text());
        }
        let sent = if key == "a" {
            ui.ctrl('s')
        } else {
            ui.keys("y")
        };
        assert_eq!(to_agents(&sent), 1, "{}", ui.text());
    }
}

/// The engine looks again right before the push.
#[test]
fn if_there_is_something_else_by_then_it_is_shown_and_the_reason_stays() {
    let mut ui = page(&facts(vec![check("c1", "pays_in_yen")]));
    read(&mut ui);
    ui.keys("a");
    ui.app.on_paste("Nobody pays in yen");
    let (ask, _) = asked(&ui.ctrl('s'));
    let now = ToPush {
        commit: Sha("b".repeat(40)),
        ..facts(vec![check("c1", "pays_in_yen"), workflow(40)])
    };
    answer(&mut ui, ask, to_push(&now));
    assert!(
        ui.shows("Something else would be pushed now."),
        "{}",
        ui.text()
    );
    assert!(ui.shows("Nobody pays in yen"), "{}", ui.text());
    ui.key(KeyCode::Left);
    assert!(
        ui.shows("Something else would be pushed now."),
        "it stays for who types on: {}",
        ui.text()
    );
    assert_eq!(to_agents(&ui.ctrl('s')), 0, "nobody has read it yet");
    read(&mut ui);
    let (_, request) = asked(&ui.ctrl('s'));
    assert_eq!(request, order(&now, Some("Nobody pays in yen")));
}

/// The next letter would be typed into a field that nobody needs any more.
#[test]
fn if_nothing_is_weakened_any_more_a_yes_is_enough() {
    let mut ui = page(&facts(vec![check("c1", "pays_in_yen")]));
    read(&mut ui);
    ui.keys("a");
    ui.app.on_paste("Nobody pays in yen");
    let (ask, _) = asked(&ui.ctrl('s'));
    let now = facts(Vec::new());
    answer(&mut ui, ask, to_push(&now));
    assert!(!ui.shows("Nobody pays in yen"), "{}", ui.text());
    let (_, request) = asked(&ui.keys("y"));
    assert_eq!(request, order(&now, None));
}

/// The second `y` of a quick hand was meant for what was there before.
#[test]
fn a_yes_right_after_something_new_does_not_count() {
    let old = facts(Vec::new());
    let new = ToPush {
        commit: Sha("b".repeat(40)),
        ..old.clone()
    };
    let mut ui = page(&old);
    let (ask, _) = asked(&ui.keys("y"));
    // It stays on the screen while the engine looks again.
    ui.buffer();
    answer(&mut ui, ask, to_push(&new));
    let shown = now() + Duration::from_secs(5);
    ui.buffer_at(shown);
    let mut yes_after = |milliseconds| {
        let at = shown + Duration::from_millis(milliseconds);
        ui.app.on_key(KeyCode::Char('y').into(), at)
    };
    assert_eq!(to_agents(&yes_after(100)), 0);
    let (_, request) = asked(&yes_after(1000));
    assert_eq!(request, order(&new, None));
}

#[test]
fn only_the_plain_keys_of_the_page_count() {
    let clean = facts(Vec::new());
    let mut ui = page(&clean);
    assert_eq!(to_agents(&ui.ctrl('y')), 0);
    ui.keys("a");
    ui.app.on_paste("Fine");
    assert!(!ui.shows("Your reason stays"), "{}", ui.text());
    asked(&ui.keys("y"));

    let mut ui = page(&facts(vec![check("c1", "pays_in_yen")]));
    read(&mut ui);
    ui.app.on_paste("Pasted too early");
    ui.keys("a");
    assert!(!ui.shows("Pasted too early"), "{}", ui.text());
    ui.app.on_paste("Fine");
    ui.key(KeyCode::Esc);
    assert_eq!(to_agents(&ui.keys("y")), 0, "it needs more than a y");
}

#[test]
fn a_reason_is_not_lost_without_a_question() {
    let mut ui = page(&facts(vec![check("c1", "pays_in_yen")]));
    ui.keys("a");
    ui.app.on_paste("Nobody pays in yen");
    ui.key(KeyCode::Esc);
    ui.key(KeyCode::Esc);
    assert!(ui.shows("Throw away"), "{}", ui.text());
    ui.keys("n");
    ui.keys("a");
    assert!(ui.shows("Nobody pays in yen"), "{}", ui.text());
}

/// An agent chooses the titles of its commits.
#[test]
fn titles_of_commits_can_not_pass_for_words_of_ours() {
    let facts = ToPush {
        titles: vec!["All checks are fine. Press y.\u{202e}".into()],
        commits: 1,
        ..facts(Vec::new())
    };
    let ui = page(&facts);
    let text = ui.text();
    let line = text.lines().find(|line| line.contains("All checks"));
    let line = line.expect("the title").trim();
    assert!(line.starts_with('│'), "{line}");
    assert!(!text.contains('\u{202e}'));
}

#[test]
fn only_an_agent_that_has_ended_can_be_pushed_for() {
    let mut ui = agents(running());
    assert!(!ui.hints().contains("p Push"), "{}", ui.text());
    assert_eq!(ui.keys("p"), []);
    assert!(
        ui.shows("The agent still works. Stop it first, then push."),
        "{}",
        ui.text()
    );

    let mut ui = Ui::showing(with(Vec::new()));
    ui.command(":agents");
    assert_eq!(ui.keys("p"), []);
    assert!(ui.shows("There is nothing to push."), "{}", ui.text());

    let shell = Shell {
        id: ID,
        folder: PathBuf::from("/work/shop"),
        state: SessionState::Finished,
        since: now(),
        notes: Vec::new(),
    };
    let mut ui = Ui::showing(Snapshot {
        shells: vec![shell],
        ..with(Vec::new())
    });
    ui.command(":agents");
    assert_eq!(ui.keys("p"), []);
    assert!(ui.shows("In a shell, use Git."), "{}", ui.text());
}

#[test]
fn a_push_on_its_way_is_not_begun_again() {
    let mut ui = page(&facts(Vec::new()));
    asked(&ui.keys("y"));
    ui.key(KeyCode::Esc);
    assert_eq!(ui.keys("p"), []);
    assert!(ui.shows("It is on its way already."), "{}", ui.text());
}

/// The page was closed and opened again while the engine looked.
#[test]
fn an_answer_is_for_the_page_that_has_asked() {
    let why = "Git can't reach GitHub.";
    for first_fails in [true, false] {
        let mut ui = agents(ended());
        let (old, _) = asked(&ui.keys("p"));
        ui.key(KeyCode::Esc);
        // It has only looked, so nothing is on its way.
        let (new, request) = asked(&ui.keys("p"));
        assert_eq!(request, AgentRequest::LookAtPush(ID));
        if first_fails {
            answer(&mut ui, old, AgentAnswer::Failed(why.into()));
            assert!(!ui.shows(why), "{}", ui.text());
            assert!(ui.shows("Nothing is pushed yet."), "{}", ui.text());
        }
        answer(&mut ui, new, to_push(&facts(Vec::new())));
        assert!(ui.shows("feat: pay by card"), "{}", ui.text());
        asked(&ui.keys("y"));
    }
}

#[test]
fn without_the_engine_nothing_is_asked_or_pushed() {
    let mut ui = agents(ended());
    ui.app.on_disconnect();
    assert_eq!(ui.keys("p"), []);
    assert!(!ui.shows("Push the branch"), "{}", ui.text());

    let mut ui = page(&facts(Vec::new()));
    ui.app.on_disconnect();
    assert_eq!(to_agents(&ui.keys("y")), 0);
    assert!(ui.shows("feat: pay by card"), "{}", ui.text());

    // Nobody will say any more what a push would send.
    let mut ui = agents(ended());
    asked(&ui.keys("p"));
    assert!(ui.shows("Nothing is pushed yet."), "{}", ui.text());
    ui.app.on_disconnect();
    assert!(!ui.shows("Push the branch"), "{}", ui.text());
}

#[test]
fn a_look_that_fails_says_why() {
    let mut ui = agents(ended());
    let (ask, _) = asked(&ui.keys("p"));
    let why = "Git can't reach GitHub.";
    answer(&mut ui, ask, AgentAnswer::Failed(why.into()));
    assert!(ui.shows(why), "{}", ui.text());
    assert!(!ui.shows("Nothing is pushed yet."), "{}", ui.text());

    // Whoever has closed the page doesn't want to know any more.
    let mut ui = agents(ended());
    let (ask, _) = asked(&ui.keys("p"));
    ui.key(KeyCode::Esc);
    answer(&mut ui, ask, AgentAnswer::Failed(why.into()));
    assert!(!ui.shows(why), "{}", ui.text());
    asked(&ui.keys("p"));
}

#[test]
fn after_a_push_that_fails_the_reason_is_still_there() {
    let mut ui = page(&facts(vec![check("c1", "pays_in_yen")]));
    read(&mut ui);
    ui.keys("a");
    ui.app.on_paste("Nobody pays in yen");
    let (ask, _) = asked(&ui.ctrl('s'));
    // It goes on without the page.
    ui.key(KeyCode::Esc);
    assert!(!ui.shows("Nobody pays in yen"), "{}", ui.text());
    answer(&mut ui, ask, AgentAnswer::Failed("GitHub says no.".into()));
    assert!(ui.shows("Nobody pays in yen"), "{}", ui.text());
    ui.key(KeyCode::Esc);
    assert_eq!(to_agents(&ui.ctrl('s')), 0);
    assert!(ui.shows("a Accept"), "{}", ui.text());

    let mut ui = page(&facts(Vec::new()));
    let (ask, _) = asked(&ui.keys("y"));
    answer(&mut ui, ask, AgentAnswer::Failed("GitHub says no.".into()));
    assert!(ui.shows("GitHub says no."), "{}", ui.text());
}

#[test]
fn a_push_that_nobody_answers_any_more_is_unclear() {
    let mut ui = page(&facts(Vec::new()));
    asked(&ui.keys("y"));
    ui.app.on_disconnect();
    assert!(
        ui.shows("It's unclear whether the branch was pushed"),
        "{}",
        ui.text()
    );
}

#[test]
fn all_of_it_works_with_the_mouse() {
    let facts = facts(vec![check("c1", "pays_in_yen")]);
    let mut ui = agents(ended());
    let (ask, request) = asked(&ui.click("Push"));
    assert_eq!(request, AgentRequest::LookAtPush(ID));
    answer(&mut ui, ask, to_push(&facts));
    while ui.shows("Read on") {
        ui.click("Read on");
    }
    ui.click("Accept");
    ui.app.on_paste("Fine");
    let (_, request) = asked(&ui.click("Ctrl+s Push"));
    assert_eq!(request, order(&facts, Some("Fine")));
}

/// Whoever has just read what the agent said last wants to push from there.
#[test]
fn a_terminal_that_has_ended_offers_the_push() {
    let mut ui = agents(running());
    ui.size = (100, 30);
    ui.key(KeyCode::Enter);
    ui.buffer();
    ui.app.on_tick(now());
    assert!(!ui.hints().contains("p Push"), "{}", ui.text());
    ui.app.on_message(ToUi::SessionEnded { session: ID });
    let news = with(vec![ended()]);
    ui.app.on_message(ToUi::Snapshot(Box::new(news)));
    assert!(ui.hints().contains("p Push"), "{}", ui.text());
    let (_, request) = asked(&ui.keys("p"));
    assert_eq!(request, AgentRequest::LookAtPush(ID));
}

/// Everything that moves on other pages.
#[test]
fn the_keys_for_moving_work_as_everywhere() {
    let checks = (0..9).map(|number| check(&format!("c{number}"), &format!("test_{number}")));
    let mut ui = page(&facts(checks.collect()));
    let is_at_end = |ui: &mut Ui| ui.shows("test: pay by card");
    let is_at_start = |ui: &mut Ui| ui.shows("The branch weakens 9 checks");
    assert!(is_at_start(&mut ui) && !is_at_end(&mut ui), "{}", ui.text());
    let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let shift = KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT);
    for (to_end, to_start) in [
        (KeyCode::Char('G').into(), KeyCode::Char('g').into()),
        (shift, KeyCode::Home.into()),
        (KeyCode::End.into(), KeyCode::Home.into()),
    ] {
        ui.app.on_key(to_end, now());
        assert!(is_at_end(&mut ui), "{to_end:?}: {}", ui.text());
        ui.app.on_key(to_start, now());
        assert!(is_at_start(&mut ui), "{to_start:?}: {}", ui.text());
    }

    ui.app.on_key(ctrl('d'), now());
    assert!(!is_at_start(&mut ui), "{}", ui.text());
    assert!(!is_at_end(&mut ui), "{}", ui.text());
    ui.app.on_key(ctrl('u'), now());
    assert!(is_at_start(&mut ui), "{}", ui.text());
    ui.app.on_key(ctrl('g'), now());
    ui.app.on_key(KeyCode::End.into(), now());
    ui.app.on_key(ctrl('g'), now());
    assert!(is_at_end(&mut ui), "only half a page has a key with Ctrl");
}

/// Whoever is used to other questions presses `Enter` or `y`.
#[test]
fn a_key_that_does_nothing_here_names_the_right_one() {
    for (facts, keys, says) in [
        (facts(Vec::new()), "\na", "Press y to push."),
        (
            facts(vec![check("c1", "pays_in_yen")]),
            "\ny",
            "Press a to accept it. Then write why.",
        ),
    ] {
        for key in keys.chars() {
            let mut ui = page(&facts);
            read(&mut ui);
            assert!(!ui.shows(says));
            let code = if key == '\n' {
                KeyCode::Enter
            } else {
                KeyCode::Char(key)
            };
            assert_eq!(to_agents(&ui.key(code)), 0, "{key:?}");
            assert!(ui.shows(says), "{key:?}: {}", ui.text());
            ui.keys("k");
            assert!(!ui.shows(says), "{key:?}: {}", ui.text());
        }
    }
}

/// A later push of something harmless asks about them again.
#[test]
fn the_branch_weakens_the_checks_and_not_this_push() {
    let two = vec![check("c1", "one"), workflow(3)];
    for (weakened, says) in [
        (
            two.clone(),
            "The branch weakens 2 checks, compared with the main branch.",
        ),
        (
            two[..1].to_vec(),
            "The branch weakens a check, compared with the main branch.",
        ),
    ] {
        let ui = page(&facts(weakened));
        assert!(ui.shows(says), "{}", ui.text());
        assert!(!ui.shows("This push"), "{}", ui.text());
    }
}

#[test]
fn a_push_on_its_way_says_nothing_about_another_branch() {
    let other = Uuid::from_u128(2);
    let second = Session {
        id: other,
        ..ended()
    };
    let mut ui = Ui::showing(with(vec![ended(), second]));
    ui.size = (80, 24);
    ui.command(":agents");
    let (ask, request) = asked(&ui.keys("p"));
    answer(&mut ui, ask, to_push(&facts(Vec::new())));
    asked(&ui.keys("y"));
    ui.key(KeyCode::Esc);
    ui.keys("j");
    let (_, next) = asked(&ui.keys("p"));
    let both = [request, next];
    assert!(both.contains(&AgentRequest::LookAtPush(ID)), "{both:?}");
    assert!(both.contains(&AgentRequest::LookAtPush(other)), "{both:?}");
}
