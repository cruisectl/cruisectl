//! What Copilot says when something went wrong. This knows the errors of version 1.0.129.

use serde_json::Value;

use super::{NAME, failed};
use crate::agent::Sign;
use crate::agent::words::Words;
use crate::ai;
use crate::domain::work::{LimitKind, StepEnd};

pub(super) struct Fault {
    kind: Kind,
    /// Its own ones, safe to show.
    pub words: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Login,
    /// The service doesn't answer any more for a while, or before somebody pays.
    Limit,
    /// Our limit for the money.
    Price,
    Other {
        why: &'static str,
        again: bool,
    },
}

const TOO_LONG: Kind = Kind::Other {
    why: "stopped, because the conversation got too long for the model",
    again: false,
};
/// It says this in place of the model, and calls the end a success.
const FILTERED: &str =
    "The model returned no content because the response was blocked by content filtering.";

impl Fault {
    /// From the event with its last error.
    pub fn read(error: &Value) -> Self {
        let message = error["message"].as_str().unwrap_or_default();
        Self {
            kind: kind(error, message),
            words: Words::of(message).text(),
        }
    }

    /// If these words of the model are none of it.
    pub fn in_words(words: &str) -> Option<Self> {
        (words == FILTERED).then(|| Self {
            kind: Kind::Other {
                why: "got no answer, because its service has blocked it",
                again: true,
            },
            words: words.into(),
        })
    }

    pub fn is_too_long(&self) -> bool {
        self.kind == TOO_LONG
    }

    pub fn sign(&self) -> Sign {
        match self.kind {
            Kind::Limit => Sign::Limit { until: None },
            _ => Sign::Alive,
        }
    }

    pub fn end(&self) -> StepEnd {
        match self.kind {
            Kind::Login => StepEnd::Login(ai::Program::Copilot.login_command().into()),
            // It only says it in a sentence.
            Kind::Limit => StepEnd::UsageLimit { until: None },
            Kind::Price => StepEnd::Limit(LimitKind::Price),
            Kind::Other { why, again } => failed(format!("{NAME} {why}"), again),
        }
    }
}

fn kind(error: &Value, message: &str) -> Kind {
    let code = error["errorCode"].as_str().unwrap_or_default();
    let of_service = error["providerErrorCode"].as_str().unwrap_or_default();
    match error["errorType"].as_str().unwrap_or_default() {
        "authorization" | "authentication" => Kind::Login,
        "quota" | "rate_limit" => Kind::Limit,
        "session_limits" => Kind::Price,
        _ if of_service == "model_max_prompt_tokens_exceeded" => TOO_LONG,
        _ if code == "empty_turn" => Kind::Other {
            why: "got an empty answer from the model",
            again: true,
        },
        _ if message.contains("is not available") && message.contains("Model") => Kind::Other {
            why: "can't use the model in your settings",
            again: false,
        },
        _ => match error["statusCode"].as_u64() {
            Some(400..500) => Kind::Other {
                why: "sent a request that was refused",
                again: false,
            },
            Some(500..) => Kind::Other {
                why: "got no answer, because its service has a problem",
                again: true,
            },
            _ => Kind::Other {
                why: "stopped with an error",
                again: true,
            },
        },
    }
}

/// Whether GitHub has refused the token before anything began. Copilot writes that only to its
/// standard error.
pub(super) fn is_refused_login(errors: &str) -> bool {
    let refused = "Failed to fetch PAT user login (";
    let status = errors.split_once(refused).map(|(_, status)| status);
    let is_refused = |status: &str| {
        let line = status.lines().next().unwrap_or_default();
        // GitHub says that with 403 too, and another token wouldn't help.
        let is_limit = line.to_ascii_lowercase().contains("rate limit");
        !is_limit && ["401", "403", "404"].iter().any(|no| line.starts_with(no))
    };
    status.is_some_and(is_refused) || errors.contains("No authentication information found")
}

/// Whether the model can't think as hard as the settings say. Copilot looks at that before it
/// asks the model, and writes it only to its standard error.
pub(super) fn is_refused_level(errors: &str) -> bool {
    errors.lines().any(|line| {
        let error = line.strip_prefix("Error: ").unwrap_or_default();
        error.starts_with("Reasoning effort ")
            || error.contains("does not support reasoning effort")
    })
}
