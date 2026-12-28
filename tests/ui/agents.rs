//! The list of what runs in terminals.

use std::path::PathBuf;

use cruisectl::domain::*;
use cruisectl::protocol::ToEngine;
use cruisectl::ui::app::Effect;
use uuid::Uuid;

use super::detail_support::*;
use super::split_support::Split;
use super::support::*;

fn agents(snapshot: Snapshot, size: (u16, u16)) -> Ui {
    let mut ui = Ui::showing(snapshot);
    ui.size = size;
    ui.command(":agents");
    ui
}

fn shell(id: u128, folder: &str, state: SessionState) -> Shell {
    Shell {
        id: Uuid::from_u128(id),
        folder: PathBuf::from(folder),
        state,
        since: now(),
        notes: Vec::new(),
    }
}

const QUIET: SessionState = SessionState::Running { quiet_since: None };

#[test]
fn everything_that_runs_is_listed_with_its_state_and_age() {
    let s = with(|s| {
        session_in(s, 151).state = SessionState::Waiting(Why::asks("Which one?"));
        s.shells.push(shell(1, "/work/shop/api", QUIET));
        s.shells.push(shell(2, "/work/old", SessionState::Finished));
    });
    let ui = agents(s, (100, 30));
    let text = ui.text();
    let line = |part: &str| {
        let found = text.lines().find(|line| line.contains(part));
        found
            .unwrap_or_else(|| panic!("no {part} in\n{text}"))
            .to_string()
    };

    assert!(line("PAY-151").contains("claude"), "{text}");
    assert!(line("PAY-151").contains("asks you"), "{text}");
    assert!(line("PAY-151").ends_with("12m"), "{text}");
    assert!(line("/work/shop/api").contains("shell"), "{text}");
    assert!(line("/work/shop/api").contains("running"), "{text}");
    let place = |part: &str| text.find(part).unwrap_or_else(|| panic!("no {part}"));
    assert!(place("Needs you") < place("PAY-151"));
    assert!(place("PAY-151") < place("Running"));
    assert!(place("Ended") < place("/work/old"));
    // What the one under the cursor wants.
    assert!(text.contains("Which one?"), "{text}");
}

#[test]
fn an_agent_with_a_usage_limit_says_how_it_goes_on() {
    let by_itself = "goes on by itself after that";
    let by_user = "tell the agent in its terminal to go on. It may show a menu there first.";
    for (goes_on, group, other, next) in [
        (true, "Running", "Needs you", by_itself),
        (false, "Needs you", "Running", by_user),
    ] {
        let s = with(|s| {
            s.sessions.retain(|session| session.story.0 == "PAY-151");
            session_in(s, 151).state = limited(goes_on);
        });
        let ui = agents(s, (200, 30));
        let text = ui.text();
        let line = text.lines().find(|line| line.contains("PAY-151"));
        assert!(line.expect("a line").contains("usage limit"), "{text}");
        let place = |part: &str| {
            text.find(part)
                .unwrap_or_else(|| panic!("no {part}: {text}"))
        };
        let (own, other) = (place(group), place(other));
        let is_there = own < place("PAY-151") && !(own < other && other < place("PAY-151"));
        assert!(is_there, "{text}");
        assert!(text.contains("resets 3pm. "), "{text}");
        assert!(text.contains(next), "{text}");
    }
}

#[test]
fn a_note_of_the_engine_is_shown() {
    let note = "Too many files to watch, so \"stalled\" can be wrong.";
    let s = with(|s| {
        s.sessions.clear();
        let mut shell = shell(1, "/work/api", QUIET);
        shell.notes.push(note.into());
        s.shells.push(shell);
    });
    assert!(agents(s, (80, 24)).shows(note));
}

#[test]
fn the_choice_stays_with_its_session() {
    let mut ui = agents(snapshot(), (80, 24));
    ui.keys("j");
    let chosen = |ui: &mut Ui| {
        let effects = ui.keys("x");
        let stops = |x: &Effect| matches!(x, Effect::Send(ToEngine::StopSession { .. }));
        assert!(!effects.iter().any(stops), "it asks first");
        let text = ui.text();
        ui.key(ESC);
        let line = text.lines().find(|line| line.contains("Stop "));
        line.map(str::to_string)
    };
    let before = chosen(&mut ui);
    assert!(before.is_some(), "{}", ui.text());
    show(&mut ui, with(|s| s.sessions.reverse()));
    assert_eq!(chosen(&mut ui), before);
}

#[test]
fn stopping_asks_first_and_names_what_ends() {
    let s = with(|s| {
        s.sessions.clear();
        s.shells.push(shell(1, "/work/api", QUIET));
    });
    let mut ui = agents(s, (80, 24));
    assert_eq!(ui.keys("x"), []);
    assert!(ui.shows("Stop shell in api?"), "{}", ui.text());

    let stop = ToEngine::StopSession {
        session: Uuid::from_u128(1),
    };
    assert_eq!(ui.keys("y"), [Effect::Send(stop)]);
}

#[test]
fn what_has_ended_cannot_be_stopped() {
    let s = with(|s| {
        s.sessions.clear();
        s.shells.push(shell(1, "/work/api", SessionState::Finished));
    });
    let mut ui = agents(s, (80, 24));
    assert!(!hints(&ui).contains("Stop"), "{}", hints(&ui));
    ui.keys("x");
    assert!(ui.shows("This has ended already."), "{}", ui.text());
}

#[test]
fn the_story_of_a_session_opens_with_a_key_of_its_own() {
    let mut ui = agents(snapshot(), (80, 24));
    ui.keys("gs");
    assert!(ui.shows("1 Overview"), "{}", ui.text());
    assert!(ui.shows("PAY-151  Add rate limit"));
    ui.key(ESC);
    assert!(ui.shows("Needs you"), "{}", ui.text());
}

#[test]
fn a_session_without_its_story_opens_the_pull_request() {
    let s = with(|s| {
        s.stories.clear();
        s.sessions.retain(|session| session.story.0 == "PAY-142");
    });
    let mut ui = agents(s, (80, 24));
    assert!(ui.shows("PAY-142"), "{}", ui.text());
    ui.keys("gs");

    assert!(ui.shows("#88  Retry failed webhooks"), "{}", ui.text());
}

#[test]
fn the_filter_leaves_matching_sessions() {
    let mut ui = agents(snapshot(), (160, 45));
    ui.keys("/copil");
    ui.key(ENTER);
    assert!(ui.shows("PAY-148") && !ui.shows("PAY-151"), "{}", ui.text());
    assert!(ui.shows("Filter: copil"));

    ui.keys("/nobody");
    assert!(ui.shows("Nothing matches \"nobody\"."), "{}", ui.text());
    ui.key(ESC);
    assert!(ui.shows("PAY-151"));
}

#[test]
fn without_sessions_it_says_how_to_open_a_shell() {
    let mut ui = agents(quiet_snapshot(), (80, 24));
    assert!(ui.shows("Type :shell to open a shell."), "{}", ui.text());
    let before = body(&ui);
    ui.keys("jG");
    ui.key(ENTER);

    assert_eq!(body(&ui), before);
}

/// The user is on the right screen already.
#[test]
fn an_empty_list_says_that_there_is_nothing_to_stop() {
    let mut ui = agents(quiet_snapshot(), (80, 24));
    ui.keys("x");
    assert_eq!(ui.bottom(), " There is nothing to stop.");
    ui.keys("gs");
    assert_eq!(ui.bottom(), " There is no story to open.");
}

#[test]
fn a_name_of_the_outside_cannot_reach_the_terminal() {
    let s = with(|s| {
        s.sessions.clear();
        s.shells.push(shell(1, "/work/\u{1b}[31mred", QUIET));
    });
    let ui = agents(s, (80, 24));
    assert!(ui.shows("/work/") && !ui.shows("\u{1b}"), "{}", ui.text());
}

fn account(site: &str, email: &str) -> JiraAccount {
    JiraAccount {
        site: site.into(),
        email: email.into(),
        board: cruisectl::domain::BoardId::Jira(7),
    }
}

/// Both sites have a story with this key.
#[test]
fn a_session_of_another_site_is_listed_with_it_and_belongs_to_no_story() {
    let s = with(|s| {
        s.account = Some(account("shop.example", "alex@shop.example"));
        s.sessions.retain(|x| x.story.0 == "PAY-151");
        s.sessions[0].account = Some(account("other.example", "alex@shop.example"));
    });

    let mut ui = agents(s.clone(), (100, 30));
    assert!(ui.shows("PAY-151 at other.example"), "{}", ui.text());
    assert!(!ui.shows("Add rate limit"), "{}", ui.text());
    ui.keys("gs");
    assert!(!ui.shows("1 Overview"), "{}", ui.text());

    let text = "No agent works on this story.";
    assert!(tab(s.clone(), story(151), "3").shows(text));
    let mut ui = Ui::showing(s);
    ui.size = (160, 50);
    ui.command(":board");
    assert!(
        ui.shows("PAY-151") && !ui.shows("claude works"),
        "{}",
        ui.text()
    );
}

#[test]
fn a_session_of_another_login_says_whose_it_is_and_belongs_to_its_story() {
    let s = with(|s| {
        s.account = Some(account("shop.example", "alex@shop.example"));
        s.sessions.retain(|x| x.story.0 == "PAY-151");
        s.sessions[0].account = Some(account("Shop.Example", "sam@shop.example"));
    });

    let mut ui = agents(s, (100, 30));

    assert!(
        ui.shows("PAY-151 as sam@shop.example  Add rate"),
        "{}",
        ui.text()
    );
    ui.keys("gs");
    assert!(ui.shows("1 Overview"), "{}", ui.text());
}

/// Two agents ask, so the first row belongs to the wrong one for one of their stories.
fn two_ask() -> Snapshot {
    with(|s| {
        for number in [151, 148] {
            let text = format!("A question about PAY-{number}?");
            session_in(s, number).state = SessionState::Waiting(Why::asks(&text));
        }
    })
}

/// The tab of the agent on the page of its story, from the board.
fn agent_of(ui: &mut Ui, number: u32) {
    ui.command(":board");
    ui.keys(&format!("/PAY-{number}"));
    ui.key(ENTER);
    ui.key(ENTER);
    ui.keys("3");
    let hints = ui.hints();
    let step = " ga Go to the terminals   ";
    assert!(hints.starts_with(step), "{}", ui.text());
}

fn is_at(ui: &mut Ui, number: u32, other: u32) {
    let question = |number| format!("A question about PAY-{number}?");
    assert!(ui.shows(&question(number)), "{number}: {}", ui.text());
    assert!(!ui.shows(&question(other)), "{number}: {}", ui.text());
    assert!(ui.hints().starts_with(" i Answer it   "), "{}", ui.hints());
    let effects = ui.keys("i");
    drop(effects);
    let opened = ui
        .app
        .on_tick(now())
        .into_iter()
        .find_map(|effect| match effect {
            Effect::Send(ToEngine::Open { session, .. }) => Some(session),
            _ => None,
        });
    let mut s = two_ask();
    assert_eq!(opened, Some(session_in(&mut s, number).id));
}

/// Else the user would answer the wrong one, and a yes can run a command.
#[test]
fn from_a_story_the_agents_open_at_its_own() {
    for (number, other) in [(151, 148), (148, 151)] {
        for is_click in [false, true] {
            let mut ui = Ui::showing(two_ask());
            agent_of(&mut ui, number);
            if is_click {
                ui.click("ga Go to");
            } else {
                ui.command(":agents");
            }
            is_at(&mut ui, number, other);
        }
    }
}

#[test]
fn from_a_story_its_agent_is_found_behind_a_filter_and_behind_another_terminal() {
    let mut ui = Ui::showing(two_ask());
    ui.command(":agents");
    ui.keys("/PAY-151");
    ui.key(ENTER);
    agent_of(&mut ui, 148);
    ui.command(":agents");
    is_at(&mut ui, 148, 151);

    // The terminal of the other one is open.
    let mut ui = Ui::showing(two_ask());
    ui.command(":agents");
    ui.keys("/PAY-151");
    ui.key(ENTER);
    ui.key(ENTER);
    agent_of(&mut ui, 148);
    ui.command(":agents");
    is_at(&mut ui, 148, 151);
}

#[test]
fn from_a_story_beside_the_agents_the_list_comes_back_at_its_own() {
    let mut ui = Ui::showing(two_ask());
    ui.size = (160, 45);
    ui.command(":agents");
    let window = |ui: &mut Ui, key: &str| {
        ui.ctrl('w');
        ui.keys(key);
        ui.buffer();
    };
    window(&mut ui, "v");
    ui.keys("ggj");
    ui.key(ENTER);
    // In the other pane, the cursor of the list goes to the other agent.
    window(&mut ui, "l");
    ui.keys("gg");
    assert!(ui.shows("A question about PAY-151?"), "{}", ui.text());
    window(&mut ui, "h");
    ui.keys("gs");
    assert!(ui.shows("1 Overview"), "{}", ui.text());
    assert!(ui.shows("PAY-148  "), "{}", ui.text());
    ui.command(":agents");
    is_at(&mut ui, 148, 151);
}

#[test]
fn from_a_story_whose_terminal_is_open_it_stays_open() {
    let mut ui = Ui::showing(two_ask());
    ui.command(":agents");
    ui.keys("/PAY-148");
    ui.key(ENTER);
    ui.key(ENTER);
    let before = ui.text();
    assert!(!ui.shows("Needs you"), "{before}");
    agent_of(&mut ui, 148);
    ui.command(":agents");
    assert_eq!(ui.text(), before);
}

/// The list or the terminal of PAY-148 on the left, and the one of PAY-151 on the right, where
/// the user is.
fn beside_another(shows_own: bool) -> Split {
    let mut ui = Ui::showing(two_ask());
    ui.size = (160, 45);
    let mut split = Split::of(ui);
    split.window("v");
    if shows_own {
        split.keys("ggj");
        split.key(ENTER);
    }
    split.window("l");
    split.keys("gg");
    split.key(ENTER);
    split
}

/// Nobody wants to arrange their panes again after each look at a story.
#[test]
fn from_a_story_no_pane_changes_if_the_list_or_its_agent_is_there() {
    for shows_own in [false, true] {
        let mut split = beside_another(shows_own);
        let left = if shows_own {
            "copilot on PAY-148"
        } else {
            "Sessions"
        };
        let are_both_there = |split: &Split| {
            let titles = split.ui.lines().swap_remove(1);
            let (left, right) = (titles.find(left), titles.find("claude on PAY-151"));
            left.is_some() && right.is_some() && left < right
        };
        assert!(are_both_there(&split), "{}", split.ui.text());
        agent_of(&mut split.ui, 148);
        split.ui.command(":agents");
        split.tick();
        assert!(are_both_there(&split), "{}", split.ui.text());
        let hints = split.ui.hints();
        if shows_own {
            assert!(hints.starts_with(" i Type   "), "{hints}");
        } else {
            assert!(hints.starts_with(" i Answer it   "), "{hints}");
            split.key(ENTER);
        }
        // Now both terminals are there, and the keys go to the own one.
        split.keys("i");
        split.told();
        split.keys("yes");
        let mut data = two_ask();
        let own = session_in(&mut data, 148).id;
        let typed: Vec<_> = split.told().iter().filter_map(receiver).collect();
        assert!(
            !typed.is_empty() && typed.iter().all(|id| *id == own),
            "{typed:?}"
        );
    }
}

fn receiver(message: &ToEngine) -> Option<Uuid> {
    match message {
        ToEngine::Input { session, .. } => Some(*session),
        _ => None,
    }
}

#[test]
fn from_a_story_its_terminal_is_found_in_another_tab() {
    let mut split = Split::of(Ui::showing(two_ask()));
    split.keys("ggj");
    split.key(ENTER);
    split.window("t");
    split.keys("gg");
    split.key(ENTER);
    agent_of(&mut split.ui, 148);
    split.ui.command(":agents");
    split.tick();
    let hints = split.ui.hints();
    assert!(hints.starts_with(" i Type   "), "{}", split.ui.text());
    split.keys("i");
    split.told();
    split.keys("y");
    let mut data = two_ask();
    let own = session_in(&mut data, 148).id;
    let typed: Vec<_> = split.told().iter().filter_map(receiver).collect();
    assert_eq!(typed, [own], "{}", split.ui.text());
}

/// Only who goes to the agents wants to see that one.
#[test]
fn a_shell_from_a_story_leaves_the_filter_of_the_agents() {
    let mut split = Split::of(Ui::showing(two_ask()));
    split.keys("/PAY-151");
    split.key(ENTER);
    assert!(split.ui.shows("1 shown"), "{}", split.ui.text());
    agent_of(&mut split.ui, 148);
    let effects = split.ui.command(":shell");
    split.take(effects);
    split.tick();
    split.ctrl('q');
    split.ui.command(":agents");
    split.tick();
    assert!(split.ui.shows("1 shown"), "{}", split.ui.text());
}

/// Somebody looks something up in a story and goes back to what they had open.
#[test]
fn a_story_whose_agent_is_over_changes_nothing_about_the_agents() {
    let mut data = two_ask();
    session_in(&mut data, 148).state = SessionState::Finished;
    let mut ui = Ui::showing(data);
    ui.command(":agents");
    // Below them, the way back to the story is new.
    let agents = |ui: &Ui| ui.lines()[..ui.lines().len() - 1].to_vec();
    let before = agents(&ui);
    ui.command(":board");
    ui.keys("/PAY-148");
    ui.key(ENTER);
    ui.key(ENTER);
    ui.command(":agents");
    assert_eq!(agents(&ui), before);
}
