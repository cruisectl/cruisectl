//! What a repo lacks before agents work in it, why that matters, and how to close the gap.
//!
//! These are hints. Only a missing sandbox stops agents that work by themselves. What we
//! could not read is said as that, never as missing or as fine.

#[cfg(test)]
mod tests;

use std::fmt;

use jiff::Timestamp;

use super::work::TestsEnd;
use super::{Sha, in_quotes};
use crate::clean::clean;

/// The files that agents read first.
const GUIDES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];

/// What is known about a repo. An `Err` says in a sentence why something isn't known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoFacts {
    /// `Err` if there is no sandbox, with the reason and what to do.
    pub sandbox: Result<(), String>,
    /// Of the main branch.
    pub guides: Result<RepoGuides, String>,
    /// Whether the settings have a `setup`.
    pub has_setup: bool,
    /// Whether the settings have a `test`.
    pub has_tests: bool,
    /// The names of those in the root of the main branch.
    pub lock_files: Result<Vec<String>, String>,
    pub rules: Result<BranchRules, String>,
    /// The last run of the tests on the main branch. `None` if there was none.
    pub main_run: Option<MainRun>,
}

/// The files that tell an agent how to work in a repo: `AGENTS.md` and `CLAUDE.md`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct RepoGuides {
    /// The text of each.
    pub texts: Vec<String>,
    /// Those that are there but can't be read, each with the reason and without a full stop.
    pub left_out: Vec<String>,
}

/// What GitHub asks for before something gets into the main branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchRules {
    pub branch: String,
    /// The names of the checks that have to pass.
    pub required: Vec<String>,
    /// Whether it waits for something else to run, such as a workflow of another repo.
    pub has_other_checks: bool,
    /// Whether a rule keeps people from pushing to it directly or from overwriting it.
    pub is_protected: bool,
}

/// A run of the setup and the tests on the main branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainRun {
    pub commit: Sha,
    pub at: Timestamp,
    /// `None` without a `setup`.
    pub setup: Option<MainRunPart>,
    /// `None` if the setup failed, so that the tests didn't run.
    pub tests: Option<MainRunPart>,
    /// The main branch has a newer commit, or the settings have changed since.
    pub is_old: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MainRunPart {
    pub how: TestsEnd,
    pub seconds: u64,
}

/// One thing that a repo should have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoPoint {
    pub what: RepoNeed,
    pub state: RepoPointState,
    /// Why it matters.
    pub why: &'static str,
    /// What to do next, in one step. `None` if nothing is to do.
    pub help: Option<String>,
    pub way: Option<RepoWay>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepoNeed {
    Sandbox,
    Guide,
    Setup,
    Tests,
    MainRun,
    RequiredChecks,
    Protection,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RepoPointState {
    Fine,
    Gap,
    /// Not there, but this repo may not need it.
    Hint,
    /// Nobody knows, with the reason.
    NotRead(String),
    /// Nobody has tried it yet.
    NotRun,
}

/// What the UI can offer for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepoWay {
    /// An example of a line for the settings of the repo.
    Setting(&'static str),
    /// A file that is missing in the repo.
    NewFile(&'static str),
    /// The page on GitHub with the rules for branches.
    RulesPage,
    RunTests,
}

/// Always all seven, in the same order.
pub fn check(facts: &RepoFacts) -> Vec<RepoPoint> {
    vec![
        sandbox(facts),
        guide(facts),
        setup(facts),
        tests(facts),
        main_run(facts),
        required_checks(facts),
        protection(facts),
    ]
}

/// Everything else is only a hint.
pub fn stops_unattended_work(points: &[RepoPoint]) -> bool {
    let is_missing =
        |point: &RepoPoint| point.what == RepoNeed::Sandbox && point.state != RepoPointState::Fine;
    points.iter().any(is_missing)
}

/// How it stands, what to do about it, and what the UI can offer.
type Finding = (RepoPointState, Option<String>, Option<RepoWay>);

const FINE: Finding = (RepoPointState::Fine, None, None);

fn point(what: RepoNeed, why: &'static str, finding: Finding) -> RepoPoint {
    let (state, help, way) = finding;
    RepoPoint {
        what,
        state,
        why,
        help,
        way,
    }
}

fn gap(help: impl Into<String>, way: Option<RepoWay>) -> Finding {
    (RepoPointState::Gap, Some(help.into()), way)
}

fn hint(help: impl Into<String>, way: Option<RepoWay>) -> Finding {
    (RepoPointState::Hint, Some(help.into()), way)
}

fn not_read(why: &str) -> Finding {
    (RepoPointState::NotRead(clean(why)), None, None)
}

fn not_run(help: &str, way: Option<RepoWay>) -> Finding {
    (RepoPointState::NotRun, Some(help.into()), way)
}

fn sandbox(facts: &RepoFacts) -> RepoPoint {
    let why = "It keeps an agent and the code of the repo away from your files and logins. \
        Without it, no agent works by itself.";
    let finding = match &facts.sandbox {
        Ok(()) => FINE,
        Err(help) => gap(help, None),
    };
    point(RepoNeed::Sandbox, why, finding)
}

fn guide(facts: &RepoFacts) -> RepoPoint {
    let why = "Agents read `AGENTS.md` or `CLAUDE.md` first. Without one, each of them has to guess \
        how to build and test, and what your team expects.";
    let finding = match &facts.guides {
        Err(why) => not_read(why),
        Ok(guides) if guides.texts.iter().any(|text| says_something(text)) => FINE,
        Ok(guides) if !guides.left_out.is_empty() => {
            let files = guides.left_out.join("; ");
            not_read(&format!("cruisectl could not read {files}."))
        }
        Ok(_) => gap(
            "Add a short `AGENTS.md`: how to build, test and format, and what nobody may touch.",
            Some(RepoWay::NewFile("AGENTS.md")),
        ),
    };
    point(RepoNeed::Guide, why, finding)
}

fn setup(facts: &RepoFacts) -> RepoPoint {
    let why = "The tests run in a clean copy, in which nothing is installed. A setup installs it \
        there, and in the folder of an agent before it starts.";
    let way = Some(RepoWay::Setting("setup = \"npm ci\""));
    let passed_without = facts.main_run.as_ref().is_some_and(|run| {
        let is_passed = |part: MainRunPart| part.how == TestsEnd::Passed;
        !run.is_old && run.setup.is_none() && run.tests.is_some_and(is_passed)
    });
    let finding = match &facts.lock_files {
        _ if facts.has_setup => FINE,
        _ if passed_without => hint(
            "The tests pass without one. If agents miss packages in their folder, name the \
                command that installs them in your settings, as in `setup = \"npm ci\"`.",
            way,
        ),
        Err(why) => not_read(why),
        Ok(files) if files.is_empty() => hint(
            "cruisectl found no lock file, so this repo may not need one. If it does, name the \
                command in your settings, as in `setup = \"npm ci\"`.",
            way,
        ),
        Ok(files) => {
            let files = clean(&files.join(", "));
            let help = format!(
                "This repo has packages to install ({files}). Name the command for it in your \
                    settings, as in `setup = \"npm ci\"`."
            );
            gap(help, way)
        }
    };
    point(RepoNeed::Setup, why, finding)
}

fn tests(facts: &RepoFacts) -> RepoPoint {
    let why = "They tell an agent whether its change works. Without a command, nobody tests what \
        it built before the pull request.";
    let finding = if facts.has_tests {
        FINE
    } else {
        gap(
            "Name the command that runs all tests in your settings, as in `test = \"npm test\"`.",
            Some(RepoWay::Setting("test = \"npm test\"")),
        )
    };
    point(RepoNeed::Tests, why, finding)
}

fn main_run(facts: &RepoFacts) -> RepoPoint {
    let why = "If the tests don't pass in the sandbox before an agent has changed anything, it \
        looks for a mistake that isn't its own.";
    let run_them = Some(RepoWay::RunTests);
    let finding = match &facts.main_run {
        _ if !facts.has_tests => not_run("Name a command for the tests first.", None),
        None if facts.sandbox.is_err() => not_run("The tests need the sandbox to run.", None),
        None => not_run("Run the tests once on the main branch.", run_them),
        Some(run) if run.is_old => hint(
            "The main branch or your settings have changed since the last run. Run the tests \
                again.",
            run_them,
        ),
        Some(run) => match what_failed(run) {
            None => FINE,
            Some(help) => gap(help, run_them),
        },
    };
    point(RepoNeed::MainRun, why, finding)
}

/// What to do about it, or nothing if all passed.
fn what_failed(run: &MainRun) -> Option<&'static str> {
    let how = |part: Option<MainRunPart>| part.map(|part| part.how);
    let help = match (how(run.setup), how(run.tests)) {
        (None | Some(TestsEnd::Passed), Some(TestsEnd::Passed)) => return None,
        (None | Some(TestsEnd::Passed), Some(TestsEnd::Code(_) | TestsEnd::Signal)) => {
            "The tests fail on the main branch. Look at what they wrote. If a program or a server \
                is missing, name it under `tools` or `package_servers` in your settings."
        }
        (None | Some(TestsEnd::Passed), Some(TestsEnd::TimeUp)) => {
            "The tests took too long. Give them more `minutes` under `[loop]` in your settings, or \
                name a faster command."
        }
        (None | Some(TestsEnd::Passed), None | Some(TestsEnd::NotRun)) => {
            "The tests didn't start. Check the command `test` in your settings."
        }
        (Some(TestsEnd::Code(_) | TestsEnd::Signal), _) => {
            "The setup fails on the main branch, so the tests didn't run. Look at what it wrote. If \
                a program or a server is missing, name it under `tools` or `package_servers` in \
                your settings."
        }
        (Some(TestsEnd::TimeUp), _) => {
            "The setup took too long, so the tests didn't run. Give it more time with \
                `setup_minutes` in your settings."
        }
        (Some(TestsEnd::NotRun), _) => {
            "The setup didn't start. Check the command `setup` in your settings."
        }
    };
    Some(help)
}

fn required_checks(facts: &RepoFacts) -> RepoPoint {
    let why = "GitHub then refuses to merge a pull request before its checks have passed.";
    let finding = match &facts.rules {
        Err(why) => not_read(why),
        Ok(rules) if rules.has_other_checks || !rules.required.is_empty() => FINE,
        Ok(rules) => gap(
            format!(
                "On GitHub, add a rule for {} that requires your checks to pass.",
                in_quotes(&rules.branch)
            ),
            Some(RepoWay::RulesPage),
        ),
    };
    point(RepoNeed::RequiredChecks, why, finding)
}

fn protection(facts: &RepoFacts) -> RepoPoint {
    let why = "Without a rule, anybody with write access can push to the main branch or overwrite \
        it, without a pull request.";
    let finding = match &facts.rules {
        Err(why) => not_read(why),
        Ok(rules) if rules.is_protected => FINE,
        Ok(rules) => gap(
            format!(
                "On GitHub, add a rule for {} that requires a pull request and blocks force pushes.",
                in_quotes(&rules.branch)
            ),
            Some(RepoWay::RulesPage),
        ),
    };
    point(RepoNeed::Protection, why, finding)
}

/// Whether an agent learns anything from it. Headings and comments say nothing, and neither
/// does a line that only names the other guide: that one is looked at by itself.
fn says_something(guide: &str) -> bool {
    let rest = without_comments(guide);
    rest.lines().map(str::trim).any(|line| {
        let name = line.trim_start_matches('@').trim_start_matches("./");
        !(line.is_empty() || line.starts_with('#') || GUIDES.contains(&name))
    })
}

/// A comment without an end counts as text.
fn without_comments(text: &str) -> String {
    let mut kept = String::new();
    let mut rest = text;
    while let Some((before, comment)) = rest.split_once("<!--") {
        let Some((_, after)) = comment.split_once("-->") else {
            break;
        };
        kept.push_str(before);
        rest = after;
    }
    kept + rest
}

/// It is a text of the repo.
impl fmt::Debug for RepoGuides {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RepoGuides")
            .field("texts", &self.texts.len())
            .field("left_out", &self.left_out)
            .finish()
    }
}
