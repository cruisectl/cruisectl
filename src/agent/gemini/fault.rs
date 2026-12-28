//! What Gemini CLI says when something went wrong. It only writes a sentence, of its service or
//! of its own. This knows those of version 0.74.1.

use super::{NAME, failed};
use crate::agent::Sign;
use crate::agent::words::Words;
use crate::ai;
use crate::domain::work::StepEnd;

pub(super) struct Fault {
    kind: Kind,
    /// Its own ones, safe to show.
    pub words: String,
    /// Gemini CLI has ended because of it.
    is_last: bool,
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
    /// Only the end can tell.
    Unknown,
}

const TOO_LONG: Kind = Kind::Other {
    why: "stopped, because the conversation got too long for the model",
    again: false,
};
const LOOP: Kind = Kind::Other {
    why: "stopped, because the model did the same thing again and again",
    again: true,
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
            is_last: false,
        }
    }

    /// The one that Gemini CLI has ended with.
    pub fn last(self) -> Self {
        Self {
            is_last: true,
            ..self
        }
    }

    pub fn is_too_long(&self) -> bool {
        self.kind == TOO_LONG
    }

    /// Gemini CLI has given up then, but calls the end a success.
    pub fn is_loop(&self) -> bool {
        self.kind == LOOP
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
            Kind::Unknown if self.is_last => kind_of_end(code),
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
    if has(&[
        "API key not valid",
        "API key expired",
        "API Key not found",
        "API key was reported as leaked",
        "invalid authentication credentials",
    ]) {
        Kind::Login
    } else if has(&[
        "exhausted your",
        "exceeded your current quota",
        "Resource has been exhausted",
        // Its own words after those of the service, whatever that one says.
        "request a quota increase",
    ]) {
        Kind::Limit
    } else if has(&[
        "is not found for API version",
        "is not supported for generateContent",
    ]) {
        Kind::Other {
            why: "can't use the model in your settings",
            again: false,
        }
    } else if has(&[
        "exceeds the maximum number of tokens",
        "Context window will overflow",
    ]) {
        TOO_LONG
    } else if has(&["Loop detected"]) {
        LOOP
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

/// It ends with the status of its service, of which only one byte is left. In the sandbox, those
/// from 400 to 448 look as if a signal had ended it, so there is no code.
fn kind_of_end(code: Option<i32>) -> Kind {
    match code {
        None => REFUSED,
        Some(code) if (500..=504).any(|status| status % 256 == code) => NO_ANSWER,
        Some(_) => Kind::Unknown,
    }
}
