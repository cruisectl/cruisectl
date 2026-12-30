//! `OpenCode` 2, with a key of the user for one service.
//!
//! It never says with which tools and servers it runs, so that can't be checked at the
//! start: a tool that we didn't allow is only noticed once it was used. It also has no
//! limit for the price, and at its limit for the turns it ends as if all was done. So
//! we count both. When a conversation gets too long, it lets the model sum it up and says
//! nothing about the price of that. So we ask for the price of the whole conversation
//! before and after a step.

mod command;
mod company;
mod events;
mod fault;
mod home;
mod key;
mod live;
mod local;
mod only;
mod service;
mod session;
mod start;
mod terminal;

use std::time::Duration;

use jiff::Timestamp;
use serde_json::Value;

use super::agents::Known;
use super::answer;
use super::ending::{NO_ANSWER, micro_dollars, wrong_form};
use super::program::Program;
use super::used::UsedTokens;
use super::words::Words;
use super::{AgentEnd, PriceOf, Rights, Sign, StepJob};
use crate::domain::work::{Act, AgentNow, LimitKind, Spent, StepEnd, Yield};
use command::{environment, session_of};
#[cfg(test)]
pub(super) use company::FORBIDDEN;
use fault::Fault;
use home::KEY;
pub(super) use local::Local;
use local::Source;
pub use local::{local_model, quiet_here};
use only::NO_OTHERS;
use service::Service;
use session::Total;

pub(super) const KNOWN: Known = Known {
    terminal: &terminal::Terminal,
    agent: Ok(&start::OpenCodeAgent),
};

const NAME: &str = "OpenCode";

/// What a step has used up as its conversation says it, with the summaries.
#[derive(Clone, Copy)]
enum Count {
    Unknown,
    /// It may have paid for something that it could not save any more.
    AtLeast(Total),
    All(Total),
}

/// Reads what one run of `OpenCode` writes, and remembers what its end needs.
pub(crate) struct OpenCode {
    now: fn() -> Timestamp,
    rights: Rights,
    service: Service,
    model: String,
    /// The JSON Schema of the answer, if there has to be one.
    shape: Option<Value>,
    most_turns: u64,
    most_micro_dollars: Option<u64>,
    /// The message of the turn that runs, or the last one.
    turn: Option<String>,
    turns: u64,
    ended_turns: u64,
    /// It tells of a tool only when that has ended.
    act: Option<Act>,
    /// The agent has said or done something, so the conversation exists.
    has_answered: bool,
    /// How the last turn ended, unless something came after it.
    reason: Option<String>,
    /// A line that nobody can read came after the last turn.
    is_unreadable: bool,
    /// The agent is done, but this still runs.
    waits_for: Option<String>,
    /// How it runs in another way than we asked for.
    strange: Option<String>,
    /// The limit that we hold ourselves.
    over: Option<LimitKind>,
    /// What went wrong, unless the agent went on since.
    fault: Option<Fault>,
    refused: Vec<String>,
    /// All that the agent said.
    words: Words,
    /// Only in the last turn.
    last_words: Words,
    /// The same as it came, to find the answer in it. `None` if a part of it got lost.
    last_text: Option<String>,
    tokens: Option<UsedTokens>,
    micro_dollars: Option<u64>,
    /// Some turn has no known price.
    is_price_open: bool,
    count: Count,
}

impl OpenCode {
    /// The reason has the form of the one in [`StepEnd::Failed`].
    pub fn new(job: &StepJob) -> Result<Self, String> {
        let model = job.choice.model.clone();
        let model = model.ok_or_else(|| format!("The settings name no model for {NAME}"))?;
        let service = Service::of(&model)?;
        // A model on this computer costs nothing, so no money can be too little for it.
        let dollars = job.limits.dollars.filter(|_| !service.is_local());
        Ok(Self {
            now: Timestamp::now,
            rights: job.rights,
            service,
            model,
            shape: job.shape.clone(),
            // Zero could mean that there is no limit.
            most_turns: job.limits.turns.max(1).into(),
            // One that is no price allows nothing.
            most_micro_dollars: dollars.map(|most| micro_dollars(most).unwrap_or(0)),
            turn: None,
            turns: 0,
            ended_turns: 0,
            act: None,
            has_answered: false,
            reason: None,
            is_unreadable: false,
            waits_for: None,
            strange: None,
            over: None,
            fault: None,
            refused: Vec::new(),
            words: Words::default(),
            last_words: Words::default(),
            last_text: Some(String::new()),
            tokens: None,
            micro_dollars: None,
            is_price_open: false,
            count: Count::Unknown,
        })
    }

    /// What the whole step has used up, once nothing of it runs any more.
    fn count(&mut self, count: Count) {
        self.count = count;
    }

    fn step_end(&self, code: Option<i32>, answer: Option<&Result<Value, String>>) -> StepEnd {
        if let Some(why) = &self.strange {
            return failed(why.clone(), false);
        }
        if let Some(limit) = self.over {
            return StepEnd::Limit(limit);
        }
        if let Some(fault) = &self.fault {
            return fault.end(&self.service);
        }
        let with_code = code
            .map(|code| format!(" (exit code {code})"))
            .unwrap_or_default();
        match self.reason.as_deref() {
            Some("stop") => {}
            Some("content-filter") => return failed("The model refused this task", false),
            Some(_) => return failed(format!("{NAME} stopped before the agent was done"), true),
            None if self.is_unreadable => {
                let why = format!(
                    "{NAME} wrote a line that cruisectl can't read, and then no result{with_code}"
                );
                return failed(why, true);
            }
            None => {
                return failed(format!("{NAME} stopped without a result{with_code}"), true);
            }
        }
        if !self.has_answered {
            return failed(format!("{NAME} ended without doing anything"), true);
        }
        if code != Some(0) {
            let why = format!("{NAME} gave a result, but then failed{with_code}");
            return failed(why, true);
        }
        if self.shape.is_some() && self.last_text.is_none() {
            return failed("A part of the agent's answer could not be read", true);
        }
        match answer {
            Some(Err(why)) => wrong_form(why),
            None if self.shape.is_some() => wrong_form(NO_ANSWER),
            _ => StepEnd::Done(Yield::Nothing),
        }
    }

    fn spent(&self, code: Option<i32>, took: Duration) -> Spent {
        let (total, is_all) = match self.count {
            Count::Unknown => (None, false),
            Count::AtLeast(total) => (Some(total), false),
            Count::All(total) => (Some(total), true),
        };
        let all = total.and_then(|total| micro_dollars(total.dollars));
        // It says zero if it doesn't know the price of the model.
        let all = all.filter(|all| *all > 0 || self.micro_dollars.is_some());
        // Each turn was rounded.
        let has_all = |all: u64| all.saturating_add(self.turns) >= self.micro_dollars.unwrap_or(0);
        let is_complete = !self.is_price_open
            && is_all
            // The same if a signal ended it, which a shell tells by such a code.
            && code.is_some_and(|code| code < 128)
            && self.ended_turns == self.turns
            && all.is_some_and(has_all);
        let told = total.map(|total| total.tokens).filter(|told| told.all > 0);
        let used = self.tokens.into_iter().chain(told);
        let used = used.reduce(|one, other| if other.all > one.all { other } else { one });
        let (micro_dollars, is_price_complete) = if self.service.is_local() {
            (Some(0), true)
        } else {
            (self.micro_dollars.max(all), is_complete)
        };
        Spent {
            seconds: took.as_secs(),
            turns: self.has_answered.then_some(self.turns),
            tokens: used.map(|used| used.all),
            cached: used.and_then(|used| used.cached),
            micro_dollars,
            is_price_complete,
            unpriced: None,
        }
    }
}

impl Program for OpenCode {
    fn read(&mut self, line: &[u8]) -> Vec<Sign> {
        events::read(self, line)
    }

    fn now(&self) -> AgentNow {
        let price = self.micro_dollars.filter(|_| !self.is_price_open);
        AgentNow {
            act: self.act,
            turns: (self.turns > 0).then_some(self.turns),
            tokens: self.tokens.map(|used| used.all),
            cached: self.tokens.and_then(|used| used.cached),
            micro_dollars: if self.service.is_local() {
                Some(0)
            } else {
                price
            },
        }
    }

    fn end(&self, code: Option<i32>, took: Duration) -> AgentEnd {
        let shape = self.shape.as_ref();
        let answer = shape.zip(self.last_text.as_ref());
        let answer = answer.map(|(shape, text)| answer::check(text, shape));
        let end = self.step_end(code, answer.as_ref());
        let answer = answer.and_then(Result::ok);
        let list = shape.zip(self.last_text.as_ref());
        let list = list.and_then(|(shape, text)| answer::in_words(text, shape));
        let said = match list {
            Some(list) => Words::of(&list),
            None if self.last_words.is_empty() => self.words.clone(),
            None => self.last_words.clone(),
        };
        let words = match (&self.strange, &self.fault) {
            (Some(why), _) => events::advice(why),
            (None, Some(fault)) if self.over.is_none() => fault.words.clone(),
            _ => said.text(),
        };
        let words = match &self.waits_for {
            Some(title) if code != Some(0) => format!(
                "The agent was done, but {NAME} went on waiting for something that the agent had \
                 left running: {title}\n\n{words}"
            ),
            _ => words,
        };
        AgentEnd {
            answer: answer.filter(|_| matches!(end, StepEnd::Done(_))),
            words,
            refused: self.refused.clone(),
            spent: self.spent(code, took),
            price_of: PriceOf::Step,
            ..AgentEnd::only(end)
        }
    }

    /// It would silently begin a new one. So we look for ourselves, before the start.
    fn has_lost(&self, _errors: &str) -> bool {
        false
    }
}

fn failed(why: impl Into<String>, again: bool) -> StepEnd {
    let why = why.into();
    StepEnd::Failed { why, again }
}

/// The answer in this last message, for the tests of those who make the forms.
#[cfg(test)]
pub(crate) fn opencode_answer(text: &str, shape: &Value) -> Result<Value, String> {
    answer::check(text, shape)
}

#[cfg(test)]
mod tests;
