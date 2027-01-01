//! What the user can start for a story, and all that the agent would be told.

use super::super::settings::{copilot_effort, repo_checks};
use super::Live;
use super::order::{Listed, RepoOrder};
use super::prepare::preparing;
use crate::agent::live::{Brief, INSTRUCTIONS, LiveError};
use crate::agent::{StepRunner, check_model, check_terminal};
use crate::ai::Program;
use crate::clean::clean;
use crate::config::{Config, MissingFolder, RepoConfig};
use crate::domain::pr_text::KnownLogins;
use crate::domain::work::WorkView;
use crate::domain::{
    AgentKind, AgentOffer, AgentRepo, Alone, ByItself, JiraAccount, Preparing, RepoChecks, Story,
    StoryDetails, StoryKey,
};
use crate::engine::Engine;
use crate::engine::create::leave_out_titles;
use crate::engine::hosting::Host;
use crate::engine::hosting::branches::{UntoldInBranch, branch_of};
use crate::engine::hosting::requests::{
    agent_of, agents_of, asks_copilot, folders_of, is_missing, may_work, missing_for, missing_of,
    model_for, named_agent, repos_of, stays_here,
};
use crate::engine::hosting::reviewer::review_after;
use crate::engine::text::missing;
use crate::pty::Network;

const OTHER_ACCOUNT: &str =
    "The account changed, so no agent has started. Look at the story again first.";
const NO_REPOS: &str = "Your settings have no repo with a name on GitHub. Add one under [[repos]], \
     with the agents that may see its code.";

/// What the user sees, and what it is made of.
pub(super) struct Offer {
    pub shown: AgentOffer,
    /// As Jira has it now.
    pub story: Box<StoryDetails>,
    known: KnownLogins,
}

impl Offer {
    /// With other instructions than the first ones.
    pub fn brief(&self, instructions: &str) -> Brief {
        Brief::new(instructions, &self.story, &self.known)
    }
}

/// The branch for a story.
pub(in crate::engine::hosting) struct Branch {
    /// Or why there can't be one.
    pub name: Result<String, String>,
    /// Why no agent can work there by itself, if one in a terminal can.
    pub not_alone: Option<String>,
}

impl Engine {
    /// Tells no agent anything.
    pub(super) async fn offer(
        &self,
        host: &Host,
        live: &Live,
        account: Option<&JiraAccount>,
        key: &StoryKey,
    ) -> Result<Offer, String> {
        self.starts_agents()?;
        let story = self.story_on_board(account, key)?;
        let (config, _) = host.settings.read(false).await?;
        let had_agent = |repo: &str| self.had_agent(account, key, repo);
        let found = RepoOrder::of(&config, &story, had_agent);
        if found.repos.is_empty() {
            return Err(NO_REPOS.into());
        }
        // Nothing starts in a repo whose folder is missing, so nobody asks GitHub about it.
        let there = found.repos.iter().filter_map(|one| match one {
            Listed::There(name, _) => Some(*name),
            Listed::Missing(_) | Listed::Unnamed(_) => None,
        });
        let names: Vec<&str> = there.collect();
        let hide = self.hide_stories(&config, &names).await;
        let mut repos = Vec::new();
        for one in found.repos {
            let (name, repo) = match one {
                Listed::There(name, repo) => (name, repo),
                Listed::Missing(name) => {
                    repos.extend(offer_of_missing(&config, name, key));
                    continue;
                }
                Listed::Unnamed(missing) => {
                    repos.push(offer_of_unnamed(missing));
                    continue;
                }
            };
            let untold = host.untold(&config, name, hide.contains(name));
            let branch = self.branch_for(Some(live), account, &story, repo, untold);
            let branch = branch.await;
            let commits_as = match &branch.name {
                Ok(branch) => {
                    let who = live.folders.who_commits(name, branch).await;
                    who.map_err(|failure| format!("{}.", failure.why))
                }
                Err(why) => Err(why.clone()),
            };
            let offered = offer_of_repo(&config, repo, name, key, branch);
            let offered = AgentRepo {
                since_main: since_main(live, name, &offered.branch).await,
                ..offered
            };
            repos.push(AgentRepo {
                commits_as,
                prepare: preparing(Some(live), repo).await,
                ..offered
            });
        }
        if let Some(first) = repos.first_mut() {
            first.why_first = found.why_first;
        }
        for repo in &mut repos {
            // Also one whose folder is missing.
            repo.asks_copilot &= !stays_here(&config, key);
            for agent in &mut repo.agents {
                if let Ok(alone) = &agent.by_itself
                    && let Err(why) = work_alone(
                        &*host.runner,
                        [&agent.id, &alone.reviewer.id],
                        repo.prepare.tries_app,
                    )
                {
                    agent.by_itself = Err(why);
                }
            }
        }
        let limits = config.of_loop;
        let by_itself = ByItself {
            hours: limits.hours,
            dollars: limits.dollars,
            million_tokens: limits.million_tokens,
        };
        let to_allow = live.questions(&config, key, &repos).await;
        let mut offer = self
            .offer_in(account, key, repos, Some(by_itself), Some(&config))
            .await?;
        offer.shown.to_allow = to_allow;
        Ok(offer)
    }

    /// Whether an agent of this account has worked on the story in this repo, in a terminal or
    /// by itself.
    pub(super) fn had_agent(
        &self,
        account: Option<&JiraAccount>,
        key: &StoryKey,
        repo: &str,
    ) -> bool {
        let is_there = |work: &WorkView| {
            work.story == *key
                && work.account.as_ref() == account
                && work.repo.eq_ignore_ascii_case(repo)
        };
        let state = self.lock();
        let mut works = state.works.iter().flatten();
        state.own.last_folder_of(account, key, repo).is_some() || works.any(is_there)
    }

    /// With the story as Jira has it now.
    pub(super) async fn offer_in(
        &self,
        account: Option<&JiraAccount>,
        key: &StoryKey,
        repos: Vec<AgentRepo>,
        by_itself: Option<ByItself>,
        config: Option<&Config>,
    ) -> Result<Offer, String> {
        let details = self.details(key.clone(), None).await;
        let mut details = details.map_err(|unread| unread.why)?;
        self.check_account(account)?;
        if let Some(config) = config {
            // The text is the same for all of them.
            let agents = repos.iter().flat_map(|repo| agents_of(config, &repo.name));
            leave_out_titles(config, key, &mut details, &agents.collect::<Vec<_>>());
        }
        let known = self.hidden_in_comments().for_agents();
        offer_of(details, known, repos, by_itself)
    }

    /// Where the next agent works on this story. It goes on where the last one in a terminal
    /// was, although the title of the story can have changed, and the name of the branch with
    /// it.
    pub(in crate::engine::hosting) async fn branch_for(
        &self,
        live: Option<&Live>,
        account: Option<&JiraAccount>,
        story: &Story,
        repo: &RepoConfig,
        untold: UntoldInBranch<'_>,
    ) -> Branch {
        let name = repo.github.as_deref().unwrap_or_default();
        let kept = match live {
            Some(live) => self.kept_branch(live, account, &story.key, name).await,
            None => None,
        };
        let new = branch_of(name, &repo.branch, story, untold);
        let not_alone = match &kept {
            Some(Ok(kept)) => untold.why_not(kept, name, &story.key, &new),
            _ => None,
        };
        Branch {
            name: kept.unwrap_or(new),
            not_alone,
        }
    }

    /// The branch of the last agent in a terminal, or why nobody can tell. `None` if there is
    /// no such branch.
    async fn kept_branch(
        &self,
        live: &Live,
        account: Option<&JiraAccount>,
        key: &StoryKey,
        repo: &str,
    ) -> Option<Result<String, String>> {
        let last = {
            let state = self.lock();
            let last = state.own.last_folder_of(account, key, repo);
            last.map(std::path::Path::to_path_buf)
        }?;
        // Without one, it was deleted since, so a new one begins.
        let branch = live.folders.branch_at(repo, &last).await.transpose()?;
        Some(branch.map_err(|failure| {
            format!(
                "The work folder of the last agent can't be looked at: {}.",
                failure.why
            )
        }))
    }

    /// The story, if the user still has the account that they saw.
    pub(super) fn story_on_board(
        &self,
        account: Option<&JiraAccount>,
        key: &StoryKey,
    ) -> Result<Story, String> {
        self.check_account(account)?;
        let snapshot = self.updates().borrow();
        let mut stories = snapshot.stories.iter();
        let story = stories.find(|story| story.key == *key);
        story.cloned().ok_or_else(|| missing(key))
    }

    pub(super) fn check_account(&self, account: Option<&JiraAccount>) -> Result<(), String> {
        if self.lock().whose.account.as_ref() == account {
            Ok(())
        } else {
            Err(OTHER_ACCOUNT.into())
        }
    }
}

fn offer_of(
    story: Box<StoryDetails>,
    known: KnownLogins,
    repos: Vec<AgentRepo>,
    by_itself: Option<ByItself>,
) -> Result<Offer, String> {
    let brief = Brief::new(INSTRUCTIONS, &story, &known);
    // It can be too long for any agent.
    brief.text().map_err(|error| error.to_string())?;
    Ok(Offer {
        shown: AgentOffer {
            story: story.key.clone(),
            title: story.title.clone(),
            repos,
            instructions: INSTRUCTIONS.into(),
            task: brief.task(),
            by_itself,
            local: Vec::new(),
            notes: Vec::new(),
            to_allow: Vec::new(),
        },
        story,
        known,
    })
}

/// What the user should know about a branch from earlier, see [`LiveFolders::since_main`].
///
/// [`LiveFolders::since_main`]: crate::engine::hosting::folders::LiveFolders::since_main
async fn since_main(live: &Live, repo: &str, branch: &Result<String, String>) -> Option<String> {
    let branch = branch.as_ref().ok()?;
    live.folders
        .since_main(repo, branch)
        .await
        .unwrap_or_else(|failure| {
            let why = failure.why;
            Some(format!(
                "Nobody could find out whether the branch lacks newer commits: {why}."
            ))
        })
}

/// Nobody can say what is set there, so nothing can start.
fn offer_of_missing(config: &Config, name: &str, story: &StoryKey) -> Option<AgentRepo> {
    // It can be the only folder.
    let missing = missing_for(config, name, story).or_else(|| missing_of(config, name).next())?;
    let why = format!("{}.", is_missing(missing));
    let other = repos_of(config, name).next();
    let mut agents = other.map_or_else(Vec::new, |other| agents(config, other, name, story));
    for agent in &mut agents {
        agent.why_not = Some(why.clone());
        agent.by_itself = Err(why.clone());
    }
    Some(AgentRepo {
        agents,
        asks_copilot: copilot_effort(config, name).is_some(),
        checks: repo_checks(config, name),
        ..without_folder(name, why)
    })
}

fn offer_of_unnamed(missing: &MissingFolder) -> AgentRepo {
    let why = format!(
        "The folder {} is missing, so nobody can tell which repo it has. Connect its disk, or \
         correct the path in your settings.",
        clean(&missing.folder)
    );
    without_folder(&missing.folder, why)
}

fn without_folder(name: &str, why: String) -> AgentRepo {
    AgentRepo {
        name: name.into(),
        branch: Err(why.clone()),
        commits_as: Err(why),
        since_main: None,
        agents: Vec::new(),
        passed_over: None,
        why_first: None,
        has_tests: true,
        asks_copilot: false,
        checks: RepoChecks::Planned,
        prepare: Preparing::default(),
        has_servers: true,
        opened: None,
        idea: None,
    }
}

fn offer_of_repo(
    config: &Config,
    repo: &RepoConfig,
    name: &str,
    story: &StoryKey,
    branch: Branch,
) -> AgentRepo {
    let mut agents = agents(config, repo, name, story);
    if let Some(why) = branch.not_alone {
        for agent in &mut agents {
            // What the settings don't allow comes first.
            agent.by_itself = agent.by_itself.clone().and(Err(why.clone()));
        }
    }
    // Without a branch no agent can start, and the form says why.
    let passed_over = match &branch.name {
        Ok(_) => passed_over(config, name, &agents),
        Err(_) => None,
    };
    AgentRepo {
        name: name.into(),
        commits_as: branch.name.clone(),
        branch: branch.name,
        since_main: None,
        passed_over,
        why_first: None,
        agents,
        has_tests: repo.test.is_some(),
        asks_copilot: asks_copilot(config, name, story),
        checks: repo_checks(config, name),
        prepare: Preparing::default(),
        has_servers: !repo.network.hosts.is_empty(),
        opened: opened(&repo.network, cfg!(target_os = "macos")),
        idea: None,
    }
}

/// On Linux, `localhost` in the sandbox is always its own.
fn opened(network: &Network, is_macos: bool) -> Option<String> {
    let warning = "Your network may reach the servers that it starts. It reaches all servers on \
                   your Mac, because \"localhost_on_macos\" is on for this repo.";
    (network.open_localhost && is_macos).then(|| warning.into())
}

/// Why the first of these agents isn't the one that the settings name. If it can't start either,
/// the reason for that is enough.
fn passed_over(config: &Config, name: &str, agents: &[AgentKind]) -> Option<String> {
    let first = agents.first().filter(|agent| agent.why_not.is_none())?;
    let named = match named_agent(config, name) {
        Ok(named) => named?,
        Err(why) => return Some(why),
    };
    let mut others = agents.iter().filter(|agent| agent.id != first.id);
    let named = others.find(|agent| agent.id == named)?;
    let why = named.why_not.as_deref()?;
    Some(format!(
        "Your settings name {} for {}, but it can't start there. {why}",
        named.name,
        clean(name)
    ))
}

/// What the settings say now of this agent there, for this story.
pub(super) fn agent_now(
    config: &Config,
    repo: &str,
    story: &StoryKey,
    id: &str,
) -> Option<AgentKind> {
    let is_it = |of: &&RepoConfig| {
        let github = of.github.as_deref();
        github.is_some_and(|github| github.eq_ignore_ascii_case(repo))
    };
    let of = config.repos.iter().find(is_it)?;
    let mut agents = agents(config, of, repo, story).into_iter();
    agents.find(|agent| agent.id == id)
}

/// All that a folder of the repo allows. Those that can start come first, and among them the one
/// that the settings name for the work.
fn agents(config: &Config, repo: &RepoConfig, name: &str, story: &StoryKey) -> Vec<AgentKind> {
    let mut ids: Vec<&str> = Vec::new();
    for entry in folders_of(config, name).iter().flat_map(|(_, all)| *all) {
        if !ids.contains(&&*entry.name) {
            ids.push(&entry.name);
        }
    }
    let kind = |id: &str| {
        let program = program(id);
        let model = may_start(config, repo, story, id, program);
        let (model, why_not) = match model {
            Ok(model) => (model, None),
            Err(why) => (None, Some(why)),
        };
        AgentKind {
            id: id.into(),
            name: program.map_or_else(|| clean(id), |program| program.name().into()),
            model,
            why_not,
            by_itself: alone(config, repo, story, id),
        }
    };
    let mut kinds: Vec<_> = ids.into_iter().map(kind).collect();
    let named = named_agent(config, name).ok().flatten();
    kinds.sort_by_key(|kind| (kind.why_not.is_some(), Some(&*kind.id) != named));
    kinds
}

fn alone(config: &Config, repo: &RepoConfig, story: &StoryKey, id: &str) -> Result<Alone, String> {
    agent_of(config, repo, Some(id))?;
    Ok(Alone {
        model: model_for(config, repo, Some(story), id)?,
        reviewer: review_after(config, repo, story, id)?,
    })
}

/// Why these agents can't work by themselves on this computer. `tries_app` is whether the repo has
/// an app for them.
pub(crate) fn work_alone(
    runner: &dyn StepRunner,
    ids: [&str; 2],
    tries_app: bool,
) -> Result<(), String> {
    let mut programs = ids.into_iter().filter_map(program);
    programs.try_for_each(|program| runner.works_alone(program, tries_app))
}

pub(super) fn program(id: &str) -> Option<Program> {
    Program::named(id)
}

/// The model that it has to use there, if the settings name one.
fn may_start(
    config: &Config,
    repo: &RepoConfig,
    story: &StoryKey,
    id: &str,
    program: Option<Program>,
) -> Result<Option<String>, String> {
    let program = program.ok_or_else(|| LiveError::NotYet(clean(id)).to_string())?;
    check_terminal(program).map_err(|error| error.to_string())?;
    may_work(config, repo, id)?;
    let model = model_for(config, repo, Some(story), id)?;
    check_model(program, model.as_deref()).map_err(|error| error.to_string())?;
    Ok(model)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::fixtures::key;
    use crate::domain::samples::details;

    /// The form for an issue of `shop/web` whose code is in `shop/pay`.
    fn for_an_issue(of_issue: &str, of_code: &str) -> AgentRepo {
        let home = tempfile::tempdir().expect("temp dir");
        for folder in ["web", "pay"] {
            std::fs::create_dir(home.path().join(folder)).expect("create");
        }
        let repo = |name: &str, rest: &str| {
            format!("[[repos]]\npath = \"~/{name}\"\ngithub = \"shop/{name}\"\n{rest}\n")
        };
        let text = repo("pay", of_code) + &repo("web", of_issue);
        let config = Config::parse(&text, Some(home.path())).expect("settings");
        let branch = Branch {
            name: Ok("feat/x".into()),
            not_alone: None,
        };
        let story = key("shop/web#12");
        offer_of_repo(&config, &config.repos[0], "shop/pay", &story, branch)
    }

    #[test]
    #[cfg_attr(
        target_os = "macos",
        ignore = "only Claude Code works in a terminal there"
    )]
    fn the_form_says_which_agents_may_not_have_the_issue() {
        let both = "agents = [\"claude\", \"codex\"]";
        let form = for_an_issue("agents = [\"codex\"]", both);
        let [codex, claude] = &form.agents[..] else {
            panic!("{form:?}");
        };
        assert_eq!((&*codex.id, &codex.why_not), ("codex", &None));
        // Claude Code would be the other one, but may not have the issue either.
        let alone = codex.by_itself.as_ref().expect("it can");
        assert_eq!(alone.reviewer.id, "codex");
        let why = "This story is an issue of shop/web, and your settings don't allow claude \
                   there. Add it to \"agents\" of that repo too.";
        assert_eq!(claude.id, "claude");
        assert_eq!(claude.why_not.as_deref(), Some(why));
        assert_eq!(claude.by_itself, Err(why.into()));

        let form = for_an_issue(both, both);
        assert!(form.agents.iter().all(|agent| agent.why_not.is_none()));
    }

    #[test]
    fn the_form_asks_no_copilot_for_an_issue_that_stays_on_this_computer() {
        let here = "agents = [\"opencode: ollama/qwen3:8b\"]";
        let of_code = format!("{here}\ncopilot_review = \"lite\"");
        assert!(for_an_issue("", &of_code).asks_copilot);
        assert!(!for_an_issue(here, &of_code).asks_copilot);
    }

    #[test]
    fn a_story_that_is_too_long_for_an_agent_is_not_offered() {
        let mut story = details();
        assert!(
            offer_of(
                Box::new(story.clone()),
                KnownLogins::none(),
                Vec::new(),
                None
            )
            .is_ok()
        );
        story.criteria = vec!["A line of it.".into(); 20_000];
        let why = offer_of(Box::new(story), KnownLogins::none(), Vec::new(), None)
            .err()
            .expect("it is too long");
        assert!(why.contains("too long for an agent"), "{why}");
    }

    #[test]
    fn only_an_open_localhost_on_macos_is_told() {
        let network = |open_localhost| Network {
            open_localhost,
            ..Network::default()
        };
        let told = opened(&network(true), true).expect("a warning");
        assert!(told.contains("Your network") && told.contains("all servers on your Mac"));
        assert_eq!(opened(&network(false), true), None);
        assert_eq!(opened(&network(true), false), None);
    }
}
