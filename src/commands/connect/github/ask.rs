//! Asks how to log in to GitHub, where the screen has room for it. Nothing uses the login of
//! gh before the user has said so.

use tokio::runtime::Runtime;

use super::super::{MOST_TRIES, agents, token};
use super::{connect, not_connected, wanted};
use crate::cli::Service;
use crate::commands::Context;
use crate::config::edit::set_login;
use crate::config::setup::{AboutQuestion, SetupError, StepEnd, Wait, wait_for};
use crate::config::{GitHubConfig, TokenFrom};
use crate::engine::github_account::FOREIGN;
use crate::github::{Connected, Failed};
use crate::ports::PortError;
use crate::secrets::github::{GitHubToken, entry, token_for};
use crate::secrets::{Reading, Secret, or_variable};

const WAYS: [(&str, TokenFrom); 2] = [
    ("With the login of gh, the program of GitHub", TokenFrom::Gh),
    ("With a token of your own", TokenFrom::Own),
];

/// What came out of the questions.
pub(super) enum LoginEnd {
    Connected {
        connected: Connected,
        /// Whether the engine will find the token.
        is_saved: bool,
    },
    LeftOut(StepEnd),
}

/// One try after the other, until one works or the user goes on without it.
pub(super) struct LoginTries {
    /// As the settings are by now.
    pub github: GitHubConfig,
    /// Whether the user has answered here how to log in.
    pub is_answered: bool,
    has_looked: bool,
    wrong_tokens: usize,
}

struct OwnToken {
    secret: Secret,
    is_typed: bool,
}

fn say(context: &mut Context, text: &str) -> Result<(), SetupError> {
    Ok(context.talk(|talk| talk.say(text))?)
}

impl LoginTries {
    pub fn new(github: &GitHubConfig) -> Self {
        Self {
            github: github.clone(),
            is_answered: false,
            has_looked: false,
            wrong_tokens: 0,
        }
    }

    pub fn connect(
        &mut self,
        context: &mut Context,
        runtime: &Runtime,
    ) -> Result<LoginEnd, SetupError> {
        // What the settings say is an answer from before.
        let mut has_way = self.github.token != TokenFrom::Any;
        while self.wrong_tokens < MOST_TRIES {
            if !has_way && !self.ask_way(context)? {
                return Self::leave(context, "skipped");
            }
            has_way = false;
            let (tried, own) = if self.github.token == TokenFrom::Own {
                let own = match self.own_token(context, runtime) {
                    Err(SetupError::Skipped) => return Self::leave(context, "skipped"),
                    own => own?,
                };
                let Some(own) = own else {
                    continue;
                };
                (self.try_token(context, runtime, &own)?, Some(own))
            } else {
                (connect(context, runtime, &self.github)?, None)
            };
            let typed = own.filter(|own| own.is_typed);
            match tried {
                Ok(connected) => {
                    let is_saved = self.save(context, typed)?;
                    return Ok(LoginEnd::Connected {
                        connected,
                        is_saved,
                    });
                }
                Err(error) => {
                    self.wrong_tokens += usize::from(typed.is_some());
                    let why = not_connected(error, &context.flags);
                    say(context, &why)?;
                }
            }
        }
        Self::leave(context, "not connected")
    }

    fn leave(context: &mut Context, why: &str) -> Result<LoginEnd, SetupError> {
        let next = format!("run: cruisectl setup{}", context.flags);
        let text = format!("GitHub isn't connected. To connect it, {next}");
        say(context, &text)?;
        Ok(LoginEnd::LeftOut(StepEnd::LeftOut(why.into())))
    }

    /// Asks how to log in, and writes the answer into the settings at once. Returns whether
    /// there is one.
    fn ask_way(&mut self, context: &mut Context) -> Result<bool, SetupError> {
        self.is_answered = true;
        // If nobody knows, the try with gh says it.
        let has_gh = agents::installed(context).is_none_or(|installed| installed.gh);
        let way = if has_gh {
            let ways = WAYS.map(|(text, _)| text.to_string());
            let about = AboutQuestion {
                question: Some("How should cruisectl log in to GitHub?".into()),
                ..AboutQuestion::meaning("It reads the pull requests and builds of your repos.")
            };
            let chosen = context.talk(|talk| {
                talk.explain(about);
                talk.choose("your login", &ways)
            });
            match chosen {
                Ok(at) => Some(WAYS[at].1),
                Err(SetupError::Skipped) => None,
                Err(error) => return Err(error),
            }
        } else {
            Some(TokenFrom::Own)
        };
        // Without an answer the engine would take the login of gh by itself.
        let is_open = self.github.token == TokenFrom::Any;
        let login = way.or(is_open.then_some(TokenFrom::Own));
        if let Some(login) = login.filter(|login| *login != self.github.token) {
            let set = set_login(&context.paths.config_file, context.home, login);
            if let Err(error) = set {
                say(context, &error.to_string())?;
            }
            self.github.token = login;
        }
        Ok(way.is_some())
    }

    /// The one that is there already, or else one that the user types. `None` if there is
    /// none and the user has to choose first, or to type it again.
    fn own_token(
        &mut self,
        context: &mut Context,
        runtime: &Runtime,
    ) -> Result<Option<OwnToken>, SetupError> {
        if !self.has_looked {
            self.has_looked = true;
            if let Some(secret) = self.look(context, runtime)? {
                let is_typed = false;
                return Ok(Some(OwnToken { secret, is_typed }));
            }
            if !self.is_answered {
                return Ok(None);
            }
        }
        let typed = token::ask(context, Service::Github)?;
        if typed.is_none() {
            say(context, token::TYPE_IT)?;
        }
        let own = |secret| OwnToken {
            secret,
            is_typed: true,
        };
        Ok(typed.map(own))
    }

    fn look(&self, context: &mut Context, runtime: &Runtime) -> Result<Option<Secret>, SetupError> {
        let store = context.store.clone();
        let reading = async { Reading::start(store, Service::Github).answer().await };
        let stored = context.talk(|talk| wait_for(talk, runtime, Wait::Keyring, reading))?;
        let why = match token_for(&self.github.host, stored, context.env) {
            Ok(GitHubToken::Found(token)) => return Ok(Some(token)),
            Ok(GitHubToken::Missing) => return Ok(None),
            Ok(GitHubToken::Foreign) => FOREIGN.to_string(),
            Err(error) => or_variable(error, Service::Github),
        };
        say(context, &why)?;
        Ok(None)
    }

    fn try_token(
        &self,
        context: &mut Context,
        runtime: &Runtime,
        own: &OwnToken,
    ) -> Result<Result<Connected, PortError>, SetupError> {
        let wanted = wanted(&self.github, TokenFrom::Own, Some(own.secret.clone()));
        let connecting = (context.github)(wanted);
        let connected =
            context.talk(|talk| wait_for(talk, runtime, Wait::GitHubLogin, connecting))?;
        Ok(connected.map_err(Failed::into))
    }

    /// Returns whether the engine will find the token.
    fn save(&self, context: &mut Context, typed: Option<OwnToken>) -> Result<bool, SetupError> {
        let Some(OwnToken { secret, .. }) = typed else {
            return Ok(true);
        };
        let entry = entry(&self.github.host, &secret);
        let Err(why) = token::save(context, Service::Github, &entry) else {
            return Ok(true);
        };
        say(context, &why)?;
        Ok(false)
    }
}
