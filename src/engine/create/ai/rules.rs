//! What the user's settings say about AI, read anew for each request.

use crate::ai::Program;
use crate::ai::local::is_of_cloud;
use crate::config::{AgentEntry, AiStories, Config};
use crate::engine::create::desk::{Desk, on_disk};

pub(super) struct Rules {
    /// The first choice first, with its model.
    pub programs: Vec<(Program, Option<String>)>,
    pub variables: Vec<String>,
    /// Whether a finished story goes to Jira without a question.
    pub creates: bool,
    /// The project, if a repo of it allows only models on this computer.
    pub stays_here: Option<String>,
}

impl Rules {
    fn of(config: &Config, project: &str) -> Self {
        let usual = Program::ALL.map(Program::command);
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
            stays_here: stays_here(config, project).then(|| project.into()),
        }
    }
}

/// Whoever allows only models of Ollama wants to keep everything on this computer, unless
/// they name one of the internet themselves.
fn stays_here(config: &Config, project: &str) -> bool {
    let is_local = |agent: &AgentEntry| {
        let model = agent
            .model
            .as_deref()
            .and_then(|model| model.strip_prefix("ollama/"));
        agent.name == Program::OpenCode.command() && model.is_some_and(|model| !is_of_cloud(model))
    };
    let mut lists = config.ai.agents(project);
    lists.any(|agents| !agents.is_empty() && agents.iter().all(is_local))
}

impl Desk {
    /// With a mistake in the settings, nobody knows who may read a story.
    pub(super) async fn rules(&self, project: &str) -> Result<Rules, String> {
        let (settings, project) = (self.settings.clone(), project.to_string());
        on_disk(move || {
            let config = settings.as_deref().map_or_else(
                || Ok(Config::default()),
                |file| Config::load(file).map_err(|problems| first(&problems)),
            )?;
            Ok(Rules::of(&config, &project))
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
