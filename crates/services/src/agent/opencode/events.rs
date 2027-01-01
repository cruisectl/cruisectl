//! The lines that `OpenCode` writes, one event as JSON in each. New kinds of events come
//! with new versions, so those that we don't know are skipped.

use jiff::Timestamp;
use serde_json::Value;

use super::command::tools;
use super::fault::Fault;
use super::{NAME, OpenCode};
use crate::agent::Sign;
use crate::agent::ending::micro_dollars;
use crate::agent::lines::MOST_LINE;
use crate::agent::used::{UsedTokens, sum};
use crate::agent::words::{MOST_WORDS, Words, identifier, name};
use crate::domain::work::{Act, Deed, LimitKind};

/// More would help nobody.
const MOST_REFUSED: usize = 50;
/// In bytes, for the name of a tool in a question.
const MOST_NAME: usize = 40;
/// How the error of a tool begins if our rules don't allow the call.
const REFUSED: &str = "Permission denied:";

/// How it says that it didn't even begin with a tool. Models also make up names of tools.
const NOT_RUN: [&str; 6] = [
    REFUSED,
    "No tool named \"",
    "The tool input could not be parsed",
    "The tool call was not executed",
    "Tool call arguments were not completed",
    "Tools are disabled on the last step.",
];
/// Which field of a tool's input says best what it was about.
const TARGETS: [&str; 5] = ["command", "filePath", "path", "pattern", "url"];

pub(super) fn read(program: &mut OpenCode, line: &[u8]) -> Vec<Sign> {
    if line.trim_ascii().is_empty() {
        return Vec::new();
    }
    // The start of a longer line could look like a whole one.
    let event = (line.len() <= MOST_LINE).then(|| serde_json::from_slice(line).ok());
    let Some(event @ Value::Object(_)) = event.flatten() else {
        program.is_unreadable = true;
        program.last_text = None;
        program.reason = None;
        program.act = None;
        return vec![Sign::Alive];
    };
    let part = &event["part"];
    let sign = match event["type"].as_str().unwrap_or_default() {
        "step_start" => begin_turn(program, part),
        "step_finish" => end_turn(program, part),
        "text" => say(program, part),
        "tool_use" => return use_tool(program, part),
        "background_wait" => {
            let title = event["jobs"][0]["title"].as_str().unwrap_or_default();
            let title = name(title);
            program.act = Some(Act::Does(Deed::Other));
            program.waits_for = Some(if title.is_empty() { "?".into() } else { title });
            Sign::Alive
        }
        "retry" => {
            let fault = Fault::read(&event["error"], (program.now)());
            let at = event["nextRetryAt"].as_i64();
            let at = at.and_then(|at| Timestamp::from_millisecond(at).ok());
            // It would ask in vain until the time of the step is up, and nobody would learn why.
            let is_in_vain = at.is_some_and(|at| fault.outlasts(at));
            program.fault = Some(fault);
            if is_in_vain {
                Sign::Over
            } else {
                Sign::Retry { at }
            }
        }
        "error" => {
            let fault = Fault::read(&event["error"], (program.now)());
            let sign = fault.sign();
            program.fault = Some(fault);
            sign
        }
        _ => Sign::Alive,
    };
    vec![sign]
}

/// A turn is one answer of the model, with the tools that it uses.
fn begin_turn(program: &mut OpenCode, part: &Value) -> Sign {
    let message = part["messageID"].as_str().unwrap_or_default();
    if program.turn.as_deref() == Some(message) {
        return Sign::Alive;
    }
    program.turn = Some(message.into());
    program.act = Some(Act::ThinksOrDoes);
    program.reason = None;
    program.is_unreadable = false;
    program.waits_for = None;
    program.last_words = Words::default();
    program.last_text = Some(String::new());
    if program.turns >= program.most_turns {
        program.over.get_or_insert(LimitKind::Turns);
        return Sign::Over;
    }
    program.turns += 1;
    Sign::Alive
}

fn end_turn(program: &mut OpenCode, part: &Value) -> Sign {
    program.fault = None;
    program.ended_turns += 1;
    program.is_unreadable = false;
    let reason = part["reason"].as_str().unwrap_or("unknown");
    let is_last = reason == "stop";
    program.reason = Some(reason.into());
    let tokens = tokens(&part["tokens"]);
    program.tokens = sum(program.tokens, tokens);
    let price = part["cost"].as_f64().and_then(micro_dollars);
    // It says zero if it doesn't know the price of the model.
    let price = price.filter(|price| *price > 0 || tokens.is_some_and(|used| used.all == 0));
    program.is_price_open |= price.is_none();
    program.micro_dollars = add(program.micro_dollars, price);
    let most = program.most_micro_dollars;
    let is_over = most.is_some_and(|most| program.micro_dollars.is_some_and(|now| now >= most));
    if is_over && !is_last {
        program.over.get_or_insert(LimitKind::Price);
        return Sign::Over;
    }
    Sign::Alive
}

fn add(sum: Option<u64>, more: Option<u64>) -> Option<u64> {
    sum.into_iter().chain(more).reduce(u64::saturating_add)
}

/// All that went through the model.
pub(super) fn tokens(tokens: &Value) -> Option<UsedTokens> {
    let cache = &tokens["cache"];
    let counts = [
        &tokens["input"],
        &tokens["output"],
        &tokens["reasoning"],
        &cache["read"],
        &cache["write"],
    ];
    let counts = counts.into_iter().filter_map(Value::as_u64);
    let all = counts.reduce(u64::saturating_add)?;
    let cached = cache["read"].as_u64();
    Some(UsedTokens { all, cached })
}

fn say(program: &mut OpenCode, part: &Value) -> Sign {
    let text = part["text"].as_str().unwrap_or_default();
    program.act = Some(Act::ThinksOrDoes);
    program.fault = None;
    program.last_words.add(text);
    // An answer that is longer than this is none that anybody asked for.
    program.last_text = program.last_text.take().and_then(|mut all| {
        all.push_str(text);
        all.push('\n');
        (all.len() <= 4 * MOST_WORDS).then_some(all)
    });
    let shown = program.words.add(text);
    if shown.is_empty() {
        return Sign::Alive;
    }
    program.has_answered = true;
    Sign::Words(shown)
}

/// It comes when the tool has ended.
fn use_tool(program: &mut OpenCode, part: &Value) -> Vec<Sign> {
    program.has_answered = true;
    let tool = part["tool"].as_str().unwrap_or_default();
    program.act = Some(Act::Did(Deed::of_tool(tool)));
    let state = &part["state"];
    let mut signs = vec![Sign::Tool(name(tool))];
    // It runs its own shell also under these names, and tells the one that the model used.
    let own = match tool {
        "bash" | "Bash" => "shell",
        _ => tool,
    };
    if has_run(state) && !tools(program.rights).contains(&own) {
        let why = format!("{NAME} used the tool \"{}\"", shown(tool));
        signs.push(Sign::Strange(advice(&why)));
        program.strange.get_or_insert(why);
    }
    let error = state["error"].as_str().unwrap_or_default();
    if error.starts_with(REFUSED) && program.refused.len() < MOST_REFUSED {
        let input = &state["input"];
        let target = TARGETS.iter().find_map(|field| input[field].as_str());
        let target = target.map(|target| format!(": {}", name(target)));
        let entry = format!("{}{}", name(tool), target.unwrap_or_default());
        if !program.refused.contains(&entry) {
            program.refused.push(entry);
        }
    }
    signs
}

/// Also if it failed, because it can have done a part of its work.
fn has_run(state: &Value) -> bool {
    let error = state["error"].as_str().unwrap_or_default();
    let is_refused = NOT_RUN.iter().any(|start| error.starts_with(start));
    // If the connection broke while the model wrote the call, the error is the one of the
    // service, in any words. Without a result, the line says nothing about the call.
    let about = &state["metadata"];
    let is_uncalled = about["providerResult"].is_object() && about["providerCall"].is_null();
    state["status"] != "error" || !(is_refused || is_uncalled)
}

/// A name that a repo may have chosen, so it can't become a sentence.
fn shown(tool: &str) -> String {
    let name = identifier(tool, MOST_NAME);
    if name.is_empty() { "?".into() } else { name }
}

/// The same with what the user can do. A question of the work has no room for that.
pub(super) fn advice(why: &str) -> String {
    format!(
        "{why}, and cruisectl doesn't allow that in this step. Update cruisectl. If that doesn't \
         help, ask whoever manages {NAME} on this computer."
    )
}
