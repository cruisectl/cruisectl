//! What Antigravity CLI writes while it does a step by itself: one event as JSON in each line.
//! New kinds of events come with new versions, so those that we don't know are skipped.

use std::collections::HashMap;
use std::mem;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;
use uuid::Uuid;

use super::fault::{Fault, is_lost};
use super::meter::{Answers, Meter, tokens};
use super::settings::{AGENT, changes_files, is_ours};
use super::{NAME, failed};
use crate::agent::answer;
use crate::agent::doing::Doing;
use crate::agent::ending::{NO_ANSWER, wrong_form};
use crate::agent::lines::MOST_LINE;
use crate::agent::program::Program;
use crate::agent::strange::{Fixed, Strange};
use crate::agent::words::{Words, identifier, name};
use crate::agent::{AgentEnd, AgentPlace, PriceOf, Sign, StepJob};
use crate::domain::work::{AgentNow, LimitKind, Spent, StepEnd, Yield};

/// More would help nobody.
const MOST_REFUSED: usize = 50;
/// In bytes, for the name of a tool in a question.
const MOST_NAME: usize = 40;
/// So many answers with nothing in them, one after the other. It would go on for ever.
const MOST_EMPTY: u32 = 5;

/// How far its output is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Open,
    /// The last event was the end of all work.
    Complete,
    /// A line that nobody can read came since then.
    Unreadable,
}

/// What it has said about its start.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Start {
    Untold,
    /// It runs our agent, in the right folder.
    Ours,
    /// It doesn't know the conversation that it should go on with.
    Lost,
}

/// Why we stop it. What it writes until it is gone changes nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stopped {
    /// It wanted to go on after the last turn.
    Turns,
    Empty,
}

/// What the agent is saying. It comes in pieces, which are shown once all of them are there.
#[derive(Default)]
struct Pieces {
    text: String,
    /// There were more than anybody needs.
    is_cut: bool,
}

impl Pieces {
    fn take(&mut self, piece: &str) {
        if self.text.len() + piece.len() <= MOST_LINE {
            self.text.push_str(piece);
        } else {
            self.is_cut = true;
        }
    }
}

/// Reads what one run of Antigravity CLI writes, and remembers what its end needs.
///
/// It never tells a price, so nothing here holds a limit for the money.
pub(crate) struct Antigravity {
    /// The JSON Schema of the answer, if there has to be one.
    shape: Option<Value>,
    /// Antigravity CLI has no limit for them itself.
    most_turns: u64,
    fixed: Fixed,
    /// The folder in which it has to start, once that is known.
    starts_in: Option<String>,
    start: Start,
    /// Its own sum also has the tokens of earlier steps, so they are counted one by one.
    answers: Answers,
    /// So many of the last ones had nothing in them.
    empty: u32,
    /// The model has said something, and used no tool since.
    has_answered: bool,
    stopped: Option<Stopped>,
    /// The tools that still run, by their number.
    begun: HashMap<u64, String>,
    doing: Doing,
    state: State,
    /// How it runs in another way than we asked for.
    strange: Option<Strange>,
    /// What went wrong, unless the agent went on since.
    fault: Option<Fault>,
    refused: Vec<String>,
    pieces: Pieces,
    /// All that the agent said.
    words: Words,
    last_words: Words,
    /// The same as it came, to find the answer in it. `None` if it got lost.
    last_text: Option<String>,
}

impl Antigravity {
    pub fn new(job: &StepJob, place: &AgentPlace) -> Self {
        Self {
            shape: job.shape.clone(),
            most_turns: job.limits.turns.into(),
            fixed: Fixed::of(job, place),
            starts_in: None,
            start: Start::Untold,
            answers: Answers::default(),
            empty: 0,
            has_answered: false,
            stopped: None,
            begun: HashMap::new(),
            doing: Doing::default(),
            state: State::Open,
            strange: None,
            fault: None,
            refused: Vec::new(),
            pieces: Pieces::default(),
            words: Words::default(),
            last_words: Words::default(),
            last_text: None,
        }
    }

    /// In another folder, what a repo names could run.
    pub fn starts_in(&mut self, folder: String) {
        self.starts_in = Some(folder);
    }

    /// Counts what it only writes into the file of its conversation. `brain` and `goes_on` are
    /// those of [`Meter::new`].
    pub fn meter(&self, brain: PathBuf, goes_on: Option<Uuid>) -> Meter {
        Meter::new(brain, goes_on, self.answers.clone(), self.most_turns)
    }

    /// As if the file had told this answer.
    #[cfg(test)]
    pub fn answered(&self, number: u64) {
        self.answers.add(number, None);
    }

    /// Has to be told before the end.
    pub fn measure(&mut self, meter: &Meter) {
        if meter.is_over() {
            self.stopped.get_or_insert(Stopped::Turns);
        }
    }

    /// Whether going on with the conversation would fail each time.
    pub fn is_stuck(&self) -> bool {
        self.start == Start::Lost || self.fault.as_ref().is_some_and(Fault::is_too_long)
    }

    /// Before the agent does anything.
    fn begins(&mut self, conversation: &Value, about: &Value) -> Sign {
        let is_there = |folder: &String| about["cwd"] == **folder;
        if about["agent"] != AGENT {
            return self.is_strange(format!("{NAME} started another agent"));
        }
        if !self.starts_in.as_ref().is_none_or(is_there) {
            return self.is_strange(format!("{NAME} started in another folder"));
        }
        let conversation = conversation.as_str().and_then(|id| id.parse().ok());
        let Some(conversation) = conversation else {
            // Nobody could find its file, and count what it doesn't tell.
            return self.is_strange(format!("{NAME} didn't name its conversation"));
        };
        self.answers.are_of(conversation);
        self.start = Start::Ours;
        Sign::Alive
    }

    fn step(&mut self, step: &Value) -> Vec<Sign> {
        if self.start != Start::Ours {
            return vec![self.is_strange(format!("{NAME} didn't say which agent it started"))];
        }
        let kind = step["step_type"].as_str().unwrap_or_default();
        match (kind, step["step_index"].as_u64()) {
            // Nobody could count its answers.
            ("agent_response" | "tool", None) => {
                vec![self.is_strange(format!("{NAME} did something without a number"))]
            }
            ("agent_response", Some(number)) => {
                let piece = step["text_delta"].as_str().unwrap_or_default();
                self.pieces.take(piece);
                if step["state"] == "ACTIVE" {
                    return vec![Sign::Alive];
                }
                self.hear(number, &step["usage"])
            }
            ("tool", Some(number)) if step["state"] == "ACTIVE" => self.begin(number, step),
            ("tool", Some(number)) => vec![self.finish(number, step)],
            // It has no words, and Antigravity CLI may try again by itself.
            ("error_message", _) => {
                self.has_answered = false;
                vec![Sign::Retry { at: None }]
            }
            _ => vec![Sign::Alive],
        }
    }

    /// After the last turn, no answer would come any more to what the agent does. What it tells
    /// can be long ago, so only the answers before this one count.
    fn is_after_last_turn(&mut self, number: u64) -> bool {
        let is_last = self.answers.before(number) >= self.most_turns;
        if is_last {
            self.stopped = Some(Stopped::Turns);
        }
        is_last
    }

    /// The model has answered.
    fn hear(&mut self, number: u64, usage: &Value) -> Vec<Sign> {
        self.answers.add(number, tokens(usage));
        let Pieces { text, is_cut } = mem::take(&mut self.pieces);
        if self.is_after_last_turn(number) {
            return vec![Sign::Over];
        }
        self.state = State::Open;
        self.doing.end_all();
        if text.trim().is_empty() {
            self.has_answered = false;
            self.empty += 1;
            if self.empty > MOST_EMPTY {
                self.fault = Some(Fault::only_empty());
                self.stopped = Some(Stopped::Empty);
                return vec![Sign::Over];
            }
            return vec![Sign::Alive];
        }
        self.empty = 0;
        self.has_answered = true;
        self.fault = None;
        let shape = self.shape.as_ref();
        let list = shape.and_then(|shape| answer::in_words(&text, shape));
        self.last_words = Words::of(list.as_deref().unwrap_or(&text));
        let shown = self.words.add(&text);
        self.last_text = (!is_cut).then_some(text);
        if shown.is_empty() {
            return vec![Sign::Alive];
        }
        vec![Sign::Words(shown)]
    }

    fn begin(&mut self, number: u64, call: &Value) -> Vec<Sign> {
        if self.is_after_last_turn(number) {
            return vec![Sign::Over];
        }
        self.state = State::Open;
        self.has_answered = false;
        self.empty = 0;
        self.fault = None;
        let tool = call["tool_name"].as_str().unwrap_or_default();
        let is_new = self.begun.insert(number, tool.into()).is_none();
        self.doing.begin(&number.to_string(), tool);
        if is_new {
            vec![Sign::Tool(name(tool))]
        } else {
            vec![Sign::Alive]
        }
    }

    fn finish(&mut self, number: u64, result: &Value) -> Sign {
        self.doing.end(&number.to_string());
        self.has_answered = false;
        self.begun.remove(&number);
        let tool = result["tool_name"].as_str().unwrap_or_default();
        let has_failed = result["state"] == "ERROR";
        if is_ours(tool) {
            let path = result["tool_info"]["parameters"]["Path"].as_str();
            let changed = (changes_files(tool) && !has_failed)
                .then(|| self.fixed.changed(NAME, tool, path))
                .flatten();
            return changed.map_or(Sign::Alive, |strange| self.is_against(strange));
        }
        // The model can ask for any name. Only one that did something is wrong.
        if !has_failed {
            // A repo may have chosen the name, so it can't become a sentence.
            let tool = identifier(tool, MOST_NAME);
            let tool = if tool.is_empty() { "?" } else { &tool };
            return self.is_against(Strange::used(NAME, tool));
        }
        self.refuse(tool);
        Sign::Alive
    }

    fn refuse(&mut self, tool: &str) {
        let entry = name(tool);
        if self.refused.len() < MOST_REFUSED && !self.refused.contains(&entry) {
            self.refused.push(entry);
        }
    }

    fn is_strange(&mut self, why: String) -> Sign {
        self.is_against(Strange::new(NAME, why))
    }

    fn is_against(&mut self, strange: Strange) -> Sign {
        let sign = Sign::Strange(strange.words());
        self.strange.get_or_insert(strange);
        sign
    }

    /// The last event of a run.
    fn close(&mut self, result: &Value) -> Sign {
        self.state = State::Complete;
        self.doing.end_all();
        // What it wasn't allowed to do is no error for it.
        let denied = result["denied_actions"].as_array();
        let denied = denied.into_iter().flatten();
        let denied: Vec<_> = denied
            .map(|one| one["action"].as_str().unwrap_or_default().to_string())
            .collect();
        for action in &denied {
            self.refuse(action);
        }
        let fault = if result["status"] != "SUCCESS" {
            let message = result["error"].as_str().unwrap_or_default();
            if self.start == Start::Untold && is_lost(message) {
                self.start = Start::Lost;
            }
            Fault::read(message)
        } else if !denied.is_empty() {
            Fault::denied()
        } else if self.has_answered {
            return Sign::Alive;
        } else {
            Fault::no_answer()
        };
        let sign = fault.sign();
        self.fault = Some(fault);
        sign
    }

    /// `None` if there was none. One after the last did nothing any more, but it took tokens.
    fn turns(&self) -> Option<u64> {
        let turns = self.answers.count().min(self.most_turns);
        (turns > 0).then_some(turns)
    }

    fn step_end(&self, code: Option<i32>, answer: Option<&Result<Value, String>>) -> StepEnd {
        if let Some(strange) = &self.strange {
            return failed(strange.why.clone(), false);
        }
        if self.stopped == Some(Stopped::Turns) {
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

impl Program for Antigravity {
    fn read(&mut self, line: &[u8]) -> Vec<Sign> {
        if self.stopped.is_some() || line.trim_ascii().is_empty() {
            return Vec::new();
        }
        // The start of a longer line could look like a whole one.
        let event = (line.len() <= MOST_LINE).then(|| serde_json::from_slice(line).ok());
        let Some(mut event @ Value::Object(_)) = event.flatten() else {
            self.state = State::Unreadable;
            self.has_answered = false;
            self.last_text = None;
            self.pieces = Pieces::default();
            self.doing.lose();
            return vec![Sign::Alive];
        };
        self.doing.goes_on();
        let kind = event["event"].take();
        let kind = kind.as_str().unwrap_or_default();
        let about = event[kind].take();
        match kind {
            "init" => vec![self.begins(&event["conversation_id"], &about)],
            "step_update" => self.step(&about),
            "result" => vec![self.close(&about)],
            _ => vec![Sign::Alive],
        }
    }

    fn now(&self) -> AgentNow {
        let tokens = self.answers.tokens();
        AgentNow {
            act: self.doing.act(),
            turns: self.turns(),
            tokens: tokens.map(|used| used.all),
            cached: tokens.and_then(|used| used.cached),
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
            (None, Some(fault)) if self.stopped.is_none() && !fault.words.is_empty() => {
                fault.words.clone()
            }
            // It was ended in the middle of them.
            _ if !self.pieces.text.trim().is_empty() => Words::of(&self.pieces.text).text(),
            _ if self.last_words.is_empty() => self.words.text(),
            _ => self.last_words.text(),
        };
        let tokens = self.answers.tokens();
        AgentEnd {
            answer: answer.filter(|_| matches!(end, StepEnd::Done(_))),
            words,
            refused: self.refused.clone(),
            spent: Spent {
                seconds: took.as_secs(),
                turns: self.turns(),
                tokens: tokens.map(|used| used.all),
                cached: tokens.and_then(|used| used.cached),
                micro_dollars: None,
                is_price_complete: false,
                unpriced: None,
            },
            price_of: PriceOf::Step,
            ..AgentEnd::only(end)
        }
    }

    /// We look for its file before the start, but only Antigravity CLI can tell whether it can
    /// read it. It says so before the agent does anything.
    fn has_lost(&self, _errors: &str) -> bool {
        self.start == Start::Lost
    }
}
