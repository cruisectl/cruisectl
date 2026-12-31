//! Asks how to log in to GitHub, where the screen has room for it. Nothing uses the login of
//! gh before the user has said so.

use tokio::runtime::Runtime;

use super::super::{MOST_TRIES, agents, token};
use super::{connect, not_connected, wanted};
use crate::commands::Context;
use crate::config::edit::set_login;
use crate::config::setup::{AboutQuestion, SetupError, StepEnd, Wait, wait_for};
use crate::config::{GitHubConfig, TokenFrom};
use crate::engine::github_account::FOREIGN;
use crate::github::{Connected, Failed, THEN_LOG_IN};
use crate::ports::PortError;
use crate::secrets::github::{GitHubToken, entry, token_for};
use crate::secrets::{Reading, Secret, or_variable};
use crate::service::Service;

const WAYS: [(&str, TokenFrom); 2] = [
    ("With the login of gh", TokenFrom::Gh),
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
    /// Whether the stories are issues, perhaps in a Project, which needs one more right.
    pub has_issues: bool,
    /// What was chosen or tried last. The arrow comes back to it, as one more `Enter` than
    /// needed must not choose the other one.
    last: Option<TokenFrom>,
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
            has_issues: false,
            last: None,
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
        let mut way = Some(self.github.token).filter(|way| *way != TokenFrom::Any);
        while self.wrong_tokens < MOST_TRIES {
            let asked = match way.take() {
                None => self.ask_way(context)?,
                known => known,
            };
            let Some(from) = asked else {
                return Ok(LoginEnd::LeftOut(StepEnd::skipped()));
            };
            let (tried, own) = if from == TokenFrom::Own {
                let own = match self.own_token(context, runtime) {
                    Err(SetupError::Skipped) => return Ok(LoginEnd::LeftOut(StepEnd::skipped())),
                    own => own?,
                };
                let Some(own) = own else {
                    continue;
                };
                (self.try_token(context, runtime, &own)?, Some(own))
            } else {
                let github = GitHubConfig {
                    token: from,
                    ..self.github.clone()
                };
                (connect(context, runtime, &github)?, None)
            };
            self.last = Some(from);
            let typed = own.filter(|own| own.is_typed);
            match tried {
                Ok(connected) => {
                    let is_saved = self.save(context, typed)?;
                    self.keep(context, from)?;
                    return Ok(LoginEnd::Connected {
                        connected,
                        is_saved,
                    });
                }
                Err(error) => {
                    self.wrong_tokens += usize::from(typed.is_some());
                    let mut why = not_connected(error, &context.flags);
                    if self.wrong_tokens < MOST_TRIES {
                        let elsewhere = format!("{THEN_LOG_IN}{}", context.flags);
                        if let Some(first) = why.strip_suffix(&elsewhere) {
                            why = format!("{first}. You can try again here.");
                        }
                    }
                    say(context, &why)?;
                }
            }
        }
        Ok(LoginEnd::LeftOut(StepEnd::LeftOut("not connected".into())))
    }

    /// Asks how to log in. A yes for gh counts from now on, but a token of the user only once
    /// there is one that works: until then, what worked before goes on. `None` if the user
    /// leaves the question.
    fn ask_way(&mut self, context: &mut Context) -> Result<Option<TokenFrom>, SetupError> {
        // If nobody knows, the try with gh says it.
        let has_gh = agents::installed(context).is_none_or(|installed| installed.gh);
        let mut way = TokenFrom::Own;
        if has_gh {
            let ways = WAYS.map(|(text, _)| text.to_string());
            let is_last = |(_, way): &(&str, TokenFrom)| Some(*way) == self.last;
            let about = AboutQuestion {
                question: Some("How should cruisectl log in to GitHub?".into()),
                first: WAYS.iter().position(is_last).unwrap_or(0),
                ..AboutQuestion::meaning(
                    "It reads the pull requests and builds of your repos. gh is GitHub's own program.",
                )
            };
            let chosen = context.talk(|talk| {
                talk.explain(about);
                talk.choose("your login", &ways)
            });
            way = match chosen {
                Ok(at) => WAYS[at].1,
                Err(SetupError::Skipped) => return Ok(None),
                Err(error) => return Err(error),
            };
        }
        self.is_answered = true;
        self.last = Some(way);
        if way == TokenFrom::Gh {
            self.keep(context, way)?;
        }
        Ok(Some(way))
    }

    /// Writes this answer into the settings.
    fn keep(&mut self, context: &mut Context, login: TokenFrom) -> Result<(), SetupError> {
        if self.github.token == login {
            return Ok(());
        }
        if let Err(error) = set_login(&context.paths.config_file, context.home, login) {
            say(context, &error.to_string())?;
        }
        self.github.token = login;
        Ok(())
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
        let project = if self.has_issues {
            ", and project if you use a Project,"
        } else {
            ""
        };
        let about = format!(
            "Make a classic token with the scopes repo and read:org{project} at \
             https://{}/settings/tokens and paste it here. It is tested first, and then kept in \
             the keyring of your system, never in a file.",
            self.github.host
        );
        let typed = token::ask(context, Service::Github, &about)?;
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
