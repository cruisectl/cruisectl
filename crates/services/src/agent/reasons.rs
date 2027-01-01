//! Why a step of an agent failed, for the user. The same failure has the same words with every
//! program, and the same answer to whether another try can help.

use crate::domain::work::StepEnd;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Reason {
    /// Follows the name of the program.
    why: &'static str,
    /// Whether another try can work.
    again: bool,
}

pub(super) const TOO_LONG: Reason =
    Reason::once("stopped, because the conversation got too long for the model");
pub(super) const BAD_LEVEL: Reason =
    Reason::once("can't use this model with the thinking level in your settings");
pub(super) const BAD_MODEL: Reason = Reason::once("can't use the model in your settings");
pub(super) const UNKNOWN_MODEL: Reason = Reason::once("doesn't know the model in your settings");
pub(super) const BAD_REQUEST: Reason = Reason::once("sent a request that was refused");
pub(super) const TASK_REFUSED: Reason =
    Reason::once("got no answer, because the model refused this task");
pub(super) const BLOCKED: Reason =
    Reason::again("got no answer, because its service has blocked it");
pub(super) const SERVICE_PROBLEM: Reason =
    Reason::again("got no answer, because its service has a problem");
pub(super) const CUT_OFF: Reason = Reason::again("stopped before the agent was done");
pub(super) const IDLE: Reason = Reason::again("ended without doing anything");
pub(super) const UNKNOWN: Reason = Reason::again("stopped with an error");

/// Follows the name of a program that has said that all went well, and then ended with a code that
/// says otherwise.
pub(super) const FAILED_AFTER_RESULT: &str = "gave a result, but then failed";

impl Reason {
    /// Every other try would end the same way.
    pub const fn once(why: &'static str) -> Self {
        Self { why, again: false }
    }

    /// The next try can work.
    pub const fn again(why: &'static str) -> Self {
        Self { why, again: true }
    }

    pub fn end(self, program: &str) -> StepEnd {
        failed(format!("{program} {}", self.why), self.again)
    }
}

pub(super) fn failed(why: impl Into<String>, again: bool) -> StepEnd {
    let why = why.into();
    StepEnd::Failed { why, again }
}

/// Why a step has ended, with what the user can do. A question of the work has no room for that.
pub(super) fn not_allowed(program: &str, why: &str) -> String {
    format!(
        "{why}, and cruisectl doesn't allow that in this step. Update cruisectl. If that doesn't \
         help, ask whoever manages {program} on this computer."
    )
}

/// The program ended before it has said how its step went.
pub(super) fn no_result(program: &str, is_unreadable: bool, code: Option<i32>) -> StepEnd {
    let how = if is_unreadable {
        "wrote a line that cruisectl can't read, and then no result"
    } else {
        "stopped without a result"
    };
    failed(format!("{program} {how}{}", with_code(code)), true)
}

pub(super) fn failed_after_result(program: &str, code: Option<i32>) -> StepEnd {
    let code = with_code(code);
    failed(format!("{program} {FAILED_AFTER_RESULT}{code}"), true)
}

/// For a program that says it in a result, and not as an error.
pub(super) fn model_refused() -> StepEnd {
    failed("The model refused this task", false)
}

pub(super) fn with_code(code: Option<i32>) -> String {
    code.map_or_else(String::new, |code| format!(" (exit code {code})"))
}
