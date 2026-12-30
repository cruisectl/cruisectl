//! What Copilot writes while it does a step by itself: one event as JSON in each line. New
//! kinds of events come with new versions, so those that we don't know are skipped.

use std::collections::HashMap;
use std::mem;
use std::time::Duration;

use serde_json::Value;

use super::fault::{Fault, is_refused_level, is_refused_login};
use super::meter::{Used, micro_dollars};
use super::start::tools;
use super::{NAME, failed};
use crate::agent::answer;
use crate::agent::doing::Doing;
use crate::agent::ending::{NO_ANSWER, wrong_form};
use crate::agent::lines::MOST_LINE;
use crate::agent::program::Program;
use crate::agent::words::{Words, identifier, name};
use crate::agent::{AgentEnd, PriceOf, Sign, StepJob};
use crate::domain::work::{AgentNow, LimitKind, Spent, StepEnd, Yield};

/// More would help nobody.
const MOST_REFUSED: usize = 50;
/// In bytes, for the name of a tool in a question.
const MOST_NAME: usize = 40;

/// How far its output is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Open,
    /// The last event was the end of all work.
    Complete,
    /// A line that nobody can read came since then.
    Unreadable,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModelState {
    NotAsked,
    /// The next message belongs to a new answer.
    Asked,
    Answered,
}

/// Reads what one run of Copilot writes, and remembers what its end needs.
pub(crate) struct Copilot {
    /// The JSON Schema of the answer, if there has to be one.
    shape: Option<Value>,
    /// All that it may use.
    tools: Vec<&'static str>,
    /// Copilot has no limit for them itself.
    most_turns: u64,
    /// It should go on with a conversation, and hasn't said yet that it does.
    is_unread: bool,
    model: ModelState,
    /// Answers of the model.
    turns: u64,
    /// It wanted to ask the model once more than it may. What it writes until it is gone
    /// changes nothing.
    is_over: bool,
    /// The tools that still run, by their ID.
    begun: HashMap<String, String>,
    doing: Doing,
    state: State,
    /// How it runs in another way than we asked for.
    strange: Option<String>,
    /// What went wrong, unless the agent went on since.
    fault: Option<Fault>,
    refused: Vec<String>,
    /// All that the agent said.
    words: Words,
    last_words: Words,
    /// The same as it came, to find the answer in it. `None` if it got lost.
    last_text: Option<String>,
    /// What the whole conversation has cost, as Copilot itself says it.
    nano: Option<u64>,
    /// The same before this step.
    nano_before: u64,
    /// From the file of the conversation.
    used: Option<Used>,
    /// What steps before it took without telling anybody.
    owed: Option<Used>,
}

impl Copilot {
    pub fn new(job: &StepJob) -> Self {
        Self {
            shape: job.shape.clone(),
            tools: tools(job.rights).collect(),
            most_turns: job.limits.turns.into(),
            is_unread: job.conversation.is_started,
            model: ModelState::NotAsked,
            turns: 0,
            is_over: false,
            begun: HashMap::new(),
            doing: Doing::default(),
            state: State::Open,
            strange: None,
            fault: None,
            refused: Vec::new(),
            words: Words::default(),
            last_words: Words::default(),
            last_text: None,
            nano: None,
            nano_before: 0,
            used: None,
            owed: None,
        }
    }

    /// Has what Copilot doesn't tell for this step alone.
    pub fn measure(&mut self, nano_before: u64, used: Option<Used>, owed: Option<Used>) {
        self.nano_before = nano_before;
        self.used = used;
        self.owed = owed;
    }

    /// Whether going on with the conversation would fail each time.
    pub fn is_stuck(&self) -> bool {
        self.fault.as_ref().is_some_and(Fault::is_too_long)
    }

    /// Copilot asks the model.
    fn ask(&mut self) -> Vec<Sign> {
        self.doing.end_all();
        if self.turns >= self.most_turns {
            self.is_over = true;
            return vec![Sign::Over];
        }
        self.state = State::Open;
        self.model = ModelState::Asked;
        vec![Sign::Alive]
    }

    /// The model has answered.
    fn hear(&mut self, answer: &Value) -> Vec<Sign> {
        if mem::replace(&mut self.model, ModelState::Answered) == ModelState::Asked {
            self.turns += 1;
        }
        self.state = State::Open;
        let text = answer["content"].as_str().unwrap_or_default();
        self.fault = Fault::in_words(text);
        if text.trim().is_empty() || self.fault.is_some() {
            return vec![Sign::Alive];
        }
        let shape = self.shape.as_ref();
        let list = shape.and_then(|shape| answer::in_words(text, shape));
        self.last_words = Words::of(list.as_deref().unwrap_or(text));
        self.last_text = Some(text.into());
        let shown = self.words.add(text);
        if shown.is_empty() {
            return vec![Sign::Alive];
        }
        vec![Sign::Words(shown)]
    }

    fn begin(&mut self, call: &Value) -> Sign {
        self.state = State::Open;
        let tool = call["toolName"].as_str().unwrap_or_default();
        let id = call["toolCallId"].as_str().unwrap_or_default();
        self.begun.insert(id.into(), tool.into());
        self.doing.begin(id, tool);
        Sign::Tool(name(tool))
    }

    fn finish(&mut self, result: &Value) -> Sign {
        let id = result["toolCallId"].as_str().unwrap_or_default();
        self.doing.end(id);
        // Its start was in a line that nobody could read, such as one with a large file.
        let Some(tool) = self.begun.remove(id) else {
            return Sign::Alive;
        };
        if self.tools.contains(&&*tool) {
            return Sign::Alive;
        }
        // The model can ask for any name. Only one that did something is wrong.
        if result["success"] != false {
            return self.is_strange(&tool);
        }
        let entry = name(&tool);
        if self.refused.len() < MOST_REFUSED && !self.refused.contains(&entry) {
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

    fn step_end(&self, code: Option<i32>, answer: Option<&Result<Value, String>>) -> StepEnd {
        if let Some(why) = &self.strange {
            return failed(why.clone(), false);
        }
        if self.is_over {
            return StepEnd::Limit(LimitKind::Turns);
        }
        if let Some(fault) = &self.fault {
            return fault.end();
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
        if code != Some(0) {
            return failed(format!("{NAME} failed{with_code}"), true);
        }
        if self.turns == 0 {
            return failed(format!("{NAME} ended without doing anything"), true);
        }
        match answer {
            Some(Err(why)) => wrong_form(why),
            None if self.shape.is_some() => wrong_form(NO_ANSWER),
            _ => StepEnd::Done(Yield::Nothing),
        }
    }

    fn spent(&self, code: Option<i32>, took: Duration) -> Spent {
        let told = self.nano.map(|nano| nano.saturating_sub(self.nano_before));
        let told = told.filter(|nano| *nano > 0).map(micro_dollars);
        let price = self.used.and_then(|used| used.micro_dollars()).max(told);
        let owed = self.owed.and_then(|owed| owed.micro_dollars());
        let price = price.into_iter().chain(owed).reduce(u64::saturating_add);
        let used = self.used.into_iter().chain(self.owed).reduce(Used::plus);
        Spent {
            seconds: took.as_secs(),
            turns: (self.turns > 0).then_some(self.turns),
            tokens: used.map(|used| used.tokens.all),
            cached: used.and_then(|used| used.tokens.cached),
            micro_dollars: price,
            // Without the file, some answers may be missing. And an agent could have changed it,
            // so Copilot itself has to tell a sum too. It does that only at its end, and never
            // for an earlier step that is owed. An agent could write a sum in its place, but
            // not give it this exit code: one that we stop has another.
            is_price_complete: price.is_some()
                && self.nano.is_some()
                && code == Some(0)
                && self.owed.is_none()
                && self.used.is_some_and(|used| used.has_all(self.turns))
                && used.is_some_and(|used| used.is_price_complete()),
            unpriced: None,
        }
    }
}

impl Program for Copilot {
    fn read(&mut self, line: &[u8]) -> Vec<Sign> {
        if line.trim_ascii().is_empty() {
            return Vec::new();
        }
        // The start of a longer line could look like a whole one.
        let event = (line.len() <= MOST_LINE).then(|| serde_json::from_slice(line).ok());
        let Some(event @ Value::Object(_)) = event.flatten() else {
            self.state = State::Unreadable;
            self.last_text = None;
            self.doing.lose();
            return vec![Sign::Alive];
        };
        self.doing.goes_on();
        let data = &event["data"];
        match event["type"].as_str().unwrap_or_default() {
            "session.resume" => self.is_unread = false,
            "assistant.turn_start" => return self.ask(),
            "assistant.message" => return self.hear(data),
            // It tries again by itself.
            "assistant.turn_retry" => return vec![Sign::Retry { at: None }],
            "tool.execution_start" => return vec![self.begin(data)],
            "tool.execution_complete" => return vec![self.finish(data)],
            // The sum only grows, so a lower one is not from Copilot.
            "session.usage_checkpoint" => self.nano = self.nano.max(data["totalNanoAiu"].as_u64()),
            "session.error" => {
                let fault = Fault::read(data);
                let sign = fault.sign();
                self.fault = Some(fault);
                return vec![sign];
            }
            "result" => self.state = State::Complete,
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
            (None, Some(fault)) if !self.is_over => fault.words.clone(),
            _ if self.last_words.is_empty() => self.words.text(),
            _ => self.last_words.text(),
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

    /// We look for its file before the start, but only Copilot can tell whether it can read it.
    /// It says that it goes on before the agent does anything.
    fn has_lost(&self, _errors: &str) -> bool {
        self.is_unread
    }

    /// Once the model was asked, an agent could have written that.
    fn has_bad_login(&self, errors: &str) -> bool {
        self.model == ModelState::NotAsked && is_refused_login(errors)
    }

    fn has_bad_level(&self, errors: &str) -> bool {
        self.model == ModelState::NotAsked && is_refused_level(errors)
    }
}

/// The same with what the user can do. A question of the work has no room for that.
fn advice(why: &str) -> String {
    format!(
        "{why}, and cruisectl doesn't allow that in this step. Update cruisectl. If that doesn't \
         help, ask whoever manages {NAME} on this computer."
    )
}
