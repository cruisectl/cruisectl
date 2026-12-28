//! What the user's settings say about AI, read anew for each request.

use crate::ai::Program;
use crate::ai::local::is_of_cloud;
use crate::config::{AgentEntry, AiStories, Config};
use crate::engine::create::desk::{Desk, on_disk};
use crate::engine::github_account::with_names;
use crate::engine::hosting::{folders_of, projects_of};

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

impl Rules {
    fn of(config: &Config, project: &str) -> Self {
        let usual: Vec<_> = Program::usual().map(Program::command).collect();
        let allowed = config.ai.allowed(project, &usual).into_iter();
        let programs = allowed.filter_map(|entry| {
            let program = Program::named(&entry.name)?;
            Some((program, entry.model))
        });
        Self {
            programs: programs.collect(),
            variables: config.ai.variables.clone(),
            creates: config.ai.stories(project) == AiStories::Create,
            stays_here: stays_here(config, project).then(|| only_here(project)),
            refusal: None,
        }
    }

    /// For code of this repo, together with stories of these projects. A program needs a yes
    /// for each folder of the repo, and has to be allowed for each project too. `why_theirs` says
    /// what the projects have to do with it.
    fn of_code(config: &Config, repo: &str, projects: &[String], why_theirs: &str) -> Self {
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
        for project in projects {
            let of_project = Self::of(config, project);
            let theirs = &of_project.programs;
            rules.programs.retain(|program| theirs.contains(program));
            if rules.programs.is_empty() && rules.refusal.is_none() {
                rules.refusal = Some(not_for_project(repo, project, why_theirs));
            }
            rules.stays_here = rules.stays_here.or(of_project.stays_here);
        }
        if folders.iter().any(|(_, agents)| are_all_local(agents)) {
            rules.stays_here = Some(only_here(repo));
        }
        rules
    }
}

const NAMED: &str = "which this pull request names";
const OF_REPO: &str = "whose code is in it";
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
    /// With a mistake in the settings, nobody knows who may read a story.
    pub(super) async fn rules(&self, project: &str) -> Result<Rules, String> {
        let project = project.to_string();
        self.read_rules(move |config| Rules::of(&config, &project))
            .await
    }

    /// See [`Rules::of_code`].
    pub(super) async fn rules_for_code(
        &self,
        repo: &str,
        projects: Vec<String>,
    ) -> Result<Rules, String> {
        // The demo has no settings that could allow it, and its AI is made up.
        if self.settings.is_none() {
            return self.rules("").await;
        }
        let repo = repo.to_string();
        let read = move |config| Rules::of_code(&with_names(config), &repo, &projects, NAMED);
        self.read_rules(read).await
    }

    /// The same for what was said about the code of a whole repo. It can be about stories of
    /// each project that the settings name for it.
    pub(super) async fn rules_for_repo(&self, repo: &str) -> Result<Rules, String> {
        if self.settings.is_none() {
            return self.rules("").await;
        }
        let repo = repo.to_string();
        let read = move |config| {
            let config = with_names(config);
            Rules::of_code(&config, &repo, &projects_of(&config, &repo), OF_REPO)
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
