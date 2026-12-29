//! Claude Code.
//!
//! Where a company gives everybody the same MCP servers through a
//! `managed-mcp.json`, Claude Code refuses `--strict-mcp-config` and ends at once.
//! So the runner looks at the settings of a company first.

mod command;
mod company;
mod events;
mod fault;
mod refused;
mod result;
mod start;
mod terminal;

use std::time::Duration;

use jiff::Timestamp;

use super::agents::Known;
use super::doing::Doing;
use super::program::Program;
use super::used::{UsedTokens, sum};
use super::words::Words;
use super::{AgentEnd, PriceOf, Rights, Sign, StepJob};
use crate::domain::work::{AgentNow, Conversation, Spent, StepEnd};
use command::command;
use company::COMPANY;
pub(super) use fault::is_usage_limit;
use fault::{Fault, Limit};
use refused::Refused;
use result::Outcome;

pub(super) const KNOWN: Known = Known {
    terminal: &terminal::Terminal,
    agent: Ok(&start::ClaudeAgent),
};

const NAME: &str = "Claude Code";
/// What it says about a conversation that it doesn't have.
const LOST: &str = "No conversation found with session ID";

/// What came after the last result and needs another one.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rest {
    Nothing,
    Work,
    /// A line that nobody can read. It could have been a result.
    Unreadable,
}

/// Reads what one run of Claude Code writes, and remembers what its end needs.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a fact of its own, and any of them go together"
)]
pub(crate) struct Claude {
    now: fn() -> Timestamp,
    rights: Rights,
    conversation: Conversation,
    /// Whether the job asks for an answer in a certain form.
    wants_answer: bool,
    /// It has told how it runs, and that is what we asked for.
    has_begun: bool,
    /// It counts on when a conversation goes on. Older versions begin at zero.
    counts_on: bool,
    /// The agent has said something, so the conversation exists.
    has_answered: bool,
    /// It has done anything at all, so it knew its conversation.
    has_gone_on: bool,
    /// How it runs in another way than we asked for.
    strange: Option<String>,
    rest: Rest,
    /// What went wrong with the last request, unless the agent went on since.
    fault: Option<Fault>,
    /// The same for a limit.
    limit: Option<Limit>,
    refused: Refused,
    words: Words,
    /// The last answer of the model. It comes in several lines, which all have its ID.
    message: Option<String>,
    /// So many answers there were so far. The program itself counts them only at its end.
    turns: u64,
    doing: Doing,
    /// Of all results.
    tokens: Option<UsedTokens>,
    /// Of the answers since the last result. If the step is cut off, no result comes, and
    /// nothing else tells them. They have only the first tokens of each answer itself.
    told: Option<UsedTokens>,
    /// A run can have several results. Only the last one says how it ended.
    outcome: Option<Outcome>,
}

impl Claude {
    pub fn new(job: &StepJob) -> Self {
        Self {
            now: Timestamp::now,
            rights: job.rights,
            conversation: job.conversation,
            wants_answer: job.shape.is_some(),
            has_begun: false,
            counts_on: false,
            has_answered: false,
            has_gone_on: false,
            strange: None,
            rest: Rest::Nothing,
            fault: None,
            limit: None,
            refused: Refused::default(),
            words: Words::default(),
            message: None,
            turns: 0,
            doing: Doing::default(),
            tokens: None,
            told: None,
            outcome: None,
        }
    }

    fn step_end(&self, code: Option<i32>) -> StepEnd {
        if let Some(why) = &self.strange {
            return failed(why.clone(), false);
        }
        let Some(outcome) = self.last() else {
            return self.without_result(code);
        };
        let end = outcome.judge(self.limit, self.wants_answer);
        if !matches!(end, StepEnd::Done(_)) {
            return end;
        }
        if !self.has_begun {
            let why = format!("{NAME} didn't say which tools and servers it uses");
            return failed(why, true);
        }
        if code != Some(0) {
            let why = format!("{NAME} gave a result, but then failed{}", with_code(code));
            return failed(why, true);
        }
        end
    }

    /// The last fault or limit may still explain it.
    fn without_result(&self, code: Option<i32>) -> StepEnd {
        let text = self.fault.as_ref().map(|fault| fault.text.as_str());
        let kind = self.fault.as_ref().map(|fault| fault.kind.as_str());
        let explained = fault::explain(kind, text.unwrap_or_default(), self.limit);
        explained.unwrap_or_else(|| {
            let code = with_code(code);
            let why = if self.rest == Rest::Unreadable {
                format!("{NAME} wrote a line that cruisectl can't read, and then no result{code}")
            } else {
                format!("{NAME} stopped without a result{code}")
            };
            failed(why, true)
        })
    }

    /// The result that ended the run, unless something came after it.
    fn last(&self) -> Option<&Outcome> {
        let outcome = self.outcome.as_ref();
        outcome.filter(|_| self.rest == Rest::Nothing)
    }

    /// It couldn't start. Once the agent has done something, nothing in the output can prove
    /// that any more.
    fn has_not_begun(&self) -> bool {
        !self.has_answered && !self.has_gone_on && self.last().is_some_and(|one| one.is_free)
    }

    /// When a conversation goes on, the price in the result isn't that of this
    /// step. A work goes on with any conversation that had a turn, but if a
    /// login or a start failed, there may be none in spite of the number.
    fn spent(&self, took: Duration) -> Spent {
        if self.has_not_begun() {
            return Spent::NO_AGENT;
        }
        let turns = self.outcome.as_ref().and_then(|one| one.turns);
        // A step that is cut off has no result.
        let turns = turns.or((self.turns > 0).then_some(self.turns));
        let price = self.last().and_then(|one| one.micro_dollars);
        let price = price.filter(|_| !self.conversation.is_started);
        let used = sum(self.tokens, self.told);
        Spent {
            seconds: took.as_secs(),
            turns: turns.filter(|_| self.has_answered),
            tokens: used.map(|used| used.all),
            cached: used.and_then(|used| used.cached),
            micro_dollars: price,
            is_price_complete: price.is_some(),
            unpriced: None,
        }
    }
}

impl Program for Claude {
    fn read(&mut self, line: &[u8]) -> Vec<Sign> {
        events::read(self, line)
    }

    fn now(&self) -> AgentNow {
        AgentNow {
            act: self.doing.act(),
            turns: (self.turns > 0).then_some(self.turns),
            ..AgentNow::default()
        }
    }

    fn end(&self, code: Option<i32>, took: Duration) -> AgentEnd {
        let last = self.outcome.as_ref().map(|outcome| &outcome.words);
        let words = last.filter(|words| !words.is_empty());
        let end = self.step_end(code);
        let answer = self.outcome.as_ref().and_then(|one| one.answer.clone());
        let total = self.last().and_then(|one| one.micro_dollars);
        AgentEnd {
            answer: answer.filter(|_| matches!(end, StepEnd::Done(_))),
            end,
            conversation_micro_dollars: total.filter(|_| self.counts_on),
            is_total_saved: self.last().is_some_and(|one| one.is_normal_end(code)),
            words: self
                .strange
                .as_deref()
                .map_or_else(|| words.unwrap_or(&self.words).text(), events::advice),
            refused: self.refused.list(),
            spent: self.spent(took),
            price_of: if self.has_not_begun() {
                PriceOf::Step
            } else {
                PriceOf::Conversation
            },
            is_conversation_lost: false,
            left_out: Vec::new(),
            blocked: Vec::new(),
            about_login: None,
            is_memory_open: false,
            out_of_memory: None,
        }
    }

    /// Only the program itself can say it, in its errors or in a result that is
    /// one. The words of the agent don't count.
    fn has_lost(&self, errors: &str) -> bool {
        let result = self.last().filter(|outcome| outcome.is_error);
        let result = result.is_some_and(|outcome| outcome.words.text().contains(LOST));
        let is_going_on = self.conversation.is_started && !self.has_gone_on;
        is_going_on && (result || errors.contains(LOST))
    }
}

fn failed(why: impl Into<String>, again: bool) -> StepEnd {
    let why = why.into();
    StepEnd::Failed { why, again }
}

fn with_code(code: Option<i32>) -> String {
    code.map(|code| format!(" (exit code {code})"))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
