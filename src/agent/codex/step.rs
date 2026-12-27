//! What Codex writes while it does a step by itself: one event as JSON in each line. New
//! kinds of events come with new versions, so those that we don't know are skipped.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::Value;
use uuid::Uuid;

use super::fault::Fault;
use super::thread::Thread;
use super::{NAME, failed};
use crate::agent::answer;
use crate::agent::lines::MOST_LINE;
use crate::agent::program::Program;
use crate::agent::words::{MOST_WORDS, Words, identifier, name};
use crate::agent::{AgentEnd, PriceOf, Rights, Sign, StepJob};
use crate::domain::work::{LimitKind, Spent, StepEnd, Yield};

/// More would help nobody.
const MOST_REFUSED: usize = 50;
/// In bytes, for the name of a tool in a question.
const MOST_NAME: usize = 40;
/// How the reason for another try begins.
const AGAIN: &str = "Reconnecting...";

/// Reads what one run of Codex writes, and remembers what its end needs.
///
/// It never tells a price, so nothing here holds a limit for the money.
pub(crate) struct Codex {
    pub(super) rights: Rights,
    pub(super) model: Option<String>,
    /// The JSON Schema of the answer, if there has to be one.
    shape: Option<Value>,
    most_turns: u64,
    thread: Option<Uuid>,
    /// Commands and changes of files. It doesn't tell the turns of the model.
    turns: u64,
    /// Those that were counted and still run.
    begun: HashSet<String>,
    /// The agent has said or done something.
    has_answered: bool,
    /// The last event was the end of all work.
    is_complete: bool,
    /// A line that nobody can read came since.
    is_unreadable: bool,
    /// How it runs in another way than we asked for.
    strange: Option<String>,
    /// The limit that we hold ourselves.
    over: Option<LimitKind>,
    /// What went wrong, unless the agent went on since.
    fault: Option<Fault>,
    refused: Vec<String>,
    /// All that the agent said.
    words: Words,
    last_words: Words,
    /// The same as it came, to find the answer in it. `None` if it got lost.
    last_text: Option<String>,
    /// Of the whole conversation, also before this step.
    tokens: Option<u64>,
    /// What the conversation had used up before this step.
    tokens_before: Option<u64>,
}

impl Codex {
    pub fn new(job: &StepJob) -> Self {
        Self {
            rights: job.rights,
            model: job.choice.model.clone(),
            shape: job.shape.clone(),
            // Zero could mean that there is no limit.
            most_turns: job.limits.turns.max(1).into(),
            thread: None,
            turns: 0,
            begun: HashSet::new(),
            has_answered: false,
            is_complete: false,
            is_unreadable: false,
            strange: None,
            over: None,
            fault: None,
            refused: Vec::new(),
            words: Words::default(),
            last_words: Words::default(),
            last_text: None,
            tokens: None,
            tokens_before: None,
        }
    }

    /// The conversation, for the next step in it. `None` if Codex hasn't begun one.
    pub fn thread(&self) -> Option<Thread> {
        let tokens = self.tokens;
        self.thread.map(|id| Thread { id, tokens })
    }

    /// Has to be told before the end. `None` if nobody knows.
    pub fn count_from(&mut self, tokens: Option<u64>) {
        self.tokens_before = tokens;
    }

    fn begin(&mut self, item: &Value) -> Vec<Sign> {
        let Some(tool) = tool_of(item) else {
            return vec![Sign::Alive];
        };
        self.has_answered = true;
        let mut signs = vec![Sign::Tool(name(tool))];
        if !matches!(tool, "shell" | "edit") {
            signs.push(self.is_strange(tool));
        }
        let id = item["id"].as_str().unwrap_or_default();
        if !self.begun.insert(id.into()) {
            return signs;
        }
        if self.turns >= self.most_turns {
            self.over.get_or_insert(LimitKind::Turns);
            signs.push(Sign::Over);
        } else {
            self.turns += 1;
        }
        signs
    }

    fn finish(&mut self, item: &Value) -> Vec<Sign> {
        match item["type"].as_str().unwrap_or_default() {
            "agent_message" => {
                return vec![self.say(item["text"].as_str().unwrap_or_default())];
            }
            // It goes on after these.
            "error" => return vec![Sign::Alive],
            _ => {}
        }
        let Some(tool) = tool_of(item) else {
            return vec![Sign::Alive];
        };
        let id = item["id"].as_str().unwrap_or_default();
        let mut signs = vec![Sign::Alive];
        if !self.begun.contains(id) {
            // Some versions only tell the end of it.
            signs = self.begin(item);
        }
        self.begun.remove(id);
        let has_changed = tool == "edit" && item["status"] == "completed";
        if has_changed && self.rights == Rights::Read {
            signs.push(self.is_strange(tool));
        }
        if was_refused(item) && self.refused.len() < MOST_REFUSED {
            let target = item["command"].as_str();
            let target = target.or_else(|| item["changes"][0]["path"].as_str());
            let target = target.map(|target| format!(": {}", name(target)));
            let entry = format!("{tool}{}", target.unwrap_or_default());
            if !self.refused.contains(&entry) {
                self.refused.push(entry);
            }
        }
        signs
    }

    fn say(&mut self, text: &str) -> Sign {
        self.last_words = Words::of(text);
        // An answer that is longer than this is none that anybody asked for.
        self.last_text = (text.len() <= 4 * MOST_WORDS).then(|| text.into());
        let shown = self.words.add(text);
        if shown.is_empty() {
            return Sign::Alive;
        }
        self.has_answered = true;
        Sign::Words(shown)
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

    fn fails(&mut self, message: &str) -> Sign {
        let why = message.strip_prefix(AGAIN);
        let fault = Fault::read(why.unwrap_or(message));
        let sign = match why {
            Some(_) => Sign::Retry { at: None },
            None => fault.sign(),
        };
        self.fault = Some(fault);
        sign
    }

    fn step_end(&self, code: Option<i32>, answer: Option<&Value>) -> StepEnd {
        if let Some(why) = &self.strange {
            return failed(why.clone(), false);
        }
        if let Some(limit) = self.over {
            return StepEnd::Limit(limit);
        }
        if let Some(fault) = &self.fault {
            return fault.end();
        }
        let with_code = code
            .map(|code| format!(" (exit code {code})"))
            .unwrap_or_default();
        if self.is_unreadable {
            let why = format!(
                "{NAME} wrote a line that cruisectl can't read, and then no result{with_code}"
            );
            return failed(why, true);
        }
        if !self.is_complete {
            return failed(format!("{NAME} stopped without a result{with_code}"), true);
        }
        if !self.has_answered {
            return failed(format!("{NAME} ended without doing anything"), true);
        }
        if code != Some(0) {
            let why = format!("{NAME} gave a result, but then failed{with_code}");
            return failed(why, true);
        }
        if self.shape.is_some() && answer.is_none() {
            let why = "The agent gave no answer in the form that it was asked for";
            return failed(why, true);
        }
        StepEnd::Done(Yield::Nothing)
    }
}

impl Program for Codex {
    fn read(&mut self, line: &[u8]) -> Vec<Sign> {
        if line.trim_ascii().is_empty() {
            return Vec::new();
        }
        // The start of a longer line could look like a whole one.
        let event = (line.len() <= MOST_LINE).then(|| serde_json::from_slice(line).ok());
        let Some(event @ Value::Object(_)) = event.flatten() else {
            self.is_unreadable = true;
            self.is_complete = false;
            self.last_text = None;
            return vec![Sign::Alive];
        };
        match event["type"].as_str().unwrap_or_default() {
            "thread.started" => {
                let id = event["thread_id"].as_str();
                let id = id.and_then(|id| Uuid::try_parse(id).ok());
                // An agent can write such a line too, but not before Codex.
                self.thread = self.thread.or(id);
            }
            "turn.started" => self.is_complete = false,
            "turn.completed" => {
                self.is_complete = true;
                self.is_unreadable = false;
                self.fault = None;
                self.tokens = tokens(&event["usage"]);
            }
            "turn.failed" => {
                self.is_complete = false;
                let message = event["error"]["message"].as_str();
                return vec![self.fails(message.unwrap_or_default())];
            }
            "error" => {
                let message = event["message"].as_str();
                return vec![self.fails(message.unwrap_or_default())];
            }
            kind @ ("item.started" | "item.completed") => {
                let item = &event["item"];
                if item["type"] != "error" {
                    self.fault = None;
                }
                self.is_complete = false;
                return if kind == "item.started" {
                    self.begin(item)
                } else {
                    self.finish(item)
                };
            }
            _ => {}
        }
        vec![Sign::Alive]
    }

    fn end(&self, code: Option<i32>, took: Duration) -> AgentEnd {
        let shape = self.shape.as_ref();
        let answer = shape.zip(self.last_text.as_ref());
        let answer = answer.and_then(|(shape, text)| answer::find(text, shape));
        let end = self.step_end(code, answer.as_ref());
        let words = match (&self.strange, &self.fault) {
            (Some(why), _) => advice(why),
            (None, Some(fault)) if self.over.is_none() => fault.words.clone(),
            _ if self.last_words.is_empty() => self.words.text(),
            _ => self.last_words.text(),
        };
        let before = self.tokens_before;
        let tokens = self.tokens.zip(before);
        AgentEnd {
            answer: answer.filter(|_| matches!(end, StepEnd::Done(_))),
            words,
            refused: self.refused.clone(),
            spent: Spent {
                seconds: took.as_secs(),
                turns: self.has_answered.then_some(self.turns),
                tokens: tokens.and_then(|(all, before)| all.checked_sub(before)),
                micro_dollars: None,
                is_price_complete: false,
            },
            price_of: PriceOf::Step,
            ..AgentEnd::only(end)
        }
    }

    /// We look for it ourselves before the start.
    fn has_lost(&self, _errors: &str) -> bool {
        false
    }
}

/// By the names that the other programs have for them. `None` for what is no tool, or for
/// one that only holds others.
fn tool_of(item: &Value) -> Option<&str> {
    match item["type"].as_str()? {
        "command_execution" => Some("shell"),
        "file_change" => Some("edit"),
        // None of these is there in a step.
        "mcp_tool_call" => Some(item["tool"].as_str().unwrap_or("mcp")),
        "collab_tool_call" => Some("agents"),
        "web_search" => Some("web_search"),
        _ => None,
    }
}

/// A command that ran has a code, also if it failed.
fn was_refused(item: &Value) -> bool {
    let is_command = item["type"] == "command_execution";
    match item["status"].as_str() {
        Some("declined") => true,
        Some("failed") => !is_command || item["exit_code"].is_null(),
        _ => false,
    }
}

/// All that went through the model. The parts from a cache and the thoughts are already in
/// these two.
fn tokens(usage: &Value) -> Option<u64> {
    let (input, output) = (&usage["input_tokens"], &usage["output_tokens"]);
    input.as_u64()?.checked_add(output.as_u64()?)
}

/// The same with what the user can do. A question of the work has no room for that.
fn advice(why: &str) -> String {
    format!(
        "{why}, and cruisectl doesn't allow that in this step. Update cruisectl. If that doesn't \
         help, ask whoever manages {NAME} on this computer."
    )
}
