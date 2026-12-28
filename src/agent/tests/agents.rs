//! Which programs can be agents at all.

use std::fs;

use crate::agent::agents::{Agent, agent_of};
use crate::agent::home::{Folders, needs, prepare};
use crate::agent::live::LiveError;
use crate::agent::{
    agent_programs, check_model, check_program, goes_on_in_terminal, price_of, step_programs,
};
use crate::ai::Program;
use crate::domain::Price;

/// Whoever adds one here has made sure of what an agent can do with its login.
#[test]
fn only_programs_with_known_rights_are_agents() {
    let able: Vec<_> = agent_programs().collect();
    let (claude, open_code) = (Program::Claude, Program::OpenCode);
    assert_eq!(able, [claude, open_code, Program::Codex, Program::Gemini]);
    let alone: Vec<_> = step_programs().collect();
    assert_eq!(alone, [claude, open_code, Program::Codex]);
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
    assert_eq!(price_of(Program::Copilot, None), Price::Told);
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

/// No limit in money can stop the others.
#[test]
fn it_is_known_which_agents_say_what_they_cost() {
    let price = |program, model| price_of(program, Some(model));
    assert_eq!(price(Program::Claude, "opus"), Price::Told);
    assert_eq!(price(Program::Codex, "gpt-6-sol"), Price::Untold);
    assert_eq!(price_of(Program::Codex, None), Price::Untold);
    assert_eq!(price_of(Program::Gemini, None), Price::Untold);
    let open_code = |model| price(Program::OpenCode, model);
    assert_eq!(open_code("openai/gpt-6-sol"), Price::TellsSome);
    // Nobody pays for that one.
    assert_eq!(open_code("ollama/qwen3:8b"), Price::Told);
}

#[test]
fn a_missing_login_is_named_before_the_start() {
    let data = tempfile::tempdir().expect("a folder");
    let needs = |program, model| needs(data.path(), program, model);
    let missing = [
        (
            Program::Claude,
            None,
            "Claude Code needs a login of its own for agents.",
        ),
        (
            Program::Codex,
            None,
            "Codex needs an API key of OpenAI. An account of ChatGPT doesn't work yet.",
        ),
        (
            Program::Gemini,
            None,
            "Gemini CLI needs an API key of Google. An account of Google doesn't work.",
        ),
        (
            Program::OpenCode,
            Some("anthropic/claude-sonnet-5"),
            "OpenCode needs an API key for anthropic. An account there doesn't work.",
        ),
    ];
    for (program, model, text) in missing {
        assert_eq!(needs(program, model).as_deref(), Some(text));
    }
    assert_eq!(needs(Program::OpenCode, Some("ollama/qwen3:8b")), None);
    assert_eq!(needs(Program::Copilot, None), None, "it is refused anyway");
    assert!(!data.path().join("agent-homes").exists(), "it only looks");

    for (program, model, text) in missing {
        let folders = Folders::new(data.path(), program);
        let name = agent_of(program).expect("an agent").login_file();
        // The user has just logged in, and no agent has started since.
        let new = folders.sign_in.join(name);
        let used = folders.login.join(".credentials.json");
        for file in [new, used] {
            fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
            fs::write(&file, "").expect("a file");
            assert_eq!(needs(program, model).as_deref(), Some(text), "it is empty");
            fs::write(&file, "made-up").expect("a file");
            assert_eq!(needs(program, model), None);
            fs::remove_file(&file).expect("it was there");
        }
    }
}
