//! What is known about each program, written out in one place. Whoever adds a program or
//! changes one sees here what its text can reach, and what it gets of the user.

use super::super::environment::may_pass;
use super::super::services::in_environment;
use super::super::version_question;
use super::*;

/// Some that no program has are there too.
const NAMES: [&str; 65] = [
    "AGY_CLI_MODEL_API_MAX_RETRIES",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_AWS_BASE_URL",
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_BEDROCK_BASE_URL",
    "ANTHROPIC_MODEL",
    "ANTHROPIC_UNIX_SOCKET",
    "AWS_ACCESS_KEY_ID",
    "BASH_ENV",
    "BUN_OPTIONS",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_SKIP_BEDROCK_AUTH",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_FOUNDRY",
    "CLAUDE_CODE_USE_GATEWAY",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CONFIG_DIR",
    "CODEX_ACCESS_TOKEN",
    "CODEX_API_KEY",
    "CODEX_HOME",
    "COPILOT_ALLOW_ALL",
    "COPILOT_ASSISTED_APPROVAL",
    "COPILOT_CACHE_HOME",
    "COPILOT_GH_HOST",
    "COPILOT_GITHUB_TOKEN",
    "COPILOT_HOME",
    "COPILOT_MODEL",
    "COPILOT_PROVIDER_API_KEY",
    "COPILOT_PROVIDER_BASE_URL",
    "CRUISECTL_JIRA_TOKEN",
    "DEEPSEEK_API_KEY",
    "DYLD_INSERT_LIBRARIES",
    "ENV",
    "GEMINI_API_KEY",
    "GEMINI_CLI_HOME",
    "GH_CONFIG_DIR",
    "GH_HOST",
    "GH_TOKEN",
    "GITHUB_COPILOT_BASE_URL",
    "GITHUB_TOKEN",
    "GIT_SSH_COMMAND",
    "GOOGLE_API_KEY",
    "GOOGLE_GEMINI_BASE_URL",
    "GOOGLE_GENAI_USE_VERTEXAI",
    "GOOGLE_GENERATIVE_AI_API_KEY",
    "GROQ_API_KEY",
    "LD_PRELOAD",
    "MISTRAL_API_KEY",
    "NODE_OPTIONS",
    "OLLAMA_BASE_URL",
    "OPENAI_API_KEY",
    "OPENAI_BASE_URL",
    "OPENCODE_API_KEY",
    "OPENCODE_CONFIG",
    "OPENCODE_CONFIG_CONTENT",
    "OPENCODE_CONFIG_DIR",
    "OPENCODE_PERMISSION",
    "OPENROUTER_API_KEY",
    "OTEL_EXPORTER_OTLP_ENDPOINT",
    "SOME_KEY",
    "SOME_KEY_COMMAND",
    "SSH_AUTH_SOCK",
    "VISUAL",
    "XAI_API_KEY",
];

fn about(program: Program) -> String {
    let environment: Environment = NAMES
        .iter()
        .map(|name| ((*name).into(), "https://example.com".into()))
        .collect();
    let choice = Choice {
        program,
        model: Some("ollama/qwen3:8b".into()),
        allowed: vec![program],
        services: Vec::new(),
        variables: Vec::new(),
    };
    let services = in_environment(&environment, &choice).expect("clear addresses");
    let services: Vec<_> = services.into_iter().map(|one| one.setting).collect();
    let gets = environment.passed(program, &[]);
    let gets: Vec<_> = gets
        .iter()
        .map(|(name, _)| name.to_string_lossy())
        .collect();
    let (arguments, variables) = version_question(program, &Environment::default());
    let variables: Vec<_> = variables
        .iter()
        .map(|(name, value)| format!("{}={}", name.display(), value.display()))
        .collect();
    let said = program.about();
    let lines = [
        format!("{program:?}: {}, {}", program.name(), program.command()),
        format!(
            "asked without being named: {}",
            Program::usual().any(|usual| usual == program)
        ),
        format!("login: {}", program.login_command()),
        format!("a login of its own for us: {}", said.login_for_us.is_some()),
        format!("goes to: {}", program.receiver()),
        format!(
            "or to the provider of its model: {}",
            program.has_providers()
        ),
        format!("gets: {}", gets.join(" ")),
        format!("left out: {}", environment.left_out(program, &[]).join(" ")),
        format!("other services: {}", services.join(" ")),
        format!("version: {}", arguments.join(" ")),
        format!("version with: {}", variables.join(" ")),
        format!("if it doesn't know an option: {}", said.if_outdated),
    ];
    lines.join("\n")
}

#[test]
fn nobody_changes_what_a_program_gets_without_noticing() {
    let all = Program::ALL.map(about).join("\n\n");
    insta::assert_snapshot!(all);
}

#[test]
fn nobody_changes_what_a_user_can_pass_on_without_noticing() {
    let (yes, no): (Vec<_>, Vec<_>) = NAMES.into_iter().partition(|name| may_pass(name));
    let all = format!(
        "may be passed on:\n{}\n\nnever:\n{}",
        yes.join("\n"),
        no.join("\n")
    );
    insta::assert_snapshot!(all);
}

#[tokio::test]
async fn one_that_writes_no_stories_gets_no_text() {
    let fake = Fake::new(Kind::Claude);
    let mut choice = fake.choice();
    (choice.program, choice.allowed) = (Program::Antigravity, vec![Program::Antigravity]);

    let answer = run(&fake.host(), &choice, &job(), &CancellationToken::new()).await;

    let error = answer.expect_err("it can't");
    assert_eq!(error, AiError::NoWriter(Program::Antigravity));
    assert_eq!(
        error.to_string(),
        "Antigravity CLI can't write stories. Choose another AI program."
    );
}
