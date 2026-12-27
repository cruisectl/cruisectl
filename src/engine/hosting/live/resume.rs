//! Goes on with an agent that has ended, and looks what one that runs has not saved yet.

use std::time::Duration;

use tokio::time::timeout;
use uuid::Uuid;

use super::Live;
use super::offer::{agent_now, program};
use super::start::Ready;
use crate::agent::live::LiveJob;
use crate::ai::Choice;
use crate::clean::clean;
use crate::domain::work::{Conversation, WorkId, WorkPlace};
use crate::domain::{AgentAnswer, JiraAccount, OpenWork};
use crate::engine::Engine;
use crate::engine::hosting::Host;
use crate::engine::hosting::folders::repo_in;
use crate::engine::works::Failure;
use crate::store::{Program as Runs, SavedSession};
use crate::terminal::{Colors, Size};

/// The user waits for the answer before they stop an agent.
const PATIENCE: Duration = Duration::from_secs(15);

const NOT_THIS: &str = "This session can't go on. Start an agent for its story instead: it finds \
     the files as they are.";
const NO_FOLDER: &str = "Its work folder is gone, so the agent can't go on there. Start an agent \
     for the story instead.";
const GONE: &str = "Its work folder is gone.";
const HAS_ENDED: &str = "It has ended already.";
const TOO_LONG: &str = "The look took too long.";

impl Engine {
    /// Starts the agent of this ended session again, in the same folder and with the same
    /// conversation. It is told nothing new, so it waits for the user.
    pub(super) async fn resume_live(
        &self,
        host: &Host,
        live: &Live,
        account: Option<&JiraAccount>,
        session: Uuid,
        screen: (Size, Colors),
    ) -> Result<AgentAnswer, String> {
        // The engine waits for it when it stops.
        let _token = live.tasks.token();
        let saved = self.lock().own.resumable(session).ok_or(NOT_THIS)?;
        let id = saved.conversation.as_deref();
        let id = id.and_then(|id| Uuid::parse_str(id).ok()).ok_or(NOT_THIS)?;
        let Some(Found { agent, place }) = find(live, saved).await? else {
            return Err(NO_FOLDER.into());
        };
        // As for a new agent, what counts is what the settings say now.
        let (config, _) = host.settings.read(false).await?;
        let known = agent_now(&config, &place.repo, &agent).zip(program(&agent));
        let (agent, program) = known.ok_or_else(|| {
            format!(
                "Your settings don't name {} for {} any more, so it can't go on.",
                clean(&agent),
                clean(&place.repo)
            )
        })?;
        if let Some(why) = agent.why_not.clone() {
            return Err(why);
        }
        let repo = repo_in(&config, &place.repo, &place.story).map_err(|failure| why(&failure))?;
        let prepare = repo.prepare.clone();
        let claim = self.claim_for(host, live, &place).await?;
        let job = LiveJob {
            choice: Choice {
                program,
                model: agent.model.clone(),
                allowed: vec![program],
                services: Vec::new(),
                variables: Vec::new(),
            },
            conversation: Conversation {
                id,
                is_started: true,
            },
            brief: None,
            continues_after_limit: config.continue_after_limit,
        };
        let ready = Ready {
            work: place,
            agent,
            job,
            claim,
            resumes: Some(session),
            fresh: None,
            prepare,
        };
        self.launch(host, live, account, ready, screen).await
    }

    /// What a stop of this agent would leave unsaved.
    pub(super) async fn open_work_of(
        &self,
        live: &Live,
        session: Uuid,
    ) -> Result<OpenWork, String> {
        let saved = self.lock().own.agent_at_work(session).ok_or(HAS_ENDED)?;
        let look = async {
            let Some(found) = find(live, saved).await? else {
                return Err(GONE.into());
            };
            live.folders
                .open_work(&found.place)
                .await
                .map_err(|failure| why(&failure))
        };
        timeout(PATIENCE, look).await.map_err(|_| TOO_LONG)?
    }
}

/// An agent of a session, and where it works.
struct Found {
    agent: String,
    place: WorkPlace,
}

/// `None` if its folder is gone.
async fn find(live: &Live, saved: SavedSession) -> Result<Option<Found>, String> {
    let Runs::Agent { agent, story, repo } = saved.program else {
        return Err(NOT_THIS.into());
    };
    let branch = live.folders.branch_at(&repo, &saved.folder).await;
    let place = |branch| WorkPlace {
        id: WorkId(saved.id),
        story,
        repo,
        branch,
    };
    let branch = branch.map_err(|failure| why(&failure))?;
    Ok(branch.map(|branch| Found {
        agent,
        place: place(branch),
    }))
}

fn why(failure: &Failure) -> String {
    format!("{}.", failure.why)
}
