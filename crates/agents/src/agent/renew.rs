//! Renews the login of the agents, which ends after some hours.
//!
//! Claude Code does it itself, as the user would start it: outside of the sandbox, in the folder
//! with the login that counts, where no agent ever was. It renews a login that ends within a
//! few minutes when it is asked about it, and saves the new one.

use std::io::{self, ErrorKind};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process_group};
use tokio::task::{JoinHandle, spawn_blocking};

use super::copy::StepCopy;
use super::home::{ACCOUNT, Folders, HomeError, LOGIN, take_new_login};
use super::login::{access, ends_within, is_over};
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
/// How long an agent that runs waits after a try, whatever came of it.
const NEXT_TRY: Duration = Duration::from_secs(30);

/// Renews the login, one at a time.
#[derive(Clone)]
pub(super) struct Renewer {
    env: Environment,
    pub patience: Duration,
    pub next_try: Duration,
    /// When the program was asked for the last time.
    asked: Arc<Mutex<Option<Instant>>>,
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
            asked: Arc::default(),
        }
    }

    /// Before an agent starts. It is an error if only the user can help.
    pub async fn renew_before(&self, folders: &Folders) -> Result<(), HomeError> {
        let renewing = self.start(folders).await;
        renewing.map_err(io::Error::other)?
    }

    /// While an agent runs with this copy. Nothing if the login needs no renewal now.
    pub fn renew_meanwhile(&self, copy: &StepCopy) -> Option<JoinHandle<Result<(), HomeError>>> {
        let is_due = ends_within(&copy.counts, SOON) && !self.has_just_asked();
        is_due.then(|| self.start(&copy.folders))
    }

    /// Goes on also if nobody waits for it.
    fn start(&self, folders: &Folders) -> JoinHandle<Result<(), HomeError>> {
        let (renewer, folders) = (self.clone(), folders.clone());
        spawn_blocking(move || renewer.renew(&folders))
    }

    /// The service can give out a login that ends soon again, and each new one ends the one
    /// before it. Or it can't be reached.
    fn has_just_asked(&self) -> bool {
        let asked = *self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.is_some_and(|at| at.elapsed() < self.next_try)
    }

    fn renew(&self, folders: &Folders) -> Result<(), HomeError> {
        // Whoever begins meanwhile waits for the new one.
        let _all = folders.lock()?;
        take_new_login(folders)?;
        let login = folders.login.join(LOGIN);
        // Whoever needs the login reads it again, and says what is wrong with it.
        let old = plain::read(&login).unwrap_or_default();
        let has_ended = ends_within(&old, Duration::ZERO);
        if !ends_within(&old, SOON) || (!has_ended && self.has_just_asked()) {
            return Ok(());
        }
        if is_over(&old) {
            return Err(HomeError::Ended);
        }
        // Without it, the start of the agent says what is missing.
        let Some(program) = self.env.find(Program::Claude.command()) else {
            return Ok(());
        };
        for _ in 0..TRIES {
            let has_answered = ask(&program, &folders.login, &self.env, self.patience);
            let now = Some(Instant::now());
            *self.asked.lock().unwrap_or_else(PoisonError::into_inner) = now;
            let has_answered = has_answered?;
            let new = match plain::read(&login) {
                Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
                new => new?,
            };
            if is_over(&new) {
                return Err(HomeError::Ended);
            }
            if access(&new) != access(&old) {
                return Ok(());
            }
            if !has_answered {
                break;
            }
        }
        // The agent begins with the old one. Its program waits for a connection, and then there
        // is a new one for it.
        tracing::warn!("Claude Code did not renew the login of the agents");
        Ok(())
    }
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
