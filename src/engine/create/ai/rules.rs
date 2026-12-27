//! What the user's settings say about AI, read anew for each request.

use crate::ai::Program;
use crate::ai::local::is_of_cloud;
use crate::config::{AgentEntry, AiStories, Config};
use crate::engine::create::desk::{Desk, on_disk};
use crate::engine::github_account::with_names;
use crate::engine::hosting::folders_of;

pub(super) struct Rules {
    /// The first choice first, with its model.
    pub programs: Vec<(Program, Option<String>)>,
    pub variables: Vec<String>,
    /// Whether a finished story goes to Jira without a question.
    pub creates: bool,
    /// Why only a model on this computer may get the texts, as a sentence, if that is so.
    pub stays_here: Option<String>,
}

impl Rules {
    fn of(config: &Config, project: &str) -> Self {
        let usual = Program::USUAL.map(Program::command);
        let allowed = config.ai.allowed(project, &usual).into_iter();
        let programs = allowed.filter_map(|entry| {
            let mut known = Program::ALL.into_iter();
            let program = known.find(|program| program.command() == entry.name)?;
            Some((program, entry.model))
        });
        Self {
            programs: programs.collect(),
            variables: config.ai.variables.clone(),
            creates: config.ai.stories(project) == AiStories::Create,
            stays_here: stays_here(config, project).then(|| only_here(project)),
        }
    }
}

impl Rules {
    /// For code of this repo, together with a story of this project. A program needs a yes
    /// for each folder of the repo, and has to be allowed for the story too.
    fn of_code(config: &Config, repo: &str, project: Option<&str>) -> Self {
        let mut rules = Self::of(config, project.unwrap_or_default());
        let folders = folders_of(config, repo);
        rules.programs.retain(|(program, model)| {
            let program = AgentEntry {
                name: program.command().into(),
                model: model.clone(),
            };
            let may_see = |agents: &[AgentEntry]| agents.iter().any(|one| one.allows(&program));
            !folders.is_empty() && folders.iter().all(|(_, agents)| may_see(agents))
        });
        if folders.iter().any(|(_, agents)| are_all_local(agents)) {
            rules.stays_here = Some(only_here(repo));
        }
        rules
    }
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
        project: Option<&str>,
    ) -> Result<Rules, String> {
        // The demo has no settings that could allow it, and its AI is made up.
        if self.settings.is_none() {
            return self.rules(project.unwrap_or_default()).await;
        }
        let (repo, project) = (repo.to_string(), project.map(String::from));
        let read = move |config| Rules::of_code(&with_names(config), &repo, project.as_deref());
        self.read_rules(read).await
    }

    async fn read_rules(
        &self,
        of: impl FnOnce(Config) -> Rules + Send + 'static,
    ) -> Result<Rules, String> {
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
