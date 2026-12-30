//! What Gemini CLI writes while it does a step by itself: one event as JSON in each line. New
//! kinds of events come with new versions, so those that we don't know are skipped.

use std::collections::HashMap;
use std::mem;
use std::time::Duration;

use serde_json::Value;

use super::fault::Fault;
use super::settings::tools;
use super::{NAME, failed};
use crate::agent::answer;
use crate::agent::doing::Doing;
use crate::agent::ending::{NO_ANSWER, wrong_form};
use crate::agent::lines::MOST_LINE;
use crate::agent::program::Program;
use crate::agent::used::{UsedTokens, sum};
use crate::agent::words::{Words, identifier, name};
use crate::agent::{AgentEnd, PriceOf, Sign, StepJob};
use crate::domain::work::{AgentNow, LimitKind, Spent, StepEnd, Yield};

/// More would help nobody.
const MOST_REFUSED: usize = 50;
/// In bytes, for the name of a tool in a question.
const MOST_NAME: usize = 40;
/// What it calls the end at its limit for the turns, which we set.
const NO_TURNS_LEFT: &str = "FatalTurnLimitedError";
/// Somebody else has ended it.
const STOPPED: &str = "FatalCancellationError";
/// It ends with this if it can't read the conversation.
const NOT_READ: i32 = 42;

/// How far its output is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Open,
    /// The last event was the end of all work.
    Complete,
    /// The same, at the limit for the turns.
    Limited,
    /// A line that nobody can read came since then.
    Unreadable,
}

/// Reads what one run of Gemini CLI writes, and remembers what its end needs.
///
/// It never tells a price, so nothing here holds a limit for the money.
pub(crate) struct Gemini {
    /// The JSON Schema of the answer, if there has to be one.
    shape: Option<Value>,
    /// All that it may use.
    tools: Vec<&'static str>,
    /// It should go on with a conversation, and hasn't named it yet. So maybe it can't read it.
    is_unread: bool,
    /// Answers of the model.
    turns: u64,
    /// The next word or tool belongs to a new answer.
    is_answered: bool,
    /// The tools that still run, by their ID.
    begun: HashMap<String, String>,
    doing: Doing,
    state: State,
    /// How it runs in another way than we asked for.
    strange: Option<String>,
    /// What went wrong, unless the agent went on since.
    fault: Option<Fault>,
    refused: Vec<String>,
    /// What it says comes in pieces. These aren't shown yet.
    pieces: String,
    /// There were more pieces than anybody needs.
    is_cut: bool,
    /// All that the agent said.
    words: Words,
    last_words: Words,
    /// The same as it came, to find the answer in it. `None` if it got lost.
    last_text: Option<String>,
    tokens: Option<UsedTokens>,
}

impl Gemini {
    pub fn new(job: &StepJob) -> Self {
        Self {
            shape: job.shape.clone(),
            tools: tools(job.rights).collect(),
            is_unread: job.conversation.is_started,
            turns: 0,
            is_answered: true,
            begun: HashMap::new(),
            doing: Doing::default(),
            state: State::Open,
            strange: None,
            fault: None,
            refused: Vec::new(),
            pieces: String::new(),
            is_cut: false,
            words: Words::default(),
            last_words: Words::default(),
            last_text: None,
            tokens: None,
        }
    }

    /// Has the tokens from another place, which only count if it didn't tell them itself, as
    /// when it was ended. `owed` is what steps before it took without telling anybody.
    pub fn measure(&mut self, used: Option<UsedTokens>, owed: Option<UsedTokens>) {
        self.tokens = sum(self.tokens.or(used), owed);
    }

    /// Whether going on with the conversation would fail each time. `code` is there if
    /// Gemini CLI has ended by itself.
    pub fn is_stuck(&self, code: Option<i32>) -> bool {
        let is_unread = self.is_unread && code == Some(NOT_READ);
        is_unread || self.fault.as_ref().is_some_and(Fault::is_too_long)
    }

    /// The model has said or asked for something.
    fn answers(&mut self) {
        if mem::take(&mut self.is_answered) {
            self.turns += 1;
        }
        self.state = State::Open;
        self.fault = None;
    }

    /// Takes a piece of what the agent says. It is shown once all of it is there.
    fn hear(&mut self, piece: &str) {
        self.answers();
        if self.pieces.len() + piece.len() <= MOST_LINE {
            self.pieces.push_str(piece);
        } else {
            self.is_cut = true;
        }
    }

    /// The agent has said all that it wanted to say here.
    fn say(&mut self) -> Option<Sign> {
        let text = mem::take(&mut self.pieces);
        let is_cut = mem::take(&mut self.is_cut);
        if text.trim().is_empty() {
            return None;
        }
        let shape = self.shape.as_ref();
        let list = shape.and_then(|shape| answer::in_words(&text, shape));
        self.last_words = Words::of(list.as_deref().unwrap_or(&text));
        let shown = self.words.add(&text);
        self.last_text = (!is_cut).then_some(text);
        (!shown.is_empty()).then_some(Sign::Words(shown))
    }

    fn begin(&mut self, event: &Value) -> Vec<Sign> {
        let mut signs: Vec<_> = self.say().into_iter().collect();
        self.answers();
        let tool = event["tool_name"].as_str().unwrap_or_default();
        let id = event["tool_id"].as_str().unwrap_or_default();
        self.begun.insert(id.into(), tool.into());
        self.doing.begin(id, tool);
        signs.push(Sign::Tool(name(tool)));
        signs
    }

    fn finish(&mut self, event: &Value) -> Sign {
        self.is_answered = true;
        let id = event["tool_id"].as_str().unwrap_or_default();
        self.doing.end(id);
        // Its start was in a line that nobody could read, such as one with a large file.
        let Some(tool) = self.begun.remove(id) else {
            return Sign::Alive;
        };
        let is_allowed = self.tools.contains(&&*tool);
        // The model can ask for any name. Only one that did something is wrong.
        if !is_allowed && event["status"] != "error" {
            return self.is_strange(&tool);
        }
        let kind = event["error"]["type"].as_str().unwrap_or_default();
        let is_refused =
            !is_allowed || matches!(kind, "policy_violation" | "path_not_in_workspace");
        let entry = name(&tool);
        if is_refused && self.refused.len() < MOST_REFUSED && !self.refused.contains(&entry) {
            self.refused.push(entry);
        }
        Sign::Alive
    }

    fn is_strange(&mut self, tool: &str) -> Sign {
        // A repo may have chosen the name, so it can't become a sentence.
        let tool = identifier(tool, MOST_NAME);
        let tool = if tool.is_empty() { "?" } else { &tool };
        let why = format!("{NAME} used the tool \"{tool}\"");
        let sign = Sign::Strange(advice(&why));
        self.strange.get_or_insert(why);
        sign
    }

    /// The last event of a run.
    fn close(&mut self, event: &Value) -> Vec<Sign> {
        let mut signs: Vec<_> = self.say().into_iter().collect();
        self.state = State::Complete;
        let stats = &event["stats"];
        self.tokens = stats["total_tokens"].as_u64().map(|all| UsedTokens {
            all,
            cached: stats["cached"].as_u64(),
        });
        if event["status"] == "success" {
            self.fault = self.fault.take().filter(Fault::is_loop);
        } else if event["error"]["type"] == NO_TURNS_LEFT {
            self.state = State::Limited;
        } else {
            let message = event["error"]["message"].as_str();
            let fault = message.map(Fault::read).or_else(|| self.fault.take());
            let mut fault = fault.unwrap_or_else(|| Fault::read(""));
            if event["error"]["type"] != STOPPED {
                fault = fault.last();
            }
            signs.push(fault.sign());
            self.fault = Some(fault);
        }
        signs.push(Sign::Alive);
        signs
    }

    fn step_end(&self, code: Option<i32>, answer: Option<&Result<Value, String>>) -> StepEnd {
        if let Some(why) = &self.strange {
            return failed(why.clone(), false);
        }
        if self.state == State::Limited {
            return StepEnd::Limit(LimitKind::Turns);
        }
        if let Some(fault) = &self.fault {
            return fault.end(code);
        }
        let with_code = code
            .map(|code| format!(" (exit code {code})"))
            .unwrap_or_default();
        if self.state == State::Unreadable {
            let why = format!(
                "{NAME} wrote a line that cruisectl can't read, and then no result{with_code}"
            );
            return failed(why, true);
        }
        if self.state != State::Complete {
            return failed(format!("{NAME} stopped without a result{with_code}"), true);
        }
        if self.turns == 0 {
            return failed(format!("{NAME} ended without doing anything"), true);
        }
        if code != Some(0) {
            let why = format!("{NAME} gave a result, but then failed{with_code}");
            return failed(why, true);
        }
        match answer {
            Some(Err(why)) => wrong_form(why),
            None if self.shape.is_some() => wrong_form(NO_ANSWER),
            _ => StepEnd::Done(Yield::Nothing),
        }
    }
}

impl Program for Gemini {
    fn read(&mut self, line: &[u8]) -> Vec<Sign> {
        if line.trim_ascii().is_empty() {
            return Vec::new();
        }
        // The start of a longer line could look like a whole one.
        let event = (line.len() <= MOST_LINE).then(|| serde_json::from_slice(line).ok());
        let Some(event @ Value::Object(_)) = event.flatten() else {
            self.state = State::Unreadable;
            self.pieces.clear();
            self.last_text = None;
            self.doing.lose();
            return vec![Sign::Alive];
        };
        self.doing.goes_on();
        match event["type"].as_str().unwrap_or_default() {
            "init" => self.is_unread = false,
            // It repeats the task first.
            "message" if event["role"] == "assistant" => {
                self.hear(event["content"].as_str().unwrap_or_default());
            }
            "tool_use" => return self.begin(&event),
            "tool_result" => return vec![self.finish(&event)],
            "error" => {
                let fault = Fault::read(event["message"].as_str().unwrap_or_default());
                // It can go on after any other warning.
                if event["severity"] == "error" || fault.is_loop() {
                    self.fault = Some(fault);
                }
            }
            "result" => return self.close(&event),
            _ => {}
        }
        vec![Sign::Alive]
    }

    fn now(&self) -> AgentNow {
        AgentNow {
            act: self.doing.act(),
            turns: (self.turns > 0).then_some(self.turns),
            ..AgentNow::default()
        }
    }

    fn end(&self, code: Option<i32>, took: Duration) -> AgentEnd {
        let shape = self.shape.as_ref();
        let answer = shape.zip(self.last_text.as_ref());
        let answer = answer.map(|(shape, text)| answer::check(text, shape));
        let end = self.step_end(code, answer.as_ref());
        let answer = answer.and_then(Result::ok);
        let words = match (&self.strange, &self.fault) {
            (Some(why), _) => advice(why),
            (None, Some(fault)) if self.state != State::Limited => fault.words.clone(),
            // It was ended in the middle of them.
            _ if !self.pieces.trim().is_empty() => Words::of(&self.pieces).text(),
            _ if self.last_words.is_empty() => self.words.text(),
            _ => self.last_words.text(),
        };
        AgentEnd {
            answer: answer.filter(|_| matches!(end, StepEnd::Done(_))),
            words,
            refused: self.refused.clone(),
            spent: Spent {
                seconds: took.as_secs(),
                turns: (self.turns > 0).then_some(self.turns),
                tokens: self.tokens.map(|used| used.all),
                cached: self.tokens.and_then(|used| used.cached),
                micro_dollars: None,
                is_price_complete: false,
                unpriced: None,
            },
            price_of: PriceOf::Step,
            ..AgentEnd::only(end)
        }
    }

    /// We look for its file before the start, but only Gemini CLI can tell whether it can read
    /// it. It names the conversation before the agent does anything.
    fn has_lost(&self, _errors: &str) -> bool {
        self.is_unread
    }
}

/// The same with what the user can do. A question of the work has no room for that.
fn advice(why: &str) -> String {
    format!(
        "{why}, and cruisectl doesn't allow that in this step. Update cruisectl. If that doesn't \
         help, ask whoever manages {NAME} on this computer."
    )
}
