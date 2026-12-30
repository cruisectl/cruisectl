//! What Codex writes while it does a step by itself: one event as JSON in each line. New
//! kinds of events come with new versions, so those that we don't know are skipped.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::watch;
use uuid::Uuid;

use super::fault::Fault;
use super::meter::{Count, Meter};
use super::thread::Thread;
use super::{NAME, failed};
use crate::agent::answer;
use crate::agent::doing::Doing;
use crate::agent::ending::{NO_ANSWER, wrong_form};
use crate::agent::lines::MOST_LINE;
use crate::agent::program::Program;
use crate::agent::used::UsedTokens;
use crate::agent::words::{Words, identifier, name};
use crate::agent::{AgentEnd, AgentPlace, PriceOf, Rights, Sign, StepJob};
use crate::domain::work::{AgentNow, LimitKind, Spent, StepEnd, Yield};

/// More would help nobody.
const MOST_REFUSED: usize = 50;
/// In bytes, for the name of a tool in a question.
const MOST_NAME: usize = 40;
/// How it tells of another try.
const AGAIN: &str = "Reconnecting...";

/// How far its output is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Open,
    /// The last event was the end of all work.
    Complete,
    /// A line that nobody can read came since then.
    Unreadable,
}

/// Reads what one run of Codex writes, and remembers what its end needs.
///
/// It never tells a price, so nothing here holds a limit for the money.
pub(crate) struct Codex {
    /// Where a step that only reads or tries something can't have used its tool for changes.
    fixed: Vec<PathBuf>,
    rights: Rights,
    pub(super) model: Option<String>,
    /// The JSON Schema of the answer, if there has to be one.
    shape: Option<Value>,
    most_turns: u64,
    /// The step goes on with a conversation.
    goes_on: bool,
    thread: Option<Uuid>,
    /// Commands and changes of files, or the answers of the model if those are more.
    turns: u64,
    /// Those that were counted and still run.
    begun: HashSet<String>,
    doing: Doing,
    /// The agent has said or done something.
    has_answered: bool,
    state: State,
    /// How it runs in another way than we asked for.
    strange: Option<Strange>,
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
    tokens: Option<UsedTokens>,
    /// What the conversation had used up before this step.
    tokens_before: Option<UsedTokens>,
    /// What its conversation says while it runs.
    counted: Option<watch::Receiver<Count>>,
}

impl Codex {
    pub fn new(job: &StepJob, place: &AgentPlace) -> Self {
        let fixed = match job.rights {
            Rights::Read | Rights::Try => vec![place.folder.clone(), place.git.clone()],
            Rights::Write => Vec::new(),
        };
        Self {
            fixed,
            rights: job.rights,
            model: job.choice.model.clone(),
            shape: job.shape.clone(),
            most_turns: job.limits.turns.into(),
            goes_on: job.conversation.is_started,
            thread: None,
            turns: 0,
            begun: HashSet::new(),
            doing: Doing::default(),
            has_answered: false,
            state: State::Open,
            strange: None,
            over: None,
            fault: None,
            refused: Vec::new(),
            words: Words::default(),
            last_words: Words::default(),
            last_text: None,
            tokens: None,
            tokens_before: None,
            counted: None,
        }
    }

    /// The conversation, for the next step in it. `None` if Codex hasn't begun one.
    pub fn thread(&self) -> Option<Thread> {
        let tokens = self.tokens;
        self.thread.map(|id| Thread::new(id, tokens))
    }

    /// Its lines don't say how often it asks the model, so while it runs, this is told instead.
    pub fn follow(&mut self, meter: &Meter) {
        self.counted = Some(meter.count());
    }

    /// Has to be told before the end. `None` if nobody knows.
    pub fn count_from(&mut self, tokens: Option<UsedTokens>) {
        self.tokens_before = tokens;
    }

    /// Adds what Codex only writes into the file of the conversation.
    pub fn measure(&mut self, meter: &Meter) {
        self.turns = self.turns.max(meter.answers());
        if meter.is_over() {
            self.over.get_or_insert(LimitKind::Turns);
        }
        // What a step had paid for when it was ended is told nowhere else.
        self.tokens = self.tokens.or(meter.tokens());
    }

    /// Whether going on with the conversation would fail each time. `code` is there if Codex
    /// has ended by itself.
    pub fn is_stuck(&self, code: Option<i32>) -> bool {
        let is_unread = self.goes_on && self.thread.is_none() && code.is_some_and(|code| code != 0);
        is_unread || self.fault.as_ref().is_some_and(Fault::is_too_long)
    }

    fn works_on(&mut self) {
        if self.state == State::Complete {
            self.state = State::Open;
        }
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
        self.doing.begin(id, tool);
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
        self.doing.end(id);
        if tool == "edit" && item["status"] == "completed" && self.has_changed_fixed(item) {
            signs.push(match self.rights {
                Rights::Try => self.is_against(Strange::changed_a_file()),
                Rights::Read | Rights::Write => self.is_strange(tool),
            });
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

    /// In a step that only reads, the sandbox prevents it, so something is wrong if it worked.
    /// One that tries the app has a copy that it can write to, but no program gets a tool for
    /// that there. A note in its own temporary folder is fine.
    fn has_changed_fixed(&self, item: &Value) -> bool {
        if self.fixed.is_empty() {
            return false;
        }
        let is_elsewhere = |change: &Value| {
            let path = change["path"].as_str().map(Path::new);
            path.is_some_and(|path| {
                path.is_absolute()
                    && !path.components().any(|part| part == Component::ParentDir)
                    && !self.fixed.iter().any(|folder| path.starts_with(folder))
            })
        };
        let changes = item["changes"].as_array();
        !changes.is_some_and(|changes| changes.iter().all(is_elsewhere))
    }

    fn say(&mut self, text: &str) -> Sign {
        let shape = self.shape.as_ref();
        let list = shape.and_then(|shape| answer::in_words(text, shape));
        self.last_words = Words::of(list.as_deref().unwrap_or(text));
        self.last_text = Some(text.into());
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
        self.is_against(Strange::used(tool))
    }

    fn is_against(&mut self, strange: Strange) -> Sign {
        let sign = Sign::Strange(strange.words());
        self.strange.get_or_insert(strange);
        sign
    }

    fn fails(&mut self, message: &str) -> Sign {
        let is_retry = message.starts_with(AGAIN);
        // It says "Reconnecting... 2/5 (why)".
        let why = message.split_once('(').filter(|_| is_retry);
        let why = why.and_then(|(_, why)| why.strip_suffix(')'));
        let fault = Fault::read(why.unwrap_or(message));
        let sign = if is_retry {
            Sign::Retry { at: None }
        } else {
            fault.sign()
        };
        self.fault = Some(fault);
        sign
    }

    fn step_end(&self, code: Option<i32>, answer: Option<&Result<Value, String>>) -> StepEnd {
        if let Some(strange) = &self.strange {
            return failed(strange.why.clone(), false);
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
        if self.state == State::Unreadable {
            let why = format!(
                "{NAME} wrote a line that cruisectl can't read, and then no result{with_code}"
            );
            return failed(why, true);
        }
        if self.state != State::Complete {
            return failed(format!("{NAME} stopped without a result{with_code}"), true);
        }
        if !self.has_answered {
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

impl Program for Codex {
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
        match event["type"].as_str().unwrap_or_default() {
            "thread.started" => {
                let id = event["thread_id"].as_str();
                let id = id.and_then(|id| Uuid::try_parse(id).ok());
                // An agent can write such a line too, but not before Codex.
                self.thread = self.thread.or(id);
            }
            "turn.started" => self.works_on(),
            "turn.completed" => {
                self.state = State::Complete;
                self.fault = None;
                self.tokens = tokens(&event["usage"]);
            }
            "turn.failed" => {
                self.works_on();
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
                self.works_on();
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

    fn now(&self) -> AgentNow {
        let count = self.counted.as_ref().map(|count| *count.borrow());
        let count = count.unwrap_or_default();
        let used = count.tokens.zip(self.tokens_before);
        // What was told at first can be less than before.
        let used = used.map(|(all, before)| all.since(before).unwrap_or_default());
        AgentNow {
            act: self.doing.act(),
            // As at the end. Its commands alone would be far too few.
            turns: (count.answers > 0).then(|| self.turns.max(count.answers)),
            tokens: used.map(|used| used.all),
            cached: used.and_then(|used| used.cached),
            micro_dollars: None,
        }
    }

    fn end(&self, code: Option<i32>, took: Duration) -> AgentEnd {
        let shape = self.shape.as_ref();
        let answer = shape.zip(self.last_text.as_ref());
        let answer = answer.map(|(shape, text)| answer::check(text, shape));
        let end = self.step_end(code, answer.as_ref());
        let answer = answer.and_then(Result::ok);
        let words = match (&self.strange, &self.fault) {
            (Some(strange), _) => strange.words(),
            (None, Some(fault)) if self.over.is_none() => fault.words.clone(),
            _ if self.last_words.is_empty() => self.words.text(),
            _ => self.last_words.text(),
        };
        let used = self.tokens.zip(self.tokens_before);
        let used = used.and_then(|(all, before)| all.since(before));
        AgentEnd {
            answer: answer.filter(|_| matches!(end, StepEnd::Done(_))),
            words,
            refused: self.refused.clone(),
            spent: Spent {
                seconds: took.as_secs(),
                turns: (self.has_answered || self.turns > 0).then_some(self.turns),
                tokens: used.map(|used| used.all),
                cached: used.and_then(|used| used.cached),
                micro_dollars: None,
                is_price_complete: false,
                unpriced: None,
            },
            price_of: PriceOf::Step,
            ..AgentEnd::only(end)
        }
    }

    /// We look for its file before the start, but only Codex can tell whether it can read it.
    /// It names the conversation before the agent does anything.
    fn has_lost(&self, _errors: &str) -> bool {
        self.goes_on && self.thread.is_none()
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

/// A command that ran has a code, also if it failed. Codex 0.180.0 tells nothing at all about
/// a command that a company forbids, so what is found here isn't all.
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
pub(super) fn tokens(usage: &Value) -> Option<UsedTokens> {
    let (input, output) = (&usage["input_tokens"], &usage["output_tokens"]);
    Some(UsedTokens {
        all: input.as_u64()?.checked_add(output.as_u64()?)?,
        cached: usage["cached_input_tokens"].as_u64(),
    })
}

/// Something that a step may not do.
struct Strange {
    /// Short enough for a question of the work.
    why: String,
    /// How the sentence goes on, and what the user can do.
    rest: String,
}

impl Strange {
    fn used(tool: &str) -> Self {
        Self {
            why: format!("{NAME} used the tool \"{tool}\""),
            rest: format!(
                ", and cruisectl doesn't allow that in this step. Update cruisectl. If that doesn't help, ask whoever manages {NAME} on this \
                 computer."
            ),
        }
    }

    /// An agent that writes itself a script to try the app does it. No other version of
    /// anything helps against that.
    fn changed_a_file() -> Self {
        Self {
            why: format!("{NAME} changed a file, but in this step it only tries the app"),
            rest: ". It was a copy, so your work is as before. Let another program do this step, \
                   for example with `reviewer = \"claude\"` in the settings of the repo."
                .into(),
        }
    }

    fn words(&self) -> String {
        format!("{}{}", self.why, self.rest)
    }
}
