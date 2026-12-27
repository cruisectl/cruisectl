//! Which programs can be agents at all.

use crate::agent::agents::{Agent, agent_of};
use crate::agent::home::prepare;
use crate::agent::live::LiveError;
use crate::agent::{agent_programs, check_model, check_program, goes_on_in_terminal};
use crate::ai::Program;

/// Whoever adds one here has made sure of what an agent can do with its login.
#[test]
fn only_programs_with_known_rights_are_agents() {
    let able: Vec<_> = agent_programs().collect();
    assert_eq!(able, [Program::Claude, Program::OpenCode, Program::Codex]);
    for program in Program::ALL {
        assert_eq!(check_program(program).is_ok(), able.contains(&program));
    }
}

#[test]
fn one_that_is_refused_says_why_whatever_is_asked_about_it() {
    let refused = || Err(LiveError::UnknownRights(Program::Copilot));
    assert_eq!(check_program(Program::Copilot), refused());
    assert_eq!(check_model(Program::Copilot, Some("gpt-5")), refused());
    assert!(!goes_on_in_terminal(Program::Copilot));
    let data = tempfile::tempdir().expect("a folder");
    assert!(prepare(data.path(), Program::Copilot).is_err());
    assert!(!data.path().join("agent-homes").exists());
}

/// The service of Claude Code is asked whose login a renewed one is. No key of another
/// program may get there.
#[test]
fn only_the_login_of_claude_code_is_one_that_can_be_renewed() {
    let renews = |one: &Program| agent_of(*one).is_ok_and(Agent::renews_login);
    let renewed: Vec<_> = Program::ALL.into_iter().filter(renews).collect();
    assert_eq!(renewed, [Program::Claude]);
}

/// The others keep nothing of a conversation in a terminal.
#[test]
fn only_claude_code_goes_on_with_a_conversation_in_a_terminal() {
    let goes_on = Program::ALL
        .into_iter()
        .filter(|one| goes_on_in_terminal(*one));
    assert_eq!(goes_on.collect::<Vec<_>>(), [Program::Claude]);
}
