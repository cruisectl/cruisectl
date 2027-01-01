//! What a repo lacks before agents work in it: collects the facts, and runs its tests once on
//! the main branch if the user wants that. A run goes on without a window, and ends with the
//! engine.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use serde_json::json;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use super::Host;
use super::folders::{MainRan, MainTests, NO_COMMAND};
use super::requests::{is_missing, name_of, repos_of};
use crate::clean::clean;
use crate::clock::{Clock, Moment, since_start};
use crate::config::{Config, RepoConfig};
use crate::domain::repo_check::{
    BranchRules, LastRun, MainRun, RanPart, RepoCommands, RepoFacts, RepoGuides, RepoPage,
    RepoRequest, RepoRuns, RunsNow, UnsureRun, check,
};
use crate::domain::{RepoHead, Sha};
use crate::engine::Engine;
use crate::engine::create::on_disk;
use crate::engine::text::LOGIN_CHANGED;
use crate::engine::works::{Cut, TestRun, seen_now};
use crate::protocol::ActionOutcome;
use crate::store::SavedMainRun;

/// A page asks again and again, and each look at GitHub costs several questions.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// The same for an answer that lacks something. Often that never comes, such as rules that this
/// login may not see, but it can also be there soon.
const FRESH_WITH_GAPS: Duration = Duration::from_secs(60);

const NOT_HERE: &str = "Repos can't be checked here.";
const NOT_IN_DEMO: &str = "In the demo, no tests run.";
const MADE_UP: &str = "The repos of the demo are made up, so GitHub isn't asked.";
const NO_COMMITS: &str = "This repo has no commits on GitHub yet.";
const CLOSING: &str = "cruisectl is about to stop, so nothing ran.";

pub(super) struct RepoChecks {
    tests: Arc<dyn MainTests>,
    clock: Clock,
    now: Mutex<Now>,
    tasks: TaskTracker,
}

#[derive(Default)]
struct Now {
    running: Option<Running>,
    /// Why the last try of a repo has no result, by its name in lowercase.
    problems: HashMap<String, String>,
    /// What GitHub said last about a repo, by the same name.
    told: HashMap<String, Told>,
    /// How often something has made the answers of GitHub too old: a run that ended, or a user
    /// who wants to look again. It counts for those that are on their way too.
    outdated: u64,
}

struct Running {
    repo: String,
    since: Timestamp,
    stop: CancellationToken,
}

/// Each part by itself: one that never comes doesn't make the other one be asked for again.
struct Told {
    /// Another login may not see it.
    login: u64,
    root: Option<Said<RootOnGitHub>>,
    /// With the branch that they are for.
    rules: Option<(String, Said<BranchRules>)>,
}

/// An `Err` says in whole sentences why it isn't known.
#[derive(Clone)]
struct Said<T> {
    /// Before the question.
    at: Moment,
    answer: Result<T, String>,
    is_whole: bool,
}

impl<T: Clone> Said<T> {
    /// The answer, as long as it counts.
    fn now(&self, now: Moment) -> Option<Result<T, String>> {
        let time = if self.is_whole {
            FRESH
        } else {
            FRESH_WITH_GAPS
        };
        (now.since(self.at) < time).then(|| self.answer.clone())
    }
}

/// The top folder of the main branch.
#[derive(Clone)]
struct RootOnGitHub {
    guides: RepoGuides,
    lock_files: Vec<String>,
    /// `None` without any commit.
    head: Option<RepoHead>,
}

/// Lets the next run begin, however this one ended.
struct Ends<'a> {
    checks: &'a RepoChecks,
}

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        self.checks.lock().running = None;
    }
}

/// An `Err` says in whole sentences why something isn't known.
struct OnGitHub {
    guides: Result<RepoGuides, String>,
    lock_files: Result<Vec<String>, String>,
    head: Result<RepoHead, String>,
    rules: Result<BranchRules, String>,
}

impl OnGitHub {
    fn unknown(why: &str) -> Self {
        Self {
            guides: Err(why.into()),
            lock_files: Err(why.into()),
            head: Err(why.into()),
            rules: Err(why.into()),
        }
    }
}

impl RepoChecks {
    pub fn new(tests: Arc<dyn MainTests>) -> Self {
        Self {
            tests,
            clock: Box::new(since_start),
            now: Mutex::default(),
            tasks: TaskTracker::new(),
        }
    }

    #[cfg(test)]
    fn with_clock(self, clock: Clock) -> Self {
        Self { clock, ..self }
    }

    fn lock(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The runs hear from the host that they have to end.
    pub async fn close(&self) {
        {
            // So that none begins that nobody waits for.
            let _now = self.lock();
            self.tasks.close();
        }
        self.tasks.wait().await;
    }

    /// `None` if nothing runs, or only for another repo.
    fn stop(&self, repo: &str) -> Option<()> {
        let now = self.lock();
        let running = now.running.as_ref()?;
        running.repo.eq_ignore_ascii_case(repo).then(|| {
            running.stop.cancel();
        })
    }

    /// What GitHub has said to this login and still counts.
    fn told<T>(
        &self,
        repo: &str,
        login: u64,
        part: impl Fn(&Told, Moment) -> Option<T>,
    ) -> Option<T> {
        let time = Moment::now(&self.clock);
        let now = self.lock();
        let told = now.told.get(&repo.to_ascii_lowercase())?;
        part(told, time).filter(|_| told.login == login)
    }

    /// `outdated` is from before the question.
    fn keep(&self, repo: &str, outdated: u64, login: u64, part: impl FnOnce(&mut Told)) {
        let mut now = self.lock();
        if now.outdated != outdated {
            return;
        }
        let none = || Told {
            login,
            root: None,
            rules: None,
        };
        let told = now.told.entry(repo.to_ascii_lowercase());
        let told = told.or_insert_with(none);
        if told.login != login {
            *told = none();
        }
        part(told);
    }

    /// Whatever GitHub is asked for next has to be new.
    fn forget(&self, repo: &str) {
        let mut now = self.lock();
        now.told.remove(&repo.to_ascii_lowercase());
        now.outdated += 1;
    }
}

impl Engine {
    /// Everything that the user can know about this repo now. What one source doesn't tell
    /// stands there as unknown, and the rest stays.
    pub(in crate::engine) async fn repo_page(&self, repo: &str) -> Result<RepoPage, String> {
        let host = self.host().ok_or(NOT_HERE)?;
        let checks = host.checks.as_ref().ok_or(NOT_HERE)?;
        let settings = host.settings.read(false).await;
        let (name, of) = match &settings {
            Ok((config, _)) => {
                let of = repo_of(config, repo)?;
                (name_of(config, repo).to_owned(), of)
            }
            Err(why) => (repo.to_owned(), Err(why.clone())),
        };
        // First, since a run saves its result before it ends. Otherwise one that ends during this
        // look would be neither here nor there.
        let (running, problem) = {
            let now = checks.lock();
            let running = now.running.as_ref().map(|running| RunsNow {
                repo: clean(&running.repo),
                since: running.since,
            });
            let problem = now.problems.get(&name.to_ascii_lowercase()).cloned();
            (running, problem)
        };
        let (sandbox, on_github, last) = tokio::join!(
            checks.tests.sandbox(),
            self.on_github(checks, &name),
            self.last_run(&name),
        );
        let host = settings
            .as_ref()
            .ok()
            .map(|(config, _)| &config.github.host);
        let address = host.map(|host| format!("https://{host}/{name}"));
        let with = settings.as_ref().ok().zip(of.as_ref().ok());
        let with = with.map(|((config, _), of)| settings_of_run(config, of));
        let main_run = main_run(&last, with.as_deref(), &on_github.head);
        let facts = RepoFacts {
            sandbox,
            guides: on_github.guides,
            commands: of.map(|of| RepoCommands {
                has_setup: of.prepare.setup.is_some(),
                has_test: of.test.is_some(),
            }),
            lock_files: on_github.lock_files,
            rules: on_github.rules,
            main_run,
        };
        let (last, unread) = match last {
            Ok(last) => (last.map(|last| Box::new(last.run)), None),
            Err(why) => (None, Some(why)),
        };
        Ok(RepoPage {
            address,
            points: check(&facts),
            repo: clean(&name),
            runs: RepoRuns {
                now: running,
                last,
                problem: problem.or(unread),
            },
        })
    }

    /// The demo has no settings and no sandbox.
    pub(in crate::engine) fn has_made_up_repos(&self) -> bool {
        self.host().is_none() && self.lock().demo
    }

    /// Those whose folder is missing right now come at the end. Several folders can belong
    /// to one repo.
    pub(in crate::engine) async fn names_of_repos(&self) -> Result<Vec<String>, String> {
        let host = self.host().ok_or(NOT_HERE)?;
        let (config, _) = host.settings.read(false).await?;
        let there = config.repos.iter().filter_map(|repo| repo.github.as_ref());
        let missing = config.missing_repos.iter().map(|repo| &repo.github);
        let mut names: Vec<String> = Vec::new();
        for name in there.chain(missing) {
            if !names.iter().any(|known| known.eq_ignore_ascii_case(name)) {
                names.push(name.clone());
            }
        }
        Ok(names)
    }

    pub(in crate::engine) async fn ask_of_repo(&self, request: RepoRequest) -> ActionOutcome {
        let done = match request {
            RepoRequest::RunTests(_) | RepoRequest::StopTests(_) if self.has_made_up_repos() => {
                Err(NOT_IN_DEMO.into())
            }
            RepoRequest::RunTests(repo) => self.run_main_tests(&repo).await,
            RepoRequest::StopTests(repo) => self.stop_main_tests(&repo),
            RepoRequest::LookAgain(repo) => self.look_at_repo_again(&repo),
        };
        done.map_or_else(ActionOutcome::Failed, ActionOutcome::Done)
    }

    fn look_at_repo_again(&self, repo: &str) -> Result<String, String> {
        if self.has_made_up_repos() {
            return Ok(MADE_UP.into());
        }
        let host = self.host().ok_or(NOT_HERE)?;
        host.checks.as_ref().ok_or(NOT_HERE)?.forget(repo);
        Ok(format!(
            "cruisectl asks GitHub again about {}.",
            clean(repo)
        ))
    }

    fn stop_main_tests(&self, repo: &str) -> Result<String, String> {
        let host = self.host().ok_or(NOT_HERE)?;
        let checks = host.checks.as_ref().ok_or(NOT_HERE)?;
        let repo_name = clean(repo);
        match checks.stop(repo) {
            Some(()) => Ok(format!("The tests of {repo_name} are being stopped.")),
            None => Err(format!("No tests run for {repo_name}.")),
        }
    }

    /// Returns once they have begun.
    async fn run_main_tests(&self, repo: &str) -> Result<String, String> {
        let host = self.host().ok_or(NOT_HERE)?;
        let checks = host.checks.as_ref().ok_or(NOT_HERE)?;
        let (config, _) = host.settings.read(true).await?;
        let of = repo_of(&config, repo)??;
        if of.test.is_none() {
            return Err(format!("{NO_COMMAND}."));
        }
        // Before the way to the remote, which can take minutes.
        checks.tests.sandbox().await.map_err(|why| {
            let why = clean(&why);
            format!("The tests can only run in the sandbox, which doesn't work here: {why}")
        })?;
        let name = name_of(&config, repo).to_owned();
        let stop = host.ending.child_token();
        let counted = {
            let mut now = checks.lock();
            if let Some(running) = &now.running {
                return Err(format!(
                    "The tests of {} run right now, and only one repo can be tested at a time. \
                     Wait until they are done, or stop them first.",
                    clean(&running.repo)
                ));
            }
            if checks.tasks.is_closed() {
                return Err(CLOSING.into());
            }
            now.problems.remove(&name.to_ascii_lowercase());
            now.running = Some(Running {
                repo: name.clone(),
                since: Timestamp::now(),
                stop: stop.clone(),
            });
            checks.tasks.token()
        };
        let text = what_runs(&name, of, cfg!(target_os = "macos"));
        let (engine, login) = (self.clone(), *self.github_logins().borrow());
        let (of_task, at_work) = (host.clone(), self.begin_work());
        tokio::spawn(async move {
            // Whoever wants to restart the engine sees that something goes on.
            let (_counted, _at_work) = (counted, at_work);
            let Some(checks) = &of_task.checks else {
                return;
            };
            let _ends = Ends { checks };
            let ran = checks.tests.run_main(&name, stop).await;
            let kept = match ran {
                Ok(Cut::Done(ran)) => engine.keep_run(&name, login, ran).await,
                // Whatever is known from before is still so.
                Ok(Cut::Stopped) => Ok(()),
                Err(failure) => Err(format!("{}.", failure.why.trim_end_matches('.'))),
            };
            // The run can have found a commit that is newer than what GitHub said before it.
            checks.forget(&name);
            if let Err(why) = kept {
                let mut now = checks.lock();
                now.problems.insert(name.to_ascii_lowercase(), clean(&why));
            }
        });
        Ok(text)
    }

    /// The error is for the user.
    async fn keep_run(&self, repo: &str, login: u64, ran: MainRan) -> Result<(), String> {
        let at = Timestamp::now();
        let part = |(run, took): (TestRun, Duration)| RanPart {
            seconds: took.as_secs(),
            seen: seen_now(run, at),
        };
        let settings = settings_of_run(&ran.config, &ran.repo);
        let run = LastRun {
            commit: ran.commit,
            at,
            setup: ran.setup.map(part),
            tests: ran.tests.map(part),
        };
        let run = SavedMainRun::new(repo, settings, run);
        let (engine, store) = (self.clone(), self.lock().store.shared());
        let save = move || {
            let mut store = store.lock().unwrap_or_else(PoisonError::into_inner);
            // With the store locked: a logout counts the login first, and deletes after that.
            if *engine.github_logins().borrow() != login {
                return Err(format!("{LOGIN_CHANGED} Run the tests again."));
            }
            let saved = store.save_main_run(&run);
            saved.map_err(|error| format!("The tests ran, but the result isn't saved: {error}"))
        };
        on_disk(save).await?
    }

    async fn last_run(&self, repo: &str) -> Result<Option<SavedMainRun>, String> {
        let (store, repo) = (self.lock().store.shared(), repo.to_owned());
        let load = move || {
            let store = store.lock().unwrap_or_else(PoisonError::into_inner);
            store.load_main_run(&repo)
        };
        on_disk(load).await?.map_err(|error| error.to_string())
    }

    async fn on_github(&self, checks: &RepoChecks, repo: &str) -> OnGitHub {
        let login = *self.github_logins().borrow();
        let root = match self.root_on_github(checks, login, repo).await {
            Ok(root) => root,
            Err(why) => return OnGitHub::unknown(&why),
        };
        let Some(head) = root.head else {
            return OnGitHub::unknown(NO_COMMITS);
        };
        let rules = self.rules_on_github(checks, login, (repo, &head.branch));
        OnGitHub {
            rules: rules.await,
            guides: Ok(root.guides),
            lock_files: Ok(root.lock_files),
            head: Ok(head),
        }
    }

    async fn root_on_github(
        &self,
        checks: &RepoChecks,
        login: u64,
        repo: &str,
    ) -> Result<RootOnGitHub, String> {
        let known = |told: &Told, now| told.root.as_ref()?.now(now);
        if let Some(known) = checks.told(repo, login, known) {
            return known;
        }
        let (outdated, at) = (checks.lock().outdated, Moment::now(&checks.clock));
        let (github, name) = (self.ports().github.clone(), repo.to_owned());
        let root = async move { github.repo_root(&name).await };
        let root = self.ask_github_for_user(login, root).await;
        let answer = root.map(|root| RootOnGitHub {
            lock_files: root.lock_files(),
            guides: root.guides,
            head: root.head,
        });
        let is_whole = answer.as_ref().is_ok_and(|root| root.head.is_some());
        let said = Said {
            at,
            answer: answer.clone(),
            is_whole,
        };
        checks.keep(repo, outdated, login, |told| told.root = Some(said));
        answer
    }

    async fn rules_on_github(
        &self,
        checks: &RepoChecks,
        login: u64,
        (repo, branch): (&str, &str),
    ) -> Result<BranchRules, String> {
        let known = |told: &Told, now| {
            let of_branch = told.rules.as_ref().filter(|(of, _)| of == branch);
            of_branch?.1.now(now)
        };
        if let Some(known) = checks.told(repo, login, known) {
            return known;
        }
        let (outdated, at) = (checks.lock().outdated, Moment::now(&checks.clock));
        let (github, name, of) = (
            self.ports().github.clone(),
            repo.to_owned(),
            branch.to_owned(),
        );
        let rules = async move { github.branch_rules(&name, &of).await };
        let answer = self.ask_github_for_user(login, rules).await;
        let said = Said {
            at,
            answer: answer.clone(),
            is_whole: answer.is_ok(),
        };
        let rules = Some((branch.to_owned(), said));
        checks.keep(repo, outdated, login, |told| told.rules = rules);
        answer
    }
}

impl Host {
    #[must_use]
    pub(super) fn with_checks(self, checks: RepoChecks) -> Self {
        Self {
            checks: Some(checks),
            ..self
        }
    }
}

/// Outside is an error if the settings don't have the repo at all, inside if its folder is
/// missing right now.
fn repo_of<'a>(config: &'a Config, repo: &str) -> Result<Result<&'a RepoConfig, String>, String> {
    if let Some(of) = repos_of(config, repo).next() {
        return Ok(Ok(of));
    }
    let mut missing = config.missing_repos.iter();
    match missing.find(|missing| missing.github.eq_ignore_ascii_case(repo)) {
        Some(missing) => Ok(Err(format!("{}.", is_missing(missing)))),
        None => Err(format!("Your settings have no repo {}.", clean(repo))),
    }
}

/// Nobody is asked before a run, since all of it is in the user's own settings. So the answer
/// says what is done with them.
fn what_runs(name: &str, of: &RepoConfig, is_macos: bool) -> String {
    let what = match &of.prepare.setup {
        Some(_) => "setup and the tests",
        None => "tests",
    };
    let files: Vec<_> = of.prepare.files.iter().map(|file| clean(file)).collect();
    let with = match &files[..] {
        [] => String::new(),
        files => format!(", with your {}", files.join(", ")),
    };
    let name = clean(name);
    let opened = if of.network.open_localhost && is_macos {
        " Others in your network may reach servers that they start, and they reach all servers on \
         your Mac, because \"localhost_on_macos\" is on for this repo."
    } else {
        ""
    };
    format!(
        "The {what} of {name} run now in the sandbox, on a copy of its main branch{with}.{opened}"
    )
}

/// All that can change how a run ends. It stays on this computer.
fn settings_of_run(config: &Config, repo: &RepoConfig) -> String {
    let tools: Vec<&PathBuf> = repo.tools.iter().collect();
    let mut settings = json!({
        "setup": repo.prepare.setup,
        "setup_minutes": repo.prepare.minutes,
        "copy_files": repo.prepare.files,
        "test": repo.test,
        "minutes": config.of_loop.minutes,
        "tools": tools,
        "package_servers": repo.network.hosts,
        "local_port": repo.network.local_port,
    });
    // Runs that were saved without this line stay as new as they were.
    if repo.network.open_localhost {
        settings["localhost_on_macos"] = true.into();
    }
    settings.to_string()
}

/// A run that nobody can compare with now isn't one that says how the repo is.
fn main_run(
    last: &Result<Option<SavedMainRun>, String>,
    settings: Option<&str>,
    head: &Result<RepoHead, String>,
) -> Result<Option<MainRun>, UnsureRun> {
    let lost = |why: &String| UnsureRun::Lost(why.clone());
    let Some(last) = last.as_ref().map_err(lost)? else {
        return Ok(None);
    };
    let has_other_settings = settings.is_some_and(|now| now != last.settings);
    let newest: Result<&Sha, &String> = head.as_ref().map(|head| &head.commit);
    match newest {
        _ if has_other_settings => Ok(Some(last.run.in_short(true))),
        Ok(newest) => Ok(Some(last.run.in_short(*newest != last.run.commit))),
        Err(why) => Err(UnsureRun::MaybeOld(format!(
            "The tests have run, but nobody knows whether the main branch is still the same. {why}"
        ))),
    }
}

#[cfg(test)]
mod tests;
