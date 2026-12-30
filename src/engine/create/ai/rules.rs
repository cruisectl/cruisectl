//! What the user's settings say about AI, read anew for each request.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::ai::local::is_of_cloud;
use crate::ai::{Choice, Program};
use crate::clean::clean;
use crate::config::{AgentEntry, AiStories, Config};
use crate::domain::{StoryDetails, StoryKey, is_github_repo, split_level};
use crate::engine::create::desk::{Desk, on_disk};
use crate::engine::github_account::{names, with_names};
use crate::engine::hosting::{self, folders_of, repos_of};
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

/// What a pull request names, or the settings for a repo, by the projects or the repos of issues.
#[derive(Clone)]
pub(super) struct NamedProjects {
    /// Their limits count also if no entry in the settings names them: that of its story,
    /// whose text can go along. All of them as long as nobody can tell which one that is.
    /// Each with what it has to do with the code.
    of_story: Vec<(String, &'static str)>,
    mentioned: Vec<(String, &'static str)>,
}

impl NamedProjects {
    /// `now` has the present keys of those that were asked about.
    pub fn of(named: &NamedByPr, now: &BTreeMap<StoryKey, StoryKey>) -> Self {
        let of = |key: &StoryKey| projects_of(key, now.get(key).unwrap_or(key)).into_iter();
        let of = |key: &StoryKey| of(key).map(|project| (project, NAMED));
        let mentioned: Vec<_> = named.keys.iter().flat_map(of).collect();
        let of_story = match &named.story {
            StoryOfPr::Known(key) | StoryOfPr::Elsewhere(key) => of(key).collect(),
            StoryOfPr::None | StoryOfPr::Unsure => Vec::new(),
            StoryOfPr::Unread => mentioned.clone(),
        };
        Self {
            of_story,
            mentioned,
        }
    }

    pub fn of_story(&self) -> impl Iterator<Item = &String> {
        names_in(&self.of_story)
    }

    /// Counts these too, which the texts about a pull request name.
    pub fn also_in_pr(&mut self, stories: &[StoryKey]) {
        self.mentioned.extend(projects_in(stories, NAMED));
    }

    fn of_repo(config: &Config, repo: &str) -> Self {
        let of_repo = hosting::projects_of(config, repo).into_iter();
        Self {
            of_story: Vec::new(),
            mentioned: of_repo.map(|project| (project, OF_REPO)).collect(),
        }
    }

    /// What one of these projects has to do with the code.
    fn why(&self, project: &str) -> &'static str {
        let mut all = self.of_story.iter().chain(&self.mentioned);
        all.find(|(known, _)| known == project)
            .map_or(NAMED, |(_, why)| why)
    }
}

fn names_in<'a>(projects: &'a [(String, &'static str)]) -> impl Iterator<Item = &'a String> {
    projects.iter().map(|(project, _)| project)
}

/// Of the stories with these keys, each once.
fn projects_in(keys: &[StoryKey], why: &'static str) -> Vec<(String, &'static str)> {
    let projects: BTreeSet<&str> = keys.iter().filter_map(StoryKey::project).collect();
    let projects = projects.into_iter();
    projects.map(|project| (project.into(), why)).collect()
}

/// The projects whose limits count for a story: that of the key by which it was asked, and that
/// of the key that it has now.
pub(in crate::engine) fn projects_of(asked: &StoryKey, now: &StoryKey) -> Vec<String> {
    let both = [asked, now].into_iter().filter_map(StoryKey::project);
    let mut both: Vec<_> = both.map(String::from).collect();
    both.dedup_by(|now, asked| now.eq_ignore_ascii_case(asked));
    both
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

    /// For stories of this project alone.
    fn of_stories(config: &Config, project: &str) -> Self {
        let mut rules = Self::of(config, project);
        if rules.programs.is_empty() && rules.refusal.is_none() {
            rules.refusal = other_models(config, project);
        }
        rules
    }

    /// For stories of this project, with a text that counts for each of `others` too, such as an
    /// epic of another project. `belongs` says in the message which text that is.
    fn of_text(config: &Config, project: &str, (belongs, others): (&str, &[String])) -> Self {
        let mut rules = Self::of_stories(config, project);
        let is_other = |other: &&String| !other.eq_ignore_ascii_case(project);
        let others: Vec<_> = others.iter().filter(is_other).collect();
        let why = |other: &str| {
            format!(
                "No AI program that may read stories of {project} may also read those of {other}, \
                 to which {belongs}, so nothing was sent. {}",
                where_to_look(config, other)
            )
        };
        rules.narrow(config, (others.iter().copied(), std::iter::empty()), why);
        for other in others {
            let programs = &mut rules.programs;
            programs.retain(|(of, model)| may_read(config, other, &[entry_of(*of, model.clone())]));
            if rules.programs.is_empty() && rules.refusal.is_none() {
                rules.refusal = Some(why(other));
            }
        }
        rules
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
        let projects = (names_in(&named.of_story), names_in(&named.mentioned));
        rules.narrow(config, projects, |project| {
            not_for_project(repo, project, named.why(project))
        });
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
        (own, mentioned): (
            impl Iterator<Item = &'a String>,
            impl Iterator<Item = &'a String>,
        ),
        why: impl Fn(&str) -> String,
    ) {
        // Everybody can mention an issue of a project that isn't theirs. Nothing of it is sent.
        let is_foreign = |project: &&String| RepoLimits::of(config, project).is_guess;
        let mentioned = mentioned.filter(|x| !is_foreign(x));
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
        let projects = (places.own.iter(), places.mentioned.iter());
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
        let projects = (places.own.iter(), places.mentioned.iter());
        rules.narrow(config, projects, not_for_whole_page);
        if places.is_unsure {
            let limits = RepoLimits::of_all(config);
            let programs = &mut rules.programs;
            programs.retain(|(of, model)| limits.allow(&entry_of(*of, model.clone())));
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

/// Why an agent that works in another repo may not get an issue of this one, if that is so.
pub(in crate::engine) fn why_no_issue(
    config: &Config,
    repo: &str,
    agent: &AgentEntry,
) -> Option<String> {
    let is_here = are_all_local(std::slice::from_ref(agent));
    let refuses = |agents: &[AgentEntry]| {
        let is_in = agents.iter().any(|one| one.allows(agent));
        !agents.is_empty() && (!is_in || !is_here && are_all_local(agents))
    };
    let limits = RepoLimits::of(config, repo);
    if !limits.lists.iter().any(|agents| refuses(agents)) {
        return None;
    }
    let shown = match &agent.model {
        Some(model) => format!("{}: {}", agent.name, model),
        None => agent.name.clone(),
    };
    let shown = clean(&shown);
    let name = clean(repo);
    Some(if limits.is_guess {
        format!(
            "Your settings don't say which repo is {name}, so its issues may only go to an \
             agent that every repo allows. {shown} isn't one. {}",
            how_to_name(&name)
        )
    } else {
        let folders = folders_of(config, repo);
        let stricter = folders.iter().find(|(_, agents)| refuses(agents));
        let (place, there) = match stricter {
            Some((folder, _)) if folders.len() > 1 => {
                (format!("in its folder {}", clean(folder)), "there")
            }
            _ => ("there".into(), "of that repo"),
        };
        format!(
            "This story is an issue of {name}, and your settings don't allow {shown} {place}. Add \
             it to \"agents\" {there} too."
        )
    })
}

/// Whether issues of this repo may only go to models on this computer.
pub(in crate::engine) fn issues_stay_here(config: &Config, repo: &str) -> bool {
    RepoLimits::of(config, repo).is_local()
}

/// The same for a repo that the settings don't know.
pub(in crate::engine) fn unknown_issues_stay_here(config: &Config) -> bool {
    RepoLimits::of_all(config).is_local()
}

/// Leaves out the titles of subtasks and linked stories that one of these programs may not read,
/// since their project or repo can be stricter than that of the story. `asked` is the key by
/// which somebody chose the story, and it can have moved since.
pub(in crate::engine) fn leave_out_titles(
    config: &Config,
    asked: &StoryKey,
    story: &mut StoryDetails,
    programs: &[AgentEntry],
) {
    let own = projects_of(asked, &story.key);
    for other in story.subtasks.iter_mut().chain(&mut story.links) {
        let project = other.key.project().unwrap_or_default();
        if !is_own(&own, project) && !may_read(config, project, programs) {
            other.title.clear();
        }
    }
}

/// The projects and repos of the other stories whose titles are left, so that somebody can look
/// again later whether a program may read them.
pub(in crate::engine) fn projects_beside(asked: &StoryKey, story: &StoryDetails) -> Vec<String> {
    let own = projects_of(asked, &story.key);
    let told = story.subtasks.iter().chain(&story.links);
    let told = told.filter(|other| !other.title.is_empty());
    let projects = told.map(|other| other.key.project().unwrap_or_default());
    let projects: BTreeSet<_> = projects.filter(|project| !is_own(&own, project)).collect();
    projects.into_iter().map(String::from).collect()
}

/// Whether each of these programs may read the stories of each of these projects.
pub(in crate::engine) fn may_read_all(
    config: &Config,
    projects: &[String],
    programs: &[AgentEntry],
) -> bool {
    let mut projects = projects.iter();
    projects.all(|project| may_read(config, project, programs))
}

/// Not for a story that has moved: whoever may read stories of the one project may not have to
/// be allowed for the other one.
fn is_own(own: &[String], project: &str) -> bool {
    matches!(own, [own] if project.eq_ignore_ascii_case(own))
}

/// Whether each of these programs may read stories of this project, or issues of this repo. If
/// the settings don't know it, they may as long as no repo has any limit.
fn may_read(config: &Config, project: &str, programs: &[AgentEntry]) -> bool {
    let mut lists: Vec<_> = config.ai.agents(project).collect();
    let of_repo = folders_of(config, project).into_iter();
    lists.extend(of_repo.map(|(_, agents)| agents));
    if lists.is_empty() {
        return RepoLimits::of_all(config).lists.is_empty();
    }
    lists.retain(|agents| !agents.is_empty());
    !programs.is_empty()
        && programs.iter().all(|program| {
            let is_here = are_all_local(std::slice::from_ref(program));
            let is_in = |agents: &&[AgentEntry]| {
                let mut agents = agents.iter();
                agents.any(|one| one.allows(program))
            };
            let mut lists = lists.iter();
            lists.all(|agents| is_in(agents) && (is_here || !are_all_local(agents)))
        })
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

const NAMED: &str = "which this pull request names";
const OF_REPO: &str = "whose code is in it";
const IN_COMMENTS: &str = "which pull requests of these comments name";
const IN_TEXTS: &str = "which these comments or rules name";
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

fn not_for_project(repo: &str, project: &str, why_theirs: &str) -> String {
    format!(
        "No AI program that may see the code of {repo} may also read stories of {project}, \
         {why_theirs}, so nothing was sent. Look at \"agents\" of the repos of {project}."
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

/// A second model beside the first one would stop the agents of that repo, since nobody could say
/// which one they are to use.
const SAME_ONE: &str = "Name the same one in each, in place of the others of that program, and in \
                        \"programs\" under [ai].";

/// If each repo allows the same program and only its models differ, the user would look for the
/// reason in vain.
///
/// `agents` also says who sees the code. So whoever follows this has to change nothing there as
/// long as all repos allow some model, and never lets a service in where only models on this
/// computer are allowed.
fn other_models(config: &Config, project: &str) -> Option<String> {
    let limits = RepoLimits::of(config, project);
    let lists = config.ai.agents(project).chain(limits.lists);
    let lists: Vec<_> = lists.filter(|agents| !agents.is_empty()).collect();
    let programs = config.ai.programs.as_ref();
    let names: Vec<&str> = match programs {
        Some(programs) => programs.iter().map(|one| &*one.name).collect(),
        None => Program::usual().map(Program::command).collect(),
    };
    let has = |agents: &[AgentEntry], name: &str| agents.iter().any(|one| one.name == name);
    let is_in_all = |name: &&str| lists.iter().all(|agents| has(agents, name));
    if lists.is_empty() || !names.iter().any(is_in_all) {
        return None;
    }
    let is_for_all = |one: &&AgentEntry| {
        let allows = |agents: &&[AgentEntry]| agents.iter().any(|other| other.allows(one));
        names.contains(&&*one.name) && lists.iter().all(allows)
    };
    let shared: Vec<_> = lists.iter().copied().flatten().filter(is_for_all).collect();
    let is_pattern = |one: &AgentEntry| one.model.as_ref().is_some_and(|x| x.ends_with('*'));
    let of_all = if is_github_repo(project) {
        format!("folder of {project}")
    } else {
        format!("repo of {project}")
    };
    let what = if let Some(one) = shared.iter().find(|one| !is_pattern(one)) {
        let one = in_settings(one);
        format!("Every {of_all} allows {one}, so add that to \"programs\" under [ai].")
    } else if let Some(one) = shared.first() {
        let one = in_settings(one);
        format!(
            "Every {of_all} allows {one}, so add the name of one such model to \"programs\" \
             under [ai]."
        )
    } else if lists.iter().any(|agents| are_all_local(agents)) {
        format!(
            "No model is in \"agents\" of every {of_all}, and one of them allows only models on \
             this computer. {SAME_ONE} It has to be one that runs on this computer."
        )
    } else {
        format!(
            "No model is in \"agents\" of every {of_all}. {SAME_ONE} An agent with it may then \
             see the code there too."
        )
    };
    let more = match programs {
        Some(_) => "",
        None => " Then only the programs in this list are asked, for all projects.",
    };
    Some(format!(
        "Your settings allow no AI program for {project}, because the models differ. {what}{more}"
    ))
}

/// As the user writes it there.
fn in_settings(AgentEntry { name, model }: &AgentEntry) -> String {
    match model {
        Some(model) => format!("\"{name}: {model}\""),
        None => format!("\"{name}\""),
    }
}

/// What the user can change so that a program may read stories of this project.
fn where_to_look(config: &Config, project: &str) -> String {
    let is_known =
        config.ai.agents(project).next().is_some() || !folders_of(config, project).is_empty();
    if is_known {
        format!("Look at \"agents\" of the repos of {project}.")
    } else if is_github_repo(project) {
        how_to_name(project)
    } else {
        format!("Your settings don't know {project}: name it in \"jira_projects\" of its repo.")
    }
}

fn how_to_name(repo: &str) -> String {
    format!("Add {repo} under [[repos]], or write github = \"{repo}\" in its entry.")
}

/// Whoever allows only models of Ollama wants to keep everything on this computer, unless
/// they name one of the internet themselves.
pub(in crate::engine) fn stays_here(config: &Config, project: &str) -> bool {
    config.ai.agents(project).any(are_all_local)
}

/// `name` is a project or a repo.
fn only_here(name: &str) -> String {
    format!("Your settings allow only models on this computer for {name}, so nothing was sent.")
}

/// Not if a model of Ollama has a name of those that run on the internet.
pub(in crate::engine) fn are_all_local(agents: &[AgentEntry]) -> bool {
    let is_local = |agent: &AgentEntry| {
        let model = agent.model.as_deref();
        let model = model.and_then(|model| model.strip_prefix("ollama/"));
        model.is_some_and(|model| !is_of_cloud(split_level(model).0))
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
            Rules::of_stories(&config, &project)
        };
        self.read(read).await
    }

    /// For new stories of this project, with what an epic of these projects says.
    pub(super) async fn rules_for_ideas(
        &self,
        project: &str,
        epic: Vec<String>,
    ) -> Result<Rules, String> {
        let project = project.to_string();
        let read = move |config| {
            Rules::of_text(&with_names(config), &project, ("the epic belongs", &epic))
        };
        self.read(read).await
    }

    /// For a story of the first of these projects. It has more than one if it has moved.
    pub(super) async fn rules_for_story(&self, projects: &[String]) -> Result<Rules, String> {
        let [project, others @ ..] = projects else {
            return self.rules("").await;
        };
        if others.is_empty() {
            return self.rules(project).await;
        }
        let (project, others) = (project.clone(), others.to_vec());
        let belongs = "the story belongs by now";
        let read = move |config| Rules::of_text(&with_names(config), &project, (belongs, &others));
        self.read(read).await
    }

    /// See [`leave_out_titles`].
    pub(super) async fn told_to(
        &self,
        choice: &Choice,
        asked: &StoryKey,
        story: &StoryDetails,
    ) -> Result<StoryDetails, String> {
        let program = entry_of(choice.program, choice.model.clone());
        let (asked, mut story) = (asked.clone(), story.clone());
        let read = move |config| {
            leave_out_titles(&with_names(config), &asked, &mut story, &[program]);
            story
        };
        self.read(read).await
    }

    /// Those of these projects whose stories this program may read.
    pub(super) async fn readable(
        &self,
        choice: &Choice,
        mut projects: HashSet<String>,
    ) -> Result<HashSet<String>, String> {
        let program = [entry_of(choice.program, choice.model.clone())];
        let read = move |config| {
            let config = with_names(config);
            projects.retain(|project| may_read(&config, project, &program));
            projects
        };
        self.read(read).await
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
        self.read(read).await
    }

    /// See [`Rules::of_report`].
    pub(super) async fn rules_for_report(&self, places: ReportPlaces) -> Result<Rules, String> {
        let read = move |config| Rules::of_report(&with_names(config), &places);
        self.read(read).await
    }

    /// See [`Rules::of_slides`].
    pub(super) async fn rules_for_slides(&self, places: ReportPlaces) -> Result<Rules, String> {
        let read = move |config| Rules::of_slides(&with_names(config), &places);
        self.read(read).await
    }

    /// The same for what was said about the code of a whole repo. It can be about stories of
    /// each project that the settings name for it, and `named` are those that are in the pull
    /// requests. `in_texts` are those that the AI would only read about.
    pub(super) async fn rules_for_repo(
        &self,
        repo: &str,
        named: &[StoryKey],
        in_texts: &[StoryKey],
    ) -> Result<Rules, String> {
        if self.settings.is_none() {
            return self.rules("").await;
        }
        let repo = repo.to_string();
        let named = projects_in(named, IN_COMMENTS);
        let in_texts = projects_in(in_texts, IN_TEXTS);
        let read = move |config| {
            let config = with_names(config);
            let mut projects = NamedProjects::of_repo(&config, &repo);
            // What was kept doesn't say which of them the pull request was about.
            projects.of_story.extend(named);
            projects.mentioned.extend(in_texts);
            Rules::of_code(&config, &repo, &projects)
        };
        self.read(read).await
    }

    /// The repos where an AI may look for rules without being asked, and after how many new
    /// comments. Each folder of a repo has to say so, and the highest number counts.
    pub(super) async fn rules_after(&self) -> Result<Vec<(String, usize)>, String> {
        self.read(|config| {
            if config.repos.iter().all(|repo| repo.rules_after.is_none()) {
                return Vec::new();
            }
            let config = with_names(config);
            let due = names(&config).into_iter().filter_map(|name| {
                let set: Vec<_> = repos_of(&config, &name).map(|it| it.rules_after).collect();
                // Nobody knows what the settings of a missing folder say.
                let is_whole = folders_of(&config, &name).len() == set.len();
                let all: Option<Vec<usize>> = set.into_iter().collect();
                let after = all.filter(|_| is_whole)?.into_iter().max()?;
                Some((name, after))
            });
            due.collect()
        })
        .await
    }

    /// The same for one repo. `None` if they may not do that there.
    pub(super) async fn rules_after_in(&self, repo: &str) -> Result<Option<usize>, String> {
        let mut all = self.rules_after().await?.into_iter();
        let is_it = |(name, _): &(String, usize)| name.eq_ignore_ascii_case(repo);
        Ok(all.find(is_it).map(|(_, after)| after))
    }

    /// The names of the AIs whose reviews the user trusts.
    pub(super) async fn ai_reviewers(&self) -> Result<Vec<String>, String> {
        self.read(|config| config.github.ai_reviewers).await
    }

    async fn read<T: Send + 'static>(
        &self,
        of: impl FnOnce(Config) -> T + Send + 'static,
    ) -> Result<T, String> {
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

fn entry_of(program: Program, model: Option<String>) -> AgentEntry {
    AgentEntry {
        name: program.command().into(),
        model,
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
