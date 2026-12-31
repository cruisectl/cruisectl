//! Starts an agent for a story, after the user has seen all that it is told.

use std::collections::BTreeSet;
use std::time::Duration;

use uuid::Uuid;

use super::offer::{agent_now, program};
use super::prepare::{Refused, agreed, in_one};
use super::suggest::SAVED;
use super::unguarded::Guard;
use super::{Claim, Live};
use crate::agent::AgentPlace;
use crate::agent::live::{LiveJob, LiveLogin, NotOpened};
use crate::agent::quiet_here;
use crate::ai::Choice;
use crate::config::{AgentEntry, Config, Prepare};
use crate::domain::work::{Conversation, Work, WorkId, WorkPlace};
use crate::domain::{AgentAnswer, AgentKind, AgentStart, JiraAccount, SetupAnswer};
use crate::engine::Engine;
use crate::engine::create::{may_read_all, projects_beside};
use crate::engine::hosting::Host;
use crate::engine::hosting::folders::{AgreedSetup, LiveStart, NotOpen, Opening, repo_in};
use crate::engine::sessions::NewSession;
use crate::engine::works::{Book, Failure};
use crate::pty::{Launch, Network};
use crate::store::Program as Runs;
use crate::terminal::{Colors, Size};

pub(super) const OTHER_SETTINGS: &str =
    "Your settings changed, so no agent has started. Look at the story again first.";
const OTHER_MEANWHILE: &str =
    "Your settings changed meanwhile, so no agent has started. Try again.";

pub(super) const ASK_IN_FORM: &str =
    "Start an agent for the story instead: the form shows what you can do about it.";

const NO_WORKS: &str = "The database can't be read, so nobody knows whether another agent works \
     there. No agent has started. Try again in a moment.";

/// An agent that may start, and all that is known about it.
pub(super) struct Ready {
    pub work: WorkPlace,
    /// As the user or the settings have it.
    pub agent: AgentKind,
    pub job: LiveJob,
    pub claim: Claim,
    /// The ended session whose conversation goes on.
    pub resumes: Option<Uuid>,
    /// Why the user wants a fresh Git folder for it.
    pub fresh: Option<String>,
    /// What may happen in the folder before.
    pub agreed: AgreedSetup,
    /// What the user said to the setup that the repo suggests.
    pub answer: Option<SetupAnswer>,
    /// The projects and repos of other stories whose titles the agent gets.
    pub beside: Vec<String>,
}

/// An agent that runs, and what the engine needs to look after it.
pub(super) struct Started {
    pub session: Uuid,
    pub work: WorkPlace,
    pub opening: Opening,
    /// Its notes name changes that are gone since a setup.
    pub has_lost: bool,
    pub login: Box<dyn LiveLogin>,
    /// Is held as long as anybody works in the folder.
    pub claim: Claim,
}

impl Engine {
    pub(super) async fn start_live(
        &self,
        host: &Host,
        live: &Live,
        account: Option<&JiraAccount>,
        start: AgentStart,
        screen: (Size, Colors),
    ) -> Result<AgentAnswer, String> {
        // The engine waits for it when it stops.
        let token = live.tasks.token();
        let offer = self.offer(host, live, account, &start.story).await?;
        let brief = offer.brief(&start.instructions);
        let mut shown = offer.shown;
        let repo = shown.repo(&start.repo);
        let agent = repo.and_then(|repo| repo.agent(&start.agent)).cloned();
        if let Some(why) = agent.as_ref().and_then(|agent| agent.why_not.clone()) {
            return Err(why);
        }
        let known = agent.zip(program(&start.agent));
        let Some((agent, program)) = known.filter(|_| shown.is_as_seen(&start)) else {
            self.add_notes(host, live, &mut shown).await;
            return Ok(AgentAnswer::Changed(Box::new(shown)));
        };
        let conversation = Conversation {
            id: Uuid::new_v4(),
            is_started: false,
        };
        let work = WorkPlace {
            id: WorkId(conversation.id),
            story: start.story,
            repo: start.repo,
            branch: start.branch,
        };
        let beside = projects_beside(&work.story, &offer.story);
        let (config, _) = host.settings.read(false).await?;
        let claim = self.claim_for(host, live, &work).await?;
        let job = LiveJob {
            choice: Choice {
                program,
                model: start.model,
                allowed: vec![program],
                services: Vec::new(),
                variables: Vec::new(),
            },
            conversation,
            brief: Some(brief),
            continues_after_limit: config.continue_after_limit,
        };
        // Before anything is made for it.
        if let Some(brief) = &job.brief {
            brief.text().map_err(|why| why.to_string())?;
        }
        let ready = Ready {
            work,
            agent,
            job,
            claim,
            resumes: None,
            fresh: start.fresh,
            agreed: agreed(start.prepare),
            answer: start.setup,
            beside,
        };
        let answer = match live.guard {
            Guard::Sandbox => self.launch(host, live, account, ready, screen).await,
            Guard::User => {
                let agreed = start.without_sandbox;
                self.launch_unguarded((host, live), account, ready, agreed, screen)
                    .await
            }
        };
        drop(token);
        answer
    }

    /// Opens the folder and the login, and starts it.
    pub(super) async fn launch(
        &self,
        host: &Host,
        live: &Live,
        account: Option<&JiraAccount>,
        ready: Ready,
        screen: (Size, Colors),
    ) -> Result<AgentAnswer, String> {
        let Ready {
            work,
            agent,
            job,
            claim,
            resumes,
            fresh,
            agreed,
            answer,
            beside,
        } = ready;
        let start = match resumes {
            None => LiveStart::New { fresh },
            Some(_) => LiveStart::GoesOn,
        };
        let conversation = job.conversation.id;
        let continues = job.continues_after_limit;
        let mut opening = match live.folders.open(&work, &start).await {
            Ok(opening) => opening,
            // Only the form can ask.
            Err(NotOpen::NeedsFresh { why, .. }) if resumes.is_some() => {
                return Err(format!("{why} {ASK_IN_FORM}"));
            }
            Err(NotOpen::NeedsFresh { why, instead }) => {
                return Ok(AgentAnswer::NeedsFresh { why, instead });
            }
            Err(NotOpen::Failed(failure)) => return Err(format!("{}.", failure.why)),
        };
        // All this can take a while.
        let changed = match resumes {
            None => OTHER_SETTINGS,
            Some(_) => OTHER_MEANWHILE,
        };
        let notes = std::mem::take(&mut opening.notes);
        let wanted = (&agreed, answer.as_ref());
        let prepared = self.prepare_live(host, live, (&work, &claim), wanted, notes, changed);
        let (is_saved, prepared) = prepared.await;
        let saved = is_saved.then(|| SAVED.to_string());
        let has_lost;
        (opening.notes, has_lost) = match prepared {
            Ok(notes) => notes,
            Err(refused) => {
                live.folders.leave(&opening.place).await;
                return refused.with(saved).answer(resumes.is_none());
            }
        };
        let runs = Runs::Agent {
            agent: agent.id.clone(),
            story: work.story.clone(),
            repo: work.repo.clone(),
        };
        let started = async {
            let opened = live.agents.open(&opening.place, job).await?;
            let new = NewSession {
                colors: screen.1,
                conversation: Some(conversation.to_string()),
                resumes,
                ..session_of(&agent, runs, opened.launch, screen.0)
            };
            let given = (&opening.place, continues, &agreed.prepare, &*beside);
            let wanted = self
                .still_wants((host, live), &work, &agent, given, changed)
                .await;
            // A conversation that goes on is about no story of the board.
            let is_same_board = || match resumes {
                None => self.check_account(account),
                Some(_) => Ok(()),
            };
            let started = match wanted.and_then(|()| is_same_board()) {
                Ok(()) => self.start_session(new).await,
                Err(why) => Err(why),
            };
            match started {
                Ok(session) => Ok((session, opened.login)),
                // It may run all the same, and could still renew its login. The next
                // engine takes that back.
                Err(why) if self.terminals().given_up().is_cancelled() => {
                    Err(NotOpened::Failed(why))
                }
                Err(why) => {
                    let about = opened.login.finish().await;
                    Err(NotOpened::Failed(with(why, about)))
                }
            }
        };
        let (session, login) = match started.await {
            Ok(started) => started,
            Err(why) => {
                live.folders.leave(&opening.place).await;
                opening.notes.extend(saved);
                return Ok(not_started(why, opening.notes));
            }
        };
        let started = Started {
            session,
            work,
            opening,
            has_lost,
            login,
            claim,
        };
        self.look_after(live, started);
        Ok(AgentAnswer::Started(session))
    }

    /// Saves what the user said to the setup, and does what the folder needs. Returns whether
    /// the settings have the setup of the repo now, and all that [`Live::prepare`] does.
    async fn prepare_live(
        &self,
        host: &Host,
        live: &Live,
        (work, claim): (&WorkPlace, &Claim),
        (agreed, answer): (&AgreedSetup, Option<&SetupAnswer>),
        notes: Vec<String>,
        changed: &str,
    ) -> (bool, Result<(Vec<String>, bool), Refused>) {
        let of = (&*work.repo, &work.story);
        let is_saved = match self.take_setup_answer(host, of, answer).await {
            Ok(is_saved) => is_saved,
            Err(why) => return (false, Err(Refused::Else(in_one(None, why, notes)))),
        };
        let limit = Duration::from_secs(u64::from(agreed.prepare.minutes) * 60);
        claim.sets_up(agreed.prepare.setup.as_ref().map(|_| limit));
        let prepared = live.prepare(host, work, agreed, notes, changed).await;
        claim.sets_up(None);
        (is_saved, prepared)
    }

    /// Whether the user still wants this agent to see the code of the repo, with all that it was
    /// given: its place with what was put there, whether it goes on after a limit, and titles of
    /// stories in these other projects. If not, it is the error `changed`, since the agent
    /// would have that until its end.
    async fn still_wants(
        &self,
        (host, live): (&Host, &Live),
        work: &WorkPlace,
        agent: &AgentKind,
        (place, continues, prepare, beside): (&AgentPlace, bool, &Prepare, &[String]),
        changed: &str,
    ) -> Result<(), String> {
        let (config, _) = host.settings.read(false).await?;
        if !still_allows(&config, work, agent, beside) {
            return Err(changed.into());
        }
        let in_words = |failure: Failure| format!("{}.", failure.why);
        let repo = repo_in(&config, &work.repo, &work.story).map_err(in_words)?;
        let gives_the_same = config.continue_after_limit == continues
            && repo.prepare == *prepare
            && servers(&repo.network) == servers(&place.network)
            && live.folders.tools(repo).await.map_err(in_words)? == place.tools;
        if gives_the_same {
            Ok(())
        } else {
            Err(changed.into())
        }
    }

    /// Keeps all others away from the branch and the story, or says why that can't be.
    pub(super) async fn claim_for(
        &self,
        host: &Host,
        live: &Live,
        place: &WorkPlace,
    ) -> Result<Claim, String> {
        let claim = live.taken.claim(&place.repo, &place.branch, &place.story);
        // With the claim, no work can begin there while this looks.
        let claim = match claim {
            Some(claim) if !self.has_work_for(host, place).await? => Some(claim),
            _ => None,
        };
        claim.ok_or_else(|| live.taken.why_not(&place.repo, &place.branch, &place.story))
    }

    /// Whether an agent that works by itself has this branch, or the story in the same repo:
    /// in a public one, its branch can have another name.
    async fn has_work_for(&self, host: &Host, place: &WorkPlace) -> Result<bool, String> {
        let has_work = self.has_work(host, |work| is_in_the_way(work, place));
        has_work.await.ok_or_else(|| NO_WORKS.into())
    }

    /// Whether there is such a work. `None` if nobody knows.
    pub(in crate::engine::hosting) async fn has_work(
        &self,
        host: &Host,
        is_it: impl Fn(&Work) -> bool,
    ) -> Option<bool> {
        if host.works.is_loaded() {
            let works = host.works.states();
            return Some(works.iter().any(|state| is_it(&state.saved.work)));
        }
        // They go on as soon as the engine has loaded them.
        let works = self.book().works().await.ok()?;
        Some(works.items.iter().any(|saved| is_it(&saved.work)))
    }
}

/// Whether the settings still let this agent see the code of the repo and the titles of stories
/// in these other projects.
pub(super) fn still_allows(
    config: &Config,
    work: &WorkPlace,
    agent: &AgentKind,
    beside: &[String],
) -> bool {
    // How it works by itself doesn't matter in a terminal, and can depend on the story.
    let is_same = |now: AgentKind| now.model == agent.model && now.why_not == agent.why_not;
    let entry = AgentEntry {
        name: agent.id.clone(),
        model: agent.model.clone(),
    };
    agent_now(config, &work.repo, &work.story, &agent.id).is_some_and(is_same)
        && may_read_all(config, beside, &[entry])
}

/// A slow computer needs much longer for an answer than a service.
pub(super) fn session_of(agent: &AgentKind, runs: Runs, launch: Launch, size: Size) -> NewSession {
    NewSession {
        stalled: quiet_here(&agent.id, agent.model.as_deref()),
        ..NewSession::new(runs, launch, size)
    }
}

/// Neither their order nor a double one matters.
fn servers(network: &Network) -> BTreeSet<&str> {
    network.hosts.iter().map(String::as_str).collect()
}

pub(super) fn with(first: String, more: impl IntoIterator<Item = String>) -> String {
    let all: Vec<_> = std::iter::once(first).chain(more).collect();
    all.join(" ")
}

/// Its folder stays, and the next start finds nothing new about it. So `notes` are said now.
fn not_started(why: NotOpened, notes: Vec<String>) -> AgentAnswer {
    match why {
        NotOpened::NeedsLogin { why, command } => AgentAnswer::NeedsLogin {
            why,
            command,
            notes,
        },
        NotOpened::Failed(why) => AgentAnswer::Failed(with(why, notes)),
    }
}

fn is_in_the_way(work: &Work, place: &WorkPlace) -> bool {
    let is_same = work.branch == place.branch || work.story == place.story;
    is_same && !work.phase.is_over() && work.repo.eq_ignore_ascii_case(&place.repo)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::domain::fixtures::{at, key};
    use crate::domain::work::Phase;
    use crate::pty;

    #[test]
    fn an_agent_with_a_model_on_this_computer_gets_more_time() {
        let launch = || Launch {
            program: "opencode".into(),
            args: Vec::new(),
            folder: "/work".into(),
            env: Vec::new(),
            more: Vec::new(),
            size: pty::Size {
                rows: 24,
                columns: 80,
            },
            limits: pty::Limits::CleanUpOnly {
                in_work_folder: true,
            },
        };
        let size = Size {
            columns: 80,
            rows: 24,
        };
        let stalled = |id: &str, model: &str| {
            let agent = AgentKind {
                id: id.into(),
                name: String::new(),
                model: Some(model.into()),
                why_not: None,
                by_itself: Err(String::new()),
            };
            session_of(&agent, Runs::Shell, launch(), size).stalled
        };
        let long = Some(Duration::from_secs(45 * 60));
        assert_eq!(stalled("opencode", "ollama/qwen3:8b"), long);
        assert_eq!(stalled("opencode", "openai/gpt-5"), None);
        assert_eq!(stalled("claude", "ollama/qwen3:8b"), None);
    }

    #[test]
    fn one_agent_has_a_story_and_a_branch_in_a_repo() {
        let place = WorkPlace {
            id: WorkId(Uuid::nil()),
            story: key("PAY-1"),
            repo: "shop/pay".into(),
            branch: "feat/PAY-1".into(),
        };
        let work = |story, repo: &str, branch: &str| {
            let id = WorkId(Uuid::nil());
            Work::new(id, key(story), repo.into(), branch.into(), at(1))
        };
        for (story, repo, branch, is_in_the_way_of_it) in [
            ("PAY-1", "shop/pay", "feat/PAY-1", true),
            ("PAY-1", "Shop/Pay", "feat/PAY-1-cards", true),
            ("PAY-2", "shop/pay", "feat/PAY-1", true),
            ("PAY-2", "shop/pay", "feat/PAY-2", false),
            ("PAY-1", "shop/web", "feat/PAY-1", false),
        ] {
            let work = work(story, repo, branch);
            assert_eq!(
                is_in_the_way(&work, &place),
                is_in_the_way_of_it,
                "{work:?}"
            );
            let over = Work {
                phase: Phase::Dropped,
                ..work
            };
            assert!(!is_in_the_way(&over, &place));
        }
    }
}
