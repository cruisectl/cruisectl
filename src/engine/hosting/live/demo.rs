//! The same in the demo, where a small script plays the agent.

use std::time::Duration;

use tokio::time::sleep;

use super::NO_AGENTS;
use super::allow::CANNOT_ALLOW;
use super::offer::Offer;
use crate::ai::Program;
use crate::config::DEFAULT_BRANCH;
use crate::domain::repo_check::GuideStory;
use crate::domain::{
    AgentAnswer, AgentKind, AgentOffer, AgentRepo, AgentRequest, AgentStart, JiraAccount, OpenWork,
    Preparing, RepoChecks, StoryKey,
};
use crate::engine::Engine;
use crate::engine::sessions::NewSession;
use crate::git::branch_name;
use crate::store::Program as Runs;
use crate::terminal::{Colors, Size};

const ONLY_LIVE: &str = "In the demo, no agent works by itself.";
const NO_PUSH: &str = "The demo has no work folders, so there is nothing to push.";
const NO_CONVERSATION: &str = "In the demo, no agent goes on with a conversation. Start a new \
                               one for the story instead.";
/// Long enough to see that it starts.
const TIME: Duration = Duration::from_millis(800);

impl Engine {
    pub(super) async fn agent_of_demo(
        &self,
        account: Option<&JiraAccount>,
        request: AgentRequest,
        screen: (Size, Colors),
    ) -> Result<AgentAnswer, String> {
        match request {
            AgentRequest::Look(story) => {
                let offer = self.offer_of_demo(account, &story).await?;
                Ok(AgentAnswer::Offer(Box::new(offer)))
            }
            AgentRequest::Start(start) => self.play(account, *start, screen).await,
            AgentRequest::Resume(_) | AgentRequest::ResumeAfterSetup { .. } => {
                Err(NO_CONVERSATION.into())
            }
            AgentRequest::LookAtPush(_) | AgentRequest::Push(_) => Err(NO_PUSH.into()),
            // It allows its only agent everywhere, and has no settings.
            AgentRequest::Allow(_) => Err(CANNOT_ALLOW.into()),
            // The scripts change no files.
            AgentRequest::OpenWork(_) => Ok(AgentAnswer::OpenWork(OpenWork::default())),
        }
    }

    async fn offer_of_demo(
        &self,
        account: Option<&JiraAccount>,
        key: &StoryKey,
    ) -> Result<AgentOffer, String> {
        let story = self.story_on_board(account, key)?;
        let branch = |repo: &str| {
            let branch = branch_name(repo, DEFAULT_BRANCH, key, &story.title, &story.kind);
            branch.map_err(|error| error.to_string())
        };
        let claude = AgentKind {
            id: Program::Claude.command().into(),
            name: Program::Claude.name().into(),
            model: None,
            why_not: None,
            by_itself: Err(ONLY_LIVE.into()),
        };
        let repo = |name: String| AgentRepo {
            branch: branch(&name),
            commits_as: Ok("Alex <alex@example.com>".into()),
            name,
            agents: vec![claude.clone()],
            since_main: None,
            passed_over: None,
            why_first: None,
            has_tests: false,
            asks_copilot: false,
            checks: RepoChecks::Planned,
            prepare: Preparing::default(),
            has_servers: false,
            opened: None,
            idea: None,
        };
        let mut names: Vec<_> = {
            let snapshot = self.updates().borrow();
            snapshot.repos.iter().map(|repo| repo.id.clone()).collect()
        };
        let named = names
            .iter()
            .position(|name| GuideStory::is_title_for(&story.title, name));
        let mut why_first = None;
        if let Some(at) = named.filter(|at| *at > 0) {
            why_first = Some(format!("The title names {}.", names[at]));
            names[..=at].rotate_right(1);
        }
        let mut repos: Vec<_> = names.into_iter().map(repo).collect();
        if let Some(first) = repos.first_mut() {
            first.why_first = why_first;
        }
        let Offer { shown, .. } = self.offer_in(account, key, repos, None, None).await?;
        Ok(shown)
    }

    async fn play(
        &self,
        account: Option<&JiraAccount>,
        start: AgentStart,
        screen: (Size, Colors),
    ) -> Result<AgentAnswer, String> {
        let shown = self.offer_of_demo(account, &start.story).await?;
        if !shown.is_as_seen(&start) {
            return Ok(AgentAnswer::Changed(Box::new(shown)));
        }
        let play = self.ports().agents.play(&start.instructions);
        let launch = play.ok_or(NO_AGENTS)?;
        sleep(TIME).await;
        let program = Runs::Agent {
            agent: start.agent,
            story: start.story,
            repo: start.repo,
        };
        let new = NewSession {
            colors: screen.1,
            ..NewSession::new(program, launch, screen.0)
        };
        let session = self.start_session(new).await?;
        Ok(AgentAnswer::Started(session))
    }
}
