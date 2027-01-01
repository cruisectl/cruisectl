//! What Claude Code in a terminal tells about a usage limit.
//!
//! It has no other way to tell it than its hooks: commands that it runs at certain moments,
//! with what has happened as their input. They answer with a sequence that it writes to the
//! terminal, and only a few of those are allowed. So ours looks like a notification with a
//! title that nobody else has. `crate::terminal` hands it on as [`Effect::AgentNews`].
//!
//! It is only good for showing: a command of the agent could write the same.
//!
//! [`Effect::AgentNews`]: crate::terminal::Effect::AgentNews

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::agent::claude::is_usage_limit;
use crate::clean::clean;
use crate::domain::Limit;

/// In seconds. The commands take no time, but the agent waits for them.
const PATIENCE: u32 = 5;
/// Of the words of the program, in characters.
const LONGEST: usize = 300;
/// Of the input that a hook hands on, in characters of Base64. Claude Code drops a sequence
/// of more than about 4,000 without a word.
const MOST_INPUT: usize = 3_000;
/// The limits that count for every model. If another one ends the work, such as "your Opus
/// limit", Claude Code only waits in some cases, and doesn't tell in which.
const OF_ALL_MODELS: [&str; 3] = ["session limit", "weekly limit", "5-hour limit"];

/// The words between the terminal and us. Behind the first two is what the program has told
/// its hook.
const STOPPED: &str = "limit-stops";
const WAITS: &str = "limit-waits";
const STAYS: &str = "limit-stays";
const RESET: &str = "limit-reset";
const OVER: &str = "limit-over";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LimitNews {
    Reached(Limit),
    /// It doesn't go on by itself after all.
    Stays,
    /// The limit is over, and only the user can go on.
    Reset,
    /// The agent got an answer or asks again.
    Over,
}

/// The settings for Claude Code. `continues` is whether it goes on by itself after a limit.
pub(in crate::agent) fn settings(continues: bool) -> String {
    let told = if continues { WAITS } else { STOPPED };
    let hook =
        |command: String| json!([{ "type": "command", "command": command, "timeout": PATIENCE }]);
    let always = || json!([{ "hooks": hook(saying(OVER)) }]);
    let settings = json!({
        "autoContinueAtUsageLimit": continues,
        "hooks": {
            "StopFailure": [
                { "matcher": "rate_limit|billing_error", "hooks": hook(telling(told)) },
            ],
            "Notification": [
                { "matcher": "quota_auto_resume_stale", "hooks": hook(saying(RESET)) },
                // By its documentation, Claude Code never sends the second one while it waits to
                // go on.
                {
                    "matcher": "quota_auto_resume_disabled|idle_prompt",
                    "hooks": hook(saying(STAYS)),
                },
            ],
            // Also when it goes on by itself.
            "UserPromptSubmit": always(),
            "Stop": always(),
        },
    });
    settings.to_string()
}

/// A command that only says this. Its input can have words of the user, which go nowhere.
fn saying(word: &str) -> String {
    format!(
        r#"cat >/dev/null; printf %s '{{"terminalSequence":"\u001b]777;notify;cruisectl;{word}\u0007"}}'"#
    )
}

/// A command that also hands on its input, unless that is too long. Coded, since it is JSON
/// in JSON.
fn telling(word: &str) -> String {
    format!(
        r#"i=$(base64 | tr -d '\n'); [ ${{#i}} -le {MOST_INPUT} ] || i=; printf '{{"terminalSequence":"\\u001b]777;notify;cruisectl;{word};%s\\u0007"}}' "$i""#
    )
}

/// What a hook has told. `None` if it is nothing about a limit, or if it can't be read: then
/// nobody knows, and the state stays as it is.
pub fn heard(news: &str) -> Option<LimitNews> {
    let (word, input) = news.split_once(';').unwrap_or((news, ""));
    match word {
        STOPPED | WAITS => reached(input, word == WAITS).map(LimitNews::Reached),
        STAYS => Some(LimitNews::Stays),
        RESET => Some(LimitNews::Reset),
        OVER => Some(LimitNews::Over),
        _ => None,
    }
}

fn reached(input: &str, continues: bool) -> Option<Limit> {
    if input.is_empty() {
        // It was too long. The agent has stopped, whatever it was.
        return Some(Limit {
            text: String::new(),
            goes_on: false,
        });
    }
    let input: Value = serde_json::from_slice(&STANDARD.decode(input).ok()?).ok()?;
    let text = input["last_assistant_message"].as_str().unwrap_or_default();
    // Servers that are busy have the same word, but are no limit.
    is_usage_limit(input["error"].as_str()?, text).then(|| Limit {
        text: clean(text).chars().take(LONGEST).collect(),
        goes_on: continues && is_of_all_models(text) && resets_soon(text),
    })
}

fn is_of_all_models(text: &str) -> bool {
    let limit = text.split_once("hit your ").map(|(_, limit)| limit);
    limit.is_some_and(|limit| OF_ALL_MODELS.iter().any(|name| limit.starts_with(name)))
}

/// Claude Code only waits by itself if the limit ends within a day. Then it names the time
/// alone, such as "resets 3:45pm", and otherwise also the day.
fn resets_soon(text: &str) -> bool {
    let Some((_, time)) = text.split_once("resets ") else {
        return false;
    };
    let time = time.strip_prefix("at ").unwrap_or(time);
    let rest = time.trim_start_matches(|c: char| c.is_ascii_digit() || c == ':');
    let rest = rest.trim_start().to_ascii_lowercase();
    rest.len() < time.len() && (rest.starts_with("am") || rest.starts_with("pm"))
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::process::{Command, Stdio};

    use super::*;
    use crate::terminal::{Effect, Screen, Size};

    /// Runs the commands that belong to an event, as Claude Code does it, and returns what
    /// the terminal hears.
    fn after(continues: bool, event: &str, kind: &str, input: &Value) -> Vec<LimitNews> {
        let settings: Value = serde_json::from_str(&settings(continues)).expect("JSON");
        let groups = settings["hooks"][event]
            .as_array()
            .expect("an event")
            .iter();
        let fits = |group: &&Value| {
            let matcher = group["matcher"].as_str();
            matcher.is_none_or(|all| all.split('|').any(|one| one == kind))
        };
        let commands = groups
            .filter(fits)
            .filter_map(|group| group["hooks"].as_array());
        let commands = commands.flatten().map(|hook| &hook["command"]);
        commands
            .flat_map(|command| {
                let answer = run(command.as_str().expect("a command"), &input.to_string());
                let answer: Value = serde_json::from_str(&answer).expect("JSON");
                let sequence = answer["terminalSequence"].as_str().expect("a sequence");
                news(sequence)
            })
            .collect()
    }

    fn run(command: &str, input: &str) -> String {
        let mut child = Command::new("/bin/sh")
            .args(["-c", command])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("a shell");
        let mut stdin = child.stdin.take().expect("an input");
        stdin.write_all(input.as_bytes()).expect("write");
        drop(stdin);
        let output = child.wait_with_output().expect("an end");
        String::from_utf8(output.stdout).expect("text")
    }

    /// Nothing of it may be shown.
    fn news(sequence: &str) -> Vec<LimitNews> {
        assert!(sequence.len() < 4000, "Claude Code drops it");
        let mut screen = Screen::new(
            Size {
                columns: 40,
                rows: 4,
            },
            10,
        );
        let effects = screen.feed(sequence.as_bytes()).into_iter();
        assert!(
            screen
                .view()
                .rows
                .iter()
                .all(|row| row.text().trim().is_empty())
        );
        effects
            .filter_map(|effect| match effect {
                Effect::AgentNews(news) => heard(&news),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    fn failure(error: &str, text: &str) -> Value {
        json!({
            "session_id": "abc123",
            "transcript_path": "/h/projects/-w/abc123.jsonl",
            "cwd": "/w",
            "hook_event_name": "StopFailure",
            "error": error,
            "error_details": "429 Too Many Requests",
            "last_assistant_message": text,
        })
    }

    fn failed(continues: bool, error: &str, text: &str) -> Vec<LimitNews> {
        after(continues, "StopFailure", error, &failure(error, text))
    }

    #[test]
    fn a_limit_comes_with_the_words_of_the_program() {
        let text = "You've hit your session limit · resets 3:45pm";
        for goes_on in [true, false] {
            let limit = Limit {
                text: text.into(),
                goes_on,
            };
            assert_eq!(
                failed(goes_on, "rate_limit", text),
                [LimitNews::Reached(limit)]
            );
        }
    }

    #[test]
    fn the_program_only_goes_on_by_itself_if_the_user_wants_it() {
        for continues in [true, false] {
            let settings: Value = serde_json::from_str(&settings(continues)).expect("JSON");
            assert_eq!(settings["autoContinueAtUsageLimit"], continues);
        }
    }

    #[test]
    fn it_only_goes_on_by_itself_if_the_limit_ends_within_a_day() {
        let goes_on = |text: &str| match &failed(true, "rate_limit", text)[..] {
            [LimitNews::Reached(limit)] => limit.goes_on,
            other => panic!("{text}: {other:?}"),
        };
        for soon in [
            "You've hit your session limit · resets 3:45pm",
            "You've hit your 5-hour limit · resets 3pm (Europe/Zurich)",
            "You’ve hit your weekly limit · resets at 3:45 PM",
        ] {
            assert!(goes_on(soon), "{soon}");
        }
        for unsure in [
            "You've hit your weekly limit · resets Mon 12:00am",
            "You've hit your weekly limit · resets Oct 9, 3pm",
            "You've hit your weekly limit · resets 9 Oct",
            "You've hit your weekly limit · resets am",
            // It doesn't wait for the limit of one kind of model if another one is in use.
            "You've hit your Opus limit · resets 3:45pm",
            "You've hit your Sonnet limit · resets 3:45pm",
            "You've hit your Opus weekly limit · resets 3:45pm",
            "You've hit your org's monthly spend limit · your session limit resets 3:45pm",
            "You've hit your team's shared budget",
            "Usage credits required for 1M context",
        ] {
            assert!(!goes_on(unsure), "{unsure}");
        }
        let billing = failed(true, "billing_error", "Credit balance is too low");
        assert!(matches!(&billing[..], [LimitNews::Reached(limit)] if !limit.goes_on));
    }

    #[test]
    fn busy_servers_and_other_failures_are_no_limit() {
        let busy = "API Error: Server is temporarily limiting requests (not your usage limit)";
        assert_eq!(failed(true, "rate_limit", busy), []);
        assert_eq!(
            failed(true, "server_error", "You've hit your session limit"),
            []
        );
    }

    #[test]
    fn the_end_of_a_limit_is_told() {
        let input = json!({ "prompt": "It's \"secret\"; \\ $(touch x) %s\n" });
        for event in ["UserPromptSubmit", "Stop"] {
            assert_eq!(after(true, event, "", &input), [LimitNews::Over], "{event}");
        }
        let notified = |kind| after(true, "Notification", kind, &input);
        for kind in ["quota_auto_resume_disabled", "idle_prompt"] {
            assert_eq!(notified(kind), [LimitNews::Stays], "{kind}");
        }
        assert_eq!(notified("quota_auto_resume_stale"), [LimitNews::Reset]);
        assert_eq!(notified("permission_prompt"), []);
    }

    #[test]
    fn what_can_not_be_read_is_no_news() {
        let coded = |text: &str| STANDARD.encode(text);
        let whole = coded(&failure("rate_limit", "You've hit your limit").to_string());
        assert!(heard(&format!("limit-stops;{whole}")).is_some());
        for odd in [
            String::new(),
            "limit".into(),
            "limit-stops;%".into(),
            format!("limit-stops;{}", &whole[..whole.len() / 8 * 4]),
            format!("limit-stops;{}", coded("{}")),
            format!("limit-stops;{}", coded("7")),
        ] {
            assert_eq!(heard(&odd), None, "{odd}");
        }
    }

    /// Claude Code drops a sequence that is too long, and nobody would know of the limit.
    #[test]
    fn a_limit_is_told_without_its_words_if_they_are_too_long() {
        for continues in [true, false] {
            let mut input = failure("rate_limit", "You've hit your session limit · resets 3pm");
            for size in [1000, 2000, 3000, 100_000] {
                input["error_details"] = json!("x".repeat(size));
                let news = after(continues, "StopFailure", "rate_limit", &input);
                let [LimitNews::Reached(limit)] = &news[..] else {
                    panic!("{size}: {news:?}");
                };
                let is_known = size < 3000;
                assert_eq!(limit.text.is_empty(), !is_known, "{size}");
                assert_eq!(limit.goes_on, continues && is_known, "{size}");
            }
        }
    }

    #[test]
    fn long_and_odd_words_are_cut_and_cleaned() {
        let text = format!(
            "You've hit your limit\u{1b}[31m\n\u{202e}{}",
            "x".repeat(1000)
        );
        let news = failed(false, "rate_limit", &text);
        let [LimitNews::Reached(limit)] = &news[..] else {
            panic!("{news:?}");
        };
        assert_eq!(limit.text.chars().count(), LONGEST);
        assert!(
            !limit
                .text
                .contains(|c: char| c.is_control() || c == '\u{202e}')
        );
    }
}
