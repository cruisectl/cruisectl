//! Renews the login of the agents, which ends after some hours.
//!
//! Claude Code does it itself, as the user would start it: outside of the sandbox, in the folder
//! with the login that counts, where no agent ever was. It renews a login that ends within a
//! few minutes when it is asked about it, and saves the new one.

use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process_group};
use tokio::task::spawn_blocking;

use super::copy::StepCopy;
use super::home::{ACCOUNT, Folders, HomeError, LOGIN, take_new_login};
use super::login::{access, ends_within};
use super::plain;
use crate::ai::{Environment, Program, version_question};
use crate::files;
use crate::pty::without_keychain;

/// Claude Code leaves a login alone that is good for five more minutes, so this has to be less.
pub(super) const SOON: Duration = Duration::from_secs(4 * 60);
/// It doesn't look at the login each time.
const TRIES: usize = 3;
/// It gives up by itself long before that. Whoever ends it earlier can lose the login: the
/// service may have renewed it already.
const PATIENCE: Duration = Duration::from_secs(60);
/// How long an agent that runs waits after a try that didn't help.
const NEXT_TRY: Duration = Duration::from_secs(30);

/// Renews the login, one at a time.
#[derive(Clone)]
pub(super) struct Renewer {
    env: Environment,
    pub patience: Duration,
    pub next_try: Duration,
    /// The last try that didn't help.
    failed: Arc<Mutex<Option<Instant>>>,
}

/// What came of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Renewed {
    /// It is good for a while.
    Good,
    /// It ends soon.
    NotYet,
    Over,
}

impl Renewer {
    pub fn new(env: &[(String, String)]) -> Self {
        let env = env.iter().cloned();
        Self {
            env: env
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
            patience: PATIENCE,
            next_try: NEXT_TRY,
            failed: Arc::default(),
        }
    }

    /// Before an agent starts. It is an error if its login has ended for good.
    pub async fn renew_before(&self, folders: &Folders) -> Result<(), HomeError> {
        match self.renew(folders).await? {
            Renewed::Good | Renewed::NotYet => Ok(()),
            Renewed::Over => Err(HomeError::Ended),
        }
    }

    /// While an agent runs with this copy. Says whether another login may count now.
    pub async fn renew_meanwhile(&self, copy: &StepCopy) -> bool {
        let failed = *self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        let is_too_early = failed.is_some_and(|at| at.elapsed() < self.next_try);
        if is_too_early || !ends_within(&copy.counts, SOON) {
            return false;
        }
        self.renew(&copy.folders).await.is_ok()
    }

    /// Goes on also if nobody waits for it any more.
    async fn renew(&self, folders: &Folders) -> io::Result<Renewed> {
        let (folders, env, failed) = (folders.clone(), self.env.clone(), self.failed.clone());
        let patience = self.patience;
        let renewing = spawn_blocking(move || {
            let result = renew(&folders, &env, patience);
            let is_good = matches!(result, Ok(Renewed::Good));
            *failed.lock().unwrap_or_else(PoisonError::into_inner) = (!is_good).then(Instant::now);
            result
        });
        renewing.await.map_err(io::Error::other).flatten()
    }
}

fn renew(folders: &Folders, env: &Environment, patience: Duration) -> io::Result<Renewed> {
    // Whoever begins meanwhile waits for the new one.
    let _all = folders.lock()?;
    take_new_login(folders)?;
    let login = folders.login.join(LOGIN);
    // Whoever needs the login reads it again, and says what is wrong with it.
    let read = || plain::read(&login).unwrap_or_default();
    let old = read();
    if !ends_within(&old, SOON) {
        return Ok(Renewed::Good);
    }
    // Without it, the start of the agent says what is missing.
    let Some(program) = env.find(Program::Claude.command()) else {
        return Ok(Renewed::NotYet);
    };
    for _ in 0..TRIES {
        let has_answered = ask(&program, &folders.login, env, patience)?;
        let new = read();
        if access(&new).is_some() && access(&new) != access(&old) {
            return Ok(Renewed::Good);
        }
        if !has_answered {
            break;
        }
    }
    tracing::warn!("Claude Code did not renew the login of the agents");
    Ok(if ends_within(&old, Duration::ZERO) {
        Renewed::Over
    } else {
        Renewed::NotYet
    })
}

/// Asks the program about the login in this folder. Says whether it has ended by itself.
fn ask(program: &Path, folder: &Path, env: &Environment, patience: Duration) -> io::Result<bool> {
    // With what it noted at an earlier start, it often answers before it has looked at the login.
    files::remove_if_there(&folder.join(ACCOUNT))?;
    let program = program.display().to_string().replace('\'', r"'\''");
    let question = format!("'{program}' auth status");
    let question = if cfg!(target_os = "macos") {
        // It would look for its login in the keychain.
        without_keychain(&question)
    } else {
        question
    };
    let (_, variables) = version_question(Program::Claude, env);
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", &format!("exec {question}")])
        .current_dir(folder)
        .env_clear()
        .envs(variables)
        .env("CLAUDE_CONFIG_DIR", folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Ctrl+C in the terminal of the user doesn't reach it there.
        .process_group(0);
    wait(command.spawn()?, patience)
}

fn wait(mut child: Child, patience: Duration) -> io::Result<bool> {
    let begun = Instant::now();
    while child.try_wait()?.is_none() {
        if begun.elapsed() > patience {
            tracing::warn!("Claude Code took too long to renew the login of the agents");
            let group = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
            if let Some(group) = group {
                let _ = kill_process_group(group, Signal::KILL);
            }
            child.wait()?;
            return Ok(false);
        }
        sleep(Duration::from_millis(50));
    }
    Ok(true)
}
