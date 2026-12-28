//! What the user's settings say about AI, read anew for each request.

use std::collections::BTreeSet;
use std::slice;

use crate::ai::Program;
use crate::ai::local::is_of_cloud;
use crate::config::{AgentEntry, AiStories, Config};
use crate::domain::{StoryKey, is_github_repo};
use crate::engine::create::desk::{Desk, on_disk};
use crate::engine::github_account::with_names;
use crate::engine::hosting::{folders_of, projects_of};
use crate::engine::linking::{NamedByPr, StoryOfPr};

pub(super) struct Rules {
    /// The first choice first, with its model.
    pub programs: Vec<(Program, Option<String>)>,
    pub variables: Vec<String>,
    /// Whether a finished story goes to Jira without a question.
    pub creates: bool,
    /// Why only a model on this computer may get the texts, as a sentence, if that is so.
    pub stays_here: Option<String>,
    /// Why there is no program for this code, and what to do.
    pub refusal: Option<String>,
}

/// What a pull request names, or the settings for a repo, by the projects or the repos of issues.
pub(super) struct NamedProjects {
    /// Their limits count also if no entry in the settings names them: that of its story,
    /// whose text can go along. All of them as long as nobody can tell which one that is.
    /// Each with what it has to do with the code.
    pub of_story: Vec<(String, &'static str)>,
    pub mentioned: Vec<(String, &'static str)>,
}

impl NamedProjects {
    pub fn of(named: &NamedByPr) -> Self {
        let mentioned = projects_in(&named.keys, NAMED);
        let of_story = match &named.story {
            StoryOfPr::Known(key) | StoryOfPr::Elsewhere(key) => {
                projects_in(slice::from_ref(key), NAMED)
            }
            StoryOfPr::None | StoryOfPr::Unsure => Vec::new(),
            StoryOfPr::Unread => mentioned.clone(),
        };
        Self {
            of_story,
            mentioned,
        }
    }

    fn of_repo(config: &Config, repo: &str) -> Self {
        let of_repo = projects_of(config, repo).into_iter();
        Self {
            of_story: Vec::new(),
            mentioned: of_repo.map(|project| (project, OF_REPO)).collect(),
        }
    }
}

/// Of the stories with these keys, each once.
fn projects_in(keys: &[StoryKey], why: &'static str) -> Vec<(String, &'static str)> {
    let projects: BTreeSet<&str> = keys.iter().filter_map(StoryKey::project).collect();
    let projects = projects.into_iter();
    projects.map(|project| (project.into(), why)).collect()
}

impl Rules {
    fn of(config: &Config, project: &str) -> Self {
        let usual: Vec<_> = Program::usual().map(Program::command).collect();
        let mut allowed = config.ai.allowed(project, &usual);
        let are_all_off = allowed.is_empty();
        let limits = RepoLimits::of(config, project);
        allowed.retain(|program| limits.allow(program));
        let stays_here = if stays_here(config, project) {
            Some(only_here(project))
        } else {
            limits.stays_here(project)
        };
        let is_refused = limits.is_guess && allowed.is_empty() && !are_all_off;
        let programs = allowed.into_iter().filter_map(|entry| {
            let program = Program::named(&entry.name)?;
            Some((program, entry.model))
        });
        Self {
            programs: programs.collect(),
            variables: config.ai.variables.clone(),
            creates: config.ai.stories(project) == AiStories::Create,
            stays_here,
            refusal: is_refused.then(|| not_for_all(project)),
        }
    }

    /// For code of this repo, together with stories of these projects. A program needs a yes
    /// for each folder of the repo, and has to be allowed for each project too.
    fn of_code(config: &Config, repo: &str, named: &NamedProjects) -> Self {
        let mut rules = Self::of(config, "");
        if rules.programs.is_empty() {
            rules.refusal = Some(ALL_OFF.into());
            return rules;
        }
        let folders = folders_of(config, repo);
        if folders.is_empty() {
            rules.programs.clear();
            rules.refusal = Some(unknown(repo));
            return rules;
        }
        rules.programs.retain(|(program, model)| {
            let program = AgentEntry {
                name: program.command().into(),
                model: model.clone(),
            };
            let may_see = |agents: &[AgentEntry]| agents.iter().any(|one| one.allows(&program));
            folders.iter().all(|(_, agents)| may_see(agents))
        });
        if rules.programs.is_empty() {
            let is_named = folders.iter().all(|(_, agents)| !agents.is_empty());
            let why = if is_named {
                not_in_both(repo)
            } else {
                not_for_repo(repo)
            };
            rules.refusal = Some(why);
        }
        // Everybody can mention an issue of a project that isn't theirs. Nothing of it is sent.
        let is_foreign = |project: &&String| RepoLimits::of(config, project).is_guess;
        let mentioned = named.mentioned.iter();
        let mentioned = mentioned.filter(|(project, _)| !is_foreign(&project));
        for (project, why_theirs) in named.of_story.iter().chain(mentioned) {
            let of_project = Self::of(config, project);
            let theirs = &of_project.programs;
            rules.programs.retain(|program| theirs.contains(program));
            if rules.programs.is_empty() && rules.refusal.is_none() {
                let usual = || not_for_project(repo, project, why_theirs);
                rules.refusal = Some(of_project.refusal.unwrap_or_else(usual));
            }
            rules.stays_here = rules.stays_here.or(of_project.stays_here);
        }
        if folders.iter().any(|(_, agents)| are_all_local(agents)) {
            rules.stays_here = Some(only_here(repo));
        }
        rules
    }
}

/// What `agents` of the repos say about the issues of a repo.
struct RepoLimits<'a> {
    /// An issue may only go to a program that each of these allows.
    lists: Vec<&'a [AgentEntry]>,
    /// No entry is surely this repo, so each of them counts. Its folder can be missing, or the
    /// repo has another name on GitHub by now. Nobody would notice that its limit is gone.
    is_guess: bool,
}

impl<'a> RepoLimits<'a> {
    /// None for a project of Jira.
    fn of(config: &'a Config, repo: &str) -> Self {
        let folders = folders_of(config, repo);
        let is_unknown = folders.is_empty() && is_github_repo(repo);
        let mut lists: Vec<_> = if is_unknown {
            config.ai.projects.iter().map(|of| &*of.agents).collect()
        } else {
            folders.into_iter().map(|(_, agents)| agents).collect()
        };
        lists.retain(|agents| !agents.is_empty());
        Self {
            lists,
            is_guess: is_unknown,
        }
    }

    fn allow(&self, program: &AgentEntry) -> bool {
        let mut lists = self.lists.iter();
        lists.all(|agents| agents.iter().any(|one| one.allows(program)))
    }

    /// Why only a model on this computer may read the issues, if that is so.
    fn stays_here(&self, repo: &str) -> Option<String> {
        let is_local = self.lists.iter().any(|agents| are_all_local(agents));
        is_local.then(|| {
            if self.is_guess {
                perhaps_only_here(repo)
            } else {
                only_here(repo)
            }
        })
    }
}

const NAMED: &str = "which this pull request names";
const OF_REPO: &str = "whose code is in it";
const IN_COMMENTS: &str = "which pull requests of these comments name";
const ALL_OFF: &str = "Your settings turn off all AI programs, so nothing was sent. Name one in \
                       \"programs\" under [ai] first.";

fn unknown(repo: &str) -> String {
    format!(
        "Your settings don't know {repo}, so nothing was sent. Add it under [[repos]], with its \
         \"path\", and name the programs that may see its code under \"agents\"."
    )
}

fn not_for_repo(repo: &str) -> String {
    format!(
        "Your settings let no AI program see the code of {repo}, so nothing was sent. Name one \
         under \"agents\" of each folder of this repo."
    )
}

fn not_in_both(repo: &str) -> String {
    let mut usual: Vec<_> = Program::usual().map(Program::command).collect();
    let last = usual.pop().unwrap_or_default();
    let others = usual.join(", ");
    format!(
        "No AI program is both under \"agents\" of each folder of {repo} and in \"programs\" \
         under [ai], so nothing was sent. Name one in both, with the same model. Without \
         \"programs\", only {others} and {last} count, without a model."
    )
}

fn not_for_project(repo: &str, project: &str, why_theirs: &str) -> String {
    format!(
        "No AI program that may see the code of {repo} may also read stories of {project}, \
         {why_theirs}, so nothing was sent. Look at \"agents\" of the repos of {project}."
    )
}

fn not_for_all(repo: &str) -> String {
    format!(
        "Your settings don't say which repo is {repo}, so its issues may only go to a program \
         that every repo allows, and nothing was sent. {}",
        how_to_name(repo)
    )
}

fn perhaps_only_here(repo: &str) -> String {
    format!(
        "Your settings don't say which repo is {repo}, and one repo allows only models on this \
         computer, so nothing was sent. {}",
        how_to_name(repo)
    )
}

fn how_to_name(repo: &str) -> String {
    format!("Add it under [[repos]], or write github = \"{repo}\" in its entry.")
}

/// Whoever allows only models of Ollama wants to keep everything on this computer, unless
/// they name one of the internet themselves.
fn stays_here(config: &Config, project: &str) -> bool {
    config.ai.agents(project).any(are_all_local)
}

/// `name` is a project or a repo.
fn only_here(name: &str) -> String {
    format!("Your settings allow only models on this computer for {name}, so nothing was sent.")
}

fn are_all_local(agents: &[AgentEntry]) -> bool {
    let is_local = |agent: &AgentEntry| {
        let model = agent.model.as_deref();
        let model = model.and_then(|model| model.strip_prefix("ollama/"));
        model.is_some_and(|model| !is_of_cloud(model))
    };
    !agents.is_empty() && agents.iter().all(is_local)
}

impl Desk {
    /// `project` is a repo for issues. With a mistake in the settings, nobody knows who may
    /// read a story.
    pub(super) async fn rules(&self, project: &str) -> Result<Rules, String> {
        let project = project.to_string();
        let read = move |config| {
            // Only then its folders matter, and their names can be on the disk.
            let is_repo = is_github_repo(&project);
            let config = if is_repo { with_names(config) } else { config };
            Rules::of(&config, &project)
        };
        self.read_rules(read).await
    }

    /// See [`Rules::of_code`].
    pub(super) async fn rules_for_code(
        &self,
        repo: &str,
        named: NamedProjects,
    ) -> Result<Rules, String> {
        // The demo has no settings that could allow it, and its AI is made up.
        if self.settings.is_none() {
            return self.rules("").await;
        }
        let repo = repo.to_string();
        let read = move |config| Rules::of_code(&with_names(config), &repo, &named);
        self.read_rules(read).await
    }

    /// The same for what was said about the code of a whole repo. It can be about stories of
    /// each project that the settings name for it, and `named` are those that are in the pull
    /// requests.
    pub(super) async fn rules_for_repo(
        &self,
        repo: &str,
        named: &[StoryKey],
    ) -> Result<Rules, String> {
        if self.settings.is_none() {
            return self.rules("").await;
        }
        let repo = repo.to_string();
        let named = projects_in(named, IN_COMMENTS);
        let read = move |config| {
            let config = with_names(config);
            let mut projects = NamedProjects::of_repo(&config, &repo);
            // What was kept doesn't say which of them the pull request was about.
            projects.of_story.extend(named);
            Rules::of_code(&config, &repo, &projects)
        };
        self.read_rules(read).await
    }

    /// The names of the AIs whose reviews the user trusts.
    pub(super) async fn ai_reviewers(&self) -> Result<Vec<String>, String> {
        self.read_rules(|config| config.github.ai_reviewers).await
    }

    async fn read_rules<T: Send + 'static>(
        &self,
        of: impl FnOnce(Config) -> T + Send + 'static,
    ) -> Result<T, String> {
        let settings = self.settings.clone();
        on_disk(move || {
            let config = settings.as_deref().map_or_else(
                || Ok(Config::default()),
                |file| Config::load(file).map_err(|problems| first(&problems)),
            )?;
            Ok(of(config))
        })
        .await?
    }
}

fn first(problems: &[crate::config::ConfigProblem]) -> String {
    let first = problems.first().map(ToString::to_string);
    format!(
        "Your settings have a mistake, so nothing was sent to an AI: {}",
        first.unwrap_or_default()
    )
}

#[cfg(test)]
mod tests;
