//! The event at the end of a run, and what it means.

use serde_json::Value;

use super::NAME;
use super::fault::{BAD_LOGIN, Fault, Limit, explain};
use crate::agent::ending::{NO_ANSWER, micro_dollars, wrong_form};
use crate::agent::reasons::{
    BAD_LEVEL, BAD_REQUEST, CUT_OFF, IDLE, Reason, SERVICE_PROBLEM, TOO_LONG, UNKNOWN,
    UNKNOWN_MODEL, failed, model_refused,
};
use crate::agent::used::UsedTokens;
use crate::agent::words::{Words, shown};
use crate::domain::work::{LimitKind, StepEnd, Yield};

/// Its word for that at the end of a run. The one for the request is only that it was wrong.
const PROMPT_TOO_LONG: &str = "prompt_too_long";

/// How a run ended, as Claude Code tells it.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Success,
    /// Its last act was to use a tool. That is only a success if the tool gave
    /// the answer that we asked for.
    Tool,
    /// There was no error, but the model didn't want to do it.
    Refused,
    /// There was no error, but the agent wasn't done.
    Cut,
    /// There was no error, but the agent did nothing.
    Idle,
    MaxTurns,
    MaxBudget,
    NoAnswer,
    /// It couldn't even begin.
    NoStart {
        again: bool,
    },
    Error,
}

pub(super) struct Outcome {
    kind: Kind,
    pub is_error: bool,
    is_crash: bool,
    /// It couldn't start and says that this cost nothing.
    pub is_free: bool,
    /// What went wrong with the last request, in Claude Code's word for it.
    fault: Option<String>,
    /// What the service answered to it, as a status of HTTP.
    status: Option<u64>,
    pub turns: Option<u64>,
    /// Of this result alone.
    pub tokens: Option<UsedTokens>,
    /// Of the whole conversation so far.
    pub micro_dollars: Option<u64>,
    pub answer: Option<Value>,
    /// What the agent said last, or what went wrong.
    pub words: Words,
}

impl Outcome {
    pub fn read(event: &Value, fault: Option<Fault>) -> Self {
        let is_bad_login = event["api_error_status"] == 401
            || event["startup_failure_reason"] == "gateway_signin_required";
        // After a crash the numbers may be zero, whatever was used up.
        let is_crash = event["subtype"] == "error_during_execution";
        let known = |number: &u64| !(is_crash && *number == 0);
        let price = event["total_cost_usd"].as_f64().and_then(micro_dollars);
        let kind = kind(event);
        let has_no_turn = event["num_turns"].as_u64() == Some(0);
        // It can be there without a value.
        let answer = Some(&event["structured_output"]).filter(|answer| !answer.is_null());
        Self {
            is_free: matches!(kind, Kind::NoStart { .. }) && has_no_turn && price == Some(0),
            kind,
            is_error: event["is_error"] == true,
            is_crash,
            fault: if is_bad_login {
                Some(BAD_LOGIN.into())
            } else if event["terminal_reason"] == PROMPT_TOO_LONG {
                Some(PROMPT_TOO_LONG.into())
            } else {
                fault.map(|fault| fault.kind)
            },
            status: event["api_error_status"].as_u64(),
            turns: event["num_turns"].as_u64().filter(known),
            tokens: tokens(&event["usage"]).filter(|used| known(&used.all)),
            micro_dollars: price.filter(known),
            answer: answer.map(shown),
            words: words(event),
        }
    }

    /// Whether the program ended by itself with this code, so that it saved
    /// what it had to. After an error that is 1.
    pub fn is_normal_end(&self, code: Option<i32>) -> bool {
        !self.is_crash && code == Some(i32::from(self.is_error))
    }

    pub fn judge(&self, limit: Option<Limit>, wants_answer: bool) -> StepEnd {
        match self.kind {
            Kind::Success | Kind::Tool if wants_answer && self.answer.is_none() => {
                wrong_form(NO_ANSWER)
            }
            Kind::Tool if !wants_answer => cut(),
            Kind::Success | Kind::Tool => StepEnd::Done(Yield::Nothing),
            Kind::Refused => model_refused(),
            Kind::Cut => cut(),
            Kind::Idle => IDLE.end(NAME),
            Kind::MaxTurns => StepEnd::Limit(LimitKind::Turns),
            Kind::MaxBudget => StepEnd::Limit(LimitKind::Price),
            Kind::NoAnswer => wrong_form(NO_ANSWER),
            Kind::NoStart { .. } | Kind::Error => self.error(limit),
        }
    }

    fn error(&self, limit: Option<Limit>) -> StepEnd {
        let fault = self.fault.as_deref();
        if let Some(end) = explain(fault, &self.words.text(), limit) {
            return end;
        }
        if let Kind::NoStart { again } = self.kind {
            return failed(
                format!("{NAME} couldn't start, its own words say why"),
                again,
            );
        }
        // It has no word of its own for most requests that the service refuses.
        let fault = match fault {
            None | Some("unknown") if self.status == Some(400) => Some("invalid_request"),
            fault => fault,
        };
        let reason = match fault {
            Some("model_not_found") => UNKNOWN_MODEL,
            Some("account_on_hold") => Reason::once("can't work, because your account is on hold"),
            // Also if the plan has ended or wasn't paid, and only its words tell which.
            Some("oauth_org_not_allowed") => {
                Reason::once("can't use your Claude plan, its own words say why")
            }
            // The field of the request that says how hard the model thinks.
            Some("invalid_request") if self.words.text().contains("output_config.effort") => {
                BAD_LEVEL
            }
            Some("invalid_request") => BAD_REQUEST,
            Some(PROMPT_TOO_LONG) => TOO_LONG,
            Some("max_output_tokens") => CUT_OFF,
            Some("cloud_credential_error") => Reason::once("found no login for your cloud"),
            Some("server_error" | "overloaded" | "rate_limit") => SERVICE_PROBLEM,
            _ => UNKNOWN,
        };
        reason.end(NAME)
    }
}

fn kind(event: &Value) -> Kind {
    match event["subtype"].as_str() {
        // It also comes with errors. Only a clear word that there was none counts.
        Some("success") if event["is_error"] == false => success(event),
        // It calls this an error, though the service answered.
        Some("success") if event["stop_reason"] == "refusal" => Kind::Refused,
        Some("error_max_turns") => Kind::MaxTurns,
        Some("error_max_budget_usd") => Kind::MaxBudget,
        Some("error_max_structured_output_retries") => Kind::NoAnswer,
        _ if event["startup_failure_reason"].is_null() => Kind::Error,
        _ => Kind::NoStart {
            // These need the network or another program for a moment.
            again: matches!(
                event["startup_failure_reason"].as_str(),
                Some(
                    "org_verify_failed"
                        | "remote_settings_required_unavailable"
                        | "org_config_required_unavailable"
                        | "worktree_unverified"
                )
            ),
        },
    }
}

/// Even without an error, the agent may not have done its work. Only what is
/// known as a good end counts, since a new version can bring other words.
fn success(event: &Value) -> Kind {
    let stop = &event["stop_reason"];
    let reason = &event["terminal_reason"];
    if stop == "refusal" {
        return Kind::Refused;
    }
    if event["num_turns"] == 0 {
        return Kind::Idle;
    }
    // Older versions don't give the reason.
    let is_complete = reason.is_null() || reason == "completed";
    if !is_complete || !event["num_turns"].is_u64() {
        return Kind::Cut;
    }
    match stop.as_str() {
        Some("end_turn" | "stop_sequence") => Kind::Success,
        Some("tool_use") => Kind::Tool,
        None if stop.is_null() => Kind::Success,
        _ => Kind::Cut,
    }
}

fn cut() -> StepEnd {
    CUT_OFF.end(NAME)
}

/// An error has a list of texts instead of one.
fn words(event: &Value) -> Words {
    let mut words = Words::of(event["result"].as_str().unwrap_or_default());
    for error in event["errors"].as_array().into_iter().flatten() {
        words.add(error.as_str().unwrap_or_default());
    }
    words
}

/// All that went through the model in this run.
pub(super) fn tokens(usage: &Value) -> Option<UsedTokens> {
    let counts = [
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
        "output_tokens",
    ]
    .map(|name| usage[name].as_u64());
    let all = counts.into_iter().flatten().reduce(u64::saturating_add)?;
    let cached = Some(counts[2].unwrap_or(0));
    Some(UsedTokens { all, cached })
}
