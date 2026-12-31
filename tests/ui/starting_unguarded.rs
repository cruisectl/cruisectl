//! Where our sandbox doesn't work, the user agrees to a warning before an agent starts.

use crossterm::event::KeyCode;
use cruisectl::domain::AgentAnswer;
use insta::assert_snapshot;

use super::starting::*;
use super::support::*;

const WARNING: &str = "This agent runs without a sandbox.\n\
     On macOS, cruisectl can't lock an agent in.\n\
     Stay beside it, and read what it asks before you say yes.";

fn asks() -> AgentAnswer {
    AgentAnswer::AsksFirst {
        warning: WARNING.into(),
    }
}

fn asked_first() -> Ui {
    let mut ui = form();
    let (ask, start) = starts(&ui.ctrl('s'));
    assert_eq!(start.without_sandbox, None);
    answer(&mut ui, ask, asks());
    ui
}

#[test]
fn the_agent_starts_after_a_yes_to_the_warning() {
    for is_click in [false, true] {
        let mut ui = asked_first();
        ui.size = (80, 24);
        if !is_click {
            assert_snapshot!(ui.text());
        }
        // The question has to be on the screen first.
        ui.text();

        let started = if is_click {
            ui.click("Start it")
        } else {
            ui.key(KeyCode::Char('y'))
        };

        let (_, start) = starts(&started);
        assert_eq!(start.without_sandbox.as_deref(), Some(WARNING));
        assert_eq!(start.agent, "claude");
    }
}

#[test]
fn after_a_no_nothing_starts_and_the_form_is_still_there() {
    let mut ui = asked_first();
    ui.text();

    assert_eq!(ui.key(KeyCode::Esc), []);

    assert!(ui.shows("No agent has started."), "{}", ui.text());
    assert!(ui.shows("Work on the story."), "{}", ui.text());
    let (_, start) = starts(&ui.ctrl('s'));
    assert_eq!(start.without_sandbox, None);
}

#[test]
fn whoever_has_closed_the_form_hears_that_nothing_started() {
    let mut ui = form();
    let (ask, _) = starts(&ui.ctrl('s'));
    ui.key(KeyCode::Esc);

    answer(&mut ui, ask, asks());

    assert!(!ui.shows("Stay beside it"), "{}", ui.text());
    assert!(ui.shows("No agent has started for"), "{}", ui.text());
}
