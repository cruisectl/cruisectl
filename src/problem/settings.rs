//! The settings of the profile. Texts of the user become a number or a yes.

use std::fs;

use super::{Part, Sources, Words, known};
use crate::config::{
    AGENTS, AgentEntry, AiConfig, AiProject, AiStories, Config, ConfigProblem, DEFAULT_BRANCH,
    GitHubConfig, IssuesConfig, JiraConfig, LoopConfig, Notifications, Prepare, RepoConfig, Sound,
    Sounds, TokenFrom,
};
use crate::domain::tidy_up::{TidyEvery, TidyTopics};
use crate::domain::{Effort, RepoChecks};
use crate::files::is_missing;
use crate::paths::Paths;
use crate::pty::Network;
use crate::ui::keymap::KeyMap;

pub(super) const TITLE: &str = "Settings";
/// So many lines and repos are shown.
const MOST: usize = 20;

pub(super) fn part(sources: &Sources, paths: &Paths) -> Part {
    if is_missing(&paths.config_file) {
        return Part::only(TITLE, "there are none yet");
    }
    let text = match fs::read_to_string(&paths.config_file) {
        Ok(text) => text,
        Err(error) => return Part::only(TITLE, Words::unread(error.kind())),
    };
    match Config::parse(&text, sources.home.as_deref()) {
        Ok(config) => about(&config),
        Err(problems) => Part::only(TITLE, mistakes(&problems)),
    }
}

/// Only where they are: their messages quote the settings.
fn mistakes(problems: &[ConfigProblem]) -> Words {
    let mut lines: Vec<_> = problems.iter().map(|problem| problem.line).collect();
    lines.dedup();
    let more = lines.len().saturating_sub(MOST);
    let mut shown: Vec<_> = lines
        .iter()
        .take(MOST)
        .map(|line| Words::of(&[line]))
        .collect();
    if more > 0 {
        shown.push(Words::of(&[&more, &" more"]));
    }
    let on = if lines.len() == 1 {
        ", on line "
    } else {
        ", on lines "
    };
    Words::of(&[
        &count(problems.len(), "mistake", "mistakes"),
        &on,
        &Words::list(&shown),
    ])
}

fn count(number: usize, one: &'static str, many: &'static str) -> Words {
    Words::of(&[&number, &" ", if number == 1 { &one } else { &many }])
}

/// The settings are taken apart without `..`, here and below. So whoever adds one has to
/// decide what a report may say about it.
fn about(config: &Config) -> Part {
    let Config {
        jira,
        issues,
        github,
        repos,
        missing_repos,
        missing_folders,
        ai,
        of_loop,
        mouse,
        leave_terminal,
        demo_template,
        notifications,
        sounds,
        continue_after_limit,
        keys,
        key_lines: _,
        warnings,
        not_alone: _,
    } = config;
    let mut part = Part::new(TITLE);
    part.say("Jira", about_jira(jira.as_ref()));
    part.say("Issues of GitHub", about_issues(issues.as_ref()));
    part.say("GitHub", about_github(github));
    part.say("AI for texts", about_ai(ai));
    if !ai.projects.is_empty() {
        part.say("Stories that AI writes", about_stories(&ai.projects));
    }
    part.say("Limits for agents", about_loop(*of_loop));
    part.say("Mouse", Words::yes_or_no(*mouse));
    part.say("Notifications", about_notifications(*notifications));
    part.say("Sounds", about_sounds(sounds));
    let has_quiet = notifications.quiet.is_some();
    part.say("Quiet hours", Words::yes_or_no(has_quiet));
    part.say(
        "Agents go on after a usage limit",
        Words::yes_or_no(*continue_after_limit),
    );
    let leave = if leave_terminal.is_some() {
        "an own one"
    } else {
        "the usual one"
    };
    part.say("Key that leaves a terminal", leave);
    part.say(
        "Template for the slides of a demo",
        Words::yes_or_no(demo_template.is_some()),
    );
    let mut own = vec![Words::of(&[&keys.len()])];
    if let Err(problems) = KeyMap::with(keys) {
        let mistakes = count(problems.len(), "mistake", "mistakes");
        own.push(Words::of(&[&"with ", &mistakes]));
    }
    part.say("Own keys", Words::list(&own));
    part.say("Warnings", Words::of(&[&warnings.len()]));
    part.say("Repos", Words::of(&[&repos.len()]));
    let missing = missing_repos.len();
    part.say(
        "Repos of GitHub without their folder",
        Words::of(&[&missing]),
    );
    let unnamed = missing_folders.len();
    part.say("Other folders that are missing", Words::of(&[&unnamed]));
    for (number, repo) in (1_usize..).zip(repos.iter().take(MOST)) {
        let repo = about_repo(repo);
        part.lines
            .push(Words::of(&[&"Repo ", &number, &": ", &repo]));
    }
    part
}

fn about_jira(jira: Option<&JiraConfig>) -> Words {
    match jira {
        None => "not set up",
        Some(JiraConfig {
            site: _,
            email: _,
            board: Some(_),
        }) => "set up, with a board",
        Some(JiraConfig {
            site: _,
            email: _,
            board: None,
        }) => "set up, without a board",
    }
    .into()
}

fn about_issues(issues: Option<&IssuesConfig>) -> Words {
    let Some(IssuesConfig { repos, project }) = issues else {
        return "not set up".into();
    };
    let repos = count(repos.len(), "repo", "repos");
    let project = if project.is_some() {
        "with a Project"
    } else {
        "without a Project"
    };
    Words::list(&[Words::of(&[&"of ", &repos]), project.into()])
}

fn about_github(github: &GitHubConfig) -> Words {
    let GitHubConfig {
        host,
        user,
        token,
        ai_reviewers,
    } = github;
    let is_usual = *host == GitHubConfig::default().host;
    let host = if is_usual {
        "github.com"
    } else {
        "another host"
    };
    let user = if user.is_some() {
        "with a user"
    } else {
        "without a user"
    };
    let token = match token {
        TokenFrom::Any => "login from anywhere",
        TokenFrom::Gh => "login from gh",
        TokenFrom::Own => "own login",
    };
    let mut all = vec![host.into(), user.into(), token.into()];
    if !ai_reviewers.is_empty() {
        all.push(Words::of(&[&ai_reviewers.len(), &" more AI that reviews"]));
    }
    Words::list(&all)
}

fn about_ai(ai: &AiConfig) -> Words {
    let AiConfig {
        programs,
        variables,
        // They have a line of their own.
        projects: _,
    } = ai;
    let programs = programs
        .as_ref()
        .map_or("all programs".into(), |all| agents(all));
    let variables = count(variables.len(), "variable", "variables");
    Words::list(&[programs, variables])
}

/// These are also the repos whose folder is missing.
fn about_stories(repos: &[AiProject]) -> Words {
    let stories = repos.iter().map(|repo| {
        let AiProject {
            // The repos say this themselves.
            jira_projects: _,
            agents: _,
            stories,
        } = repo;
        *stories
    });
    let stories: Vec<_> = stories.collect();
    let count = |what| stories.iter().filter(|stories| **stories == what).count();
    let drafts = count(Some(AiStories::Draft));
    let created = count(Some(AiStories::Create));
    let silent = count(None);
    Words::list(&[
        Words::of(&[&"drafts in ", &drafts]),
        Words::of(&[&"created at once in ", &created]),
        Words::of(&[&"not set in ", &silent, &" of the repos"]),
    ])
}

/// Those that cruisectl knows, and whether a model is chosen.
fn agents(all: &[AgentEntry]) -> Words {
    let all = all.iter().map(|AgentEntry { name, model }| {
        let name = known(name, &AGENTS);
        let model = if model.is_some() { " with a model" } else { "" };
        Words::of(&[&name, &model])
    });
    let all: Vec<_> = all.collect();
    if all.is_empty() {
        return "no agent".into();
    }
    Words::list(&all)
}

fn about_loop(limits: LoopConfig) -> Words {
    let LoopConfig {
        agents,
        waiting_prs,
        minutes,
        turns,
        hours,
        dollars,
        million_tokens,
    } = limits;
    Words::list(&[
        Words::of(&[&agents, &" at once"]),
        Words::of(&[&waiting_prs, &" waiting pull requests"]),
        Words::of(&[&minutes, &" minutes"]),
        Words::of(&[&turns, &" turns"]),
        Words::of(&[&hours, &" hours"]),
        Words::of(&[&dollars, &" dollars"]),
        Words::of(&[&million_tokens, &" million tokens"]),
    ])
}

fn about_notifications(wanted: Notifications) -> Words {
    let Notifications {
        needs_me,
        finished,
        failed,
        reviews,
        comments,
        pipelines,
        // It has a line of its own.
        quiet: _,
    } = wanted;
    let kinds = [needs_me, finished, failed, reviews, comments, pipelines];
    if kinds.iter().all(|is_wanted| *is_wanted == needs_me) {
        return Words::yes_or_no(needs_me);
    }
    let all = [
        (needs_me, "agents that need the user"),
        (finished, "agents that finished"),
        (failed, "agents that failed"),
        (reviews, "reviews"),
        (comments, "comments"),
        (pipelines, "pipelines"),
    ];
    let names = all.into_iter().filter(|(is_wanted, _)| *is_wanted);
    let names: Vec<Words> = names.map(|(_, name)| name.into()).collect();
    Words::of(&[&"only ", &Words::list(&names)])
}

/// Never where a file is.
fn about_sounds(sounds: &Sounds) -> Words {
    if *sounds == Sounds::ours() || *sounds == Sounds::default() {
        return Words::yes_or_no(*sounds == Sounds::ours());
    }
    let Sounds {
        needs_me,
        finished,
        failed,
    } = sounds;
    let all = [
        (needs_me, "needs the user"),
        (finished, "finished"),
        (failed, "failed"),
    ];
    let all = all.map(|(sound, name)| {
        let which = match sound {
            Sound::Off => "none for what ",
            Sound::Ours => "the usual one for what ",
            Sound::File(_) => "an own one for what ",
        };
        Words::of(&[&which, &name])
    });
    Words::list(&all)
}

fn about_repo(repo: &RepoConfig) -> Words {
    let RepoConfig {
        path: _,
        github,
        quick_environments,
        jira_projects,
        agents: allowed,
        agent,
        reviewer,
        branch,
        test,
        checks,
        ask_before_push,
        copilot_review,
        pr_title,
        pr_template,
        public_story,
        story_key,
        review_column,
        most_lines,
        templates,
        network:
            Network {
                hosts,
                local_port,
                model,
                open_localhost,
            },
        tools,
        prepare: Prepare {
            setup,
            minutes: _,
            files,
        },
        app,
        memory_gb,
        tidy_ups,
        rules_after,
    } = repo;
    let mut all = vec![agents(allowed)];
    let set = [
        (github.is_some(), "a name on GitHub"),
        (agent.is_some(), "a chosen agent"),
        (reviewer.is_some(), "a chosen reviewer"),
        (branch != DEFAULT_BRANCH, "own names for branches"),
        (test.is_some(), "a test"),
        (setup.is_some(), "a setup"),
        (app.is_some(), "an app to start"),
        (*checks == RepoChecks::LeftOut, "no planned checks"),
        (*ask_before_push, "asks before a push"),
        (pr_title.is_some(), "own titles"),
        (pr_template.is_some(), "a template for descriptions"),
        (*public_story, "stories may be public"),
        (!*story_key, "no keys of stories"),
        (review_column.is_some(), "a status or column for reviews"),
        (most_lines.is_some(), "a size that is too big"),
        (rules_after.is_some(), "looks for rules by itself"),
        (local_port.is_some(), "a port"),
        (model.is_some(), "a local model"),
        (*open_localhost, "localhost is open on macOS"),
        (memory_gb.is_some(), "a limit for the memory"),
    ];
    all.extend(
        set.iter()
            .filter(|(is_set, _)| *is_set)
            .map(|(_, what)| (*what).into()),
    );
    if let Some(effort) = copilot_review {
        all.push(how_well(*effort));
    }
    if let Some(set) = tidy_ups {
        all.push(how_often(set.every));
    }
    // The usual ones are no choice of the user.
    let own_topics = tidy_ups
        .as_ref()
        .filter(|set| set.topics != TidyTopics::default())
        .map_or(0, |set| set.topics.all().len());
    let counts = [
        (jira_projects.len(), "project in Jira", "projects in Jira"),
        (
            quick_environments.len(),
            "quick environment",
            "quick environments",
        ),
        (
            templates.len(),
            "template for stories",
            "templates for stories",
        ),
        (hosts.len(), "package server", "package servers"),
        (tools.len(), "folder with tools", "folders with tools"),
        (files.len(), "file to copy", "files to copy"),
        (
            own_topics,
            "own topic for tidying up",
            "own topics for tidying up",
        ),
    ];
    let counts = counts.into_iter().filter(|(number, ..)| *number > 0);
    all.extend(counts.map(|(number, one, many)| count(number, one, many)));
    Words::list(&all)
}

fn how_well(copilot_reviews: Effort) -> Words {
    match copilot_reviews {
        Effort::Lite => "Copilot reviews a little".into(),
        Effort::Balanced => "Copilot reviews".into(),
        Effort::Max => "Copilot reviews thoroughly".into(),
    }
}

fn how_often(tidies_up: TidyEvery) -> Words {
    match tidies_up {
        TidyEvery::Daily => "tidying up every day".into(),
        TidyEvery::Weekly => "tidying up every week".into(),
        TidyEvery::Monthly => "tidying up every month".into(),
    }
}

#[cfg(test)]
mod tests;
