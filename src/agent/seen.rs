//! How a step ended, by what its program wrote. For the programs that tell in an event of its
//! own that all work is over: Codex, Copilot CLI and Antigravity CLI.

use serde_json::Value;

use super::answer;
use super::ending::{NO_ANSWER, wrong_form};
use crate::domain::work::{LimitKind, StepEnd, Yield};

/// How far the output of a program is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum StepOutput {
    Open,
    /// The last event was the end of all work.
    Complete,
    /// A line that nobody can read came since then.
    Unreadable,
}

/// What was seen of a step, once its program is gone.
pub(super) struct SeenStep<'a> {
    /// What the program is called.
    pub name: &'static str,
    /// How it ran in another way than we asked for.
    pub strange: Option<&'a str>,
    /// The limit that we hold ourselves.
    pub limit: Option<LimitKind>,
    /// What went wrong, unless the agent went on since.
    pub fault: Option<StepEnd>,
    pub output: StepOutput,
    /// The program ended all work, but the agent did nothing. This counts more than `code`.
    pub is_idle: bool,
    /// `None` if a signal ended the program.
    pub code: Option<i32>,
    /// What to say of a program that ended all work, but not with the code 0. Follows its name.
    pub bad_code: &'static str,
    /// The JSON Schema of the answer, if there has to be one.
    pub shape: Option<&'a Value>,
    /// What the agent said last, to find the answer in it.
    pub last_text: Option<&'a str>,
}

impl SeenStep<'_> {
    /// With the answer, if there has to be one and the step is done.
    pub fn end(self) -> (StepEnd, Option<Value>) {
        if let Some(end) = self.failure() {
            return (end, None);
        }
        let Some(shape) = self.shape else {
            return (StepEnd::Done(Yield::Nothing), None);
        };
        match self.last_text.map(|text| answer::check(text, shape)) {
            Some(Ok(answer)) => (StepEnd::Done(Yield::Nothing), Some(answer)),
            Some(Err(why)) => (wrong_form(&why), None),
            None => (wrong_form(NO_ANSWER), None),
        }
    }

    /// The first that is true counts, since it says best what helps.
    fn failure(&self) -> Option<StepEnd> {
        if let Some(why) = self.strange {
            let why = why.into();
            return Some(StepEnd::Failed { why, again: false });
        }
        if let Some(limit) = self.limit {
            return Some(StepEnd::Limit(limit));
        }
        if self.fault.is_some() {
            return self.fault.clone();
        }
        let with_code = self.code.map(|code| format!(" (exit code {code})"));
        let with_code = with_code.unwrap_or_default();
        let why = match self.output {
            StepOutput::Unreadable => {
                format!("wrote a line that cruisectl can't read, and then no result{with_code}")
            }
            StepOutput::Open => format!("stopped without a result{with_code}"),
            StepOutput::Complete if self.is_idle => "ended without doing anything".into(),
            StepOutput::Complete if self.code != Some(0) => format!("{}{with_code}", self.bad_code),
            StepOutput::Complete => return None,
        };
        let why = format!("{} {why}", self.name);
        Some(StepEnd::Failed { why, again: true })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each of these is true at the same time, and is taken away once it was told.
    #[test]
    fn what_helps_best_is_told_first() {
        let mut strange = Some("It used another tool");
        let mut limit = Some(LimitKind::Turns);
        let mut fault = Some(StepEnd::Unreachable);
        let mut output = StepOutput::Unreadable;
        let mut is_idle = true;
        let mut code = Some(1);
        let shape = serde_json::json!({"type": "object"});
        let mut told = Vec::new();
        while told.len() < 8 {
            let seen = SeenStep {
                name: "It",
                strange,
                limit,
                fault: fault.clone(),
                output,
                is_idle,
                code,
                bad_code: "failed",
                shape: Some(&shape),
                last_text: Some("{}"),
            };
            let (end, answer) = seen.end();
            assert_eq!(answer.is_some(), matches!(end, StepEnd::Done(_)));
            match &end {
                StepEnd::Failed { again: false, .. } => strange = None,
                StepEnd::Limit(_) => limit = None,
                StepEnd::Unreachable => fault = None,
                _ if output == StepOutput::Unreadable => output = StepOutput::Open,
                _ if output == StepOutput::Open => output = StepOutput::Complete,
                _ if is_idle => is_idle = false,
                _ => code = Some(0),
            }
            told.push(end);
        }
        let failed = |why: &str, again| StepEnd::Failed {
            why: format!("It {why}"),
            again,
        };
        let expected = [
            failed("used another tool", false),
            StepEnd::Limit(LimitKind::Turns),
            StepEnd::Unreachable,
            failed(
                "wrote a line that cruisectl can't read, and then no result (exit code 1)",
                true,
            ),
            failed("stopped without a result (exit code 1)", true),
            failed("ended without doing anything", true),
            failed("failed (exit code 1)", true),
            StepEnd::Done(Yield::Nothing),
        ];
        assert!(told == expected, "{told:?}");
    }
}
