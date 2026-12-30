//! What the user's settings say about works.

use std::sync::Arc;

use super::reviewer::reviewer_of;
use crate::ai::Program;
use crate::blocking::Repeated;
use crate::config::Config;
use crate::domain::work::{LoopLimits, LoopRules};
use crate::domain::{Effort, RepoChecks};
use crate::engine::create::{DISK_LIMIT, issues_stay_here, on_disk, unknown_issues_stay_here};
use crate::engine::github_account::with_names;
use crate::engine::text::SLOW_DISK;
use crate::engine::works::{LocalIssues, Reviewer, Settings};

/// Reads the settings anew. It is told whether the user surely has some, and then missing
/// ones are an error. The error is for the user.
pub type ReadSettings = Arc<dyn Fn(bool) -> Result<Config, String> + Send + Sync>;

const MICROS: u64 = 1_000_000;

type Found = Result<(Config, Settings), String>;

/// Reads the settings again and again. That goes to the folders of the repos, and one of
/// them can be on a disk that is gone.
#[derive(Clone)]
pub(in crate::engine) struct Reader {
    settings: ReadSettings,
    calls: Arc<Repeated<Found>>,
}

impl Reader {
    pub fn new(settings: ReadSettings) -> Self {
        let calls = Arc::default();
        Self { settings, calls }
    }

    /// In the settings that this returns, each repo has its name on GitHub if it has one.
    pub async fn read(&self, are_there: bool) -> Found {
        let (settings, calls) = (self.settings.clone(), self.calls.clone());
        let read = move || {
            let config = with_names(settings(are_there)?);
            let settings = settings_of(&config);
            Ok((config, settings))
        };
        on_disk(move || {
            let found = calls.within(DISK_LIMIT, read);
            found.unwrap_or_else(|_| Err(SLOW_DISK.into()))
        })
        .await?
    }
}

fn settings_of(config: &Config) -> Settings {
    let own = config.of_loop;
    let of_repo = |ask_before_push, copilot| LoopRules {
        ask_before_push,
        copilot,
        step_seconds: u64::from(own.minutes) * 60,
        seconds: u64::from(own.hours) * 60 * 60,
        micro_dollars: u64::from(own.dollars) * MICROS,
        tokens: u64::from(own.million_tokens) * 1_000_000,
    };
    let mut of_repos: Vec<(String, LoopRules)> = Vec::new();
    for repo in &config.repos {
        let Some(name) = &repo.github else {
            continue;
        };
        let asks = repo.ask_before_push;
        let copilot = copilot_effort(config, name).is_some();
        let mut known = of_repos.iter_mut();
        match known.find(|(known, _)| known.eq_ignore_ascii_case(name)) {
            // Two folders of one repo: a push needs no question only if both say so.
            Some((_, rules)) => {
                *rules = of_repo(rules.ask_before_push || asks, copilot);
            }
            None => of_repos.push((name.clone(), of_repo(asks, copilot))),
        }
    }
    // The folder of another copy is missing, which could be the stricter one.
    for (name, rules) in &mut of_repos {
        let mut missing = config.missing_repos.iter();
        if missing.any(|other| other.github.eq_ignore_ascii_case(name)) {
            *rules = of_repo(true, false);
        }
    }
    Settings {
        limits: LoopLimits {
            agents: usize::try_from(own.agents).unwrap_or(usize::MAX),
            waiting_prs: usize::try_from(own.waiting_prs).unwrap_or(usize::MAX),
        },
        // A repo can be missing for a moment, as when its folder is on a disk that isn't
        // there. Nobody knows then what the user has set for it.
        rules: of_repo(true, false),
        of_repos,
        reviewers: reviewers_of(config),
        local_issues: local_issues_of(config),
    }
}

/// Also of the repos whose folder is missing.
fn local_issues_of(config: &Config) -> LocalIssues {
    let there = config.repos.iter().filter_map(|repo| repo.github.as_ref());
    let missing = config.missing_repos.iter().map(|repo| &repo.github);
    let all = there.chain(missing);
    LocalIssues {
        of_repos: all
            .map(|name| (name.clone(), issues_stay_here(config, name)))
            .collect(),
        of_others: unknown_issues_stay_here(config),
    }
}

/// How thoroughly Copilot reviews what an agent builds by itself in this repo, if it does.
/// Each review can cost money, so all folders of the repo have to say so, and the cheapest
/// way counts. A folder that is missing could be the one that says no.
pub(super) fn copilot_effort(config: &Config, repo: &str) -> Option<Effort> {
    let is_it = |name: &str| name.eq_ignore_ascii_case(repo);
    if config.missing_repos.iter().any(|of| is_it(&of.github)) {
        return None;
    }
    let of_repo = config.repos.iter();
    let of_repo = of_repo.filter(|of| of.github.as_deref().is_some_and(is_it));
    let efforts: Option<Vec<Effort>> = of_repo.map(|of| of.copilot_review).collect();
    efforts?.into_iter().min()
}

/// Whether agents settle how the criteria of a story get checked before they build it. All
/// folders of the repo have to say no. A folder that is missing could be the one that doesn't.
pub(super) fn repo_checks(config: &Config, repo: &str) -> RepoChecks {
    let is_it = |name: &str| name.eq_ignore_ascii_case(repo);
    let mut of_repo = config.repos.iter();
    let is_any_missing = config.missing_repos.iter().any(|of| is_it(&of.github));
    let mut does_one = || {
        of_repo
            .any(|of| of.checks == RepoChecks::Planned && of.github.as_deref().is_some_and(is_it))
    };
    if is_any_missing || does_one() {
        RepoChecks::Planned
    } else {
        RepoChecks::LeftOut
    }
}

/// Without those that nobody can tell yet. The user is asked once a review begins.
fn reviewers_of(config: &Config) -> Vec<Reviewer> {
    let mut all: Vec<Reviewer> = Vec::new();
    for repo in &config.repos {
        let Some(name) = &repo.github else {
            continue;
        };
        if all.iter().any(|one| one.repo.eq_ignore_ascii_case(name)) {
            continue;
        }
        for writer in Program::ALL.map(Program::command) {
            // For an issue of another repo it can be somebody else. This only says whose usage
            // limit a review waits for, and the step itself looks again.
            let found = reviewer_of(config, repo, None, writer).ok();
            all.extend(found.map(|program| Reviewer {
                repo: name.clone(),
                writer: writer.into(),
                program,
            }));
        }
    }
    all
}

#[cfg(test)]
mod tests;
