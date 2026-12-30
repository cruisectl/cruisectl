//! What Codex says when something went wrong. It only writes a sentence, never a kind, so
//! this knows those of version 0.180.0.

use serde_json::Value;

use super::{NAME, failed};
use crate::agent::Sign;
use crate::agent::ending::NO_SUCH_LEVEL;
use crate::agent::words::Words;
use crate::ai;
use crate::domain::work::StepEnd;

pub(super) struct Fault {
    kind: Kind,
    /// Codex's own ones, safe to show.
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
}

const TOO_LONG: Kind = Kind::Other {
    why: "stopped, because the conversation got too long for the model",
    again: false,
};

const BAD_LEVEL: Kind = Kind::Other {
    why: NO_SUCH_LEVEL,
    again: false,
};

impl Fault {
    pub fn read(message: &str) -> Self {
        // It hands on some errors of the service as they came.
        let error = serde_json::from_str::<Value>(message).ok();
        let inner = error.as_ref().map(|error| &error["error"]["message"]);
        let is_raw = error.as_ref().is_some_and(Value::is_object);
        let words = inner.and_then(Value::as_str).unwrap_or(message);
        let field = error.as_ref().map(|error| &error["error"]["param"]);
        let is_level = field.is_some_and(|field| field == "reasoning.effort");
        let kind = if is_level {
            BAD_LEVEL
        } else {
            kind(words, is_raw)
        };
        Self {
            kind,
            words: Words::of(words).text(),
        }
    }

    pub fn is_too_long(&self) -> bool {
        self.kind == TOO_LONG
    }

    pub fn sign(&self) -> Sign {
        match self.kind {
            Kind::Limit => Sign::Limit { until: None },
            Kind::Login | Kind::Other { .. } => Sign::Alive,
        }
    }

    pub fn end(&self) -> StepEnd {
        match self.kind {
            Kind::Login => StepEnd::Login(ai::Program::Codex.login_command().into()),
            // It says a time only for an account, and in no form that can be read safely.
            Kind::Limit => StepEnd::UsageLimit { until: None },
            Kind::Other { why, again } => failed(format!("{NAME} {why}"), again),
        }
    }
}

fn kind(message: &str, is_raw: bool) -> Kind {
    let has = |parts: &[&str]| parts.iter().any(|part| message.contains(part));
    let (why, again) = if has(&["401 Unauthorized"]) {
        return Kind::Login;
    } else if has(&[
        "Quota exceeded",
        "hit your usage limit",
        "429 Too Many Requests",
        "rate limit exceeded",
        "Rate limit reached",
    ]) {
        return Kind::Limit;
    } else if has(&["does not exist or you do not have access"]) {
        ("can't use the model in your settings", false)
    } else if has(&["ran out of room in the model's context window"]) {
        return TOO_LONG;
    } else if has(&["Invalid prompt", "flagged"]) {
        ("got no answer, because the model refused this task", false)
    } else if is_raw || has(&["400 Bad Request", "403 Forbidden"]) {
        ("sent a request that was refused", false)
    } else if has(&[
        "high demand",
        "tream disconnected",
        "Connection failed",
        "connection failed",
        "imeout",
        "status 50",
    ]) {
        ("got no answer, because its service has a problem", true)
    } else {
        ("stopped with an error", true)
    };
    Kind::Other { why, again }
}
