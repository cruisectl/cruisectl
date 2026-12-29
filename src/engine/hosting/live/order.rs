//! Which repo the form before the start of an agent begins with.

use crate::clean::clean;
use crate::config::{Config, MissingFolder, RepoConfig};
use crate::domain::Story;
use crate::domain::repo_check::GuideStory;
use crate::engine::create::are_all_local;
use crate::engine::hosting::requests::{
    folders_of, is_for, missing_for, name_of, repo_for, repos_of,
};

/// A repo of the settings, or what is known of it.
#[derive(Clone, Copy)]
pub(super) enum Listed<'a> {
    There(&'a str, &'a RepoConfig),
    /// The folder for the story is missing.
    Missing(&'a str),
    /// So is this one, and nobody can tell the name of its repo.
    Unnamed(&'a MissingFolder),
}

impl<'a> Listed<'a> {
    /// What the form calls it.
    pub fn name(self) -> &'a str {
        match self {
            Self::There(name, _) | Self::Missing(name) => name,
            Self::Unnamed(missing) => &missing.folder,
        }
    }

    /// GitHub takes any case for the same repo.
    fn on_github(self) -> Option<&'a str> {
        match self {
            Self::There(name, _) | Self::Missing(name) => Some(name),
            Self::Unnamed(_) => None,
        }
    }

    /// Whether a folder of the repo is for the project of the story.
    fn belongs(self, config: &Config, story: &Story) -> bool {
        match self {
            Self::There(name, _) | Self::Missing(name) => {
                repos_of(config, name).any(|repo| is_for(&repo.jira_projects, &story.key))
                    || missing_for(config, name, &story.key).is_some()
            }
            Self::Unnamed(missing) => is_for(&missing.jira_projects, &story.key),
        }
    }

    /// Whether the user lets only models on this computer see the repo.
    fn stays_here(self, config: &Config) -> bool {
        match self {
            Self::There(name, _) | Self::Missing(name) => {
                let folders = folders_of(config, name);
                folders.iter().any(|(_, agents)| are_all_local(agents))
            }
            Self::Unnamed(missing) => are_all_local(&missing.agents),
        }
    }
}

pub(super) struct RepoOrder<'a> {
    /// Each one once.
    pub repos: Vec<Listed<'a>>,
    /// Why the first one is it, if the title is about the guide of another repo than the first
    /// one of the settings.
    pub why_first: Option<String>,
}

impl<'a> RepoOrder<'a> {
    /// `had_agent` tells whether an agent has worked on the story in this repo.
    pub fn of(config: &'a Config, story: &Story, had_agent: impl Fn(&str) -> bool) -> Self {
        let mut repos = as_in_settings(config, story);
        let is_named = |one: &Listed<'_>| GuideStory::is_title_for(&story.title, one.name());
        // With 0, the settings have it first too.
        let Some(at) = repos.iter().position(is_named).filter(|at| *at > 0) else {
            return Self {
                repos,
                why_first: None,
            };
        };
        let (usual, named) = (repos[0], repos[at]);
        let goes_on = had_agent(named.name());
        let other = repos.iter().position(|one| had_agent(one.name()));
        let (first, why) = if let Some(other) = other.filter(|_| !goes_on) {
            let name = clean(repos[other].name());
            let why = format!("An agent has worked on this story in {name} already.");
            (other, why)
        } else if !goes_on && usual.stays_here(config) && !named.stays_here(config) {
            let why = format!(
                "Your settings allow only models on this computer for {}, but not for {}.",
                clean(usual.name()),
                clean(named.name())
            );
            (0, why)
        } else {
            let project = story.key.project();
            let project = project.filter(|_| usual.belongs(config, story));
            let project = project.map_or_else(String::new, |it| format!(" for {}", clean(it)));
            let why = format!("Your settings have {} first{project}.", clean(usual.name()));
            (at, why)
        };
        repos[..=first].rotate_right(1);
        Self {
            repos,
            why_first: Some(format!("The title names {}. {why}", clean(named.name()))),
        }
    }
}

/// First those for the project of the story. One whose folder is missing keeps its place, so
/// that only the user chooses another one.
fn as_in_settings<'a>(config: &'a Config, story: &Story) -> Vec<Listed<'a>> {
    let mut found: Vec<Listed<'a>> = Vec::new();
    let mut add = |one: Listed<'a>| {
        let is_it = |known: &Listed<'_>| {
            let names = known.on_github().zip(one.on_github());
            names.is_some_and(|(known, name)| known.eq_ignore_ascii_case(name))
        };
        if !found.iter().any(is_it) {
            found.push(one);
        }
    };
    let named = |name| {
        let name = name_of(config, name);
        let repo = repo_for(config, name, &story.key);
        repo.map_or(Listed::Missing(name), |repo| Listed::There(name, repo))
    };
    for at in 0..=config.repos.len() {
        let missing = config.missing_repos.iter().filter(|one| one.before == at);
        missing.for_each(|one| add(named(&one.github)));
        let unnamed = config.missing_folders.iter().filter(|one| one.before == at);
        unnamed.for_each(|one| add(Listed::Unnamed(one)));
        let there = config.repos.get(at).and_then(|repo| repo.github.as_deref());
        if let Some(name) = there {
            add(named(name));
        }
    }
    found.sort_by_key(|one| !one.belongs(config, story));
    found
}
