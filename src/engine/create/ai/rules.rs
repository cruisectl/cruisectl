//! What the user's settings say about AI, read anew for each request.

use crate::ai::Program;
use crate::ai::local::is_of_cloud;
use crate::config::{AgentEntry, AiStories, Config};
use crate::domain::{StoryKey, is_github_repo};
use crate::engine::create::desk::{Desk, on_disk};
use crate::engine::github_account::with_names;
use crate::engine::hosting::folders_of;
use crate::engine::linking::{NamedByPr, StoryOfPr};

pub(super) struct Rules {
    /// The first choice first, with its model.
    pub programs: Vec<(Program, Option<String>)>,
    pub variables: Vec<String>,
    /// Whether a finished story goes to Jira without a question.
    pub creates: bool,
    /// Why only a model on this computer may get the texts, as a sentence, if that is so.
    pub stays_here: Option<String>,
    /// Why there is no program for this code, and what to do.
    pub refusal: Option<String>,
}

/// What a pull request names, by the projects or the repos of issues.
pub(super) struct NamedProjects {
    /// Their limits count also if no entry in the settings names them: that of its story,
    /// whose text can go along. All of them as long as nobody can tell which one that is.
    pub of_story: Vec<String>,
    pub mentioned: Vec<String>,
}

impl NamedProjects {
    pub fn of(named: &NamedByPr) -> Self {
        let of = |key: &StoryKey| key.project().map(String::from);
        let mentioned: Vec<_> = named.keys.iter().filter_map(of).collect();
        let of_story = match &named.story {
            StoryOfPr::Known(key) | StoryOfPr::Elsewhere(key) => of(key).into_iter().collect(),
            StoryOfPr::None | StoryOfPr::Unsure => Vec::new(),
            StoryOfPr::Unread => mentioned.clone(),
        };
        Self {
            of_story,
            mentioned,
        }
    }
}

/// Whose limits hold for a page of the report.
#[derive(Default)]
pub(super) struct ReportPlaces {
    /// The projects of its stories and of those that its pull requests are about, and the
    /// repos in which something was done.
    pub own: Vec<String>,
    /// The projects of other stories that something on it names.
    pub mentioned: Vec<String>,
    /// Whether something on it can belong to a story, or name one, of which nobody knows.
    pub is_unsure: bool,
}

impl Rules {
    fn of(config: &Config, project: &str) -> Self {
        let usual: Vec<_> = Program::usual().map(Program::command).collect();
        let mut allowed = config.ai.allowed(project, &usual);
        let are_all_off = allowed.is_empty();
        let limits = RepoLimits::of(config, project);
        allowed.retain(|program| limits.allow(program));
        let stays_here = if stays_here(config, project) {
            Some(only_here(project))
        } else {
            limits.stays_here(project)
        };
        let is_refused = limits.is_guess && allowed.is_empty() && !are_all_off;
        let programs = allowed.into_iter().filter_map(|entry| {
            let program = Program::named(&entry.name)?;
            Some((program, entry.model))
        });
        Self {
            programs: programs.collect(),
            variables: config.ai.variables.clone(),
            creates: config.ai.stories(project) == AiStories::Create,
            stays_here,
            refusal: is_refused.then(|| not_for_all(project)),
        }
    }

    /// For code of this repo, together with stories of these projects. A program needs a yes
    /// for each folder of the repo, and has to be allowed for each project too.
    fn of_code(config: &Config, repo: &str, named: &NamedProjects) -> Self {
        let mut rules = Self::of(config, "");
        if rules.programs.is_empty() {
            rules.refusal = Some(ALL_OFF.into());
            return rules;
        }
        let folders = folders_of(config, repo);
        if folders.is_empty() {
            rules.programs.clear();
            rules.refusal = Some(unknown(repo));
            return rules;
        }
        rules.programs.retain(|(program, model)| {
            let program = AgentEntry {
                name: program.command().into(),
                model: model.clone(),
            };
            let may_see = |agents: &[AgentEntry]| agents.iter().any(|one| one.allows(&program));
            folders.iter().all(|(_, agents)| may_see(agents))
        });
        if rules.programs.is_empty() {
            let is_named = folders.iter().all(|(_, agents)| !agents.is_empty());
            let why = if is_named {
                not_in_both(repo)
            } else {
                not_for_repo(repo)
            };
            rules.refusal = Some(why);
        }
        let projects = (named.of_story.iter(), &*named.mentioned);
        rules.narrow(config, projects, |project| not_for_project(repo, project));
        if folders.iter().any(|(_, agents)| are_all_local(agents)) {
            rules.stays_here = Some(only_here(repo));
        }
        rules
    }

    /// Only what each of these lets see its stories. `why` says for one of them why nothing is
    /// left.
    fn narrow<'a>(
        &mut self,
        config: &Config,
        (own, mentioned): (impl Iterator<Item = &'a String>, &'a [String]),
        why: impl Fn(&str) -> String,
    ) {
        // Everybody can mention an issue of a project that isn't theirs. Nothing of it is sent.
        let is_foreign = |project: &&String| RepoLimits::of(config, project).is_guess;
        let mentioned = mentioned.iter().filter(|x| !is_foreign(x));
        for project in own.chain(mentioned) {
            let of_project = Self::of(config, project);
            let theirs = &of_project.programs;
            self.programs.retain(|program| theirs.contains(program));
            if self.programs.is_empty() && self.refusal.is_none() {
                self.refusal = Some(of_project.refusal.unwrap_or_else(|| why(project)));
            }
            self.stays_here = self.stays_here.take().or(of_project.stays_here);
        }
    }

    /// For several stories, and what they name. A program has to be allowed for each of them.
    fn of_slides(config: &Config, places: &ReportPlaces) -> Self {
        let mut rules = Self::of(config, "");
        if rules.programs.is_empty() {
            rules.refusal = Some(ALL_OFF.into());
            return rules;
        }
        let projects = (places.own.iter(), &*places.mentioned);
        rules.narrow(config, projects, not_for_all_slides);
        rules
    }

    /// For what was done in several places. A program has to be allowed for each of them.
    fn of_report(config: &Config, places: &ReportPlaces) -> Self {
        let mut rules = Self::of(config, "");
        if rules.programs.is_empty() {
            rules.refusal = Some(ALL_OFF.into());
            return rules;
        }
        let projects = (places.own.iter(), &*places.mentioned);
        rules.narrow(config, projects, not_for_whole_page);
        if places.is_unsure {
            let limits = RepoLimits::of_all(config);
            rules.programs.retain(|(program, model)| {
                limits.allow(&AgentEntry {
                    name: program.command().into(),
                    model: model.clone(),
                })
            });
            if rules.programs.is_empty() && rules.refusal.is_none() {
                rules.refusal = Some(UNSURE_FOR_ALL.into());
            }
            if limits.is_local() {
                rules.stays_here = rules.stays_here.or(Some(UNSURE_ONLY_HERE.into()));
            }
        }
        rules
    }
}

/// What `agents` of the repos say about the issues of a repo.
struct RepoLimits<'a> {
    /// An issue may only go to a program that each of these allows.
    lists: Vec<&'a [AgentEntry]>,
    /// No entry is surely this repo, so each of them counts. Its folder can be missing, or the
    /// repo has another name on GitHub by now. Nobody would notice that its limit is gone.
    is_guess: bool,
}

impl<'a> RepoLimits<'a> {
    /// None for a project of Jira.
    fn of(config: &'a Config, repo: &str) -> Self {
        let folders = folders_of(config, repo);
        if folders.is_empty() && is_github_repo(repo) {
            return Self::of_all(config);
        }
        let mut lists: Vec<_> = folders.into_iter().map(|(_, agents)| agents).collect();
        lists.retain(|agents| !agents.is_empty());
        Self {
            lists,
            is_guess: false,
        }
    }

    /// Those of all repos, for something that can belong to each of them.
    fn of_all(config: &'a Config) -> Self {
        let lists = config.ai.projects.iter().map(|of| &*of.agents);
        Self {
            lists: lists.filter(|agents| !agents.is_empty()).collect(),
            is_guess: true,
        }
    }

    fn allow(&self, program: &AgentEntry) -> bool {
        let mut lists = self.lists.iter();
        lists.all(|agents| agents.iter().any(|one| one.allows(program)))
    }

    /// Why only a model on this computer may read the issues, if that is so.
    fn stays_here(&self, repo: &str) -> Option<String> {
        self.is_local().then(|| {
            if self.is_guess {
                perhaps_only_here(repo)
            } else {
                only_here(repo)
            }
        })
    }

    fn is_local(&self) -> bool {
        self.lists.iter().any(|agents| are_all_local(agents))
    }
}

const ALL_OFF: &str = "Your settings turn off all AI programs, so nothing was sent. Name one in \
                       \"programs\" under [ai] first.";

const UNSURE_FOR_ALL: &str = "cruisectl couldn't read which stories some pull request on this page \
                              names, so the page may only go to a program that every repo \
                              allows, and nothing was sent. Read the report again, or choose \
                              other days.";
const UNSURE_ONLY_HERE: &str = "cruisectl couldn't read which stories some pull request on this \
                                page names, and one repo allows only models on this computer, \
                                so nothing was sent. Read the report again, or choose other days.";

fn unknown(repo: &str) -> String {
    format!(
        "Your settings don't know {repo}, so nothing was sent. Add it under [[repos]], with its \
         \"path\", and name the programs that may see its code under \"agents\"."
    )
}

fn not_for_repo(repo: &str) -> String {
    format!(
        "Your settings let no AI program see the code of {repo}, so nothing was sent. Name one \
         under \"agents\" of each folder of this repo."
    )
}

fn not_in_both(repo: &str) -> String {
    let mut usual: Vec<_> = Program::usual().map(Program::command).collect();
    let last = usual.pop().unwrap_or_default();
    let others = usual.join(", ");
    format!(
        "No AI program is both under \"agents\" of each folder of {repo} and in \"programs\" \
         under [ai], so nothing was sent. Name one in both, with the same model. Without \
         \"programs\", only {others} and {last} count, without a model."
    )
}

/// `place` is a project or a repo.
fn not_for_all_slides(place: &str) -> String {
    format!(
        "No AI program may read all of these stories, because of {place}, so nothing was sent. \
         Look at \"programs\" under [ai] and at \"agents\" of its repos, or take the slides \
         about it away."
    )
}

fn not_for_whole_page(place: &str) -> String {
    format!(
        "No AI program may read all of this page, because of {place}, so nothing was sent. Look at \
         \"programs\" under [ai] and at \"agents\" of its repos, or go to a day without it."
    )
}

fn not_for_project(repo: &str, project: &str) -> String {
    format!(
        "No AI program that may see the code of {repo} may also read stories of {project}, which \
         this pull request names, so nothing was sent. Look at \"agents\" of the repos of \
         {project}."
    )
}

fn not_for_all(repo: &str) -> String {
    format!(
        "Your settings don't say which repo is {repo}, so its texts may only go to a program \
         that every repo allows, and nothing was sent. {}",
        how_to_name(repo)
    )
}

fn perhaps_only_here(repo: &str) -> String {
    format!(
        "Your settings don't say which repo is {repo}, and one repo allows only models on this \
         computer, so nothing was sent. {}",
        how_to_name(repo)
    )
}

fn how_to_name(repo: &str) -> String {
    format!("Add it under [[repos]], or write github = \"{repo}\" in its entry.")
}

/// Whoever allows only models of Ollama wants to keep everything on this computer, unless
/// they name one of the internet themselves.
fn stays_here(config: &Config, project: &str) -> bool {
    config.ai.agents(project).any(are_all_local)
}

/// `name` is a project or a repo.
fn only_here(name: &str) -> String {
    format!("Your settings allow only models on this computer for {name}, so nothing was sent.")
}

fn are_all_local(agents: &[AgentEntry]) -> bool {
    let is_local = |agent: &AgentEntry| {
        let model = agent.model.as_deref();
        let model = model.and_then(|model| model.strip_prefix("ollama/"));
        model.is_some_and(|model| !is_of_cloud(model))
    };
    !agents.is_empty() && agents.iter().all(is_local)
}

impl Desk {
    /// `project` is a repo for issues. With a mistake in the settings, nobody knows who may
    /// read a story.
    pub(super) async fn rules(&self, project: &str) -> Result<Rules, String> {
        let project = project.to_string();
        let read = move |config| {
            // Only then its folders matter, and their names can be on the disk.
            let is_repo = is_github_repo(&project);
            let config = if is_repo { with_names(config) } else { config };
            Rules::of(&config, &project)
        };
        self.read_rules(read).await
    }

    /// See [`Rules::of_code`].
    pub(super) async fn rules_for_code(
        &self,
        repo: &str,
        named: NamedProjects,
    ) -> Result<Rules, String> {
        // The demo has no settings that could allow it, and its AI is made up.
        if self.settings.is_none() {
            return self.rules("").await;
        }
        let repo = repo.to_string();
        let read = move |config| Rules::of_code(&with_names(config), &repo, &named);
        self.read_rules(read).await
    }

    /// See [`Rules::of_report`].
    pub(super) async fn rules_for_report(&self, places: ReportPlaces) -> Result<Rules, String> {
        let read = move |config| Rules::of_report(&with_names(config), &places);
        self.read_rules(read).await
    }

    /// See [`Rules::of_slides`].
    pub(super) async fn rules_for_slides(&self, places: ReportPlaces) -> Result<Rules, String> {
        let read = move |config| Rules::of_slides(&with_names(config), &places);
        self.read_rules(read).await
    }

    async fn read_rules(
        &self,
        of: impl FnOnce(Config) -> Rules + Send + 'static,
    ) -> Result<Rules, String> {
        let settings = self.settings.clone();
        on_disk(move || {
            let config = settings.as_deref().map_or_else(
                || Ok(Config::default()),
                |file| Config::load(file).map_err(|problems| first(&problems)),
            )?;
            Ok(of(config))
        })
        .await?
    }
}

fn first(problems: &[crate::config::ConfigProblem]) -> String {
    let first = problems.first().map(ToString::to_string);
    format!(
        "Your settings have a mistake, so nothing was sent to an AI: {}",
        first.unwrap_or_default()
    )
}

#[cfg(test)]
mod tests;
