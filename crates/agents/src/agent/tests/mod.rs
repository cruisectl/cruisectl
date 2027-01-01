//! Steps of made-up agents that really run in the sandbox. A shell script plays
//! the program, so nothing here talks to a provider.

mod agents;
mod antigravity;
mod app;
mod codex;
mod company;
mod copilot;
mod home;
#[cfg(not(target_os = "macos"))]
mod leftover;
#[cfg(not(target_os = "macos"))]
mod limits;
mod live;
mod login;
#[cfg(not(target_os = "macos"))]
mod look;
mod open_code;
#[cfg(not(target_os = "macos"))]
mod planted;
#[cfg(not(target_os = "macos"))]
mod renewal;
#[cfg(not(target_os = "macos"))]
mod results;
#[cfg(not(target_os = "macos"))]
mod run;
#[cfg(target_os = "macos")]
mod seatbelt;
mod submodules;
#[cfg(not(target_os = "macos"))]
mod test_run;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[cfg(target_os = "macos")]
use self::seatbelt::results;
use super::made_up::{ACCOUNT, NOBODY, People, a_login, a_token, noted};
use super::samples::{CONVERSATION, job};
use super::*;
use crate::domain::work::{StepEnd, WorkId};
use crate::git::{AgentGit, LeftBehind};
/// For what is only so on Linux.
use crate::pty::fake::has_sandbox as has_bubblewrap;
use crate::pty::fake::{Fake, script, write};
use crate::pty::network_made_up::{MadeUp, PUBLIC, echo};
use crate::pty::{Network, start_piped_with};

const WORK: WorkId = WorkId(Uuid::from_u128(1));
const OTHER: WorkId = WorkId(Uuid::from_u128(2));
/// What Claude Code wrote in a run that worked.
const GOOD: &str = include_str!("../claude/tests/lines/build.jsonl");

/// Perl is there wherever Git is, and macOS has no `setsid`.
const DETACHED: &str = "perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' sleep 1000";

/// Whether the steps can run. On macOS, `seatbelt` says it.
fn has_sandbox() -> bool {
    has_bubblewrap()
}

/// A repo, a runner with a login of its own, and a program to play the agent.
struct Stage {
    fake: Fake,
    data: PathBuf,
    runner: Runner,
    people: Arc<People>,
    /// What the settings of the repo name.
    network: Network,
    tools: Vec<PathBuf>,
    variables: Vec<(String, String)>,
    is_copy: bool,
}

impl Stage {
    fn new() -> Self {
        let fake = Fake::new();
        let data = fake.home.join("data of ours");
        fs::create_dir(&data).expect("create");
        let mut env = fake.env();
        env[1].1 = format!("{}:/usr/bin:/bin", fake.root.join("bin").display());
        let people = Arc::<People>::default();
        let mut runner = Runner::new(&data, env);
        // Not the one of this computer.
        (runner.company, runner.profiles) = (fake.root.join("company"), None);
        runner.ollama = NOBODY;
        runner.ollama_wait = Duration::ZERO;
        runner.registry = Arc::clone(&people) as _;
        let stage = Self {
            runner,
            fake,
            data,
            people,
            network: Network::default(),
            tools: Vec::new(),
            variables: Vec::new(),
            is_copy: false,
        };
        write(&stage.login(), &a_login("the first login"));
        write(&stage.data.join("agent-homes/claude/account.json"), ACCOUNT);
        stage
    }

    /// Does this, and then says that everything went well.
    fn playing(body: &str) -> Self {
        let stage = Self::new();
        stage.play(body);
        stage
    }

    fn play(&self, body: &str) {
        self.play_only(&format!("cat >/dev/null\n{body}\n{}", good()));
    }

    fn play_only(&self, body: &str) {
        script(
            &self.fake.root.join("bin/claude"),
            &format!("#!/bin/sh\n{body}\n"),
        );
    }

    fn counts(&self) -> String {
        fs::read_to_string(self.login()).expect("a login")
    }

    /// How many copies there are.
    fn copies(&self) -> usize {
        let steps = self.data.join("agent-homes/claude/steps");
        steps.read_dir().expect("a folder").count()
    }

    /// Whether a result of this work may not be shown.
    fn holds(&self, work: WorkId, text: &str) -> bool {
        let logins = self.runner.logins_of(&work).expect("can be read");
        logins.are_in(text.as_bytes())
    }

    fn login_folder(&self) -> PathBuf {
        self.data.join("agent-homes/claude/login")
    }

    fn login(&self) -> PathBuf {
        self.login_folder().join(".credentials.json")
    }

    fn place(&self) -> AgentPlace {
        let git = AgentGit {
            folder: self.fake.folder.clone(),
            git: self.fake.git.clone(),
            reads: vec![self.fake.objects()],
            submodules: Vec::new(),
            left_behind: LeftBehind::default(),
        };
        let place = AgentPlace::new(&git, self.fake.temp.clone());
        AgentPlace {
            network: self.network.clone(),
            tools: self.tools.clone(),
            variables: self.variables.clone(),
            is_copy: self.is_copy,
            ..place
        }
    }

    /// Every listed host is then the same made-up server.
    async fn with_internet(&mut self) -> Arc<MadeUp> {
        let internet = MadeUp::new(&[&[PUBLIC]], echo().await);
        let outside = Arc::clone(&internet);
        self.runner.start = Arc::new(move |launch, input| {
            let bwrap = Some(Path::new("/usr/bin/bwrap"));
            start_piped_with(launch, input, bwrap, Arc::clone(&outside) as _)
        });
        internet
    }

    async fn run(&self, job: StepJob) -> AgentEnd {
        self.run_for(WORK, job).await
    }

    async fn run_for(&self, work: WorkId, job: StepJob) -> AgentEnd {
        let stop = CancellationToken::new();
        self.runner
            .run(&work, &self.place(), job, stop, &|_, _| {})
            .await
    }

    /// What the agent wrote into this file in its temporary folder.
    fn note(&self, name: &str) -> String {
        let file = fs::read_to_string(self.fake.temp.join(name));
        file.expect("a note of the agent")
    }

    /// How much still runs of the agents of this stage.
    #[cfg(target_os = "macos")]
    fn running(&self) -> usize {
        let folder = self.fake.folder.canonicalize().expect("a path");
        let left = crate::family::programs_in(&folder);
        left.expect("should be listed").len()
    }

    #[cfg(not(target_os = "macos"))]
    fn running(&self) -> usize {
        let folder = format!("TMPDIR={}", self.fake.temp.display());
        crate::pty::fake::with_variable(&folder).len()
    }
}

/// Puts this login in the place of the one that the step has, as Claude Code does it.
fn renew(login: &str) -> String {
    format!(
        "printf '%s' '{login}' >\"$CLAUDE_CONFIG_DIR/new\"
         mv \"$CLAUDE_CONFIG_DIR/new\" \"$CLAUDE_CONFIG_DIR/.credentials.json\""
    )
}

/// What a step says about its login. `None` if there is nothing to say.
fn said(end: &AgentEnd) -> Option<&str> {
    end.about_login.as_deref()
}

/// One of which only the first token was renewed.
fn half_renewed(name: &str) -> String {
    let (old, new) = (a_token("the first login"), a_token(name));
    a_login("the first login").replace(&old, &new)
}

/// Prints the lines of a run that worked.
fn good() -> String {
    format!("cat <<'LINES'\n{GOOD}\nLINES")
}

fn in_conversation(id: u128) -> StepJob {
    let mut job = job();
    job.conversation.id = Uuid::from_u128(id);
    job
}

fn with_limits(time: Duration, quiet: Duration) -> StepJob {
    let mut job = job();
    job.limits.time = time;
    job.limits.quiet = quiet;
    job
}

fn is_done(end: &AgentEnd) -> bool {
    matches!(end.end, StepEnd::Done(_))
}

/// Why the step failed, and whether to try again.
fn failure(end: &AgentEnd) -> (&str, bool) {
    match &end.end {
        StepEnd::Failed { why, again } => (why, *again),
        other => panic!("should have failed: {other:?}"),
    }
}
