//! How hard a program should think, behind the name of its model.

use super::tests::{one, parse, problems, repo};
use super::*;

fn with_agent(agent: &str) -> String {
    repo(&format!("agents = [\"{agent}\"]"))
}

fn entry(name: &str, model: &str) -> AgentEntry {
    AgentEntry {
        name: name.into(),
        model: Some(model.into()),
    }
}

#[test]
fn a_level_stands_behind_the_model() {
    for (name, model) in [
        ("agy", "gemini-4-neon#none"),
        ("claude", "opus#xhigh"),
        ("claude", "opus[1m]#low"),
        ("codex", "gpt-6-sol#medium"),
        ("copilot", "gpt-6-sol#minimal"),
        // Its levels are up to the provider and the user's own settings.
        ("opencode", "openai/gpt-6-sol#extra"),
    ] {
        let text = with_agent(&format!("{name}: {model}"));
        let config = parse(&text).expect("loads");
        assert_eq!(config.repos[0].agents, [entry(name, model)]);
    }
}

/// Claude Code would only warn and take its usual one, and Codex hands on every word.
#[test]
fn a_level_that_a_program_does_not_know_is_a_mistake() {
    for (agent, level, known) in [
        ("agy", "minimal", "none, low, medium, high, xhigh or max"),
        ("claude", "extreme", "low, medium, high, xhigh or max"),
        ("codex", "ultra", "low, medium, high, xhigh or max"),
        ("codex", "High", "low, medium, high, xhigh or max"),
        ("codex", "", "low, medium, high, xhigh or max"),
        (
            "copilot",
            "ultra",
            "none, minimal, low, medium, high, xhigh or max",
        ),
    ] {
        let message = format!("\"{level}\" is not a thinking level for {agent}. Use {known}.");
        let text = with_agent(&format!("{agent}: some-model#{level}"));
        assert_eq!(problems(&text), one(3, &message));
    }
    assert_eq!(
        problems("[ai]\nprograms = [\"codex: some-model#ultra\"]\n"),
        one(
            2,
            "\"ultra\" is not a thinking level for codex. Use low, medium, high, xhigh or max."
        )
    );
}

/// Which levels there are depends on the model, and the usual one can change with an update.
#[test]
fn a_level_needs_the_name_of_one_model() {
    for (agent, model) in [
        ("codex", "#high"),
        ("codex", "gpt-*#high"),
        ("opencode", "anthropic/*#high"),
    ] {
        let message = format!(
            "A thinking level needs the full name of a model, like \"{agent}: model#high\"."
        );
        let text = with_agent(&format!("{agent}: {model}"));
        assert_eq!(problems(&text), one(3, &message), "{model}");
    }
}

/// Without the user's own settings, which no agent gets, these models have no levels.
#[test]
fn an_agent_has_no_level_for_a_model_of_ollama() {
    assert_eq!(
        problems(&with_agent("opencode: ollama/qwen3:8b#high")),
        one(
            3,
            "An agent can't set a thinking level for a model of Ollama. Leave out \"#high\"."
        )
    );
    // Writing stories does get them.
    assert!(parse("[ai]\nprograms = [\"opencode: ollama/qwen3:8b#high\"]\n").is_ok());
}

#[test]
fn who_may_see_the_code_does_not_depend_on_the_level() {
    for allowed in ["gpt-6-sol", "gpt-6-sol#high", "gpt-6-*"] {
        let allowed = entry("codex", allowed);
        for asked in ["gpt-6-sol", "gpt-6-sol#high", "gpt-6-sol#low"] {
            assert!(allowed.allows(&entry("codex", asked)), "{allowed:?}");
        }
        for asked in ["gpt-5#high", "gpt-5"] {
            assert!(!allowed.allows(&entry("codex", asked)), "{allowed:?}");
        }
    }
}
