//! Agents where our sandbox doesn't work: they start beside the user as in their own terminal,
//! once they have agreed to a warning. There, nothing of cruisectl limits an agent, so none works
//! by itself and no setup runs.

use std::sync::Arc;

use uuid::Uuid;

use super::follow::put_away;
use super::offer::program;
use super::start::{OTHER_SETTINGS, Ready, session_of, still_allows, with};
use super::{Claim, Live};
use crate::agent::live::check_unguarded;
use crate::config::Prepare;
use crate::domain::{AgentAnswer, AgentKind, AgentOffer, JiraAccount};
use crate::engine::Engine;
use crate::engine::create::on_disk;
use crate::engine::hosting::Host;
use crate::engine::hosting::folders::{LiveFolders, OpenFolder, repo_in};
use crate::engine::sessions::{HAS_NO_SANDBOX, NewSession, missing_note};
use crate::files;
use crate::git::variables_for_shell;
use crate::store::Program as Runs;
use crate::terminal::{Colors, Size};

/// What the file with the warning that the user has agreed to is called, in the data folder.
pub(super) const AGREED: &str = "agents-without-sandbox";

/// `{}` is the name of the program. Whoever has agreed to other words is asked again.
const WARNING: &str = "\
This agent runs without a sandbox.
On macOS, cruisectl can't lock an agent in. It starts like {} in your own terminal: it can read \
and change everything that you can, not only the folder of this story, and it can use your logins \
and the internet. What it does without asking you is up to your own settings of {}.
Stay beside it, and read what it asks before you say yes.";

const ONLY_ON_LINUX: &str = "Agents work by themselves only on Linux, in the sandbox of \
     cruisectl. Here you can start one in a terminal and work with it.";

/// What keeps an agent away from everything that isn't its business.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Guard {
    Sandbox,
    /// The user, who sees what it does and answers its questions.
    User,
}

impl Guard {
    pub fn here() -> Self {
        if HAS_NO_SANDBOX {
            Self::User
        } else {
            Self::Sandbox
        }
    }
}

fn warning(agent: &AgentKind) -> String {
    WARNING.replace("{}", &agent.name)
}

/// Why some of them can't start, or not by themselves. What the settings don't allow comes
/// first, and those that can start come before the others.
pub(super) fn fit_agents(agents: &mut [AgentKind]) {
    for agent in &mut *agents {
        let check = program(&agent.id).map_or(Ok(()), check_unguarded);
        let why = check.err().map(|error| error.to_string());
        agent.why_not = agent.why_not.take().or(why);
        if agent.by_itself.is_ok() {
            agent.by_itself = Err(ONLY_ON_LINUX.into());
        }
    }
    agents.sort_by_key(|agent| agent.why_not.is_some());
}

/// Each uses the login of the user, and says itself if there is none. cruisectl keeps nothing
/// with which a conversation could go on.
pub(super) fn fit_notes(offer: &mut AgentOffer) {
    for note in &mut offer.notes {
        note.needs = None;
        note.goes_on = false;
    }
}

/// What the settings name for the folder and nobody does there.
fn left_out(prepare: &Prepare) -> Option<String> {
    let setup = prepare.setup.as_ref().map(|_| "run the setup");
    let files = (!prepare.files.is_empty()).then_some("copy the files");
    let both: Vec<&str> = setup.into_iter().chain(files).collect();
    (!both.is_empty()).then(|| {
        format!(
            "cruisectl didn't {} of your settings, since that needs its sandbox. If the agent \
             needs it, do it yourself in the work folder.",
            both.join(" or ")
        )
    })
}

impl Live {
    /// Whether the user has agreed to these words, now or earlier on this computer.
    async fn is_agreed(&self, warning: &str, now: Option<&str>) -> bool {
        let file = self.agreed.clone();
        if now == Some(warning) {
            let saved = on_disk(move || files::replace(&file, WARNING)).await;
            // Then they are asked again the next time.
            match saved {
                Ok(Ok(())) => {}
                Ok(Err(error)) => tracing::warn!("could not save a yes: {error}"),
                Err(why) => tracing::warn!("could not save a yes: {why}"),
            }
            return true;
        }
        let known = on_disk(move || std::fs::read_to_string(file)).await;
        matches!(known, Ok(Ok(text)) if text == WARNING)
    }
}

impl Engine {
    /// Starts it with the login and the settings of the user, or asks first. `agreed` is the
    /// warning that they have just said yes to.
    pub(super) async fn launch_unguarded(
        &self,
        (host, live): (&Host, &Live),
        account: Option<&JiraAccount>,
        ready: Ready,
        agreed: Option<String>,
        screen: (Size, Colors),
    ) -> Result<AgentAnswer, String> {
        let warning = warning(&ready.agent);
        if !live.is_agreed(&warning, agreed.as_deref()).await {
            return Ok(AgentAnswer::AsksFirst { warning });
        }
        let opened = live.folders.open_unguarded(&ready.work).await;
        let mut place = opened.map_err(|failure| format!("{}.", failure.why))?;
        let started = self.start_in(host, live, account, &ready, &mut place, screen);
        let session = match started.await {
            Ok(session) => session,
            Err(why) => {
                live.folders.leave_unguarded(&place).await;
                return Err(with(why, place.notes));
            }
        };
        let (engine, folders) = (self.clone(), Arc::clone(&live.folders));
        live.tasks.spawn(async move {
            engine
                .follow_unguarded(folders, session, place, ready.claim)
                .await;
        });
        Ok(AgentAnswer::Started(session))
    }

    async fn start_in(
        &self,
        host: &Host,
        live: &Live,
        account: Option<&JiraAccount>,
        ready: &Ready,
        place: &mut OpenFolder,
        (size, colors): (Size, Colors),
    ) -> Result<Uuid, String> {
        let Ready {
            work,
            agent,
            job,
            beside,
            ..
        } = ready;
        let own = variables_for_shell(&live.root, &place.folder).await;
        place.notes.extend(missing_note(&own, "agent"));
        let launch = live.agents.open_unguarded(&place.folder, &place.temp, job);
        let mut launch = launch.await?;
        launch.more.extend(own.variables);
        // All this can take a while.
        let (config, _) = host.settings.read(false).await?;
        if !still_allows(&config, work, agent, beside) {
            return Err(OTHER_SETTINGS.into());
        }
        self.check_account(account)?;
        let repo = repo_in(&config, &work.repo, &work.story);
        let repo = repo.map_err(|failure| format!("{}.", failure.why))?;
        place.notes.extend(left_out(&repo.prepare));
        let runs = Runs::Agent {
            agent: agent.id.clone(),
            story: work.story.clone(),
            repo: work.repo.clone(),
        };
        let new = NewSession {
            colors,
            notes: place.notes.clone(),
            is_unguarded: true,
            ..session_of(agent, runs, launch, size)
        };
        self.start_session(new).await
    }

    /// Until its end. There is no login to give back, and its commits are on the branch already.
    async fn follow_unguarded(
        &self,
        folders: Arc<dyn LiveFolders>,
        session: Uuid,
        place: OpenFolder,
        claim: Claim,
    ) {
        if !self.until_ended(session).await {
            return;
        }
        folders.leave_unguarded(&place).await;
        self.change(|state| state.note(session, vec![put_away(&place.folder)]));
        drop(claim);
    }
}
