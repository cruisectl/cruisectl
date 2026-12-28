//! Which programs can be agents at all.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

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

const TOKEN: &str = "made-up-key-0123456789";

fn put(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
    fs::write(file, text).expect("a file");
}

fn login_of_codex() -> Value {
    json!({"auth_mode": "apikey", "OPENAI_API_KEY": TOKEN})
}

fn login_of_open_code(service: &str) -> Value {
    let value = json!({"type": "key", "key": TOKEN});
    json!([{"id": "x", "integrationID": service, "active": true, "value": value}])
}

const OF_CODEX: &str = "Codex needs an API key of OpenAI. An account of ChatGPT doesn't work yet.";
const OF_GEMINI: &str = "Gemini CLI needs an API key of Google. An account of Google doesn't work.";
const OF_OPEN_CODE: &str =
    "OpenCode needs an API key for anthropic. An account there doesn't work.";
const FOR_ANTHROPIC: Option<&str> = Some("anthropic/claude-sonnet-5");

#[test]
fn a_missing_login_is_named_before_the_start() {
    let data = tempfile::tempdir().expect("a folder");
    let needs = |program, model| needs(data.path(), program, model);
    let of_claude = "Claude Code needs a login of its own for agents.";
    assert_eq!(needs(Program::Claude, None).as_deref(), Some(of_claude));
    assert_eq!(needs(Program::Codex, None).as_deref(), Some(OF_CODEX));
    assert_eq!(needs(Program::Gemini, None).as_deref(), Some(OF_GEMINI));
    let of_open_code = needs(Program::OpenCode, FOR_ANTHROPIC);
    assert_eq!(of_open_code.as_deref(), Some(OF_OPEN_CODE));
    assert_eq!(needs(Program::OpenCode, Some("ollama/qwen3:8b")), None);
    assert_eq!(needs(Program::Copilot, None), None, "it is refused anyway");
    assert!(!data.path().join("agent-homes").exists(), "it only looks");
}

/// A start would refuse all but the last ones. For the agent that reviews, that would come only
/// after the other one has done its work.
#[test]
fn only_a_login_that_a_start_would_take_is_there() {
    let account = json!({"auth_mode": "chatgpt", "tokens": {"access_token": TOKEN}});
    let key = login_of_codex().to_string();
    let for_other = login_of_open_code("openai").to_string();
    let for_this = login_of_open_code("anthropic").to_string();
    let of_gemini = json!({"GEMINI_API_KEY": TOKEN}).to_string();
    let strange = json!({"GEMINI_API_KEY": format!("{TOKEN}\nX=1")}).to_string();
    for (program, file, model, text, is_there) in [
        (Program::Codex, "auth.json", None, "", false),
        (
            Program::Codex,
            "auth.json",
            None,
            &*account.to_string(),
            false,
        ),
        (Program::Codex, "auth.json", None, &key[..20], false),
        (Program::Codex, "auth.json", None, &key, true),
        (
            Program::OpenCode,
            ".credentials.json",
            FOR_ANTHROPIC,
            &for_other,
            false,
        ),
        (
            Program::OpenCode,
            ".credentials.json",
            FOR_ANTHROPIC,
            &for_this[..20],
            false,
        ),
        (
            Program::OpenCode,
            ".credentials.json",
            FOR_ANTHROPIC,
            &for_this,
            true,
        ),
        (Program::Gemini, "key.json", None, &strange, false),
        (Program::Gemini, "key.json", None, &of_gemini[..20], false),
        (Program::Gemini, "key.json", None, &of_gemini, true),
    ] {
        let data = tempfile::tempdir().expect("a folder");
        let folders = Folders::new(data.path(), program);
        // The user has just logged in, or an agent has started since.
        let new = folders.sign_in.join(file);
        for file in [new, folders.login.join(".credentials.json")] {
            put(&file, text);
            let needs = needs(data.path(), program, model);
            assert_eq!(needs.is_none(), is_there, "{program:?} {text}");
            assert_eq!(fs::read_to_string(&file).expect("it stays"), text);
            fs::remove_file(&file).expect("it was there");
        }
    }
}

/// The next start takes it instead of the one before, whatever is in there.
#[test]
fn a_new_login_counts_instead_of_the_old_one() {
    let data = tempfile::tempdir().expect("a folder");
    let folders = Folders::new(data.path(), Program::OpenCode);
    let old = login_of_open_code("anthropic").to_string();
    put(&folders.login.join(".credentials.json"), &old);
    let needs = || needs(data.path(), Program::OpenCode, FOR_ANTHROPIC);
    assert_eq!(needs(), None);

    let new = login_of_open_code("openai").to_string();
    put(&folders.sign_in.join(".credentials.json"), &new);
    assert_eq!(needs().as_deref(), Some(OF_OPEN_CODE));
    // The program still writes it.
    put(&folders.sign_in.join(".credentials.json"), &new[..20]);
    assert_eq!(needs(), None);
}

/// It also has to say whose login it is.
#[test]
fn a_login_of_claude_code_needs_its_account() {
    let login = json!({"claudeAiOauth": {"accessToken": TOKEN}}).to_string();
    let account = json!({"oauthAccount": {
        "accountUuid": "made-up-account", "organizationUuid": "made-up-organization",
    }})
    .to_string();
    for is_new in [true, false] {
        let data = tempfile::tempdir().expect("a folder");
        let folders = Folders::new(data.path(), Program::Claude);
        let (file, of_account) = if is_new {
            (&folders.sign_in, folders.sign_in.join(".claude.json"))
        } else {
            (&folders.login, folders.account.clone())
        };
        let file = file.join(".credentials.json");
        let is_missing = || needs(data.path(), Program::Claude, None).is_some();

        put(&file, &login);
        assert!(is_missing(), "nobody knows whose it is");
        put(&of_account, &account);
        assert!(!is_missing());
        put(&file, &login[..30]);
        assert!(is_missing(), "half of it");
    }
}
