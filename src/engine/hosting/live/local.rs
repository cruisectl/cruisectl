//! What the user should know about models on this computer before an agent uses one.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinSet;
use tokio::time::timeout;

use crate::agent::live::LiveAgents;
use crate::agent::local_model;
use crate::ai::local::LocalError;
use crate::domain::{AgentOffer, LocalNote};

/// The user waits for the form, and it helps without this too.
const PATIENCE: Duration = Duration::from_secs(3);

/// Asks Ollama about all that the agents of this offer could use, at the same time.
pub(super) async fn add_local_notes(agents: &Arc<dyn LiveAgents>, offer: &mut AgentOffer) {
    let mut found = BTreeSet::new();
    let mut add = |id: &str, model: &Option<String>| {
        let model = model.as_deref();
        if let Some((model, name)) = model.zip(local_model(id, model)) {
            found.insert((id.to_string(), model.to_string(), name.to_string()));
        }
    };
    for agent in offer.agents_to_allow() {
        add(&agent.id, &agent.model);
    }
    for agent in offer.repos.iter().flat_map(|repo| &repo.agents) {
        add(&agent.id, &agent.model);
        if let Ok(alone) = &agent.by_itself {
            add(&agent.id, &alone.model);
            add(&alone.reviewer.id, &alone.reviewer.model);
        }
    }
    let mut looks = JoinSet::new();
    for (agent, model, name) in found {
        let agents = Arc::clone(agents);
        looks.spawn(async move {
            let looked = timeout(PATIENCE, agents.look_for_model(&name)).await;
            let looked = looked.unwrap_or(Err(LocalError::Slow));
            let is_here = looked.is_ok();
            let is_elsewhere = matches!(looked, Err(LocalError::Elsewhere { .. }));
            let warning = match looked {
                Ok(model) => model.warning(),
                Err(error) => Some(error.to_string().into()),
            };
            let (warning, advice) = warning.map(|it| (it.what, it.advice)).unzip();
            LocalNote {
                agent,
                model,
                is_here,
                is_elsewhere,
                warning,
                advice: advice.flatten(),
            }
        });
    }
    offer.local = looks.join_all().await;
}

#[cfg(test)]
pub(super) mod tests {
    use std::path::Path;

    use async_trait::async_trait;

    use super::*;
    use crate::agent::AgentPlace;
    use crate::agent::live::{LiveJob, NotOpened, Opened};
    use crate::ai::Program;
    use crate::ai::local::LocalModel;
    use crate::domain::{AgentKind, AgentRepo, Alone, RepoChecks, Reviewer, StoryKey};
    use crate::pty::Launch;

    pub struct Nothing;

    #[async_trait]
    impl LiveAgents for Nothing {
        fn installed(&self) -> Vec<Program> {
            Vec::new()
        }

        async fn open(&self, _: &AgentPlace, _: LiveJob) -> Result<Opened, NotOpened> {
            Err(NotOpened::Failed("Not here.".into()))
        }

        async fn open_unguarded(&self, _: &Path, _: &Path, _: &LiveJob) -> Result<Launch, String> {
            Err("Nothing starts.".into())
        }

        async fn look_for_model(&self, name: &str) -> Result<LocalModel, LocalError> {
            Err(LocalError::Missing(name.into()))
        }

        fn needs(&self, _: Program, _: Option<&str>) -> Option<String> {
            None
        }
    }

    /// The reviewer gets the code too, and each way to work can have a model of its own.
    pub fn offer_with_three_models() -> AgentOffer {
        let model = |name: &str| Some(format!("ollama/{name}"));
        let agent = AgentKind {
            id: "opencode".into(),
            name: "OpenCode".into(),
            model: model("live"),
            why_not: None,
            by_itself: Ok(Alone {
                model: model("alone"),
                reviewer: Reviewer {
                    id: "opencode".into(),
                    name: "OpenCode".into(),
                    model: model("second"),
                },
            }),
        };
        let repo = AgentRepo {
            name: "shop/pay".into(),
            branch: Ok("feat/pay".into()),
            commits_as: Ok("Alex <alex@example.com>".into()),
            agents: vec![agent],
            since_main: None,
            passed_over: None,
            why_first: None,
            has_tests: true,
            asks_copilot: false,
            checks: RepoChecks::Planned,
            prepare: crate::domain::Preparing::default(),
            has_servers: true,
            idea: None,
        };
        AgentOffer {
            story: StoryKey("PAY-1".into()),
            title: String::new(),
            repos: vec![repo.clone(), repo],
            instructions: String::new(),
            task: String::new(),
            by_itself: None,
            local: Vec::new(),
            notes: Vec::new(),
            to_allow: Vec::new(),
        }
    }

    #[tokio::test]
    async fn every_model_that_the_user_can_choose_is_looked_at_once() {
        let mut offer = offer_with_three_models();
        let agents: Arc<dyn LiveAgents> = Arc::new(Nothing);

        add_local_notes(&agents, &mut offer).await;

        let mut models: Vec<_> = offer.local.iter().map(|note| &*note.model).collect();
        models.sort_unstable();
        assert_eq!(models, ["ollama/alone", "ollama/live", "ollama/second"]);
    }
}
