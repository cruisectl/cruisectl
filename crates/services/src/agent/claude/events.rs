//! The lines that Claude Code writes, one event as JSON in each. New kinds of
//! events come with new versions, so those that we don't know are skipped.

use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use super::command::{SWITCHED_OFF, built_in, tools};
use super::fault::{Fault, Limit, is_known};
use super::result::{Outcome, tokens};
use super::{Claude, NAME, Rest};
use crate::agent::lines::MOST_LINE;
use crate::agent::used::sum;
use crate::agent::words::{identifier, name};
use crate::agent::{Rights, Sign};
use crate::ai::Version;

/// The tool with which it gives an answer in the form that we asked for.
const ANSWER_TOOL: &str = "StructuredOutput";
/// These are there without being asked for, and change nothing.
const OWN_TOOLS: [&str; 2] = [ANSWER_TOOL, "EndConversation"];
/// In bytes.
const MOST_VERSION: usize = 12;
const MOST_NAME: usize = 40;
/// Those of its own plugins that we have seen, besides those that are switched off.
/// The first two guard the rules of a company and only come with one.
pub(super) const KNOWN_PLUGINS: [&str; 6] = [
    "cc-plugin-sec-default",
    "cc-plugin-hipaa-default",
    "cc-plugin-privacy",
    "cc-plugin-flag-gate",
    "cc-plugin-flag",
    "cc-plugin-verbs",
];
/// In one start, so that nobody can fill the log.
const MOST_NOTED: usize = 10;
const MOST_WAIT: SignedDuration = SignedDuration::from_hours(8 * 24);

pub(super) fn read(claude: &mut Claude, line: &[u8]) -> Vec<Sign> {
    if line.trim_ascii().is_empty() {
        return Vec::new();
    }
    // The start of a longer line could look like a whole one.
    let event = (line.len() <= MOST_LINE).then(|| serde_json::from_slice(line).ok());
    let Some(event @ Value::Object(_)) = event.flatten() else {
        claude.rest = Rest::Unreadable;
        claude.doing.lose();
        return vec![Sign::Alive];
    };
    take(claude, &event)
}

fn take(claude: &mut Claude, event: &Value) -> Vec<Sign> {
    claude.doing.goes_on();
    let text = |field: &str| event[field].as_str().unwrap_or_default();
    claude.has_gone_on |= matches!(
        (text("type"), text("subtype")),
        ("system", "init") | ("assistant" | "user", _)
    );
    match (text("type"), text("subtype")) {
        ("system", "init") => {
            claude.counts_on = counts_on(&event["claude_code_version"]);
            return vec![begin(claude, event)];
        }
        ("system", "api_retry") => {
            let at = retry_time(event, (claude.now)());
            return vec![Sign::Retry { at }];
        }
        ("system", "permission_denied") => claude.refused.add_name(&event["tool_name"]),
        ("rate_limit_event", _) => return vec![limit(claude, &event["rate_limit_info"])],
        ("assistant", _) => {
            claude.rest = claude.rest.max(Rest::Work);
            count(claude, &event["message"]);
            let signs = said(claude, &event["message"]["content"]);
            let text = texts(&signs);
            let is_answer = event["error"].is_null() && !is_known(&text);
            claude.fault = event["error"].as_str().map(|kind| Fault {
                kind: name(kind),
                text,
            });
            if is_answer {
                claude.has_answered = true;
                // So the limit is over.
                claude.limit = None;
            }
            return signs;
        }
        ("user", _) => {
            claude.rest = claude.rest.max(Rest::Work);
            let parts = event["message"]["content"].as_array();
            for part in parts.into_iter().flatten() {
                let tool = part["tool_use_id"].as_str();
                claude.doing.end(tool.unwrap_or_default());
            }
        }
        ("result", _) => {
            claude.refused.add_calls(&event["permission_denials"]);
            let outcome = Outcome::read(event, claude.fault.take());
            let told = claude.told.take();
            // After a crash, the result doesn't have them.
            claude.tokens = sum(claude.tokens, outcome.tokens.or(told));
            claude.outcome = Some(outcome);
            claude.doing.end_all();
            claude.rest = Rest::Nothing;
        }
        _ => {}
    }
    vec![Sign::Alive]
}

/// Counts the answers of the model by their IDs.
fn count(claude: &mut Claude, message: &Value) {
    let id = message["id"].as_str();
    if id.is_some() && claude.message.as_deref() != id {
        claude.message = id.map(Into::into);
        claude.turns += 1;
        // What the program says itself, such as about a login, took none.
        let used = tokens(&message["usage"]).filter(|used| used.all > 0);
        claude.told = sum(claude.told, used);
        claude.doing.end_all();
    }
}

/// Whether the total of this version has what earlier runs of the conversation
/// cost.
fn counts_on(version: &Value) -> bool {
    let version = Version::find(version.as_str().unwrap_or_default());
    version.is_some_and(|version| version >= Version(2, 1, 277))
}

/// Checks that it runs as we asked for.
fn begin(claude: &mut Claude, event: &Value) -> Sign {
    match strange(claude.rights, event) {
        None => {
            // An agent could write more lines like this one.
            if !claude.has_begun {
                note_plugins(event);
            }
            claude.has_begun = true;
            Sign::Alive
        }
        Some(why) => {
            let sign = Sign::Strange(advice(&why));
            claude.strange.get_or_insert(why);
            sign
        }
    }
}

/// What is wrong with the start, short enough for a question to the user.
fn strange(rights: Rights, event: &Value) -> Option<String> {
    let is_known = |tool: &Value| {
        let known = tools(rights).iter().chain(&OWN_TOOLS);
        known.into_iter().any(|known| tool == known)
    };
    let never = |_: &Value| false;
    let mode = &event["permissionMode"];
    let problem = unexpected("MCP server", &event["mcp_servers"], never)
        .or_else(|| unexpected("plugin", &event["plugins"], is_own_plugin))
        .or_else(|| unexpected("tool", &event["tools"], is_known))
        .or_else(|| {
            let is_right = mode == "dontAsk";
            (!is_right).then(|| format!("started with the rights \"{}\"", named(mode, MOST_NAME)))
        })?;
    let version = named(&event["claude_code_version"], MOST_VERSION);
    Some(format!("{NAME} {version} {problem}"))
}

/// Newer versions bring plugins of their own and list them too. One that we don't
/// know is allowed, or each new version could stop all agents. What it can use
/// still has to be in the list of tools. One from a repo, a folder or a marketplace
/// has its real place here.
fn is_own_plugin(plugin: &Value) -> bool {
    let name = plugin["name"].as_str().unwrap_or_default();
    let is_built_in = plugin["path"] == "builtin" && plugin["source"] == built_in(name);
    is_built_in && !name.is_empty() && !should_be_off(name)
}

/// Also under a new name, which our setting would miss. Another of these plugins
/// got the start of its name only in a later version.
fn should_be_off(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let is_same = |off: &str| name == off || off.strip_prefix("cc-plugin-") == Some(&name);
    name.contains("agents-md") || SWITCHED_OFF.into_iter().any(is_same)
}

/// A plugin that we don't know may have to be switched off too.
fn note_plugins(event: &Value) {
    let version = named(&event["claude_code_version"], MOST_VERSION);
    for plugin in unknown_plugins(event) {
        tracing::warn!("{NAME} {version} has a plugin of its own that is new: {plugin}");
    }
}

pub(super) fn unknown_plugins(event: &Value) -> Vec<String> {
    let all = event["plugins"].as_array().into_iter().flatten();
    let unknown = all.map(|plugin| &plugin["name"]).filter(|name| {
        let is_known = |known: &&str| *name == *known;
        !KNOWN_PLUGINS.iter().any(is_known)
    });
    let names = unknown.map(|name| named(name, MOST_NAME));
    names.take(MOST_NOTED).collect()
}

/// The same with what the user can do. A question of the work has no room for
/// that.
pub(super) fn advice(why: &str) -> String {
    format!(
        "{why}, and cruisectl doesn't allow that in this step. Update cruisectl. If that doesn't \
         help, ask whoever manages {NAME} on this computer."
    )
}

/// What is wrong with this list if it has something that we don't know.
fn unexpected(kind: &str, list: &Value, is_known: impl Fn(&Value) -> bool) -> Option<String> {
    let Some(list) = list.as_array() else {
        return Some(format!("didn't say with which {kind}s it started"));
    };
    let other = list.iter().find(|one| !is_known(one))?;
    let text = if other.is_object() {
        &other["name"]
    } else {
        other
    };
    Some(format!(
        "started with the {kind} \"{}\"",
        named(text, MOST_NAME)
    ))
}

/// A name that a repo may have chosen, so it can't become a sentence.
fn named(value: &Value, most: usize) -> String {
    let name = identifier(value.as_str().unwrap_or_default(), most);
    if name.is_empty() { "?".into() } else { name }
}

/// What the agent says in these signs.
fn texts(signs: &[Sign]) -> String {
    let texts = signs.iter().filter_map(|sign| match sign {
        Sign::Words(text) => Some(text.as_str()),
        _ => None,
    });
    texts.collect::<Vec<_>>().join("\n")
}

/// When it tries again. A limit names a moment, other faults a delay.
fn retry_time(event: &Value, now: Timestamp) -> Option<Timestamp> {
    let limit = moment(&event["usage_limit"]["resets_at"], now);
    limit.or_else(|| {
        let delay = event["retry_delay_ms"].as_u64()?;
        let delay = SignedDuration::from_millis(delay.try_into().ok()?);
        now.checked_add(delay).ok().filter(|at| is_soon(*at, now))
    })
}

/// In whole seconds since 1970. One that can't be the end of a limit is unknown.
fn moment(value: &Value, now: Timestamp) -> Option<Timestamp> {
    let moment = Timestamp::from_second(value.as_i64()?).ok();
    moment.filter(|at| is_soon(*at, now))
}

/// No limit lasts longer than a week. An agent can write lines like those of its
/// program, and that may not stop a work for years.
fn is_soon(at: Timestamp, now: Timestamp) -> bool {
    at.duration_since(now) <= MOST_WAIT
}

fn limit(claude: &mut Claude, info: &Value) -> Sign {
    match info["status"].as_str() {
        Some("rejected") => {
            // Without credits, no time ends it: somebody has to buy some.
            let is_paid = info["errorCode"] != "credits_required";
            let until = moment(&info["resetsAt"], (claude.now)()).filter(|_| is_paid);
            claude.limit = Some(Limit { until });
            return Sign::Limit { until };
        }
        Some("allowed" | "allowed_warning") => claude.limit = None,
        _ => {}
    }
    Sign::Alive
}

/// The words and tools in a message of the agent.
fn said(claude: &mut Claude, content: &Value) -> Vec<Sign> {
    let parts = content.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut signs = Vec::new();
    for part in parts {
        let field = |field: &str| part[field].as_str().unwrap_or_default();
        match field("type") {
            "text" => {
                let shown = claude.words.add(field("text"));
                signs.extend((!shown.is_empty()).then_some(Sign::Words(shown)));
            }
            "tool_use" if field("name") != ANSWER_TOOL => {
                claude.doing.begin(field("id"), field("name"));
                signs.push(Sign::Tool(name(field("name"))));
            }
            _ => {}
        }
    }
    if signs.is_empty() {
        signs.push(Sign::Alive);
    }
    signs
}
