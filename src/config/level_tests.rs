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
        ("claude", "hihg", "low, medium, high, xhigh or max"),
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
    assert_eq!(
        problems(&with_agent("gemini: some-model#high")),
        one(
            3,
            "cruisectl can't set a thinking level for gemini. Leave out \"#high\"."
        )
    );
}

/// Which levels there are depends on the model, and the usual one can change with an update.
#[test]
fn a_level_needs_the_name_of_one_model() {
    let message = "A thinking level needs the full name of a model, like \"codex: model#high\".";
    for model in ["#high", "gpt-*#high"] {
        let text = with_agent(&format!("codex: {model}"));
        assert_eq!(problems(&text), one(3, message), "{model}");
    }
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
