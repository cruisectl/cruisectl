//! Asks which agents may work on the repos, where the screen has room for a tick for each
//! of them.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::super::{Context, say};
use super::{Reached, begin, count_of, current, end, saved_so_far};
use crate::agent::{check_model, check_program};
use crate::ai::{Installed, Program};
use crate::blocking::within;
use crate::config::edit::{Allowed, allow_agent};
use crate::config::setup::{
    AboutQuestion, SetupError, SetupStep, StepEnd, TickOption, Ticks, shorten,
};
use crate::config::{AgentEntry, Config, expand_home};
use crate::engine::github_account::with_names;

/// Somebody waits for it, and a disk in the network may never answer.
const LOOK_LIMIT: Duration = Duration::from_secs(2);

/// Looks for the files of programs. `None` if the disk didn't answer in time.
pub(in crate::commands) fn installed(context: &Context) -> Option<Installed> {
    let programs = context.programs.clone();
    within(LOOK_LIMIT, move || Installed::look(&programs)).ok()
}

/// A repo on GitHub, whose code can be in several folders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::commands) struct RepoToAllow {
    /// `owner/name`
    pub github: String,
    /// Also those that are missing right now.
    pub folders: Vec<FolderToAllow>,
    /// The program that reviews what agents built, if the settings name one. Copilot does it on
    /// GitHub, beside this one.
    pub reviewer: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::commands) struct FolderToAllow {
    pub path: PathBuf,
    pub agents: Vec<AgentEntry>,
}

impl RepoToAllow {
    /// Whether at least one of the folders names an agent.
    pub fn has_agent(&self) -> bool {
        self.folders.iter().any(|folder| !folder.agents.is_empty())
    }

    /// Its folders as the user reads them.
    pub fn places(&self, home: Option<&Path>) -> String {
        let folders = self.folders.iter();
        let folders = folders.map(|folder| shorten(&folder.path, home));
        folders.collect::<Vec<_>>().join(", ")
    }

    /// The same as the settings do it with a yes: a folder that allows it already stays.
    pub fn allow(&mut self, agent: &AgentEntry) {
        for folder in &mut self.folders {
            if !folder.agents.iter().any(|one| one.allows(agent)) {
                folder.agents.push(agent.clone());
            }
        }
    }
}

pub(in crate::commands) fn repos_of(config: &Config, home: Option<&Path>) -> Vec<RepoToAllow> {
    let config = with_names(config.clone());
    let there = config.repos.into_iter();
    let there = there.filter_map(|repo| {
        let (path, agents) = (repo.path, repo.agents);
        let mut reviewer = repo.reviewer;
        reviewer.take_if(|agent| *agent == Program::Copilot.command());
        Some((repo.github?, FolderToAllow { path, agents }, reviewer))
    });
    let missing = config.missing_repos.into_iter().map(|repo| {
        let path = expand_home(&repo.folder, home);
        let agents = repo.agents;
        (repo.github, FolderToAllow { path, agents }, None)
    });
    let mut repos: Vec<RepoToAllow> = Vec::new();
    for (github, folder, reviewer) in there.chain(missing) {
        let is_same = |repo: &&mut RepoToAllow| repo.github.eq_ignore_ascii_case(&github);
        if let Some(known) = repos.iter_mut().find(is_same) {
            known.folders.push(folder);
            known.reviewer = known.reviewer.take().or(reviewer);
        } else {
            repos.push(RepoToAllow {
                github,
                folders: vec![folder],
                reviewer,
            });
        }
    }
    repos
}

/// Lets agents see the code of the repos that the user ticks for them. Only those repos are
/// offered that have no agent yet.
pub(super) fn set_up(context: &mut Context, reached: &Reached) -> Result<(), String> {
    if !context.has_guide() {
        return Ok(());
    }
    let mut repos = repos_of(&current(context)?, context.home);
    if repos.is_empty() {
        end(context, SetupStep::Agents, StepEnd::needs("a repo"));
        return Ok(());
    }
    repos.retain(|repo| !repo.has_agent());
    if repos.is_empty() {
        let end_of_it = StepEnd::Done("every repo has one already".into());
        end(context, SetupStep::Agents, end_of_it);
        return Ok(());
    }
    begin(context, SetupStep::Agents);
    let installed = installed(context);
    for program in ready_programs(context, installed)? {
        let ticked = match ask(context, program, &repos) {
            Ok(ticked) => ticked,
            Err(SetupError::Skipped) => break,
            Err(error) => {
                let saved = saved_so_far(context, reached.account.as_ref(), reached.token);
                let flags = &context.flags;
                return Err(format!(
                    "{error} {saved} To go on, run: cruisectl setup{flags}"
                ));
            }
        };
        for at in ticked {
            allow(context, program, &mut repos[at])?;
        }
    }
    let allowed = repos.iter().filter(|repo| repo.has_agent()).count();
    let reached = if allowed == 0 {
        let flags = &context.flags;
        let next = format!("No agent was allowed. To choose again, run: cruisectl setup{flags}");
        say(context, &next)?;
        StepEnd::LeftOut("none allowed".into())
    } else {
        StepEnd::Done(format!("allowed in {}", count_of(allowed, "repo")))
    };
    end(context, SetupStep::Agents, reached);
    Ok(())
}

/// Those that are installed and need nothing but a yes. Says what the others need.
/// `None` is that the disk didn't answer.
pub(super) fn ready_programs(
    context: &mut Context,
    installed: Option<Installed>,
) -> Result<Vec<Program>, String> {
    let again = format!("run: cruisectl setup{}", context.flags);
    let Some(installed) = installed else {
        let text = "Your disk didn't say in time which agents are installed. To try again,";
        say(context, &format!("{text} {again}"))?;
        return Ok(Vec::new());
    };
    let programs = installed.programs.into_iter();
    let programs = programs.filter(|program| check_program(*program).is_ok());
    let (ready, others): (Vec<_>, Vec<_>) =
        programs.partition(|program| check_model(*program, None).is_ok());
    for program in &others {
        let (name, command) = (program.name(), program.command());
        let text = format!(
            "{name} needs a model. To let it work on a repo, name one in the settings: \
             agents = [\"{command}: service/model\"]"
        );
        say(context, &text)?;
    }
    if ready.is_empty() && others.is_empty() {
        let text = "No program was found that can work as an agent. Once you have one, such as \
                    Claude Code,";
        say(context, &format!("{text} {again}"))?;
    }
    Ok(ready)
}

/// Returns the places of the repos that this one may work on.
fn ask(
    context: &mut Context,
    program: Program,
    repos: &[RepoToAllow],
) -> Result<Vec<usize>, SetupError> {
    let home = context.home;
    let option = |repo: &RepoToAllow| TickOption {
        text: repo.github.clone(),
        note: repo.places(home),
        is_ticked: false,
    };
    let options: Vec<_> = repos.iter().map(option).collect();
    // In a small window the meaning gives way, but not what the user says yes to.
    let question = format!(
        "Which repos may {} work on? It sends their code to {}.",
        program.name(),
        program.receiver()
    );
    let about =
        AboutQuestion::meaning("Other AI programs then get no stories of that repo any more.");
    let ticked = context.talk(|talk| {
        talk.explain(about);
        talk.tick_or_name(&Ticks {
            question: &question,
            options: &options,
            noun: "repo",
            other: "",
            typed: "",
        })
    });
    Ok(ticked?.places)
}

/// Nothing here is a failure of the setup: all the rest works without agents.
pub(super) fn allow(
    context: &mut Context,
    program: Program,
    repo: &mut RepoToAllow,
) -> Result<(), String> {
    let agent = AgentEntry {
        name: program.command().into(),
        model: None,
    };
    allow_entry(context, &agent, program.name(), "setup", repo)
}

/// `name` is what the user calls this agent, and `command` leads to this question again.
pub(in crate::commands) fn allow_entry(
    context: &mut Context,
    agent: &AgentEntry,
    name: &str,
    command: &str,
    repo: &mut RepoToAllow,
) -> Result<(), String> {
    let (file, home) = (&context.paths.config_file, context.home);
    let is_still = |config: &Config| repos_of(config, home).contains(repo);
    let folders: Vec<_> = repo
        .folders
        .iter()
        .map(|folder| folder.path.clone())
        .collect();
    let said = match allow_agent(file, home, &folders, agent, is_still) {
        Ok(Allowed::Now | Allowed::Before) => {
            repo.allow(agent);
            format!("{name} may work on {}.", repo.github)
        }
        Ok(Allowed::Gone | Allowed::Changed) => format!(
            "Your settings have changed meanwhile, so {name} may not work on {} yet. \
             To choose again, run: cruisectl {command}{}",
            repo.github, context.flags
        ),
        Err(error) => error.to_string(),
    };
    say(context, &said)
}
