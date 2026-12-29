//! The question whether an agent may see the code of a repo, for a repo that allows none yet.
//! A yes writes the agent into the settings, and only what is there ever counts.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::task::spawn_blocking;
use tokio::time::timeout;

use super::Live;
use crate::agent::{check_model, check_program, receiver_of};
use crate::ai::Program;
use crate::clean::{clean, clean_lines};
use crate::config::edit::Allowed;
use crate::config::{AgentEntry, Config, expand_home};
use crate::domain::{
    AgentAnswer, AgentRepo, AgentToAllow, AgentYes, JiraAccount, LostStories, RepoToAllow, StoryKey,
};
use crate::engine::Engine;
use crate::engine::create::{on_disk, stays_here};
use crate::engine::github_account::with_names;
use crate::engine::hosting::Host;
use crate::engine::hosting::requests::{Folder, folders_of, missing_of, repos_of};
use crate::engine::text::REPORT;

pub(super) const CANNOT_ALLOW: &str =
    "Your settings can't be changed here. Add the agent to \"agents\" of the repo yourself.";
const NOT_OFFERED: &str =
    "This agent can't be allowed there, so nothing was changed. Choose another one.";
const TOO_SLOW: &str = "The disk took too long, so nothing was changed. Try again.";
const PERHAPS: &str = "The disk takes long, and your settings may still change. Look at the story \
     again in a moment.";

/// For the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::engine::hosting) struct Yes {
    /// All of the repo, as the settings have them.
    pub(super) folders: Vec<PathBuf>,
    pub agent: AgentEntry,
}

impl Yes {
    /// With the home folder filled in.
    pub fn folders_from(&self, home: Option<&Path>) -> Vec<PathBuf> {
        let full = |folder: &PathBuf| match folder.to_str() {
            Some(folder) => expand_home(folder, home),
            None => folder.clone(),
        };
        self.folders.iter().map(full).collect()
    }
}

/// Writes it into the settings if they are still as the user saw them, which the second part
/// says. The error is for the user.
pub(in crate::engine::hosting) type SaveYes =
    Arc<dyn Fn(&Yes, &dyn Fn(&Config) -> bool) -> Result<Allowed, String> + Send + Sync>;

impl Engine {
    /// Changes the settings only if they still lead to the question that the user saw.
    pub(super) async fn allow(
        &self,
        host: &Host,
        live: &Live,
        account: Option<&JiraAccount>,
        yes: AgentYes,
    ) -> Result<AgentAnswer, String> {
        self.starts_agents()?;
        self.story_on_board(account, &yes.story)?;
        let AgentYes {
            story,
            seen,
            agent,
            model,
        } = yes;
        let mut agents = seen.agents.iter();
        let chosen = agents.find(|one| one.id == agent && one.model == model);
        let chosen = chosen.filter(|one| one.why_not.is_none());
        let name = chosen.ok_or(NOT_OFFERED)?.name.clone();
        let save = host.save_yes.clone().ok_or(CANNOT_ALLOW)?;
        let read = host.settings.read(true).await;
        let (config, _) = read.map_err(|why| format!("Nothing was changed. {why}"))?;
        let folders = paths_of(&config, &seen.repo);
        let new = Yes {
            folders: folders.clone(),
            agent: AgentEntry { name: agent, model },
        };
        let installed = live.installed().await.ok_or(TOO_SLOW)?;
        let (repo, story_seen) = (seen.repo.clone(), story.clone());
        let saving = within(live.saving, move |may_write| {
            save(&new, &|config| {
                // The settings that were read above have these names already.
                let config = with_names(config.clone());
                let is_same =
                    question(&config, &seen.repo, &story_seen, &installed).as_ref() == Some(&seen);
                // They can have changed twice, and be as the user saw them again. Only the
                // folders of the yes are written.
                is_same && paths_of(&config, &seen.repo) == folders && may_write()
            })
        });
        let saved = saving.await.map_err(|why| clean_lines(&why))?;
        let offer = self.offer_with_notes(host, live, account, &story).await;
        match saved {
            Allowed::Now | Allowed::Before => offer.map(AgentAnswer::Offer).map_err(|why| {
                let repo = clean(&repo);
                format!(
                    "Your settings allow {name} in {repo} now, but the form can't show it: {why}"
                )
            }),
            Allowed::Gone | Allowed::Changed => offer.map(AgentAnswer::Changed).map_err(|why| {
                format!("Your settings are different now, so nothing was changed. {why}")
            }),
        }
    }
}

impl Live {
    /// The questions about those of these repos in which an agent could start after a yes.
    /// There are none if nobody can say which programs are installed. The form still says then
    /// that the settings allow no agent there.
    pub(super) async fn questions(
        &self,
        config: &Config,
        story: &StoryKey,
        repos: &[AgentRepo],
    ) -> Vec<RepoToAllow> {
        // An agent that is allowed can start without this look.
        let mut open = repos.iter().filter(|repo| repo.agents.is_empty());
        if open.all(|repo| repo.branch.is_err()) {
            return Vec::new();
        }
        let Some(installed) = self.installed().await else {
            return Vec::new();
        };
        let able = repos.iter().filter(|repo| repo.branch.is_ok());
        let asked = able.filter_map(|repo| question(config, &repo.name, story, &installed));
        asked.collect()
    }

    /// `None` if the disk doesn't answer in time.
    async fn installed(&self) -> Option<Vec<Program>> {
        let (calls, agents) = (Arc::clone(&self.programs), Arc::clone(&self.agents));
        let patience = self.patience;
        let look = move || calls.within(patience, move || agents.installed());
        on_disk(look).await.ok()?.ok()
    }
}

/// What to ask about this repo. `None` if one of its folders names an agent: then the user has
/// decided already.
fn question(
    config: &Config,
    repo: &str,
    story: &StoryKey,
    installed: &[Program],
) -> Option<RepoToAllow> {
    let folders = folders_of(config, repo);
    if folders.is_empty() || folders.iter().any(|(_, agents)| !agents.is_empty()) {
        return None;
    }
    let projects = projects_of(config, repo);
    let choice = |(program, model): (Program, Option<String>)| {
        let entry = AgentEntry {
            name: program.command().into(),
            model,
        };
        let those = |is_it: &dyn Fn(&str) -> bool| {
            let those = projects.iter().filter(|project| is_it(project));
            those.cloned().collect()
        };
        let is_elsewhere = receiver_of(program, entry.model.as_deref()).is_some();
        AgentToAllow {
            name: program.name().into(),
            why_not: why_not(program, &entry, installed, &folders).or_else(|| {
                // A yes for this repo changes nothing for the one of an issue.
                let (of, _) = story
                    .issue()
                    .filter(|(of, _)| !of.eq_ignore_ascii_case(repo))?;
                crate::engine::create::why_no_issue(config, of, &entry)
            }),
            loses: lost(config, &projects, &entry, installed),
            leaves_none: those(&|project| leaves_none(config, project, &entry, installed)),
            takes_out: those(&|project| is_elsewhere && stays_here(config, project)),
            id: entry.name,
            model: entry.model,
        }
    };
    let all = Program::ALL.into_iter();
    let all = all.flat_map(|program| models_of(config, program).map(move |model| (program, model)));
    let mut agents: Vec<_> = all.map(choice).collect();
    agents.sort_by_key(|agent| agent.why_not.is_some());
    Some(RepoToAllow {
        repo: repo.into(),
        folders: folders.into_iter().map(|(folder, _)| folder).collect(),
        agents,
    })
}

/// The models with which this program can be asked about. One that has many services needs one,
/// or the code could go to a service that nobody chose. Those that the user has named for their
/// stories are such a choice.
fn models_of(config: &Config, program: Program) -> impl Iterator<Item = Option<String>> {
    let mut models: Vec<String> = Vec::new();
    let named = config.ai.programs.iter().flatten();
    let named = named.filter(|entry| program.has_providers() && entry.name == program.command());
    for model in named.filter_map(|entry| entry.model.as_ref()) {
        if !model.ends_with('*') && !models.contains(model) {
            models.push(model.clone());
        }
    }
    let usual = models.is_empty().then_some(None);
    models.into_iter().map(Some).chain(usual)
}

fn why_not(
    program: Program,
    entry: &AgentEntry,
    installed: &[Program],
    folders: &[Folder<'_>],
) -> Option<String> {
    let name = program.name();
    if let Err(error) = check_program(program) {
        return Some(error.to_string());
    }
    if !installed.contains(&program) {
        return Some(format!(
            "cruisectl can't find {name} on this computer. Install it, then look at the story again."
        ));
    }
    if entry.model.is_none() && program.has_providers() {
        let place = if folders.len() == 1 {
            "this repo"
        } else {
            "each folder of this repo"
        };
        let example = format!("{}: anthropic/claude-sonnet-5", entry.name);
        return Some(format!(
            "{name} needs a model, and your settings name none. Write one into them for {place}, \
             like agents = [\"{example}\"]."
        ));
    }
    let model = check_model(program, entry.model.as_deref());
    model.err().map(|error| error.to_string())
}

/// The projects whose stories belong to this repo, each one once.
fn projects_of(config: &Config, repo: &str) -> Vec<String> {
    let there = repos_of(config, repo).flat_map(|of| &of.jira_projects);
    let missing = missing_of(config, repo).flat_map(|of| &of.jira_projects);
    let mut projects: Vec<String> = Vec::new();
    for project in there.chain(missing) {
        if !projects.iter().any(|one| one.eq_ignore_ascii_case(project)) {
            projects.push(project.clone());
        }
    }
    projects
}

/// The programs that write and check stories of this project today. Without those that aren't
/// installed, since nobody misses them.
fn writers(config: &Config, project: &str, installed: &[Program]) -> Vec<(Program, AgentEntry)> {
    let usual: Vec<_> = Program::usual().map(Program::command).collect();
    let today = config.ai.allowed(project, &usual).into_iter();
    let known = today.filter_map(|entry| Some((Program::named(&entry.name)?, entry)));
    let writes = |(program, entry): &(Program, AgentEntry)| {
        // Without a model that it needs, it writes none today.
        let has_model = entry.model.is_some() || !program.has_providers();
        has_model && installed.contains(program)
    };
    known.filter(writes).collect()
}

/// See [`AgentToAllow::loses`].
fn lost(
    config: &Config,
    projects: &[String],
    agent: &AgentEntry,
    installed: &[Program],
) -> Vec<LostStories> {
    let mut lost: Vec<LostStories> = Vec::new();
    for project in projects {
        let today = writers(config, project, installed);
        let stays = |program: Program| {
            let mut today = today.iter();
            today.any(|(other, entry)| *other == program && agent.allows(entry))
        };
        for (program, _) in &today {
            if stays(*program) {
                continue;
            }
            let name = program.name();
            match lost.iter_mut().find(|one| one.program == name) {
                Some(known) if known.projects.contains(project) => {}
                Some(known) => known.projects.push(project.clone()),
                None => lost.push(LostStories {
                    program: name.into(),
                    projects: vec![project.clone()],
                }),
            }
        }
    }
    lost
}

/// See [`AgentToAllow::leaves_none`].
fn leaves_none(config: &Config, project: &str, agent: &AgentEntry, installed: &[Program]) -> bool {
    let today = writers(config, project, installed);
    !today.is_empty() && !today.iter().any(|(_, entry)| agent.allows(entry))
}

/// All folders of the repo, for [`Yes`].
fn paths_of(config: &Config, repo: &str) -> Vec<PathBuf> {
    let there = repos_of(config, repo).map(|of| of.path.clone());
    let missing = missing_of(config, repo).map(|of| PathBuf::from(&of.folder));
    there.chain(missing).collect()
}

/// Does what writes into the settings. It asks in the last moment whether it still may, since
/// nothing can stop it once the user has heard that it took too long.
pub(super) async fn within(
    limit: Duration,
    save: impl FnOnce(&dyn Fn() -> bool) -> Result<Allowed, String> + Send + 'static,
) -> Result<Allowed, String> {
    // Whoever is first decides.
    let is_decided = Arc::new(AtomicBool::new(false));
    let may_write = {
        let is_decided = Arc::clone(&is_decided);
        move || !is_decided.swap(true, Ordering::SeqCst)
    };
    match timeout(limit, spawn_blocking(move || save(&may_write))).await {
        Ok(Ok(saved)) => saved,
        Ok(Err(_)) => Err(REPORT.into()),
        Err(_) if is_decided.swap(true, Ordering::SeqCst) => Err(PERHAPS.into()),
        Err(_) => Err(TOO_SLOW.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::fixtures::key;

    #[test]
    fn a_yes_is_offered_only_for_agents_that_may_have_the_issue_too() {
        let home = tempfile::tempdir().expect("temp dir");
        for folder in ["web", "pay"] {
            std::fs::create_dir(home.path().join(folder)).expect("create");
        }
        let repo = |name: &str, agents: &str| {
            format!("[[repos]]\npath = \"~/{name}\"\ngithub = \"shop/{name}\"\nagents = {agents}\n")
        };
        let text = repo("pay", "[]") + &repo("web", "[\"codex\"]");
        let config = Config::parse(&text, Some(home.path())).expect("settings");
        let installed = [Program::Claude, Program::Codex];
        let choices = |story| {
            let asked = question(&config, "shop/pay", &key(story), &installed);
            let agents = asked.expect("a question").agents.into_iter();
            let known = agents.filter(|one| installed.iter().any(|it| it.command() == one.id));
            known.map(|one| (one.id, one.why_not)).collect::<Vec<_>>()
        };

        let of_issue = choices("shop/web#12");

        assert_eq!(of_issue[0], ("codex".into(), None));
        let (id, why) = &of_issue[1];
        assert_eq!(id, "claude");
        let why = why.as_deref().expect("a reason");
        assert!(
            why.contains("don't allow claude there. Add it to \"agents\""),
            "{why}"
        );
        for other in ["PAY-1", "shop/pay#12"] {
            assert!(choices(other).iter().all(|(_, why)| why.is_none()));
        }
    }
}
