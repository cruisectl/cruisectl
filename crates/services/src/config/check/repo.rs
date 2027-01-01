//! The checks for one `[[repos]]` entry.

use toml::de::{DeTable, DeValue};

use super::{Checker, Value, suggestion};
use crate::config::{
    AgentEntry, AiProject, DEFAULT_BRANCH, MissingFolder, MissingRepo, RepoConfig, expand_home,
};
use crate::domain::{RepoChecks, split_level};

pub const AGENTS: [&str; 5] = ["agy", "claude", "codex", "copilot", "opencode"];
/// The one before Antigravity CLI, and the name of the new one that isn't its command.
const OF_GOOGLE: [&str; 2] = ["gemini", "antigravity"];
/// This reviewer can also run on GitHub, so it does not need to see the code here.
const GITHUB_REVIEWER: &str = "copilot";
const LIST_MESSAGE: &str = "\"repos\" must be a list of tables, like [[repos]].";
const FIELDS: [&str; 34] = [
    "path",
    "github",
    "quick_environments",
    "jira_projects",
    "agents",
    "agent",
    "reviewer",
    "branch",
    "test",
    "plan_checks",
    "ask_before_push",
    "copilot_review",
    "pr_title",
    "pr_template",
    "public_story",
    "story_key",
    "review_column",
    "most_lines",
    "templates",
    "ai_stories",
    "package_servers",
    "local_port",
    "localhost_on_macos",
    "tools",
    "setup",
    "setup_minutes",
    "copy_files",
    "start",
    "ready",
    "try_minutes",
    "memory_gb",
    "tidy",
    "tidy_topics",
    "rules_after",
];

impl Checker<'_> {
    pub(super) fn repos(&mut self, value: &Value<'_>) -> Vec<RepoConfig> {
        let DeValue::Array(items) = value.get_ref() else {
            self.report(value.span().start, LIST_MESSAGE);
            return Vec::new();
        };
        let mut repos = Vec::new();
        for item in items {
            match item.get_ref() {
                DeValue::Table(table) => {
                    let before = repos.len();
                    repos.extend(self.repo(table, item.span().start, before));
                }
                _ => self.report(item.span().start, LIST_MESSAGE),
            }
        }
        repos
    }

    /// `before` is as in [`MissingRepo::before`].
    fn repo(&mut self, table: &DeTable<'_>, at: usize, before: usize) -> Option<RepoConfig> {
        self.unknown_fields(table, &FIELDS);
        let written = self.required(table, "path", at);
        let path = written.as_ref();
        let path = path.and_then(|(path, at)| self.folder(path, *at));
        let agents = self.agents(table);
        let agent = self.chosen(table, "agent", &agents, None);
        let reviewer = self.chosen(table, "reviewer", &agents, Some(GITHUB_REVIEWER));
        let projects = self.texts(table, "jira_projects");
        let projects: Vec<_> = projects.into_iter().map(|(project, _)| project).collect();
        let stories = self.ai_stories(table);
        self.ai_projects.push(AiProject {
            jira_projects: projects.clone(),
            agents: agents.clone(),
            stories,
        });
        let story_key = self.story_key(table);
        let branch = self.text(table, "branch").map(|(branch, _)| branch);
        let github = self.github_repo(table);
        let quick_environments = self.quick_environments(table);
        let review_column = self.review_column(table);
        let most_lines = self.most_lines(table);
        match (&path, written, &github) {
            (None, Some((folder, _)), Some(github)) => self.missing_repos.push(MissingRepo {
                folder,
                github: github.clone(),
                before,
                jira_projects: projects.clone(),
                agents: agents.clone(),
                agent: agent.clone(),
                quick_environments: quick_environments.clone(),
                review_column: review_column.clone(),
                most_lines,
                story_key,
            }),
            (None, Some((folder, _)), None) => self.missing_folders.push(MissingFolder {
                folder,
                before,
                jira_projects: projects.clone(),
                agents: agents.clone(),
            }),
            _ => {}
        }
        let network = self.network(table);
        Some(RepoConfig {
            github,
            quick_environments,
            jira_projects: projects,
            agent,
            reviewer,
            branch: branch.unwrap_or_else(|| DEFAULT_BRANCH.to_string()),
            test: self.text(table, "test").map(|(test, _)| test),
            checks: if self.flag(table, "plan_checks", true) {
                RepoChecks::Planned
            } else {
                RepoChecks::LeftOut
            },
            ask_before_push: self.flag(table, "ask_before_push", false),
            copilot_review: self.copilot_review(table),
            pr_title: self.pr_title(table),
            pr_template: self.pr_template(table),
            public_story: self.flag(table, "public_story", false),
            story_key,
            review_column,
            most_lines,
            templates: self.templates(table),
            app: self.app(table, network.local_port),
            network,
            tools: self.tools(table),
            prepare: self.prepare(table),
            memory_gb: self.memory_gb(table),
            tidy_ups: self.tidy_ups(table),
            rules_after: self.rules_after(table),
            agents,
            path: path?,
        })
    }

    /// Whether others may read the keys of stories. A pattern that has one needs that.
    fn story_key(&mut self, table: &DeTable<'_>) -> bool {
        let is_told = self.flag(table, "story_key", true);
        for name in ["branch", "pr_title"].iter().filter(|_| !is_told) {
            let Some(value) = table.get(*name) else {
                continue;
            };
            let has_key = matches!(value.get_ref(), DeValue::String(text) if text.contains("{key"));
            if has_key {
                self.report(
                    value.span().start,
                    format!(
                        "\"{name}\" has the key of the story in it, but \"story_key\" leaves it \
                         out. Change one of the two."
                    ),
                );
            }
        }
        is_told
    }

    fn folder(&mut self, written: &str, at: usize) -> Option<std::path::PathBuf> {
        let path = expand_home(written, self.home);
        if !path.is_absolute() {
            self.report(at, "\"path\" must start with / or ~/.");
            return None;
        }
        let real = path.canonicalize().ok().filter(|real| real.is_dir());
        let Some(real) = real else {
            // Perhaps on a disk that is not plugged in, so not a mistake.
            let warning = format!("The repo folder \"{written}\" is missing, so it is left out.");
            self.warnings.push(warning);
            return None;
        };
        if let Some((_, line)) = self.seen.iter().find(|(seen, _)| *seen == real) {
            let message =
                format!("This repo is already listed on line {line}. Remove one of the two.");
            self.report(at, message);
        } else {
            self.seen.push((real, self.line_of(at)));
        }
        Some(path)
    }

    fn agents(&mut self, table: &DeTable<'_>) -> Vec<AgentEntry> {
        let entries = self.entries(table, "agents");
        let mut agents = Vec::new();
        for (entry, at) in entries {
            if let Some(level) = level_of_ollama(&entry) {
                let text = "An agent can't set a thinking level for a model of Ollama. Leave out";
                self.report(at, format!("{text} \"#{level}\"."));
            } else if AGENTS.contains(&entry.name.as_str()) {
                agents.push(entry);
            } else {
                self.unknown_agent(&entry.name, at);
            }
        }
        agents
    }

    /// A list of names, each perhaps with a model, and where they are.
    pub(super) fn entries(&mut self, table: &DeTable<'_>, key: &str) -> Vec<(AgentEntry, usize)> {
        let mut entries = Vec::new();
        for (entry, at) in self.texts(table, key) {
            let (name, model) = match entry.split_once(':') {
                Some((name, model)) => (name.trim(), Some(model.trim())),
                None => (entry.trim(), None),
            };
            if name.is_empty() || model == Some("") {
                self.report(at, "An agent is a name, or \"name: model-pattern\".");
                continue;
            }
            if let Some(mistake) = model.and_then(|model| wrong_level(name, model)) {
                self.report(at, mistake);
                continue;
            }
            let entry = AgentEntry {
                name: name.to_string(),
                model: model.map(str::to_string),
            };
            entries.push((entry, at));
        }
        entries
    }

    fn unknown_agent(&mut self, name: &str, at: usize) {
        let advice = match suggestion(name, &AGENTS) {
            _ if OF_GOOGLE.contains(&name) => {
                "Google's agent is Antigravity CLI. Write \"agy\" instead. It needs its own API \
                 key, also if you gave one to Gemini CLI."
                    .to_string()
            }
            Some(meant) => format!("Did you mean \"{meant}\"?"),
            None => "Use agy, claude, codex, copilot or opencode.".to_string(),
        };
        self.report(at, format!("\"{name}\" is not a known agent. {advice}"));
    }

    /// The `agent` or `reviewer` setting, which must be one of the listed agents.
    fn chosen(
        &mut self,
        table: &DeTable<'_>,
        key: &str,
        agents: &[AgentEntry],
        unlisted: Option<&str>,
    ) -> Option<String> {
        let (name, at) = self.text(table, key)?;
        let listed = agents.iter().any(|agent| agent.name == name);
        if !listed && unlisted != Some(name.as_str()) {
            let message =
                format!("\"{name}\" is not in \"agents\". Add it there or pick a listed one.");
            self.report(at, message);
        }
        Some(name)
    }

    pub(super) fn flag(&mut self, table: &DeTable<'_>, key: &str, default: bool) -> bool {
        let Some(value) = table.get(key) else {
            return default;
        };
        value.get_ref().as_bool().unwrap_or_else(|| {
            self.report(
                value.span().start,
                format!("\"{key}\" must be true or false."),
            );
            default
        })
    }
}

/// Only the user's own settings give such a model levels, and no agent gets those.
fn level_of_ollama(agent: &AgentEntry) -> Option<&str> {
    let model = agent
        .model
        .as_deref()
        .filter(|_| agent.name == "opencode")?;
    split_level(model.strip_prefix("ollama/")?).1
}

/// What is wrong with how hard the model should think. Claude Code would only warn about a level
/// that it doesn't know, and Codex hands on every word to its service.
fn wrong_level(agent: &str, model: &str) -> Option<String> {
    let (name, level) = split_level(model);
    let level = level?;
    if name.is_empty() || name.contains('*') {
        return Some(format!(
            "A thinking level needs the full name of a model, like \"{agent}: model#high\"."
        ));
    }
    let (known, use_one): (&[&str], _) = match agent {
        "agy" => (
            &["none", "low", "medium", "high", "xhigh", "max"],
            "none, low, medium, high, xhigh or max",
        ),
        "claude" | "codex" => (
            &["low", "medium", "high", "xhigh", "max"],
            "low, medium, high, xhigh or max",
        ),
        "copilot" => (
            &["none", "minimal", "low", "medium", "high", "xhigh", "max"],
            "none, minimal, low, medium, high, xhigh or max",
        ),
        // The provider and the user's own settings decide which ones OpenCode has.
        _ => return None,
    };
    let is_known = known.contains(&level);
    (!is_known).then(|| format!("\"{level}\" is not a thinking level for {agent}. Use {use_one}."))
}
