//! The options, variables and hosts of each program.

use serde_json::json;

use super::*;
use crate::agent::live::limit;
use crate::agent::opencode::{FORBIDDEN, Local};
use crate::ai::local::LocalModel;
use crate::pty;

#[test]
fn claude_begins_a_conversation_with_our_id() {
    let mut job = job(Program::Claude);
    job.choice.model = Some("opus[1m]".into());

    let start = start(&job, CLAUDE);

    assert_eq!(start.program, "claude");
    assert_eq!(
        start.arguments,
        [
            "--strict-mcp-config",
            "--no-chrome",
            "--setting-sources=user,project",
            "--permission-mode=default",
            "--model=opus[1m]",
            "--settings",
            &limit::settings(false),
            "--disallowedTools",
            "Read(//**/.credentials.json),Edit(//**/.credentials.json)",
            "--allowedTools",
            "Read(//tmp/own/cruisectl-task.md)",
            // It ends the list of tools before it.
            "--session-id",
            ID,
            &first_words(&start),
        ]
    );
    assert_eq!(
        variables(&start),
        [
            ("CLAUDE_CONFIG_DIR", "/h"),
            ("DISABLE_AUTOUPDATER", "1"),
            ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
            ("CLAUDE_CODE_DISABLE_ARTIFACT", "1"),
            ("ENABLE_CLAUDEAI_MCP_SERVERS", "false"),
        ]
    );
    let hosts = ["api.anthropic.com", "platform.claude.com"];
    assert_eq!(start.network.hosts, hosts);
}

/// It would be shown as going on by itself, and never would.
#[test]
fn claude_goes_on_after_a_limit_only_in_a_version_that_can() {
    let mut job = job(Program::Claude);
    job.continues_after_limit = true;
    for (version, can) in [
        ("2.1.233 (Claude Code)", false),
        ("2.1.234 (Claude Code)", true),
        ("3.0.0 (Claude Code)", true),
        ("", false),
    ] {
        let start = start(&job, version);
        let settings = limit::settings(can);
        assert!(start.arguments.contains(&settings), "{version}");
    }
}

#[test]
fn claude_goes_on_with_a_conversation() {
    let mut job = resumed(Program::Claude);
    job.continues_after_limit = true;

    let start = start(&job, CLAUDE);

    assert_eq!(
        start.arguments,
        [
            "--strict-mcp-config",
            "--no-chrome",
            "--setting-sources=user,project",
            "--permission-mode=default",
            "--settings",
            &limit::settings(true),
            "--disallowedTools",
            "Read(//**/.credentials.json),Edit(//**/.credentials.json)",
            "--resume",
            ID,
        ]
    );
}

#[test]
fn copilot_begins_a_conversation_with_our_id() {
    let mut job = job(Program::Copilot);
    job.choice.model = Some("gpt-5.4".into());

    let start = start(&job, COPILOT);

    assert_eq!(start.program, "copilot");
    assert_eq!(
        start.arguments,
        [
            "--no-auto-update",
            "--sync-session=off",
            "--disable-builtin-mcps",
            "--disable-mcp-server=computer-use",
            "--deny-tool=read(/h/config.json)",
            "--deny-tool=write(/h/config.json)",
            "--model=gpt-5.4",
            &format!("--session-id={ID}"),
            &format!("--interactive={}", first_words(&start)),
        ]
    );
    assert_eq!(
        variables(&start),
        [
            ("COPILOT_HOME", "/h"),
            ("COPILOT_CACHE_HOME", "/h/cache"),
            ("COPILOT_AUTO_UPDATE", "false"),
        ]
    );
    assert_eq!(
        start.network.hosts,
        [
            "api.github.com",
            "api.githubcopilot.com",
            "api.individual.githubcopilot.com",
            "api.business.githubcopilot.com",
            "api.enterprise.githubcopilot.com",
        ]
    );
}

#[test]
fn copilot_goes_on_with_a_conversation() {
    let start = start(&resumed(Program::Copilot), COPILOT);

    let last = &start.arguments[6..];
    assert_eq!(last, [format!("--resume={ID}")]);
}

#[test]
fn open_code_gets_an_id_that_it_accepts() {
    let new = start(&job(Program::OpenCode), "");
    let old = start(&resumed(Program::OpenCode), "");

    assert_eq!(new.program, "opencode");
    // It makes the conversation if there is none with this ID.
    let session = "--session=ses_00000000000000000000000000004a11";
    let prompt = format!("--prompt={}", first_words(&new));
    assert_eq!(new.arguments, ["--standalone", session, &prompt]);
    assert_eq!(old.arguments, ["--standalone", session]);
}

#[test]
fn open_code_uses_nothing_but_its_home_and_our_settings() {
    let start = start(&job(Program::OpenCode), "");

    let mut all = variables(&start);
    all.retain(|(name, _)| *name != OPEN_CODE_SETTINGS);
    let expected = [
        ("XDG_CONFIG_HOME", "/h"),
        ("XDG_DATA_HOME", "/h/data"),
        ("XDG_STATE_HOME", "/h/state"),
        ("XDG_CACHE_HOME", "/h/cache"),
        ("OPENCODE_DB", "/h/conversation/opencode.db"),
        ("OPENCODE_DISABLE_PROJECT_CONFIG", "1"),
        ("OPENCODE_DISABLE_CLAUDE_CODE", "1"),
        ("OPENCODE_DISABLE_AUTOUPDATE", "1"),
        ("OPENCODE_DISABLE_MODELS_FETCH", "1"),
        ("OPENCODE_DISABLE_LSP_DOWNLOAD", "1"),
        // Else they are in its first list of models.
        ("OPENCODE_DISABLE_FREE_MODELS", "1"),
        // Nobody can turn the questions off in its window.
        (
            "OPENCODE_CLI_CONFIG_CONTENT",
            r#"{"session":{"permissions":"prompt"}}"#,
        ),
    ];
    assert_eq!(all, expected);
    assert_eq!(start.network.hosts, ["api.anthropic.com"]);
}

/// By default it would ask for nothing. The last rule that fits counts, so the wide one
/// has to be the first.
#[test]
fn open_code_asks_for_all_but_reading_the_work_folder_and_its_task() {
    let settings = settings(&start(&job(Program::OpenCode), ""));

    let rule = |action: &str, resource: &str, effect: &str| json!({ "action": action, "resource": resource, "effect": effect });
    assert_eq!(
        settings,
        json!({
            "share": "disabled",
            "update": "disable",
            "automations": false,
            "formatter": false,
            "lsp": false,
            "model": "cruisectl/claude-x",
            "instructions": ["/w/AGENTS.md"],
            "policies": [
                rule("provider.use", "*", "deny"),
                rule("provider.use", "cruisectl", "allow"),
                rule("mcp.use", "*", "deny"),
                rule("plugin.use", "*", "deny"),
                rule("skill.use", "*", "deny"),
                rule("websearch.use", "*", "deny"),
            ],
            "providers": { "cruisectl": {
                "canonical": "anthropic",
                "settings": { "apiKey": "{file:/h/key}" },
                "models": { "claude-x": {} },
            } },
            "permissions": [
                rule("*", "*", "ask"),
                rule("read", "*", "allow"),
                rule("read", "*.env", "ask"),
                rule("read", "*.env.*", "ask"),
                rule("glob", "*", "allow"),
                rule("grep", "*", "allow"),
                rule("question", "*", "allow"),
                rule("external_directory", "/tmp/own/*", "allow"),
                rule("external_directory", "/h/data/opencode/tool-output/*", "allow"),
                rule("execute", "*", "deny"),
                rule("read", "/h/key", "deny"),
                rule("edit", "/h/key", "deny"),
            ],
            "agents": {
                "explore": { "permissions": [
                    rule("edit", "*", "deny"),
                    rule("subagent", "*", "deny"),
                ]},
                "plan": { "permissions": [
                    rule("edit", "*", "deny"),
                    rule("subagent", "general", "deny"),
                ]},
                "title": { "disabled": true },
            },
        })
    );
}

/// With a second one, its window can take that one without a word.
#[test]
fn open_code_knows_only_the_model_of_the_settings() {
    for (model, service, name, ours) in [
        ("openai/gpt-5.4", "openai", "gpt-5.4", "cruisectl/gpt-5.4"),
        (
            "openrouter/a/b:free",
            "openrouter",
            "a/b:free",
            "cruisectl/a/b:free",
        ),
        ("opencode/zen#high", "opencode", "zen", "cruisectl/zen#high"),
    ] {
        let mut job = job(Program::OpenCode);
        job.choice.model = Some(model.into());
        let settings = settings(&start(&job, ""));
        let providers = settings["providers"].as_object().expect("providers");
        assert_eq!(providers.len(), 1, "{model}");
        let provider = &providers["cruisectl"];
        assert_eq!(provider["canonical"], service);
        assert_eq!(provider["models"], json!({ name: {} }));
        assert_eq!(settings["model"], ours);
    }
}

/// Settings that count after ours may not ask for these instead.
#[test]
fn what_open_code_is_forbidden_is_known() {
    let settings = settings(&start(&job(Program::OpenCode), ""));
    let rules = settings["permissions"].as_array().expect("rules");
    let denied = rules.iter().filter(|rule| rule["effect"] == "deny");
    let denied: Vec<_> = denied.map(|rule| rule["action"].clone()).collect();
    assert_eq!(denied, FORBIDDEN);
}

#[test]
fn open_code_reaches_only_the_service_of_its_model() {
    let mut job = job(Program::OpenCode);
    for (model, host) in [
        ("openai/gpt-5.4", "api.openai.com"),
        ("openrouter/a/b:free", "openrouter.ai"),
        ("opencode/zen", "opencode.ai"),
    ] {
        job.choice.model = Some(model.into());
        assert_eq!(start(&job, "").network.hosts, [host]);
    }
}

#[test]
fn codex_starts_with_its_own_home_and_a_strict_reading_of_our_settings() {
    let mut job = job(Program::Codex);
    job.choice.model = Some("gpt-6-sol".into());

    let start = start(&job, "");

    assert_eq!(start.program, "codex");
    let words = first_words(&start);
    assert_eq!(
        start.arguments,
        [
            "--no-daemon",
            "--strict-config",
            "--model=gpt-6-sol",
            &format!(
                "{words} Before you change anything, read the rules of the repo in `AGENTS.md`, \
                 if it has that file."
            ),
        ]
    );
    assert_eq!(variables(&start), [("CODEX_HOME", "/h")]);
    assert_eq!(start.network.hosts, ["api.openai.com"]);
}

#[test]
fn how_hard_the_model_thinks_is_an_option() {
    for (program, version, expected) in [
        (Program::Claude, "", ["--model=some-model", "--effort=high"]),
        (
            Program::Copilot,
            "1.0.129",
            ["--model=some-model", "--reasoning-effort=high"],
        ),
    ] {
        for mut job in [job(program), resumed(program)] {
            job.choice.model = Some("some-model#high".into());
            let arguments = start(&job, version).arguments;
            let mut pairs = arguments.windows(2);
            assert!(pairs.any(|pair| pair == expected), "{arguments:?}");
        }
    }
    // In a terminal, Codex only takes it from its settings.
    let mut job = job(Program::Codex);
    job.choice.model = Some("some-model#high".into());
    let expected = ["--no-daemon", "--strict-config", "--model=some-model"];
    assert_eq!(start(&job, "").arguments[..3], expected);
    assert_eq!(start(&job, "").arguments.len(), 4);
}

/// Codex then takes the newest one that it knows.
#[test]
fn codex_needs_no_model() {
    let start = start(&job(Program::Codex), "");

    assert_eq!(start.arguments[..2], ["--no-daemon", "--strict-config"]);
    assert_eq!(start.arguments.len(), 3);
}

/// It only reads files in the folders that it knows, and the task is in another one.
#[test]
fn gemini_starts_with_our_rules_and_may_read_its_task() {
    let mut job = job(Program::Gemini);
    job.choice.model = Some("gemini-2.5-pro".into());

    let start = start(&job, "");

    assert_eq!(start.program, "gemini");
    let words = first_words(&start);
    assert_eq!(
        start.arguments,
        [
            "--admin-policy=/h/cruisectl.toml",
            "--include-directories=/tmp/own",
            "--model=gemini-2.5-pro",
            &format!(
                "--prompt-interactive={words} Before you change anything, read the rules of the \
                 repo in `GEMINI.md` and `AGENTS.md`, if it has those files."
            ),
        ]
    );
    assert_eq!(
        variables(&start),
        [
            // It has all in the folder `.gemini` there, and only its key beside it.
            ("GEMINI_CLI_HOME", "/"),
            ("GEMINI_CLI_NO_RELAUNCH", "true"),
        ]
    );
    assert_eq!(start.network.hosts, ["generativelanguage.googleapis.com"]);
}

/// It asks before the same things as with a service.
#[test]
fn open_code_with_a_model_of_this_computer_reaches_nothing_else_and_asks_the_same() {
    let mut job = job(Program::OpenCode);
    job.choice.model = Some("ollama/qwen3:8b".into());
    let local = Local::made_up(LocalModel {
        name: "qwen3:8b".into(),
        has_tools: true,
        most_tokens: Some(40_960),
        tokens: None,
        own_tokens: None,
        tokens_now: None,
        parameters: None,
    });
    let start = describe(&job, &places(), "", Some(&local));
    let start = start.unwrap_or_else(|error| panic!("{error}"));

    let expected = Network {
        hosts: Vec::new(),
        local_port: None,
        model: Some(pty::LocalModel {
            port: 11434,
            name: "qwen3:8b:local".into(),
        }),
    };
    assert_eq!(start.network, expected);
    let with_service = super::start(&super::job(Program::OpenCode), "");
    let (here, there) = (settings(&start), settings(&with_service));
    for same in [
        "permissions",
        "agents",
        "instructions",
        "share",
        "formatter",
    ] {
        assert_eq!(here[same], there[same], "{same}");
    }
    assert_eq!(here["model"], "ollama/qwen3:8b");
    let models = here["providers"]["ollama"]["models"].as_object();
    assert_eq!(models.expect("models").len(), 1);
    let environment = format!("{:?}", start.environment);
    assert!(!environment.contains("apiKey"), "{environment}");
}
