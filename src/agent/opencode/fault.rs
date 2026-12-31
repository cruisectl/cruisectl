//! What `OpenCode` says when something went wrong.

use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use super::{NAME, Service};
use crate::agent::Sign;
use crate::agent::reasons::{
    BAD_MODEL, BAD_REQUEST, CUT_OFF, Reason, SERVICE_PROBLEM, TASK_REFUSED, TOO_LONG, UNKNOWN,
    UNKNOWN_MODEL,
};
use crate::agent::words::Words;
use crate::ai;
use crate::domain::work::StepEnd;

/// No limit lasts longer. An agent can write lines like those of its program, and that
/// may not stop a work for years.
const MOST_WAIT: SignedDuration = SignedDuration::from_hours(8 * 24);

/// Both moments are counted from now, but by two programs.
const SAME_MOMENT: SignedDuration = SignedDuration::from_mins(1);

pub(super) struct Fault {
    kind: Kind,
    /// When it is over, if the service says so and a limit can last that long.
    until: Option<Timestamp>,
    /// `OpenCode`'s own ones, safe to show.
    pub words: String,
    /// When it is over, however late the service says that is.
    over_at: Option<Timestamp>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Login,
    /// The service doesn't answer any more for a while, or before somebody pays.
    Limit,
    Other(Reason),
}

impl Fault {
    pub fn read(error: &Value, now: Timestamp) -> Self {
        let message = error["message"].as_str().unwrap_or_default();
        let wait = error["retryAfterMs"].as_i64().filter(|wait| *wait > 0);
        let wait = wait.map(SignedDuration::from_millis);
        let over_at = wait.map(|wait| now.checked_add(wait).unwrap_or(Timestamp::MAX));
        let until = wait.filter(|wait| *wait <= MOST_WAIT);
        Self {
            kind: kind(error, message),
            until: until.and_then(|wait| now.checked_add(wait).ok()),
            words: Words::of(message).text(),
            over_at,
        }
    }

    pub fn sign(&self) -> Sign {
        match self.kind {
            Kind::Limit => Sign::Limit { until: self.until },
            Kind::Login | Kind::Other(_) => Sign::Alive,
        }
    }

    /// Whether it is a limit that still holds at the next try. `OpenCode` never waits longer than
    /// 15 minutes, whatever the service says.
    pub fn outlasts(&self, next_try: Timestamp) -> bool {
        let rest = self.over_at.map(|over| over.duration_since(next_try));
        self.is_limit() && rest.is_some_and(|rest| rest > SAME_MOMENT)
    }

    pub fn is_limit(&self) -> bool {
        self.kind == Kind::Limit
    }

    pub fn end(&self, service: &Service) -> StepEnd {
        match self.kind {
            // There is no login. Our own proxy answers like that to what it doesn't let
            // through.
            Kind::Login if service.is_local() => BAD_REQUEST.end(NAME),
            Kind::Login => StepEnd::Login(ai::Program::OpenCode.login_command().into()),
            Kind::Limit => StepEnd::UsageLimit { until: self.until },
            Kind::Other(reason) => reason.end(NAME),
        }
    }
}

fn kind(error: &Value, message: &str) -> Kind {
    let reason = match error["type"].as_str().unwrap_or_default() {
        "provider.auth" => return Kind::Login,
        // It has tried for a while already when it says the first one.
        "provider.rate-limit"
        | "provider.quota"
        | "provider.budget-limit"
        | "provider.model-budget-limit"
        | "provider.go-limit"
        | "provider.free-limit"
        | "provider.chatgpt-workspace-limit" => return Kind::Limit,
        "provider.go-active" | "provider.go-access" => {
            Reason::once("can't use the model in your settings with your plan")
        }
        "provider.invalid-request" => match refused(error, message) {
            Some(kind) => return kind,
            None => BAD_REQUEST,
        },
        "provider.content-filter" => TASK_REFUSED,
        "provider.no-route" | "provider.unsupported-operation" => BAD_MODEL,
        "provider.internal"
        | "provider.unknown"
        | "provider.invalid-output"
        | "provider.timeout"
        | "provider.transport" => SERVICE_PROBLEM,
        "output-limit" => CUT_OFF,
        _ if ["Model not found", "Model unavailable"]
            .iter()
            .any(|start| message.starts_with(start)) =>
        {
            UNKNOWN_MODEL
        }
        _ => UNKNOWN,
    };
    Kind::Other(reason)
}

/// What the service said about a request that it didn't take, if that is clear. `OpenCode` has
/// one word for all of these.
fn refused(error: &Value, message: &str) -> Option<Kind> {
    let message = message.to_lowercase();
    // The second one is a limit that the user has set.
    let limits = ["credit balance is too low", "reached your specified"];
    if limits.iter().any(|words| message.contains(words)) {
        Some(Kind::Limit)
    } else if message.contains("prompt is too long") {
        Some(Kind::Other(TOO_LONG))
    } else if error["status"] == 404 && message.contains("model") {
        Some(Kind::Other(UNKNOWN_MODEL))
    } else {
        None
    }
}
