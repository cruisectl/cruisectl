//! What a repo lacks before agents work in it, why that matters, and how to close the gap.
//!
//! These are hints. Only a missing sandbox stops agents. What we
//! could not read is said as that, never as missing or as fine.

mod guide;
mod guide_story;
mod page;
#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

pub use self::guide_story::GuideStory;
pub use self::page::{LastRun, RanPart, RepoPage, RepoRequest, RepoRuns, RunsNow};

use self::guide::{Says, says};
use super::work::TestsEnd;
use super::{Sha, in_quotes};
use crate::clean::{clean_start, cut_after};

/// Letters of a reason that somebody else has written.
const LONGEST_REASON: usize = 300;
const FOR_GEMINI: &str = "GEMINI.md";
/// Names or reasons in one sentence.
const MOST_NAMES: usize = 3;
/// Whoever has only this lock file installs its packages with [`NPM_CI`].
const NPM_LOCK: &str = "package-lock.json";
const NPM_CI: RepoWay = RepoWay::Setting(Cow::Borrowed("setup = \"npm ci\""));
const NO_TEST: &str = "Name a command for the tests first.";
const NO_SANDBOX: &str = "Get the sandbox to work first. The tests can only run in it.";
const NPM_TEST: RepoWay = RepoWay::Setting(Cow::Borrowed("test = \"npm test\""));

/// What is known about a repo. An `Err` says in a sentence why something isn't known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoFacts {
    /// `Err` if there is no sandbox. The reason can be the words of another program.
    pub sandbox: Result<(), String>,
    /// Of the main branch.
    pub guides: Result<RepoGuides, String>,
    /// `Err` also if the folder of the repo is missing, since no settings count then.
    pub commands: Result<RepoCommands, String>,
    /// The names of those in the root of the main branch.
    pub lock_files: Result<Vec<String>, String>,
    pub rules: Result<BranchRules, String>,
    /// The last run of the tests on the main branch. `None` if there was none.
    pub main_run: Result<Option<MainRun>, UnsureRun>,
}

/// Why the last run doesn't say how the main branch is, in a sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnsureRun {
    /// It can't be read any more.
    Lost(String),
    /// The main branch can have changed since. Another run doesn't tell that either.
    MaybeOld(String),
}

/// Which commands the settings name for a repo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RepoCommands {
    pub has_setup: bool,
    pub has_test: bool,
}

/// The files that tell an agent how to work in a repo.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct RepoGuides {
    /// The text of `AGENTS.md` and `CLAUDE.md`.
    pub texts: Vec<String>,
    /// That of `GEMINI.md`, which not every agent reads.
    pub for_gemini: Option<String>,
    /// Those that are there but can't be read.
    pub left_out: Vec<UnreadGuide>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadGuide {
    /// Such as `AGENTS.md`.
    pub name: String,
    /// It stands behind "since", without a full stop.
    pub why: String,
}

/// What GitHub asks for before something gets into the main branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchRules {
    pub branch: String,
    /// The names of the checks that have to pass.
    pub required: Vec<String>,
    pub others: OtherChecks,
    /// Whether a rule keeps people from pushing to it directly. `None` if GitHub doesn't say.
    pub stops_pushes: Option<bool>,
    /// The same for a push that overwrites its commits.
    pub stops_overwriting: Option<bool>,
}

/// Whether GitHub waits for something else to run, such as a workflow of another repo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OtherChecks {
    No,
    Yes,
    /// It may, since we don't know this kind of rule.
    Unknown(String),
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoPoint {
    pub what: RepoNeed,
    pub state: RepoPointState,
    /// Why it matters.
    pub why: Cow<'static, str>,
    /// What to do next, in one step. `None` if nothing is to do.
    pub help: Option<String>,
    pub way: Option<RepoWay>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepoNeed {
    Sandbox,
    Guide,
    Setup,
    Tests,
    MainRun,
    RequiredChecks,
    Protection,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepoPointState {
    Fine,
    Gap,
    /// Not there, but this repo may not need it.
    Hint,
    /// Nobody knows, with the reason.
    NotRead(String),
    /// Nobody has tried it yet, or the last try came to no end.
    NotRun,
    /// It was tried, but something has changed since that can change the result.
    Old,
}

/// What the UI can offer for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepoWay {
    /// An example of a line for the settings of the repo.
    Setting(Cow<'static, str>),
    /// A file that is missing in the repo, or is there and says nothing. Never overwrite one
    /// unseen.
    NewFile(Cow<'static, str>),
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

/// Everything else is only a hint. Without a word about the sandbox, nobody knows of one.
pub fn stops_agents(points: &[RepoPoint]) -> bool {
    let has_sandbox =
        |point: &RepoPoint| point.what == RepoNeed::Sandbox && point.state == RepoPointState::Fine;
    !points.iter().any(has_sandbox)
}

/// How it stands, what to do about it, and what the UI can offer.
type Finding = (RepoPointState, Option<String>, Option<RepoWay>);

const FINE: Finding = (RepoPointState::Fine, None, None);

fn point(what: RepoNeed, why: &'static str, finding: Finding) -> RepoPoint {
    let (state, help, way) = finding;
    RepoPoint {
        what,
        state,
        why: why.into(),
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
    (RepoPointState::NotRead(reason(why)), None, None)
}

fn not_run(help: &str, way: Option<RepoWay>) -> Finding {
    (RepoPointState::NotRun, Some(help.into()), way)
}

/// Words from somewhere else as a sentence of their own, short and harmless.
fn reason(words: &str) -> String {
    let words = clean_start(words, LONGEST_REASON + 1);
    let words = cut_after(words.trim(), LONGEST_REASON);
    if words.is_empty() {
        "Nobody knows why.".into()
    } else if words.ends_with(['.', '!', '?', '…']) {
        words
    } else {
        format!("{words}.")
    }
}

/// The first of them, and how many more there are.
fn few(all: &[String], show: impl Fn(&str) -> String, between: &str) -> String {
    let mut shown: Vec<_> = all.iter().take(MOST_NAMES).map(|one| show(one)).collect();
    let more = all.len().saturating_sub(MOST_NAMES);
    if more > 0 {
        shown.push(format!("{more} more"));
    }
    shown.join(between)
}

fn sandbox(facts: &RepoFacts) -> RepoPoint {
    let why = "It keeps an agent and the code of the repo away from your files and logins. \
        Without it, no agent starts.";
    let finding = match &facts.sandbox {
        Ok(()) => FINE,
        Err(words) => gap(
            format!(
                "On Linux, install or update the package bubblewrap. The sandbox doesn't work \
                    here for this reason: {}",
                reason(words)
            ),
            None,
        ),
    };
    point(RepoNeed::Sandbox, why, finding)
}

fn guide(facts: &RepoFacts) -> RepoPoint {
    let why = "Agents read `AGENTS.md` or `CLAUDE.md` first. Without one, each of them has to guess \
        how to build and test, and what your team expects.";
    let finding = match &facts.guides {
        Err(why) => not_read(why),
        Ok(guides) => guide_in(guides),
    };
    point(RepoNeed::Guide, why, finding)
}

fn guide_in(guides: &RepoGuides) -> Finding {
    // Then all that it says can be that the rules are there.
    let names_unread = |text: &String| {
        let mut unread = guides.left_out.iter();
        unread.any(|unread| text.contains(&unread.name))
    };
    let mut other = None;
    for text in &guides.texts {
        match says(text) {
            Says::Something if names_unread(text) => {}
            Says::Something => return FINE,
            Says::LookAt(file) => other = other.or(Some(file)),
            Says::Nothing => {}
        }
    }
    let for_gemini = guides.for_gemini.as_deref().map_or(Says::Nothing, says);
    if other.as_deref() == Some(FOR_GEMINI) {
        match &for_gemini {
            Says::Something => return FINE,
            Says::LookAt(file) => other = Some(file.clone()),
            Says::Nothing => {}
        }
    }
    if !guides.left_out.is_empty() {
        let sentence = |file: &UnreadGuide| format!("{}, since {}", file.name, file.why);
        let all: Vec<String> = guides.left_out.iter().map(sentence).collect();
        let without_end = |words: &str| reason(words).trim_end_matches('.').to_owned();
        let files = few(&all, without_end, "; ");
        return (
            RepoPointState::NotRead(format!("cruisectl could not read {files}.")),
            None,
            None,
        );
    }
    if let Some(file) = other {
        let why = format!(
            "The guide names {} and hardly more. cruisectl can't tell whether that says how to \
                work here, so look yourself.",
            in_quotes(&file)
        );
        return (RepoPointState::NotRead(why), None, None);
    }
    if for_gemini != Says::Nothing {
        return hint(
            "This repo has only a `GEMINI.md`, and not every agent reads that. Write an `AGENTS.md` \
                that says the same.",
            Some(RepoWay::NewFile("AGENTS.md".into())),
        );
    }
    gap(
        "Write a short `AGENTS.md`: how to build, test and format, and what nobody may touch.",
        Some(RepoWay::NewFile("AGENTS.md".into())),
    )
}

/// Whether this repo surely installs its packages with npm, and nothing else.
fn is_for_npm(facts: &RepoFacts) -> bool {
    let files = facts.lock_files.as_deref();
    files.is_ok_and(|files| files == [NPM_LOCK])
}

fn setup(facts: &RepoFacts) -> RepoPoint {
    let why = "The tests run in a clean copy, in which nothing is installed. A setup installs it \
        there, and in the folder of an agent before it starts.";
    let finding = match &facts.commands {
        Err(why) => not_read(why),
        Ok(commands) if commands.has_setup => FINE,
        Ok(_) => missing_setup(facts),
    };
    point(RepoNeed::Setup, why, finding)
}

fn missing_setup(facts: &RepoFacts) -> Finding {
    let (example, way) = if is_for_npm(facts) {
        (", as in `setup = \"npm ci\"`", Some(NPM_CI))
    } else {
        ("", None)
    };
    let name_it =
        format!("name the command that installs them as `setup` in your settings{example}.");
    let has_passed = match &facts.main_run {
        Ok(Some(run)) => {
            let is_passed = |part: MainRunPart| part.how == TestsEnd::Passed;
            !run.is_old && run.setup.is_none() && run.tests.is_some_and(is_passed)
        }
        Ok(None) | Err(_) => false,
    };
    if has_passed {
        let help = format!(
            "The tests pass without one. If agents miss packages in their folder, {name_it}"
        );
        return hint(help, way);
    }
    match &facts.lock_files {
        Err(why) => not_read(why),
        Ok(files) if files.is_empty() => hint(
            format!(
                "cruisectl found no lock file in the top folder, so this repo may not need one. If \
                    it has packages to install, {name_it}"
            ),
            way,
        ),
        Ok(files) => {
            let has = format!(
                "This repo has packages to install, see {}.",
                few(files, in_quotes, ", ")
            );
            if facts.main_run.is_err() {
                // The tests can have passed without one.
                let help = format!("{has} If its tests don't do that themselves, {name_it}");
                return hint(help, way);
            }
            let help =
                format!("{has} In your settings, name the command for that as `setup`{example}.");
            gap(help, way)
        }
    }
}

fn tests(facts: &RepoFacts) -> RepoPoint {
    let why = "They tell an agent whether its change works. Without a command, nobody tests what \
        it built before the pull request.";
    let finding = match &facts.commands {
        Err(why) => not_read(why),
        Ok(commands) if commands.has_test => FINE,
        Ok(_) if is_for_npm(facts) => gap(
            "Name the command that runs all tests as `test` in your settings, as in \
                `test = \"npm test\"`.",
            Some(NPM_TEST),
        ),
        Ok(_) => gap(
            "Name the command that runs all tests as `test` in your settings.",
            None,
        ),
    };
    point(RepoNeed::Tests, why, finding)
}

fn main_run(facts: &RepoFacts) -> RepoPoint {
    let why = "If the tests don't pass in the sandbox before an agent has changed anything, it \
        looks for a mistake that isn't its own.";
    let finding = match (&facts.commands, &facts.main_run) {
        (Ok(commands), run) if !commands.has_test => {
            let has_run = !matches!(run, Ok(None) | Err(UnsureRun::Lost(_)));
            let state = if has_run {
                RepoPointState::Old
            } else {
                RepoPointState::NotRun
            };
            (state, Some(NO_TEST.into()), None)
        }
        (Err(why), _) => not_read(why),
        (Ok(_), Err(UnsureRun::Lost(why))) => {
            let state = RepoPointState::NotRead(reason(why));
            another_run(state, "Run the tests again.", facts.sandbox.is_ok())
        }
        (Ok(_), Err(UnsureRun::MaybeOld(why))) => {
            let help = "Look again once GitHub answers.";
            (
                RepoPointState::NotRead(reason(why)),
                Some(help.into()),
                None,
            )
        }
        (Ok(_), Ok(None)) if facts.sandbox.is_err() => not_run(NO_SANDBOX, None),
        (Ok(_), Ok(None)) => not_run(
            "Run the tests once on the main branch.",
            Some(RepoWay::RunTests),
        ),
        (Ok(_), Ok(Some(run))) => after_run(run, facts.sandbox.is_ok()),
    };
    point(RepoNeed::MainRun, why, finding)
}

fn after_run(run: &MainRun, can_run: bool) -> Finding {
    let (state, help) = if run.is_old {
        let help = "The main branch or your settings have changed since the last run. Run the tests \
            again.";
        (RepoPointState::Old, help.to_string())
    } else {
        match what_failed(run) {
            None => return FINE,
            Some(failed) => failed,
        }
    };
    another_run(state, &help, can_run)
}

fn another_run(state: RepoPointState, help: &str, can_run: bool) -> Finding {
    if can_run {
        return (state, Some(help.into()), Some(RepoWay::RunTests));
    }
    let help = format!("{NO_SANDBOX} {help}");
    (state, Some(help), None)
}

/// What to do about it, or nothing if all passed.
fn what_failed(run: &MainRun) -> Option<(RepoPointState, String)> {
    let how = |part: Option<MainRunPart>| part.map(|part| part.how);
    let mut state = RepoPointState::Gap;
    let help = match (how(run.setup), how(run.tests)) {
        (None | Some(TestsEnd::Passed), Some(TestsEnd::Passed)) => return None,
        (None | Some(TestsEnd::Passed), Some(TestsEnd::Code(_))) => {
            "The tests fail on the main branch. Look at what they wrote. If a program is missing, \
                add its folder to `tools` in your settings. If a server is, add it to \
                `package_servers`."
        }
        (None | Some(TestsEnd::Passed), Some(TestsEnd::Signal)) => {
            // Nobody knows whether they pass.
            state = RepoPointState::NotRun;
            "The tests were ended from outside, for example because the memory ran out. Run them \
                again."
        }
        (None | Some(TestsEnd::Passed), Some(TestsEnd::TimeUp)) => {
            "The tests took too long. Give them more `minutes` under `[loop]` in your settings, or \
                name a faster command."
        }
        (None | Some(TestsEnd::Passed), Some(TestsEnd::OutOfMemory(full))) => {
            // Nobody knows whether they pass.
            let advice = full.advice("They");
            let help = format!("The memory ran out while the tests ran. {advice}.");
            return Some((RepoPointState::NotRun, help));
        }
        (None | Some(TestsEnd::Passed), None | Some(TestsEnd::NotRun)) => {
            "The tests didn't start. Check the command `test` in your settings."
        }
        (Some(TestsEnd::Code(_)), _) => {
            "The setup fails on the main branch, so the tests didn't run. Look at what it wrote. If \
                a program is missing, add its folder to `tools` in your settings. If a server is, \
                add it to `package_servers`."
        }
        (Some(TestsEnd::Signal), _) => {
            state = RepoPointState::NotRun;
            "The setup was ended from outside, for example because the memory ran out, so the \
                tests didn't run. Run them again."
        }
        (Some(TestsEnd::TimeUp), _) => {
            "The setup took too long, so the tests didn't run. Give it more time with \
                `setup_minutes` in your settings."
        }
        (Some(TestsEnd::OutOfMemory(full)), _) => {
            let advice = full.advice("It");
            let help =
                format!("The memory ran out during the setup, so the tests didn't run. {advice}.");
            return Some((RepoPointState::NotRun, help));
        }
        (Some(TestsEnd::NotRun), _) => {
            "The setup didn't start. Check the command `setup` in your settings."
        }
    };
    Some((state, help.to_string()))
}

fn required_checks(facts: &RepoFacts) -> RepoPoint {
    let why = "GitHub then refuses to merge a pull request before its checks have passed.";
    let finding = match &facts.rules {
        Err(why) => not_read(why),
        Ok(rules) => required_in(rules),
    };
    point(RepoNeed::RequiredChecks, why, finding)
}

fn required_in(rules: &BranchRules) -> Finding {
    let branch = in_quotes(&rules.branch);
    let page = Some(RepoWay::RulesPage);
    match &rules.others {
        _ if !rules.required.is_empty() => FINE,
        OtherChecks::Yes => FINE,
        OtherChecks::No => gap(
            format!("On GitHub, add a rule for {branch} that requires your checks to pass."),
            page,
        ),
        OtherChecks::Unknown(kind) => {
            let why = format!(
                "GitHub has a rule for {branch} that cruisectl doesn't know, {}. It may wait for \
                    checks or not, so look there yourself.",
                in_quotes(kind)
            );
            (RepoPointState::NotRead(why), None, page)
        }
    }
}

fn protection(facts: &RepoFacts) -> RepoPoint {
    let why = "Without rules, anybody with write access can push to the main branch or overwrite \
        it, without a pull request.";
    let finding = match &facts.rules {
        Err(why) => not_read(why),
        Ok(rules) => protection_in(rules),
    };
    point(RepoNeed::Protection, why, finding)
}

fn protection_in(rules: &BranchRules) -> Finding {
    let branch = in_quotes(&rules.branch);
    let page = Some(RepoWay::RulesPage);
    match (rules.stops_pushes, rules.stops_overwriting) {
        (Some(true), Some(true)) => FINE,
        (Some(false), Some(false)) => gap(
            format!(
                "On GitHub, add a rule for {branch} that requires a pull request and blocks force \
                    pushes."
            ),
            page,
        ),
        (Some(false), _) => hint(
            format!(
                "People can still push to {branch} directly. On GitHub, add a rule that requires a \
                    pull request."
            ),
            page,
        ),
        (_, Some(false)) => hint(
            format!(
                "People can still overwrite {branch}. On GitHub, add a rule that blocks force \
                    pushes."
            ),
            page,
        ),
        (pushes, overwriting) => {
            let what = match (pushes, overwriting) {
                (None, None) => "push to it directly or overwrite it",
                (None, _) => "push to it directly",
                _ => "overwrite it",
            };
            let why = format!(
                "GitHub has rules for {branch}, but doesn't say whether people can still {what}. \
                    Look there yourself."
            );
            (RepoPointState::NotRead(why), None, page)
        }
    }
}

/// It is a text of the repo.
impl fmt::Debug for RepoGuides {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RepoGuides")
            .field("texts", &self.texts.len())
            .field("for_gemini", &self.for_gemini.is_some())
            .field("left_out", &self.left_out)
            .finish()
    }
}
