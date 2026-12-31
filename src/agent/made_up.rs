//! Agents with a made-up login, for tests.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::Notify;

use super::account::Account;
use super::owner::{Owner, Registry};
use super::{LoginValues, Runner};
use crate::pty::fake::write;

/// Only the system can listen there, and it doesn't. So no test asks a real Ollama.
pub const NOBODY: u16 = 1;

/// Says whose login it is.
pub const ACCOUNT: &str = r#"{"oauthAccount":{"accountUuid":"sam"}}"#;

/// Plays the service that knows whose login it is.
#[derive(Default)]
pub struct People {
    /// The token, and whose it is.
    pub known: Mutex<Vec<(String, &'static str)>>,
    pub asked: Mutex<Vec<String>>,
    pub is_silent: AtomicBool,
    pub is_slow: AtomicBool,
    pub answer: Notify,
}

impl People {
    /// The login with this name belongs to this account.
    pub fn belongs(&self, name: &str, account: &'static str) {
        let mut known = self.known.lock().expect("no panic");
        known.push((a_token(name), account));
    }

    /// Any token belongs to this account.
    pub fn knows(&self, token: &str, account: &'static str) {
        let mut known = self.known.lock().expect("no panic");
        known.push((token.into(), account));
    }

    /// Whether nobody answers.
    pub fn is_silent(&self, is_silent: bool) {
        self.is_silent.store(is_silent, Ordering::Relaxed);
    }

    /// From now on an answer waits for [`Self::answers`].
    pub fn is_slow(&self) {
        self.is_slow.store(true, Ordering::Relaxed);
    }

    pub fn answers(&self) {
        self.answer.notify_one();
    }

    /// The tokens that it was asked about.
    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().expect("no panic").clone()
    }
}

#[async_trait]
impl Registry for People {
    async fn owner(&self, token: &str) -> Owner {
        self.asked.lock().expect("no panic").push(token.into());
        if self.is_silent.load(Ordering::Relaxed) {
            return Owner::NoAnswer;
        }
        if self.is_slow.load(Ordering::Relaxed) {
            self.answer.notified().await;
        }
        let known = self.known.lock().expect("no panic");
        let account = known.iter().find(|(known, _)| known == token);
        let account = account.and_then(|(_, id)| Account::new(&(*id).into(), &"home".into()));
        account.map_or(Owner::Nobody, Owner::Is)
    }
}

/// For tests of others: agents with a made-up login. No service is asked whose it is.
pub fn with_login(data: &Path, env: Vec<(String, String)>) -> Runner {
    let mut runner = Runner::new(data, env);
    // Not the one of this computer.
    (runner.company, runner.profiles) = (data.join("company"), None);
    runner.ollama = NOBODY;
    runner.ollama_wait = Duration::ZERO;
    let people = People::default();
    people.is_silent(true);
    runner.registry = Arc::new(people);
    let homes = data.join("agent-homes/claude");
    fs::create_dir_all(homes.join("login")).expect("create");
    write(
        &homes.join("login/.credentials.json"),
        &a_login("the first login"),
    );
    write(&homes.join("account.json"), ACCOUNT);
    runner
}

/// For tests of others: this work had an agent of this program with this login.
pub fn noted(data: &Path, program: &str, work: &str, value: &str) {
    let folder = data
        .join("agent-homes")
        .join(program)
        .join("works")
        .join(work);
    let line = LoginValues::of(value).lines_beside(&LoginValues::default());
    write(&folder.join("had-logins"), &line);
}

/// The file of a login with this name in its value.
pub fn a_login(name: &str) -> String {
    let (access, refresh) = (a_token(name), a_token(name).replace("token", "fresh"));
    format!(r#"{{"claudeAiOauth":{{"accessToken":"{access}","refreshToken":"{refresh}"}}}}"#)
}

/// It looks like a real one: long and in one piece.
pub fn a_token(name: &str) -> String {
    format!("made-up-token-called-{}", name.replace(' ', "-"))
}
