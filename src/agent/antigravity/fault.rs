//! What Antigravity CLI says when something went wrong. It only writes a sentence, of its
//! service or of its own. This knows those of version 1.6.6.

use super::{NAME, failed};
use crate::agent::Sign;
use crate::agent::ending::NO_SUCH_LEVEL;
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
}

const fn once(why: &'static str) -> Kind {
    Kind::Other { why, again: false }
}

const fn again(why: &'static str) -> Kind {
    Kind::Other { why, again: true }
}

const TOO_LONG: Kind = once("stopped, because the conversation got too long for the model");
const UNKNOWN: Kind = again("stopped with an error");
/// How it says that it doesn't know a conversation.
const LOST: [&str; 2] = ["conversation \"", "\" not found"];

/// What it says, in this order.
const KNOWN: [(&str, Kind); 14] = [
    // It names both options if they don't fit together, before it asks its service.
    ("\" --effort \"", once(NO_SUCH_LEVEL)),
    ("API key not valid", Kind::Login),
    ("API key expired", Kind::Login),
    ("API key was reported as leaked", Kind::Login),
    ("invalid authentication credentials", Kind::Login),
    ("exceeds the maximum number of tokens", TOO_LONG),
    (
        "exceeded the output token limit",
        again("stopped, because an answer of the model got too long"),
    ),
    (
        "blocked by content safety filters",
        again("got no answer, because its service has blocked it"),
    ),
    ("Error 404", once("can't use the model in your settings")),
    ("Error 401", Kind::Login),
    ("Error 429", Kind::Limit),
    ("Error 403", once("may not use its service with this key")),
    ("Error 4", once("sent a request that was refused")),
    (
        "Error 5",
        again("got no answer, because its service has a problem"),
    ),
];

impl Fault {
    pub fn read(message: &str) -> Self {
        let known = KNOWN.iter().find(|(part, _)| message.contains(part));
        Self {
            kind: known.map_or(UNKNOWN, |(_, kind)| *kind),
            words: Words::of(message).text(),
        }
    }

    /// Antigravity CLI ended a run without an answer, and called it a success.
    pub fn no_answer() -> Self {
        Self {
            kind: again("ended without an answer of the model"),
            words: String::new(),
        }
    }

    /// The model gave nothing but empty answers. Antigravity CLI would ask it for ever.
    pub fn only_empty() -> Self {
        Self {
            kind: again("got only empty answers from the model"),
            words: String::new(),
        }
    }

    /// It would have needed a yes for this, and ended.
    pub fn denied() -> Self {
        Self {
            kind: once("wanted to do something that its rules don't allow, and stopped there"),
            words: String::new(),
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

    pub fn end(&self) -> StepEnd {
        match self.kind {
            Kind::Login => StepEnd::Login(ai::Program::Antigravity.login_command().into()),
            // It only says it in a sentence.
            Kind::Limit => StepEnd::UsageLimit { until: None },
            Kind::Other { why, again } => failed(format!("{NAME} {why}"), again),
        }
    }
}

/// Whether it says that it doesn't know the conversation that it should go on with.
pub(super) fn is_lost(message: &str) -> bool {
    message.starts_with(LOST[0]) && message.contains(LOST[1])
}
