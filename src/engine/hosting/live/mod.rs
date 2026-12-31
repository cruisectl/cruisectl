//! Agents in terminals: the user hands them a story, and works with them.
//!
//! The user sees everything that an agent is told before it starts. Meanwhile, the
//! engine watches its login and its folder, and in the end it takes over the commits.

mod allow;
mod demo;
mod follow;
mod left;
mod local;
mod notes;
mod offer;
mod order;
mod prepare;
mod push;
mod resume;
mod start;
mod suggest;
mod unguarded;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tokio_util::task::TaskTracker;

pub(super) use self::allow::{SaveYes, Yes};
use self::notes::add_notes;
use self::offer::Offer;
pub(super) use self::prepare::preparing;
pub(super) use self::suggest::{NewSetup, SAVED, SaveSetup};
use self::unguarded::Guard;
use super::Host;
use super::folders::LiveFolders;
use crate::agent::live::LiveAgents;
use crate::ai::Program;
use crate::blocking::Repeated;
use crate::clean::clean;
use crate::domain::{AgentAnswer, AgentOffer, AgentRequest, JiraAccount, StoryKey};
use crate::engine::Engine;
use crate::engine::create::DISK_LIMIT;
use crate::terminal::{Colors, Size};

/// How long the user waits for the form until nobody can say whether a file holds secrets.
const PATIENCE: Duration = Duration::from_secs(3);
/// Between two looks at a folder in which an agent works.
const PAUSE: Duration = Duration::from_secs(5);
/// The place of all work folders, in the data folder.
const WORK: &str = "work";

const NO_AGENTS: &str = "Agents can't start here. Please report this.";

/// What agents in terminals need.
pub(super) struct Live {
    folders: Arc<dyn LiveFolders>,
    agents: Arc<dyn LiveAgents>,
    /// The work folders that somebody has right now.
    taken: Taken,
    /// Those that start, run or are looked after.
    tasks: TaskTracker,
    pause: Duration,
    /// For a look into `files`, and for `programs`.
    patience: Duration,
    /// For a yes that goes into the settings.
    saving: Duration,
    /// Where all work folders are.
    root: PathBuf,
    guard: Guard,
    /// The warning that the user has agreed to on this computer, if there is no sandbox.
    agreed: PathBuf,
    /// Looks into the files that agents get from the user, on whatever disk they are.
    files: Arc<Repeated<Vec<bool>>>,
    /// Looks which AI programs are installed.
    programs: Arc<Repeated<Vec<Program>>>,
}

impl Live {
    pub fn new(folders: Arc<dyn LiveFolders>, agents: Arc<dyn LiveAgents>, data: &Path) -> Self {
        // Without links, as the folders of shells.
        let data = data.canonicalize().unwrap_or_else(|_| data.into());
        Self {
            folders,
            agents,
            taken: Taken::default(),
            tasks: TaskTracker::new(),
            pause: PAUSE,
            patience: PATIENCE,
            saving: DISK_LIMIT,
            root: data.join(WORK),
            guard: Guard::here(),
            agreed: data.join(unguarded::AGREED),
            files: Arc::default(),
            programs: Arc::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Place {
    Branch(String),
    /// In a public repo, the branch of the same story can have another name for another
    /// agent.
    Story(StoryKey),
}

/// The repo in lowercase, and what somebody has there.
type Part = (String, Place);

#[derive(Clone, Copy)]
pub(super) enum HeldBy {
    Agent,
    /// Its setup runs there now. It ends at this time, however slow it is.
    SetupUntil(Instant),
    /// Something that the user has asked for, such as an undo.
    User,
    /// Its work folder goes to the trash, which nobody has asked for.
    CleanUp,
}

#[derive(Clone, Default)]
struct Taken(Arc<Mutex<HashMap<Part, HeldBy>>>);

/// Nobody else gets this work folder or this story in the same repo while somebody has this.
pub(super) struct Claim {
    taken: Taken,
    parts: Vec<Part>,
}

fn parts(repo: &str, branch: &str, story: &StoryKey) -> Vec<Part> {
    let mut parts = branch_alone(repo, branch);
    parts.push((repo.to_ascii_lowercase(), Place::Story(story.clone())));
    parts
}

/// For something that has no story.
fn branch_alone(repo: &str, branch: &str) -> Vec<Part> {
    vec![(repo.to_ascii_lowercase(), Place::Branch(branch.into()))]
}

impl Taken {
    /// `None` if somebody has one of them already.
    fn claim(&self, repo: &str, branch: &str, story: &StoryKey) -> Option<Claim> {
        self.claim_all(parts(repo, branch, story), HeldBy::Agent)
    }

    fn claim_all(&self, parts: Vec<Part>, by: HeldBy) -> Option<Claim> {
        let mut taken = self.lock();
        if parts.iter().any(|part| taken.contains_key(part)) {
            return None;
        }
        taken.extend(parts.iter().cloned().map(|part| (part, by)));
        Some(Claim {
            taken: self.clone(),
            parts,
        })
    }

    /// For the user, if there is no [`Claim`].
    fn why_not(&self, repo: &str, branch: &str, story: &StoryKey) -> String {
        let of = format!("{story} or on the branch {}", clean(branch));
        self.who_has(&parts(repo, branch, story), &of)
    }

    fn who_has(&self, parts: &[Part], of: &str) -> String {
        let taken = self.lock();
        let held: Vec<HeldBy> = parts
            .iter()
            .filter_map(|part| taken.get(part).copied())
            .collect();
        let ends = held.iter().find_map(|by| match by {
            HeldBy::SetupUntil(end) => Some(*end),
            HeldBy::Agent | HeldBy::User | HeldBy::CleanUp => None,
        });
        let Some(end) = ends else {
            if held.iter().any(|by| matches!(by, HeldBy::CleanUp)) {
                return "Its work folder is being cleaned up, because its pull request was merged. \
                        Try again in a moment."
                    .into();
            }
            if held.iter().any(|by| matches!(by, HeldBy::User)) {
                return format!(
                    "Something else that you have asked for is still under way on {of}. Try again \
                     in a moment."
                );
            }
            return format!(
                "Another agent still works on {of}, or its work is being put away. Look at \
                 :agents, or try again in a moment."
            );
        };
        let left = end.saturating_duration_since(Instant::now());
        let minutes = left.as_secs().div_ceil(60).max(1);
        format!(
            "The setup still runs for another agent on {of}, for {minutes} min at most. That agent \
             starts afterwards. To end the setup sooner, run \"cruisectl stop\", which also ends \
             everything else that runs in cruisectl."
        )
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<Part, HeldBy>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Claim {
    /// Others hear from now on that a setup runs there, for so long at most. `None` once it is
    /// over.
    fn sets_up(&self, limit: Option<Duration>) {
        let end = limit.and_then(|limit| Instant::now().checked_add(limit));
        let by = end.map_or(HeldBy::Agent, HeldBy::SetupUntil);
        let mut taken = self.taken.lock();
        taken.extend(self.parts.iter().cloned().map(|part| (part, by)));
    }

    /// Others hear from now on that no agent holds it, but something else for the user.
    fn is_for_user(&self) {
        let mut taken = self.taken.lock();
        let parts = self.parts.iter().cloned();
        taken.extend(parts.map(|part| (part, HeldBy::User)));
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut taken = self.taken.lock();
        for part in &self.parts {
            taken.remove(part);
        }
    }
}

impl Engine {
    /// Something about an agent in a terminal. It goes on even if nobody waits for the
    /// answer.
    pub async fn agent(
        &self,
        account: Option<JiraAccount>,
        request: AgentRequest,
        screen: (Size, Colors),
    ) -> AgentAnswer {
        let host = self.host();
        let answer = match host.as_deref().map(|host| (host, &host.live)) {
            Some((host, Some(live))) => match request {
                AgentRequest::Look(story) => {
                    let offer = self.offer_with_notes(host, live, account.as_ref(), &story);
                    offer.await.map(AgentAnswer::Offer)
                }
                AgentRequest::Start(start) => {
                    let _at_work = self.begin_work();
                    let starting = self.start_live(host, live, account.as_ref(), *start, screen);
                    // It has many steps, so it's large.
                    Box::pin(starting).await
                }
                AgentRequest::Resume(session) => {
                    let _at_work = self.begin_work();
                    let of = (session, None);
                    let going_on = self.resume_live(host, live, account.as_ref(), of, screen);
                    Box::pin(going_on).await
                }
                AgentRequest::ResumeAfterSetup { session, minutes } => {
                    let _at_work = self.begin_work();
                    let of = (session, Some(minutes));
                    let going_on = self.resume_live(host, live, account.as_ref(), of, screen);
                    Box::pin(going_on).await
                }
                AgentRequest::OpenWork(session) => {
                    let open = self.open_work_of(live, session).await;
                    open.map(AgentAnswer::OpenWork)
                }
                AgentRequest::LookAtPush(session) => {
                    let _at_work = self.begin_work();
                    Box::pin(self.look_at_push(host, live, session)).await
                }
                AgentRequest::Push(order) => {
                    let _at_work = self.begin_work();
                    Box::pin(self.push_session(host, live, *order)).await
                }
                AgentRequest::Allow(yes) => {
                    let _at_work = self.begin_work();
                    self.allow(host, live, account.as_ref(), *yes).await
                }
            },
            _ if self.lock().demo => {
                let made_up = self.agent_of_demo(account.as_ref(), request, screen);
                made_up.await
            }
            _ => Err(NO_AGENTS.into()),
        };
        answer.unwrap_or_else(AgentAnswer::Failed)
    }

    /// All that the form shows before the user has decided anything.
    async fn offer_with_notes(
        &self,
        host: &Host,
        live: &Live,
        account: Option<&JiraAccount>,
        story: &StoryKey,
    ) -> Result<Box<AgentOffer>, String> {
        let Offer { mut shown, .. } = self.offer(host, live, account, story).await?;
        self.add_notes(host, live, &mut shown).await;
        Ok(Box::new(shown))
    }

    /// What others know about it: Ollama and GitHub. Neither waits for the other.
    async fn add_notes(&self, host: &Host, live: &Live, offer: &mut AgentOffer) {
        let story = offer.story.clone();
        let names: Vec<_> = offer.repos.iter().map(|repo| repo.name.clone()).collect();
        if live.guard == Guard::User {
            // No setup runs there.
            add_notes(&live.agents, offer).await;
            unguarded::fit_notes(offer);
            return;
        }
        let ideas = self.setup_ideas(host, &story, &names);
        let (ideas, ()) = tokio::join!(ideas, add_notes(&live.agents, offer));
        for (at, idea) in ideas {
            offer.repos[at].idea = Some(idea);
        }
    }

    /// Where all work folders are, if there can be any.
    pub(in crate::engine) fn work_root(&self) -> Option<PathBuf> {
        let host = self.host()?;
        host.live.as_ref().map(|live| live.root.clone())
    }
}

impl Host {
    /// Keeps agents in terminals away from this story and branch, as long as somebody has the
    /// claim. It is an error for the user if one has them already.
    pub(super) fn claim(
        &self,
        repo: &str,
        branch: &str,
        story: &StoryKey,
    ) -> Result<Option<Claim>, String> {
        let Some(live) = &self.live else {
            return Ok(None);
        };
        let claim = live.taken.claim(repo, branch, story);
        claim
            .map(Some)
            .ok_or_else(|| live.taken.why_not(repo, branch, story))
    }

    /// The same for something that is done on a branch whose story nobody knows for sure.
    pub(super) fn claim_branch(
        &self,
        repo: &str,
        branch: &str,
        by: HeldBy,
    ) -> Result<Option<Claim>, String> {
        let Some(live) = &self.live else {
            return Ok(None);
        };
        let parts = branch_alone(repo, branch);
        let of = format!("the branch {}", clean(branch));
        let claim = live.taken.claim_all(parts.clone(), by);
        claim
            .map(Some)
            .ok_or_else(|| live.taken.who_has(&parts, &of))
    }

    /// Waits until the agents that have just ended are looked after.
    pub(super) async fn close_live(&self) {
        if let Some(live) = &self.live {
            live.tasks.close();
            live.tasks.wait().await;
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
