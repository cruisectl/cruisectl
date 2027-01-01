//! Agents with a made-up login, for tests.

use std::fs;
use std::path::Path;
use std::time::Duration;

use super::{LoginValues, Runner};
use crate::pty::fake::write;

/// Only the system can listen there, and it doesn't. So no test asks a real Ollama.
pub const NOBODY: u16 = 1;

/// Says whose login it is.
pub const ACCOUNT: &str = r#"{"oauthAccount":{"accountUuid":"sam"}}"#;

/// For tests of others: agents with a made-up login.
pub fn with_login(data: &Path, env: Vec<(String, String)>) -> Runner {
    let mut runner = Runner::new(data, env);
    // Not the one of this computer.
    (runner.company, runner.profiles) = (data.join("company"), None);
    runner.ollama = NOBODY;
    runner.ollama_wait = Duration::ZERO;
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
