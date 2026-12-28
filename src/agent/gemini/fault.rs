//! What Gemini CLI says when something went wrong. It writes a sentence of its service or of
//! its own, and ends with the status of the service. This knows those of version 0.74.1.

use super::{NAME, failed};
use crate::agent::Sign;
use crate::agent::words::Words;
use crate::ai;
use crate::domain::work::StepEnd;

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
    Other {
        why: &'static str,
        again: bool,
    },
    /// Only the status can tell.
    Unknown,
}

const TOO_LONG: Kind = Kind::Other {
    why: "stopped, because the conversation got too long for the model",
    again: false,
};
const REFUSED: Kind = Kind::Other {
    why: "sent a request that was refused",
    again: false,
};
const NO_ANSWER: Kind = Kind::Other {
    why: "got no answer, because its service has a problem",
    again: true,
};

impl Fault {
    pub fn read(message: &str) -> Self {
        Self {
            kind: kind(message),
            words: Words::of(message).text(),
        }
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

    /// `code` is the one that Gemini CLI has ended with.
    pub fn end(&self, code: Option<i32>) -> StepEnd {
        let kind = match self.kind {
            Kind::Unknown => kind_of_status(code),
            kind => kind,
        };
        match kind {
            Kind::Login => StepEnd::Login(ai::Program::Gemini.login_command().into()),
            // It never says until when.
            Kind::Limit => StepEnd::UsageLimit { until: None },
            Kind::Other { why, again } => failed(format!("{NAME} {why}"), again),
            Kind::Unknown => failed(format!("{NAME} stopped with an error"), true),
        }
    }
}

fn kind(message: &str) -> Kind {
    let has = |parts: &[&str]| parts.iter().any(|part| message.contains(part));
    if has(&["API key not valid", "API key expired", "API Key not found"]) {
        Kind::Login
    } else if has(&["exhausted your", "exceeded your current quota"]) {
        Kind::Limit
    } else if has(&["is not found for API version", "is not supported for"]) {
        Kind::Other {
            why: "can't use the model in your settings",
            again: false,
        }
    } else if has(&[
        "exceeds the maximum number of tokens",
        "Context window will overflow",
    ]) {
        TOO_LONG
    } else if has(&["returned an empty response"]) {
        // Also if the service didn't want to answer, which it doesn't tell.
        Kind::Other {
            why: "got an empty answer from the model",
            again: true,
        }
    } else {
        Kind::Unknown
    }
}

/// It ends with the status of its service, of which only one byte is left.
fn kind_of_status(code: Option<i32>) -> Kind {
    let is = |status: i32| code == Some(status % 256);
    if is(401) {
        Kind::Login
    } else if is(429) {
        Kind::Limit
    } else if is(400) || is(403) {
        REFUSED
    } else if (500..=504).any(is) {
        NO_ANSWER
    } else {
        Kind::Unknown
    }
}
