//! Which repo the form before the start of an agent begins with.

use crate::clean::clean;
use crate::config::{Config, RepoConfig};
use crate::domain::Story;
use crate::domain::repo_check::GuideStory;
use crate::engine::create::are_all_local;
use crate::engine::hosting::requests::{folders_of, is_for, missing_for, repo_for, repos_of};

pub(super) struct RepoOrder<'a> {
    /// Each repo once with its name. The folder for the story can be missing.
    pub repos: Vec<(&'a str, Option<&'a RepoConfig>)>,
    /// Why the first one is it, if the title is about the guide of another repo than the first
    /// one of the settings.
    pub why_first: Option<String>,
}

impl<'a> RepoOrder<'a> {
    /// `had_agent` tells whether an agent has worked on the story in this repo.
    pub fn of(config: &'a Config, story: &Story, had_agent: impl Fn(&str) -> bool) -> Self {
        let mut repos = as_in_settings(config, story);
        let is_named = |(name, _): &(&str, _)| GuideStory::is_title_for(&story.title, name);
        // With 0, the settings have it first too.
        let Some(at) = repos.iter().position(is_named).filter(|at| *at > 0) else {
            return Self {
                repos,
                why_first: None,
            };
        };
        let (usual, named) = (repos[0].0, repos[at].0);
        let goes_on = had_agent(named);
        let other = repos.iter().position(|(name, _)| had_agent(name));
        let (first, why) = if let Some(other) = other.filter(|_| !goes_on) {
            let name = clean(repos[other].0);
            let why = format!("An agent has worked on this story in {name} already.");
            (other, why)
        } else if !goes_on && stays_here(config, usual) && !stays_here(config, named) {
            let why = format!(
                "Your settings allow only models on this computer for {}, but not for {}.",
                clean(usual),
                clean(named)
            );
            (0, why)
        } else {
            let project = story.key.project();
            let project = project.filter(|_| belongs(config, usual, story));
            let project = project.map_or_else(String::new, |it| format!(" for {}", clean(it)));
            let why = if is_home(usual, story) {
                format!("The issue is in {}.", clean(usual))
            } else {
                format!("Your settings have {} first{project}.", clean(usual))
            };
            (at, why)
        };
        repos[..=first].rotate_right(1);
        Self {
            repos,
            why_first: Some(format!("The title names {}. {why}", clean(named))),
        }
    }
}

/// First those for the project of the story, or the repo of the issue. One whose only folder is missing is there if the
/// title is about its guide.
fn as_in_settings<'a>(config: &'a Config, story: &Story) -> Vec<(&'a str, Option<&'a RepoConfig>)> {
    let there = config.repos.iter();
    let there = there.filter_map(|repo| repo.github.as_deref());
    let missing = config.missing_repos.iter().map(|repo| &*repo.github);
    let missing = missing.filter(|name| GuideStory::is_title_for(&story.title, name));
    let mut found: Vec<&str> = Vec::new();
    for name in there.chain(missing) {
        if !found.iter().any(|known| known.eq_ignore_ascii_case(name)) {
            found.push(name);
        }
    }
    found.sort_by_key(|name| !belongs(config, name, story));
    let found = found.into_iter();
    found
        .map(|name| (name, repo_for(config, name, &story.key)))
        .collect()
}

/// Whether the story is an issue of this repo.
fn is_home(name: &str, story: &Story) -> bool {
    let home = story.key.issue();
    home.is_some_and(|(home, _)| home.eq_ignore_ascii_case(name))
}

/// Whether the issue is one of the repo, or a folder of it is for the project of the story.
fn belongs(config: &Config, name: &str, story: &Story) -> bool {
    is_home(name, story)
        || repos_of(config, name).any(|repo| is_for(&repo.jira_projects, &story.key))
        || missing_for(config, name, &story.key).is_some()
}

/// Whether the user lets only models on this computer see the repo.
fn stays_here(config: &Config, name: &str) -> bool {
    let folders = folders_of(config, name);
    folders.iter().any(|(_, agents)| are_all_local(agents))
}
