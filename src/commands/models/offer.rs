//! Lets Ollama download one of the models, and agents work with it. Both only after a yes.

use std::io::Write;

use tokio::runtime::Runtime;

use super::super::connect::{RepoToAllow, allow_entry, current, installed, repos_of};
use super::super::{Context, say};
use super::by_hand;
use crate::ai::local::{LocalError, Warning};
use crate::ai::{LocalOllama, Program, PullStep};
use crate::clean::clean;
use crate::config::setup::SetupError;
use crate::config::{AgentEntry, models_for_all};
use crate::domain::local_models::{SuitedModel, in_gigabytes};

#[cfg(test)]
mod tests;

/// Wide enough for all that stands in the line about a download.
const PROGRESS_WIDTH: usize = 40;

pub(super) fn offer(
    context: &mut Context,
    runtime: &Runtime,
    ollama: &LocalOllama,
    models: &[SuitedModel],
) -> Result<(), String> {
    let Some(first) = models.first() else {
        return Ok(());
    };
    let name = &first.name;
    if let Err(error) = runtime.block_on(ollama.check(name)) {
        let steps = by_hand(name);
        let text = format!(
            "{steps}\n\n{error} Then \"cruisectl models{}\" can download a model for you.",
            context.flags
        );
        return say(context, &text);
    }
    // With a mistake in them, nothing could be allowed after the long download.
    current(context)?;
    let picked = pick(context, models)?;
    let model = match picked {
        Some(model) if get(context, runtime, ollama, model)? => model,
        _ => return say(context, "Nothing was downloaded."),
    };
    let name = &model.name;
    let found = runtime.block_on(ollama.look(name));
    let found = found.map_err(|error| error.to_string())?;
    if !found.has_tools {
        return Err(format!(
            "{name} can't use tools, so it can't work as an agent. To choose another model, run: \
             cruisectl models{}",
            context.flags
        ));
    }
    let warning = found
        .warning()
        .map(|Warning { what, advice }| match advice {
            Some(advice) => format!("{what} {advice}"),
            None => what,
        });
    if let Some(warning) = warning {
        say(context, &warning)?;
    }
    let_agents_use(context, name)?;
    // `None` is that the disk didn't answer.
    let programs = installed(context).map(|installed| installed.programs);
    if programs.is_some_and(|programs| !programs.contains(&Program::OpenCode)) {
        let text = "OpenCode isn't installed. Agents need it for models of Ollama: version 2.";
        say(context, text)?;
    }
    Ok(())
}

fn pick<'a>(
    context: &mut Context,
    models: &'a [SuitedModel],
) -> Result<Option<&'a SuitedModel>, String> {
    let question = "Number of the model to download, or Enter for none";
    loop {
        let places = numbers(context, question, models.len())?;
        match places[..] {
            [] => return Ok(None),
            [at] => return Ok(Some(&models[at])),
            _ => say(context, "Type only one number.")?,
        }
    }
}

/// Asks until each number is one of the list. Returns the places in it, none for no answer.
fn numbers(context: &mut Context, question: &str, count: usize) -> Result<Vec<usize>, String> {
    loop {
        let typed = match context.talk(|talk| talk.ask(question, None)) {
            Ok(typed) => typed,
            // Nobody has to choose something.
            Err(SetupError::Cancelled) => return Ok(Vec::new()),
            Err(error) => return Err(error.to_string()),
        };
        let words = typed.split([' ', ',']).filter(|word| !word.is_empty());
        let place = |word: &str| {
            let at = word.parse::<usize>().ok()?.checked_sub(1)?;
            (at < count).then_some(at)
        };
        if let Some(mut places) = words.map(place).collect::<Option<Vec<_>>>() {
            places.sort_unstable();
            places.dedup();
            return Ok(places);
        }
        let text = if count == 1 {
            "Type 1 or press Enter.".to_string()
        } else {
            format!("Type a number from 1 to {count}.")
        };
        say(context, &text)?;
    }
}

/// Whether Ollama has the model in the end. `false` is that the user doesn't want it.
fn get(
    context: &mut Context,
    runtime: &Runtime,
    ollama: &LocalOllama,
    model: &SuitedModel,
) -> Result<bool, String> {
    let name = &model.name;
    match runtime.block_on(ollama.look(name)) {
        Ok(_) => {
            say(context, &format!("Ollama has {name} already."))?;
            return Ok(true);
        }
        Err(LocalError::Missing(_)) => {}
        Err(error) => return Err(error.to_string()),
    }
    let question = format!(
        "Ollama gets {name} from ollama.com, which is {}. Download it now?",
        model.size()
    );
    let is_wanted = context.talk(|talk| talk.agree(&question));
    if !is_wanted.map_err(|error| error.to_string())? {
        return Ok(false);
    }
    say(
        context,
        "Ctrl+C stops the download. If you try again soon, it goes on where it stopped.",
    )?;
    let mut line = ProgressLine::default();
    let output = &mut *context.output;
    let pulled = ollama.pull(name, model.download, |step| line.show(output, step));
    let pulled = runtime.block_on(pulled);
    // The line has no end yet.
    say(context, "")?;
    pulled.map_err(|error| error.to_string())?;
    say(context, &format!("{name} is ready."))?;
    Ok(true)
}

/// A line that is written again and again.
#[derive(Default)]
struct ProgressLine {
    last: String,
}

impl ProgressLine {
    /// It only informs, so a failure doesn't matter.
    fn show(&mut self, output: &mut dyn Write, step: PullStep) {
        let text = match step {
            PullStep::Loading { done: 0, .. } => return,
            PullStep::Loading { done, total } => {
                let share = u128::from(done) * 100 / u128::from(total.max(1));
                format!(
                    "Downloaded {:.1} of {:.1} GB ({share}%)",
                    in_gigabytes(done),
                    in_gigabytes(total)
                )
            }
            PullStep::Checking => "Checking the download...".into(),
        };
        if text != self.last {
            let _ = write!(output, "\r{text:<PROGRESS_WIDTH$}");
            let _ = output.flush();
            self.last = text;
        }
    }
}

/// What a yes for a model would do in a repo.
enum YesInRepo {
    /// Agents can use it there already.
    Nothing,
    Allows,
    /// It has these other ones, and with two of them no agent could start.
    HasOther(Vec<String>),
    /// It allows the model only by a pattern, but agents need the full name of one.
    LacksName,
}

fn yes_in(repo: &RepoToAllow, agent: &AgentEntry) -> YesInRepo {
    let models_in = |repo: &RepoToAllow| -> Vec<String> {
        let folders: Vec<_> = repo.folders.iter().map(|folder| &*folder.agents).collect();
        let models = models_for_all(&folders, &agent.name).into_iter();
        models.map(String::from).collect()
    };
    let mut others = models_in(repo);
    let has_it = others.iter().any(|one| Some(one) == agent.model.as_ref());
    others.retain(|one| Some(one) != agent.model.as_ref());
    if !others.is_empty() {
        return YesInRepo::HasOther(others);
    }
    if has_it {
        return YesInRepo::Nothing;
    }
    let mut after = repo.clone();
    after.allow(agent);
    if models_in(&after).is_empty() {
        YesInRepo::LacksName
    } else {
        YesInRepo::Allows
    }
}

/// Asks for which repos. Only those are offered where agents can use the model after a yes.
fn let_agents_use(context: &mut Context, name: &str) -> Result<(), String> {
    let agent = AgentEntry {
        name: Program::OpenCode.command().into(),
        model: Some(format!("ollama/{name}")),
    };
    let all = repos_of(&current(context)?, context.home);
    if all.is_empty() {
        let text = format!(
            "Your settings have no repo on GitHub yet. Once they do, let agents use it with \
             agents = [\"opencode: ollama/{name}\"] there."
        );
        return say(context, &text);
    }
    let mut repos = Vec::new();
    let mut has_all = true;
    for repo in all {
        let github = &repo.github;
        let text = match yes_in(&repo, &agent) {
            YesInRepo::Nothing => continue,
            YesInRepo::Allows => {
                repos.push(repo);
                continue;
            }
            YesInRepo::HasOther(others) => format!(
                "{github} has another model for OpenCode: {}. A repo can have only one. To \
                 change it, put \"opencode: ollama/{name}\" in its place in your settings.",
                clean(&others.join(", "))
            ),
            YesInRepo::LacksName => format!(
                "{github} allows {name}, but agents need the full name of one model. Add \
                 \"opencode: ollama/{name}\" to its agents in your settings."
            ),
        };
        has_all = false;
        say(context, &text)?;
    }
    if repos.is_empty() {
        if !has_all {
            return Ok(());
        }
        let text = format!("Agents may work with {name} on all your repos already.");
        return say(context, &text);
    }
    let mut about = "\nAgents get the code of a repo only if you allow it.".to_string();
    if repos.iter().any(|repo| !repo.has_agent()) {
        about +=
            " If a repo has no agent yet, other AI programs then get no stories of it any more.";
    }
    say(context, &about)?;
    for (at, repo) in repos.iter().enumerate() {
        let places = repo.places(context.home);
        say(context, &format!("{}. {}, {places}", at + 1, repo.github))?;
    }
    for text in repos.iter().filter_map(|repo| new_reviewer(repo, name)) {
        say(context, &text)?;
    }
    let question = if repos.len() == 1 {
        format!("Type 1 to let agents with {name} work on it, or press Enter for none")
    } else {
        format!("Numbers of the repos for agents with {name}, such as \"1 2\", or Enter for none")
    };
    let label = format!("{} with {name}", Program::OpenCode.name());
    for at in numbers(context, &question, repos.len())? {
        allow_entry(context, &agent, &label, "models", &mut repos[at])?;
    }
    Ok(())
}

/// Without a reviewer in the settings, the first other program reviews what an agent built. So
/// a yes can change who does that, also for work that is under way.
fn new_reviewer(repo: &RepoToAllow, name: &str) -> Option<String> {
    let is_named = |command: &str| {
        let mut folders = repo.folders.iter();
        folders.all(|folder| folder.agents.iter().any(|agent| agent.name == command))
    };
    // This one reviews on GitHub, beside the others.
    let is_on_github = |program: &Program| *program == Program::Copilot;
    if repo.reviewer.is_some() {
        return None;
    }
    let all = Program::ALL
        .into_iter()
        .filter(|program| !is_on_github(program));
    let there: Vec<_> = all
        .clone()
        .filter(|program| *program != Program::OpenCode && is_named(program.command()))
        .collect();
    let first_other = |writer: Program| {
        let mut others = all.clone().filter(|program| *program != writer);
        others.find(|program| *program == Program::OpenCode || there.contains(program))
    };
    let mut writers = there.clone();
    writers.retain(|writer| first_other(*writer) == Some(Program::OpenCode));
    let first = *writers.first()?;
    let before = there.iter().find(|program| **program != first);
    let before = before.unwrap_or(&first).command();
    let names: Vec<_> = writers.iter().map(|writer| writer.name()).collect();
    let build = if names.len() == 1 { "builds" } else { "build" };
    // Two agents review each other's work, and no single name keeps that.
    let advice = if there.len() == 1 {
        "To keep the reviewer, add this to the repo in your settings:"
    } else {
        "To choose the reviewer yourself, name it for the repo in your settings, such as"
    };
    Some(format!(
        "In {}, {name} would then also review what {} {build}. {advice} reviewer = \"{before}\"",
        repo.github,
        names.join(" and ")
    ))
}
