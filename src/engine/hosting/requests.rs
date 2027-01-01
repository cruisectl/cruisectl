//! What the user wants from the works.

use std::collections::HashSet;
use std::time::Duration;

use jiff::Timestamp;
use tokio::task::JoinSet;
use tokio::time::timeout;

use super::Host;
use super::branches::{UntoldInBranch, start_of_branches};
use super::live::{SAVED, opened, preparing, work_alone};
use super::reviewer::review_after;
use super::settings::copilot_effort;
use super::sources::{hides_key, tells_everybody};
use crate::agent::agent_programs;
use crate::ai::Program;
use crate::clean::clean;
use crate::config::{AgentEntry, Config, MissingRepo, RepoConfig};
use crate::domain::review::{Decision, Said};
use crate::domain::work::{
    HandOver, Hold, LostFile, Need, Noted, Open, OwnWords, UserWish, Wish, WorkId, WorkRequest,
};
use crate::domain::{
    IssueGap, LineRemark, NotedBranch, NotesOf, Story, StoryKey, StoryService, either, tells_opened,
};
use crate::engine::Engine;
use crate::engine::create::{issues_stay_here, why_no_issue};
use crate::engine::text::missing;
use crate::engine::works::{MOVED_ON, NewWork, reader_of};
use crate::protocol::ActionOutcome;
use crate::secrets::Hidden;
use crate::store::{Beside, TrialSecrets};

const ONLY_A_DEMO: &str = "In the demo, no agent builds a story for real. Nothing was changed.";
const OTHER_ACCOUNT: &str =
    "The account changed, so no agent has begun. Close the form and press s to see it again.";
const OTHER_OFFER: &str = "Something on the form is different by now, so no agent has begun. Close it and press s to see it again.";
const GIVEN: &str = "The agent gets this comment.";
const OTHER_NOTES: &str = "Your notes have changed since, so the agent got nothing. Press Ctrl+s \
    to see them as they are now.";
const DECIDED: &str =
    "This file isn't asked about any more, so nothing was changed. Look at the work again.";
const OLDER_NOTES: &str = "The code has changed since you looked, so it checks first whether \
    everything still fits.";
const STILL_LISTED: &str = "That isn't saved in your list of notes yet, so they can be there \
    again after a restart.";
const NO_REASON: &str = "Write why this is fine.";
/// How long the user waits for GitHub when they hand a story over.
const ABOUT_LIMIT: Duration = Duration::from_secs(10);

impl Engine {
    /// Counts once this returns, also after a crash. The user sees it by then.
    pub async fn work(&self, request: WorkRequest) -> ActionOutcome {
        let Some(host) = self.host() else {
            return ActionOutcome::Failed(ONLY_A_DEMO.into());
        };
        let nothing_to_say = |()| String::new();
        let result = match request {
            WorkRequest::PutAway(away) => self.put_noticed_away(away).await.map(nothing_to_say),
            WorkRequest::Start(order) => self.hand_over(&host, *order).await,
            WorkRequest::Move { work, place } => {
                host.works.move_to(work, place).await.map(nothing_to_say)
            }
            WorkRequest::Tell { work, seen, what } => {
                let is_new = host.is_new(work, seen, &what);
                let said = match &what {
                    UserWish::Pick(_) => GIVEN,
                    _ => "",
                };
                let may_act = match &what {
                    UserWish::GoAs(me) => self.lock().may_act(Some(me)),
                    _ => Ok(()),
                };
                match may_act {
                    _ if is_new => Err(MOVED_ON.into()),
                    Err(why) => Err(why.into()),
                    Ok(()) => match what {
                        UserWish::SendNotes { text, notes } => {
                            self.send_notes(&host, work, seen, text, notes).await
                        }
                        what => {
                            let told = host
                                .pass_on(work, seen, what, &self.hidden_in_comments())
                                .await;
                            told.map(|()| said.into())
                        }
                    },
                }
            }
        };
        self.show_works(&host);
        result.map_or_else(ActionOutcome::Failed, ActionOutcome::Done)
    }

    /// The notes stay on the list of the user until the work has them on the disk. If the
    /// engine ends in between, they are there twice, but none is lost.
    async fn send_notes(
        &self,
        host: &Host,
        work: WorkId,
        seen: Timestamp,
        text: String,
        notes: Vec<Noted>,
    ) -> Result<String, String> {
        let mut states = host.works.states().into_iter();
        let its = states.find(|state| state.saved.work.id == work);
        let its = its.map(|state| state.saved.work);
        let is_ahead = |one: &Noted| its.as_ref().is_some_and(|work| work.is_ahead_of(one));
        let is_older = notes.iter().any(is_ahead);
        let of = its.map(|work| match work.pr {
            Some(pr) => NotesOf::Pr(pr),
            None => NotesOf::Folder(NotedBranch::new(&work.repo, &work.branch)),
        });
        let own: Vec<LineRemark> = notes.iter().map(|one| one.note.clone()).collect();
        if let Some(of) = &of
            && !self.lock().has_notes(of, &own)
        {
            return Err(OTHER_NOTES.into());
        }
        let wish = UserWish::SendNotes { text, notes };
        host.pass_on(work, seen, wish, &self.hidden_in_comments())
            .await?;
        let is_saved = self.drop_notes(&own).await;
        let given = match own.len() {
            1 => "The agent has your note now.".into(),
            count => format!("The agent has your {count} notes now."),
        };
        let older = is_older.then_some(OLDER_NOTES);
        let listed = (!is_saved).then_some(STILL_LISTED);
        let said = [older, listed].into_iter().flatten();
        Ok(said.fold(given, |said, more| format!("{said} {more}")))
    }

    async fn hand_over(&self, host: &Host, order: HandOver) -> Result<String, String> {
        self.starts_agents()?;
        let config = self.loop_settings(host).await?;
        let repo = repo_of(&config, &order.repo, &order.story)?;
        let agent = agent_of(&config, repo, order.agent.as_deref())?;
        let model = model_for(&config, repo, Some(&order.story), &agent)?;
        // It comes only after the push, which is too late to hear that it can't work.
        let reviewer = review_after(&config, repo, &order.story, &agent)?;
        work_alone(&*host.runner, [&agent, &reviewer.id], repo.app.is_some())?;
        let name = name_of(&config, &order.repo).to_owned();
        let untold = host.untold(&config, &name, self.hides_story(&config, &name).await);
        let words = order.words.as_ref().map_or("", OwnWords::as_str);
        let words = OwnWords::of(words)?;
        let story = self.story_for(&order)?;
        let live = host.live.as_ref();
        let account = order.account.as_ref();
        let found = self.branch_for(live, account, &story, repo, untold).await;
        let branch = found.name?;
        if let Some(why) = found.not_alone {
            return Err(why);
        }
        // A branch that is there already needs no setting, so a mistake in that stops nothing.
        let up_to_key = start_of_branches(&name, &repo.branch, &story, untold);
        let up_to_key = up_to_key.unwrap_or_else(|_| branch.clone());
        let prepare = preparing(live, repo).await.after(order.setup.as_ref());
        let opens = live.and_then(|live| opened(live, &repo.network));
        let is_as_seen = prepare.is_some_and(|now| order.prepare.tells(&now))
            && branch == order.branch
            && model == order.model
            && reviewer == order.reviewer
            && tells_opened(order.opened.as_deref(), opens.as_deref())
            && asks_copilot(&config, &name, &order.story) == order.asks_copilot;
        if !is_as_seen {
            return Err(OTHER_OFFER.into());
        }
        let tries_app = order.prepare.tries_app;
        let files = order.prepare.files.into_iter();
        let known_secrets = files.filter(|file| file.may_be_secret);
        let known_secrets: Vec<String> = known_secrets.map(|file| file.path).collect();
        // The form has named both of them.
        let second = reader_of(program_of(&reviewer.id)?, reviewer.model.as_deref());
        let trial_secrets = tries_app.then(|| TrialSecrets {
            reader: second,
            files: known_secrets.clone(),
        });
        let new = NewWork {
            story: story.key,
            repo: name,
            branch,
            up_to_key,
            part: None,
            beside: Beside {
                account: order.account,
                agent: Some(agent.clone()),
                me: order.me,
                kind: Some(story.kind),
                words,
                only_here: order.only_here || stays_here(&config, &order.story),
                skips_checks: !order.plans_checks,
                known_secrets,
                trial_secrets,
                ..Beside::default()
            },
        };
        let text = format!("{} is handed to {agent}.", new.story);
        host.check_company(program_of(&agent)?, program_of(&reviewer.id)?)
            .await?;
        // Until the work is there. From then on, a start in a terminal finds the work itself.
        let _claim = host.claim(&new.repo, &new.branch, &new.story)?;
        let (of, answer) = ((&*new.repo, &new.story), order.setup.as_ref());
        let is_saved = self.take_setup_answer(host, of, answer).await?;
        host.works.add(new).await.map_err(|why| {
            let more = is_saved.then(|| format!(" {SAVED}"));
            why + &more.unwrap_or_default()
        })?;
        Ok(text)
    }

    /// Whether strangers could read the names of branches, and the user hasn't allowed them to
    /// read about stories. If GitHub doesn't tell, they could.
    async fn hides_story(&self, config: &Config, repo: &str) -> bool {
        self.hide_stories(config, &[repo]).await.contains(repo)
    }

    /// Those of these repos where that is so. It asks about all of them at the same time.
    pub(super) async fn hide_stories(&self, config: &Config, repos: &[&str]) -> HashSet<String> {
        let mut looks = JoinSet::new();
        for repo in repos.iter().filter(|repo| !tells_everybody(config, repo)) {
            let (github, repo) = (self.ports().github.clone(), String::from(*repo));
            looks.spawn(async move {
                let about = timeout(ABOUT_LIMIT, github.about_repo(&repo)).await;
                let is_public = about.ok().and_then(Result::ok).and_then(|it| it.is_public);
                (is_public != Some(false)).then_some(repo)
            });
        }
        looks.join_all().await.into_iter().flatten().collect()
    }

    /// Whether agents can work on the stories at all, also those in a terminal.
    pub(super) fn starts_agents(&self) -> Result<(), String> {
        match self.lock().service() {
            StoryService::Jira => Ok(()),
            StoryService::GitHub => Err(IssueGap::Agents.why().into()),
        }
    }

    /// The story, if the user still has the accounts that they saw.
    fn story_for(&self, order: &HandOver) -> Result<Story, String> {
        let state = self.lock();
        state.may_act(order.me.as_deref())?;
        let snapshot = self.updates().borrow();
        if snapshot.account != order.account {
            return Err(OTHER_ACCOUNT.into());
        }
        let mut stories = snapshot.stories.iter();
        let story = stories.find(|story| story.key == order.story);
        story.cloned().ok_or_else(|| missing(&order.story))
    }
}

impl Host {
    /// `title` says whether others must not read that one.
    pub(super) fn untold(&self, config: &Config, repo: &str, title: bool) -> UntoldInBranch<'_> {
        UntoldInBranch {
            title,
            key: hides_key(config, repo).then_some(&self.codes),
        }
    }

    /// Both, since the reviewer would stop only after the push.
    async fn check_company(&self, writer: Program, reviewer: Program) -> Result<(), String> {
        if let Some(why) = self.runner.why_company_stops(writer).await {
            return Err(why);
        }
        if reviewer == writer {
            return Ok(());
        }
        match self.runner.why_company_stops(reviewer).await {
            None => Ok(()),
            Some(why) => Err(format!(
                "{why} {} would review this story. To let another program do that, name it as \
                 the \"reviewer\" in your settings.",
                reviewer.name()
            )),
        }
    }

    /// Whether this wish answers something else than what the user saw at `seen`.
    fn is_new(&self, work: WorkId, seen: Timestamp, wish: &UserWish) -> bool {
        let mut states = self.works.states().into_iter();
        let state = states.find(|state| state.saved.work.id == work);
        state.is_some_and(|state| {
            let work = &state.saved.work;
            work.since != seen && wish.is_answer(work.hold.as_ref())
        })
    }

    /// Whether the user hasn't decided yet about what this file lacks. The time of the question
    /// stays the same while they answer for one file after the other.
    fn asks_about(&self, work: WorkId, file: &LostFile) -> bool {
        let mut states = self.works.states().into_iter();
        let state = states.find(|state| state.saved.work.id == work);
        let hold = state.and_then(|state| state.saved.work.hold);
        let Some(Hold::Needs(Need::LinesLost { files, .. })) = hold else {
            return false;
        };
        files.iter().any(|left| left.file == *file)
    }

    /// `hidden` has the logins that no agent may get.
    async fn pass_on(
        &self,
        work: WorkId,
        seen: Timestamp,
        wish: UserWish,
        hidden: &Hidden,
    ) -> Result<(), String> {
        let wish = match wish {
            UserWish::Pause => Wish::Pause,
            UserWish::Go => Wish::Go,
            UserWish::CheckAgain => Wish::CheckAgain,
            UserWish::GoAs(me) => Wish::GoAs { me, seen },
            UserWish::SetCheck { criterion, way } => {
                let way = way.anew(|text| hidden.redact(text));
                let way = way.map_err(|why| why.to_string())?;
                return self.works.set_check(work, criterion, way).await;
            }
            UserWish::TakeOver => Wish::TakeOver,
            UserWish::HandBack => return self.works.hand_back(work).await,
            UserWish::Accept { checks, reason } => {
                let reason = clean(&reason);
                let reason = reason.trim();
                if reason.is_empty() {
                    return Err(NO_REASON.into());
                }
                return self.works.accept(work, checks, reason).await;
            }
            // It is only between the user and the agent, so it needs no reason.
            UserWish::Decide { point, leave } if matches!(*point, Open::Noted { .. }) => {
                Wish::Decide {
                    point: *point,
                    is_wanted: leave.is_none(),
                }
            }
            UserWish::Decide { point, leave } => {
                let decision = match leave {
                    None => Decision::Wants,
                    Some(reason) => Decision::Rejects(Said::of(&reason).ok_or(NO_REASON)?),
                };
                return self.works.decide(work, *point, decision).await;
            }
            UserWish::LeaveRest(reason) => {
                let reason = Said::of(&reason).ok_or(NO_REASON)?;
                return self.works.leave_rest(work, reason).await;
            }
            UserWish::DecideLoss { file, .. } if !self.asks_about(work, &file) => {
                return Err(DECIDED.into());
            }
            UserWish::DecideLoss { file, agreed } => Wish::DecideLoss { file, agreed },
            UserWish::Undo => Wish::Undo,
            UserWish::AskCopilot => Wish::AskCopilot,
            UserWish::WithoutCopilot => Wish::WithoutCopilot,
            UserWish::SendBack(text) => Wish::SendBack(text),
            UserWish::SendNotes { text, notes } => {
                return self.works.send_notes(work, text, notes).await;
            }
            UserWish::Pick(comment) => return self.works.pick(work, comment).await,
            UserWish::Drop => Wish::Drop,
            UserWish::Forget { left } => {
                return self.works.forget(work, seen, left.as_ref()).await;
            }
        };
        self.works.wish(work, wish).await
    }
}

fn repo_of<'a>(config: &'a Config, name: &str, story: &StoryKey) -> Result<&'a RepoConfig, String> {
    repo_for(config, name, story).ok_or_else(|| match missing_for(config, name, story) {
        Some(missing) => format!("{}.", is_missing(missing)),
        None => format!(
            "Your settings have no repo {}. Add it with the agents that may see its code.",
            clean(name)
        ),
    })
}

/// A folder of a repo and the agents that may see the code there.
pub(in crate::engine) type Folder<'a> = (String, &'a [AgentEntry]);

fn may_see((_, agents): &Folder<'_>, agent: &str) -> bool {
    agents.iter().any(|entry| entry.name == agent)
}

pub(in crate::engine) fn repos_of<'a>(
    config: &'a Config,
    name: &str,
) -> impl Iterator<Item = &'a RepoConfig> {
    let is_it = |repo: &&RepoConfig| {
        let github = repo.github.as_ref();
        github.is_some_and(|github| github.eq_ignore_ascii_case(name))
    };
    config.repos.iter().filter(is_it)
}

/// The folder of a repo whose settings count for a story: the first one for its project, or
/// else the first one. `None` if it is missing, since the others may be meant for something
/// else.
pub(super) fn repo_for<'a>(
    config: &'a Config,
    name: &str,
    story: &StoryKey,
) -> Option<&'a RepoConfig> {
    let for_it = repos_of(config, name).find(|repo| is_for(&repo.jira_projects, story));
    for_it.or_else(|| {
        let mut others = repos_of(config, name);
        others
            .next()
            .filter(|_| missing_for(config, name, story).is_none())
    })
}

/// A folder that is missing, but would be the one for this story. Only [`repo_for`] knows whether
/// another one is there for it.
pub(super) fn missing_for<'a>(
    config: &'a Config,
    name: &str,
    story: &StoryKey,
) -> Option<&'a MissingRepo> {
    let mut missing = config.missing_repos.iter();
    missing
        .find(|repo| repo.github.eq_ignore_ascii_case(name) && is_for(&repo.jira_projects, story))
}

/// For the user, without a full stop.
pub(super) fn is_missing(repo: &MissingRepo) -> String {
    format!(
        "The folder {} of {} is missing. Connect its disk, or correct the path in your settings",
        clean(&repo.folder),
        clean(&repo.github)
    )
}

/// The name of a repo as its first folder has it. Another folder can write it in another way,
/// and all that belongs to the repo has to be found under one name.
pub(super) fn name_of<'a>(config: &'a Config, name: &'a str) -> &'a str {
    let first = repos_of(config, name).next();
    first
        .and_then(|repo| repo.github.as_deref())
        .unwrap_or(name)
}

/// Whether the user has set the project of the story for a folder with these ones.
pub(super) fn is_for(projects: &[String], story: &StoryKey) -> bool {
    let mut projects = projects.iter();
    let of_story = story.project();
    of_story.is_some_and(|of_story| projects.any(|one| one.eq_ignore_ascii_case(of_story)))
}

/// All folders of a repo, also those that are missing right now.
pub(in crate::engine) fn folders_of<'a>(config: &'a Config, name: &str) -> Vec<Folder<'a>> {
    let there = repos_of(config, name);
    let there = there.map(|repo| (repo.path.display().to_string(), &*repo.agents));
    let missing = missing_of(config, name);
    let missing = missing.map(|other| (other.folder.clone(), &*other.agents));
    there.chain(missing).collect()
}

/// The projects whose code is in the repo, by the settings of all its folders.
pub(in crate::engine) fn projects_of(config: &Config, name: &str) -> Vec<String> {
    let there = repos_of(config, name).flat_map(|repo| &repo.jira_projects);
    let missing = missing_of(config, name).flat_map(|other| &other.jira_projects);
    let mut projects: Vec<_> = there.chain(missing).cloned().collect();
    projects.sort();
    projects.dedup();
    projects
}

/// All agents that may see the code of a repo, whoever works there in the end.
pub(super) fn agents_of(config: &Config, name: &str) -> Vec<AgentEntry> {
    let folders = folders_of(config, name).into_iter();
    folders.flat_map(|(_, agents)| agents).cloned().collect()
}

pub(super) fn missing_of<'a>(
    config: &'a Config,
    name: &str,
) -> impl Iterator<Item = &'a MissingRepo> {
    let missing = config.missing_repos.iter();
    missing.filter(|other| other.github.eq_ignore_ascii_case(name))
}

/// The program for the work. It may see the code only if the user has said so for every
/// folder of the repo, also for one that is missing right now.
pub(super) fn agent_of(
    config: &Config,
    repo: &RepoConfig,
    wanted: Option<&str>,
) -> Result<String, String> {
    let name = repo.github.as_deref().unwrap_or_default();
    let named = match wanted {
        Some(agent) => Some(agent),
        None => named_agent(config, name)?,
    };
    let agent = match named {
        Some(agent) => agent,
        None => only_agent(&clean(name), &folders_of(config, name))?,
    };
    may_work(config, repo, agent)?;
    program_of(agent).map(|program| program.command().into())
}

/// The one that the settings name for the work in this repo. It can be one that can't start. A
/// folder that is missing counts too, or a disk that isn't connected would change the choice.
pub(super) fn named_agent<'a>(config: &'a Config, name: &str) -> Result<Option<&'a str>, String> {
    let there = repos_of(config, name).map(|repo| &repo.agent);
    let missing = missing_of(config, name).map(|repo| &repo.agent);
    let mut named = there.chain(missing).filter_map(Option::as_deref);
    let first = named.next();
    if named.all(|other| Some(other) == first) {
        return Ok(first);
    }
    Err(format!(
        "Your settings name several agents for {}. Name the same \"agent\" in all folders of it.",
        clean(name)
    ))
}

/// Whether every folder of the repo allows this agent, also one that only works in a terminal.
pub(super) fn may_work(config: &Config, repo: &RepoConfig, agent: &str) -> Result<(), String> {
    let name = repo.github.as_deref().unwrap_or_default();
    let folders = folders_of(config, name);
    let Some((folder, _)) = folders.iter().find(|folder| !may_see(folder, agent)) else {
        return Ok(());
    };
    let (agent, folder, github) = (clean(agent), clean(folder), clean(name));
    let place = if folders.len() == 1 {
        github
    } else {
        format!("{folder}, which has {github} too")
    };
    Err(format!(
        "Your settings don't allow {agent} in {place}. Add it to \"agents\" there."
    ))
}

/// The program with this name in the settings, if it can work by itself.
pub(super) fn program_of(agent: &str) -> Result<Program, String> {
    agent_programs()
        .find(|program| program.command() == agent)
        .ok_or_else(|| {
            let able: Vec<_> = agent_programs().map(Program::command).collect();
            let able = either(&able);
            let agent = clean(agent);
            format!("{agent} can't work on a story by itself yet, only {able} can.")
        })
}

/// The model for an agent that may work there, or `None` for the usual one of the
/// program, which one with providers doesn't have. Every folder of the repo has to allow it.
pub(in crate::engine) fn model_of(
    config: &Config,
    repo: &RepoConfig,
    agent: &str,
) -> Result<Option<String>, String> {
    let name = repo.github.as_deref().unwrap_or_default();
    let folders = folders_of(config, name);
    let allows = |model: Option<&str>| {
        let entry = AgentEntry {
            name: agent.into(),
            model: model.map(Into::into),
        };
        let mut folders = folders.iter();
        folders.all(|(_, agents)| agents.iter().any(|one| one.allows(&entry)))
    };
    let needs_model = Program::named(agent).is_some_and(Program::has_providers);
    if !needs_model && allows(None) {
        return Ok(None);
    }
    let named = folders.iter().flat_map(|(_, agents)| *agents);
    let named = named.filter(|entry| entry.name == agent);
    let mut named: Vec<&str> = named.filter_map(|entry| entry.model.as_deref()).collect();
    named.sort_unstable();
    named.dedup();
    named.retain(|model| !model.ends_with('*') && allows(Some(model)));
    match named[..] {
        [only] => Ok(Some(only.into())),
        _ => {
            let example = if needs_model {
                "opencode: anthropic/claude-sonnet-5"
            } else {
                "claude: opus"
            };
            Err(format!(
                "Your settings name no single model of {} for {}. Name the same one in all \
                 folders of it, like agents = [\"{example}\"].",
                clean(agent),
                clean(name)
            ))
        }
    }
}

/// The same for an agent that also gets this story. An issue belongs to a repo of its own, which
/// can allow fewer agents than the one with the code.
pub(super) fn model_for(
    config: &Config,
    repo: &RepoConfig,
    story: Option<&StoryKey>,
    agent: &str,
) -> Result<Option<String>, String> {
    let model = model_of(config, repo, agent)?;
    let of_issue = story.and_then(StoryKey::issue);
    let why = of_issue.and_then(|(of, _)| {
        let entry = AgentEntry {
            name: agent.into(),
            model: model.clone(),
        };
        why_no_issue(config, of, &entry)
    });
    why.map_or(Ok(model), Err)
}

/// Whether only models on this computer may get this story, since it is an issue of a repo that
/// allows no others.
pub(super) fn stays_here(config: &Config, story: &StoryKey) -> bool {
    let of_issue = story.issue();
    of_issue.is_some_and(|(repo, _)| issues_stay_here(config, repo))
}

/// Whether Copilot reviews what an agent builds by itself for this story.
pub(super) fn asks_copilot(config: &Config, repo: &str, story: &StoryKey) -> bool {
    copilot_effort(config, repo).is_some() && !stays_here(config, story)
}

/// The one that every folder allows. If no agent is allowed everywhere, it is one that a
/// folder allows, so that the user hears which other one doesn't.
fn only_agent<'a>(github: &str, folders: &[Folder<'a>]) -> Result<&'a str, String> {
    let all = folders.iter().flat_map(|(_, agents)| *agents);
    let mut all: Vec<&str> = all.map(|entry| &*entry.name).collect();
    all.sort_unstable();
    all.dedup();
    let is_everywhere = |agent: &&&str| folders.iter().all(|folder| may_see(folder, agent));
    let allowed: Vec<&str> = all.iter().filter(is_everywhere).copied().collect();
    match (&allowed[..], &all[..]) {
        ([only], _) | ([], [only, ..]) => Ok(only),
        ([], []) => Err(format!(
            "Your settings allow no agent in {github}. Add one to \"agents\" there."
        )),
        ([first, ..], _) => Err(format!(
            "Your settings allow several agents in {github}. Name one there, like \
             agent = \"{first}\"."
        )),
    }
}

#[cfg(test)]
mod tests;
