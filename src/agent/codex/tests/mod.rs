//! The recorded lines come from the real Codex 0.180.0, which got them from a made-up model
//! without a network. The errors are its own sentences for what a service answers.

use std::fs;
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

use super::Codex;
use super::meter::Meter;
use super::start::command;
use super::thread::Thread;
use crate::agent::lines::Lines;
use crate::agent::program::Program as _;
use crate::agent::samples::{job, place};
use crate::agent::used::UsedTokens;
use crate::agent::{AgentEnd, Rights, Sign, StepJob};
use crate::ai::Program;
use crate::domain::work::{Act, AgentNow, Deed, LimitKind, Spent, StepEnd, Yield};
use crate::pty::AgentHome;

const TOOK: Duration = Duration::from_millis(95_900);
const BUILD: &str = include_str!("lines/build.jsonl");
/// With a model that gets one tool for all, in which it writes a program.
const TOOL: &str = include_str!("lines/tool.jsonl");

fn writer() -> StepJob {
    let mut job = job();
    job.choice.program = Program::Codex;
    job.choice.allowed = vec![Program::Codex];
    job
}

fn reader() -> StepJob {
    StepJob {
        rights: Rights::Read,
        shape: Some(json!({
            "type": "object",
            "required": ["steps"],
            "properties": {"steps": {"type": "array"}},
        })),
        ..writer()
    }
}

/// Reads the output and returns all signs, and the end with this exit code.
fn read(job: &StepJob, output: &str, code: Option<i32>) -> (Vec<Sign>, AgentEnd) {
    let mut program = Codex::new(job, &place());
    let signs = feed(&mut program, output);
    program.count_from(Some(UsedTokens::NOTHING));
    (signs, program.end(code, TOOK))
}

fn feed(program: &mut Codex, output: &str) -> Vec<Sign> {
    let mut lines = Lines::default();
    let mut signs = Vec::new();
    for part in output.as_bytes().chunks(100) {
        let found = lines.take(part);
        signs.extend(found.iter().flat_map(|line| program.read(line)));
    }
    signs.extend(lines.last().iter().flat_map(|line| program.read(line)));
    signs
}

fn end(output: &str) -> AgentEnd {
    read(&writer(), output, Some(0)).1
}

/// The first lines of a run, without its end.
fn begun(count: usize) -> String {
    let lines = BUILD.lines().take(count);
    lines.map(|line| format!("{line}\n")).collect()
}

/// How it ends if the service can't go on.
fn failing(message: &str) -> String {
    let error = json!({"type": "error", "message": message});
    let failed = json!({"type": "turn.failed", "error": {"message": message}});
    format!("{}{error}\n{failed}\n", begun(4))
}

/// The run says this last.
fn saying(text: &str) -> String {
    let said = json!({
        "type": "item.completed",
        "item": {"id": "item_9", "type": "agent_message", "text": text},
    });
    let last = BUILD.lines().last().expect("an end");
    format!("{}{said}\n{last}\n", begun(4))
}

/// Whether another try may help, and why it failed.
fn failure(end: &AgentEnd) -> (bool, &str) {
    match &end.end {
        StepEnd::Failed { why, again } | StepEnd::WrongForm { why, again } => (*again, why),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_clean_result_is_done() {
    let end = end(BUILD);

    assert_eq!(end.end, StepEnd::Done(Yield::Nothing));
    assert_eq!(end.words, "The total now has the discount.");
    assert!(end.refused.is_empty());
}

#[test]
fn a_missing_price_is_unknown_and_not_zero() {
    let expected = Spent {
        seconds: 95,
        turns: Some(2),
        tokens: Some(45),
        cached: Some(10),
        micro_dollars: None,
        is_price_complete: false,
        unpriced: None,
    };
    assert_eq!(end(BUILD).spent, expected);
}

/// It counts from the beginning of the conversation.
#[test]
fn what_earlier_steps_used_up_does_not_count_again() {
    let spent = |before| {
        let mut program = Codex::new(&writer(), &place());
        feed(&mut program, BUILD);
        program.count_from(before);
        let spent = program.end(Some(0), TOOK).spent;
        (spent.tokens, spent.cached)
    };
    let used = |all, cached| Some(UsedTokens { all, cached });
    assert_eq!(spent(used(15, Some(4))), (Some(30), Some(6)));
    // An older step hasn't kept that.
    assert_eq!(spent(used(15, None)), (Some(30), None));
    for unknown in [None, used(46, Some(4))] {
        assert_eq!(spent(unknown), (None, None));
    }
}

#[test]
fn the_conversation_is_known_for_the_next_step() {
    let thread = |output: &str| {
        let mut program = Codex::new(&writer(), &place());
        feed(&mut program, output);
        program.thread()
    };
    let id = Uuid::try_parse("01a2b7a9-a1b1-7242-b9ff-e957cff4fb96").expect("an ID");
    let used = UsedTokens {
        all: 45,
        cached: Some(10),
    };
    assert_eq!(thread(BUILD), Some(Thread::new(id, Some(used))));
    // Nobody knows what it had used up when it was ended.
    assert_eq!(thread(&begun(3)), Some(Thread::new(id, None)));
    assert_eq!(thread(""), None);
    // An agent could name another one later.
    let other = r#"{"type":"thread.started","thread_id":"01a2b7a9-a1b1-7242-b9ff-000000000000"}"#;
    let changed = thread(&format!("{BUILD}{other}\n")).expect("a conversation");
    assert_eq!(changed.id, id);
}

#[test]
fn the_user_sees_what_it_does() {
    let (signs, _) = read(&writer(), BUILD, Some(0));

    let shown: Vec<_> = signs.into_iter().filter(|x| *x != Sign::Alive).collect();
    let expected = [
        Sign::Tool("shell".into()),
        Sign::Tool("edit".into()),
        Sign::Words("The total now has the discount.".into()),
    ];
    assert!(shown == expected, "{shown:?}");
}

/// Its commands are told as well, so it isn't counted beside them.
#[test]
fn a_tool_that_holds_commands_is_no_turn() {
    let end = end(TOOL);

    assert_eq!(end.end, StepEnd::Done(Yield::Nothing));
    assert_eq!(end.spent.turns, Some(1));
}

#[test]
fn a_limit_for_the_turns_ends_it() {
    let mut job = writer();
    job.limits.turns = 1;
    let (signs, end) = read(&job, BUILD, None);
    assert!(signs.contains(&Sign::Over));
    assert_eq!(end.end, StepEnd::Limit(LimitKind::Turns));

    job.limits.turns = 2;
    let (signs, end) = read(&job, BUILD, Some(0));
    assert!(!signs.contains(&Sign::Over));
    assert_eq!(end.end, StepEnd::Done(Yield::Nothing));

    // Also if only the end of each command is told.
    let output: String = BUILD
        .lines()
        .filter(|line| !line.contains("item.started"))
        .map(|line| format!("{line}\n"))
        .collect();
    job.limits.turns = 1;
    let end = read(&job, &output, None).1;
    assert_eq!(end.end, StepEnd::Limit(LimitKind::Turns));
}

#[test]
fn a_reader_gives_its_answer() {
    let (_, end) = read(&reader(), &saying("{\"steps\": [\"a\"]}"), Some(0));

    assert_eq!(end.end, StepEnd::Done(Yield::Nothing));
    assert_eq!(end.answer, Some(json!({"steps": ["a"]})));
    assert_eq!(end.words, "steps:\n- a");
}

/// Whoever was asked for no form may have a reason to write JSON.
#[test]
fn the_words_of_a_writer_stay_as_they_are() {
    let (_, end) = read(&writer(), &saying("{\"steps\": [\"a\"]}"), Some(0));

    assert_eq!(end.words, "{\"steps\": [\"a\"]}");
}

#[test]
fn another_answer_than_the_form_is_a_failure() {
    let long = format!("{{\"steps\": [\"{}\"]}}", "a".repeat(300 * 1024));
    for (text, expected) in [
        ("I am done.", "The agent's answer has no JSON"),
        (
            "{\"steps\": 1}",
            "The agent's answer has a number in `steps` instead of a list",
        ),
        ("", "The agent's answer has no JSON"),
        (&long, "The agent's answer is too long"),
    ] {
        let (_, end) = read(&reader(), &saying(text), Some(0));

        assert!(matches!(end.end, StepEnd::WrongForm { .. }));
        assert_eq!(failure(&end), (true, expected));
        assert_eq!(end.answer, None);
    }
}

/// The sandbox prevents it, so something is wrong if it worked.
#[test]
fn a_reading_step_that_changed_a_file_is_stopped() {
    let (signs, end) = read(&reader(), BUILD, None);

    assert!(signs.iter().any(|sign| matches!(sign, Sign::Strange(_))));
    assert_eq!(failure(&end), (false, "Codex used the tool \"edit\""));
    let tried = BUILD.replace("\"status\":\"completed\"", "\"status\":\"failed\"");
    let (signs, _) = read(&reader(), &tried, Some(0));
    assert!(!signs.iter().any(|sign| matches!(sign, Sign::Strange(_))));
}

/// It has the tool in every step, so only what it does with it can be looked at.
#[test]
fn a_step_that_tries_something_ends_when_it_changes_a_file() {
    let mut job = reader();
    job.rights = Rights::Try;
    let (_, end) = read(&job, BUILD, None);

    let why = "Codex changed a file, but in this step it only tries the app";
    assert_eq!(failure(&end), (false, why));
    let words = format!(
        "{why}. It was a copy, so your work is as before. Let another program do this step, \
         for example with `reviewer = \"claude\"` in the settings of the repo."
    );
    assert_eq!(end.words, words);
}

#[test]
fn a_reading_step_may_make_notes_for_itself() {
    let is_strange = |changes: Value| {
        let item = json!({"type": "file_change", "changes": changes, "status": "completed"});
        let event = json!({"type": "item.completed", "item": item});
        let (signs, _) = read(&reader(), &format!("{}{event}\n", begun(4)), None);
        signs.iter().any(|sign| matches!(sign, Sign::Strange(_)))
    };
    let at = |path: &str| json!({"path": path, "kind": "add"});
    assert!(!is_strange(json!([at("/temp/notes.md"), at("/worker/x")])));
    for changes in [
        json!([at("/temp/notes.md"), at("/work/total.rs")]),
        json!([at("/git/config")]),
        json!([at("/temp/../work/total.rs")]),
        json!([at("total.rs")]),
        json!([{"kind": "add"}]),
        json!(null),
    ] {
        assert!(is_strange(changes.clone()), "{changes}");
    }
}

#[test]
fn a_tool_that_should_not_be_there_stops_it() {
    for (item, name) in [
        (
            json!({"type": "mcp_tool_call", "server": "x", "tool": "send it.now"}),
            "sendit.now",
        ),
        (json!({"type": "mcp_tool_call"}), "mcp"),
        (json!({"type": "web_search", "query": "x"}), "web_search"),
        (
            json!({"type": "collab_tool_call", "tool": "spawn_agent"}),
            "agents",
        ),
    ] {
        for kind in ["item.started", "item.completed"] {
            let event = json!({"type": kind, "item": item});
            let (signs, end) = read(&writer(), &format!("{}{event}\n", begun(4)), None);

            assert!(signs.iter().any(|sign| matches!(sign, Sign::Strange(_))));
            let (again, why) = failure(&end);
            assert!(!again && why.contains(name), "{why}");
            assert!(end.words.contains("Update cruisectl"));
        }
    }
}

/// Codex 0.180.0 has this word, but no step was seen in which it wrote it: it tells nothing
/// about a command that a company forbids.
#[test]
fn what_was_refused_is_named() {
    let refused = BUILD
        .replace("\"exit_code\":1", "\"exit_code\":null")
        .replace("\"status\":\"completed\"", "\"status\":\"declined\"");

    let expected = [
        "shell: /bin/bash -lc 'grep -rn discount .'",
        "edit: /work/total.rs",
    ];
    assert_eq!(end(&refused).refused, expected);

    // An agent chooses the words of a command.
    let declined = |id: usize, command: &str| {
        let item = json!({
            "id": format!("item_{id}"), "type": "command_execution", "command": command,
            "exit_code": null, "status": "declined",
        });
        format!("{}\n", json!({"type": "item.completed", "item": item}))
    };
    let same = declined(1, "a\u{1b}[31m\nb") + &declined(2, "a\u{1b}[31m\nb");
    let refused = end(&same).refused;
    assert_eq!(refused.len(), 1);
    assert!(!refused[0].contains(['\u{1b}', '\n']), "{refused:?}");
    let many: String = (0..60).map(|id| declined(id, &id.to_string())).collect();
    assert_eq!(end(&many).refused.len(), 50);
}

/// Otherwise an older answer would count as the last one.
#[test]
fn an_answer_that_nobody_can_read_is_no_answer() {
    let old = saying("{\"steps\": [\"old\"]}");
    let (old, last) = old.trim_end().rsplit_once('\n').expect("an end");
    let long = json!({
        "type": "item.completed",
        "item": {"id": "x", "type": "agent_message", "text": "a".repeat(1024 * 1024)},
    });
    // What is kept of this one looks like a whole one.
    let said = saying("{\"steps\": [\"cut\"]}");
    let said = said.lines().rev().nth(1).expect("what it said");
    let cut = format!("{said}{}x", " ".repeat(1024 * 1024));
    for lost in ["oops", &long.to_string(), &cut] {
        let (_, end) = read(&reader(), &format!("{old}\n{lost}\n{last}\n"), Some(0));

        let expected = "The agent gave no answer in the form that it was asked for";
        assert_eq!(failure(&end), (true, expected));
    }
}

#[test]
fn an_answer_counts_only_if_the_step_is_done() {
    let (_, end) = read(&reader(), &saying("{\"steps\": [\"a\"]}"), Some(1));

    assert!(failure(&end).0);
    assert_eq!(end.answer, None);
}

#[test]
fn a_command_that_is_told_twice_is_one_turn() {
    let command = BUILD.lines().nth(2).expect("a command");
    let output = BUILD.replace(command, &format!("{command}\n{command}"));

    assert_eq!(end(&output).spent.turns, Some(2));
}

#[test]
fn a_run_without_its_end_is_a_failure() {
    let last = BUILD.lines().last().expect("an end");
    let nothing_done = format!("{}{last}\n", begun(2));
    let went_on = format!("{BUILD}{}\n", BUILD.lines().nth(2).expect("a command"));
    let odd = format!("{BUILD}oops\n");
    let again = format!("{BUILD}{{\"type\":\"turn.started\"}}\n");
    for output in [
        &begun(7),
        "",
        "Error: oops",
        "{\"type\":\"new\"}",
        &nothing_done,
        &went_on,
        &odd,
        &again,
    ] {
        for code in [Some(0), Some(1), None] {
            let (_, end) = read(&writer(), output, code);
            assert!(failure(&end).0, "{output}");
        }
    }
    for code in [Some(1), Some(143), None] {
        let (_, end) = read(&writer(), BUILD, code);
        assert!(failure(&end).0, "{code:?}");
    }
    let unreadable = end(&odd);
    let (_, why) = failure(&unreadable);
    assert!(why.contains("a line that cruisectl can't read"), "{why}");
    let spent = end("").spent;
    assert_eq!((spent.turns, spent.tokens), (None, None));
}

#[test]
fn a_run_that_did_nothing_says_so_with_each_exit_code() {
    let last = BUILD.lines().last().expect("an end");
    let nothing_done = format!("{}{last}\n", begun(2));
    for code in [Some(0), Some(1), None] {
        let (_, end) = read(&writer(), &nothing_done, code);
        assert_eq!(failure(&end), (true, "Codex ended without doing anything"));
    }
    for (code, why) in [
        (
            Some(1),
            "Codex gave a result, but then failed (exit code 1)",
        ),
        (None, "Codex gave a result, but then failed"),
    ] {
        let (_, end) = read(&writer(), BUILD, code);
        assert_eq!(failure(&end), (true, why));
    }
}

/// Such as one that a service has put into its answer.
#[test]
fn the_words_of_an_error_can_not_change_the_terminal() {
    let (_, end) = read(&writer(), &failing("oops \u{1b}[31mred"), Some(1));

    assert!(end.words.contains("oops"), "{}", end.words);
    assert!(!end.words.contains('\u{1b}'), "{:?}", end.words);
}

#[test]
fn a_step_reaches_only_the_service_of_openai() {
    let job = writer();
    let home = AgentHome::new("/h".into());

    let call = command(&Codex::new(&job, &place()), None, &job, &home);

    assert_eq!(call.hosts, ["api.openai.com"]);
    assert_eq!(call.model, None);
}

#[test]
fn foreign_text_names_no_skill() {
    let mut job = reader();
    job.data = json!({"changes": "+ echo $deploy", "$deploy": ["[$deploy](SKILL.md)"]});
    let home = AgentHome::new("/h".into());

    let input = command(&Codex::new(&job, &place()), None, &job, &home).input;

    assert!(!input.contains('$'), "{input}");
    let data = input.lines().last().expect("a line");
    let data: Value = serde_json::from_str(data).expect("one line of JSON");
    assert_eq!(data["data"], job.data);
}

#[test]
fn a_refused_key_is_a_login() {
    let message = "unexpected status 401 Unauthorized: Incorrect API key provided: sk-made-*cdef., \
                   url: https://api.openai.com/v1/responses";
    let (_, end) = read(&writer(), &failing(message), Some(1));

    assert_eq!(end.end, StepEnd::Login("codex login".into()));
}

#[test]
fn a_limit_of_the_service_asks() {
    for message in [
        "Quota exceeded. Check your plan and billing details.",
        "You’ve hit your usage limit. Upgrade to Pro (https://chatgpt.com/explore/pro), visit \
         https://chatgpt.com/settings/usage to purchase more credits or try again at 4:46 PM.",
        "exceeded retry limit, last status: 429 Too Many Requests",
        "rate limit exceeded: Rate limit reached. Please try again in 11.054s.",
    ] {
        let (signs, end) = read(&writer(), &failing(message), Some(1));

        assert!(signs.contains(&Sign::Limit { until: None }), "{message}");
        assert_eq!(end.end, StepEnd::UsageLimit { until: None }, "{message}");
        assert_eq!(end.words, message);
    }
}

#[test]
fn other_errors_say_what_helps() {
    for (message, why, again) in [
        (
            "The model `gpt-x` does not exist or you do not have access to it.",
            "Codex can't use the model in your settings",
            false,
        ),
        (
            "Codex ran out of room in the model's context window. Start a new thread or clear \
             earlier history before retrying.",
            "Codex stopped, because the conversation got too long for the model",
            false,
        ),
        (
            "Invalid prompt: your prompt was flagged as potentially violating our usage policy.",
            "Codex got no answer, because the model refused this task",
            false,
        ),
        (
            r#"{"error": {"message": "Unsupported value: 'max'", "param": "reasoning.effort"}}"#,
            "Codex can't use this model with the thinking level in your settings",
            false,
        ),
        (
            r#"{"error": {"message": "Invalid value: tools", "code": "invalid_value"}}"#,
            "Codex sent a request that was refused",
            false,
        ),
        (
            "We’re currently experiencing high demand, which may cause temporary errors.",
            "Codex got no answer, because its service has a problem",
            true,
        ),
        (
            "unexpected status 400 Bad Request: x",
            "Codex sent a request that was refused",
            false,
        ),
        (
            "unexpected status 403 Forbidden: x",
            "Codex sent a request that was refused",
            false,
        ),
        (
            "stream disconnected before completion: x",
            "Codex got no answer, because its service has a problem",
            true,
        ),
        (
            "Connection failed: error sending request",
            "Codex got no answer, because its service has a problem",
            true,
        ),
        (
            "request timeout",
            "Codex got no answer, because its service has a problem",
            true,
        ),
        (
            "unexpected status 503 Service Unavailable: x",
            "Codex got no answer, because its service has a problem",
            true,
        ),
        ("Something new", "Codex stopped with an error", true),
        ("", "Codex stopped with an error", true),
    ] {
        let (_, end) = read(&writer(), &failing(message), Some(1));
        assert_eq!(failure(&end), (again, why), "{message}");
    }
    let raw = r#"{"error": {"message": "Invalid value: tools", "code": "invalid_value"}}"#;
    let (_, end) = read(&writer(), &failing(raw), Some(1));
    assert_eq!(end.words, "Invalid value: tools");
}

#[test]
fn another_try_is_no_failure() {
    let again = json!({
        "type": "error",
        "message": "Reconnecting... 2/5 (unexpected status 401 Unauthorized: x)",
    });
    let (first, rest) = BUILD.split_at(begun(2).len());
    let output = format!("{first}{again}\n{rest}");
    let (signs, end) = read(&writer(), &output, Some(0));
    assert!(signs.contains(&Sign::Retry { at: None }));
    assert_eq!(end.end, StepEnd::Done(Yield::Nothing));

    // If it was the last one, it says why.
    let (_, end) = read(&writer(), &format!("{first}{again}\n"), None);
    assert_eq!(end.end, StepEnd::Login("codex login".into()));
    assert_eq!(end.words, "unexpected status 401 Unauthorized: x");
    let bare = json!({"type": "error", "message": "Reconnecting... 2/5"});
    let (_, end) = read(&writer(), &format!("{first}{bare}\n"), None);
    assert_eq!(end.words, "Reconnecting... 2/5");
    // A warning comes as something that it has done.
    let warning = r#"{"type":"item.completed","item":{"id":"x","type":"error","message":"m"}}"#;
    let (_, end) = read(&writer(), &format!("{first}{warning}\n{rest}"), Some(0));
    assert_eq!(end.end, StepEnd::Done(Yield::Nothing));
}

#[test]
fn success_with_an_error_is_no_success() {
    let error = json!({"type": "error", "message": "Something broke"});
    let end = end(&format!("{BUILD}{error}\n"));

    assert_eq!(failure(&end), (true, "Codex stopped with an error"));
    assert_eq!(end.words, "Something broke");
}

/// A conversation that goes on without it would think as hard as the program does by itself.
#[test]
fn how_hard_it_thinks_is_an_option_of_each_step() {
    let mut job = writer();
    job.choice.model = Some("gpt-6-sol#medium".into());
    let id = Uuid::from_u128(7);
    let home = AgentHome::new("/agents/codex".into());
    for thread in [None, Some(Thread::new(id, None))] {
        let goes_on = thread.is_some();
        let call = command(&Codex::new(&job, &place()), thread, &job, &home);

        let options = &call.arguments[3..5];
        assert_eq!(options, ["--model=gpt-6-sol", "--effort=medium"]);
        assert_eq!(call.arguments.iter().any(|one| one == "resume"), goes_on);
    }
}

#[test]
fn only_its_own_conversation_is_gone_on_with() {
    let folder = tempfile::tempdir().expect("temp dir");
    let sessions = folder.path().join("sessions");
    let day = sessions.join("2026/12/27");
    std::fs::create_dir_all(&day).expect("create");
    let id = Uuid::from_u128(7);
    let used = UsedTokens {
        all: 3,
        cached: Some(2),
    };
    let thread = Thread::new(id, Some(used));
    thread.save(folder.path()).expect("save");
    assert_eq!(Thread::read(folder.path()), Some(thread));

    assert!(thread.file_in(&sessions).is_none());
    let write = |name: String| std::fs::write(day.join(name), "x").expect("write");
    write(format!(
        "rollout-2026-12-27T13-19-03-{}.jsonl",
        Uuid::from_u128(8)
    ));
    assert!(thread.file_in(&sessions).is_none());
    write(format!("rollout-2026-12-27T13-19-03-{id}.jsonl"));
    assert!(thread.file_in(&sessions).is_some());

    let file = day.join(format!("rollout-2026-12-27T13-19-03-{id}.jsonl"));
    std::fs::rename(&file, folder.path().join("other")).expect("move");
    std::os::unix::fs::symlink(folder.path().join("other"), &file).expect("link");
    assert!(thread.file_in(&sessions).is_none());
    std::fs::rename(folder.path().join("other"), &file).expect("move");
    assert!(thread.file_in(&sessions).is_some());

    // Nothing is looked for behind a link.
    std::fs::rename(&sessions, folder.path().join("away")).expect("move");
    std::fs::create_dir(&sessions).expect("create");
    std::os::unix::fs::symlink(folder.path().join("away/2026"), sessions.join("2026"))
        .expect("link");
    assert!(thread.file_in(&sessions).is_none());
}

/// So that the next step begins a new one.
#[test]
fn a_conversation_that_can_not_go_on_is_forgotten() {
    let mut going_on = writer();
    going_on.conversation.is_started = true;
    let is_stuck = |job: &StepJob, output: &str, code| {
        let mut program = Codex::new(job, &place());
        feed(&mut program, output);
        (program.is_stuck(code), program.has_lost(""))
    };
    assert_eq!(is_stuck(&going_on, "", Some(1)), (true, true));
    // It has begun one, or we have ended it.
    assert_eq!(is_stuck(&going_on, &begun(1), Some(1)), (false, false));
    assert!(!is_stuck(&going_on, "", None).0);
    assert_eq!(is_stuck(&writer(), "", Some(1)), (false, false));
    let too_long = failing("Codex ran out of room in the model's context window. Start anew.");
    // This one has cost something, so it isn't lost before the next step.
    assert_eq!(is_stuck(&writer(), &too_long, Some(1)), (true, false));
    assert!(!is_stuck(&writer(), &failing("Something new"), Some(1)).0);
}

#[test]
fn a_saved_name_that_can_not_be_read_is_none() {
    let folder = tempfile::tempdir().expect("temp dir");
    assert_eq!(Thread::read(folder.path()), None);
    for text in ["", "{}", "{\"id\": \"--last\", \"tokens\": 1}"] {
        std::fs::write(folder.path().join("thread.json"), text).expect("write");
        assert_eq!(Thread::read(folder.path()), None, "{text}");
    }
}

/// So that no reader takes it for a value of the wrong kind.
#[test]
fn odd_events_are_no_end() {
    for value in [
        json!(null),
        json!([]),
        json!("x"),
        json!({"a": 1}),
        json!(-1),
    ] {
        for kind in [
            "thread.started",
            "turn.completed",
            "turn.failed",
            "error",
            "item.started",
            "item.completed",
        ] {
            let mut event: Value = json!({"type": kind});
            for field in ["thread_id", "usage", "error", "message", "item"] {
                event[field] = value.clone();
            }
            let mut program = Codex::new(&writer(), &place());
            feed(&mut program, &format!("{event}\n"));
            let end = program.end(Some(0), TOOK);
            assert!(!matches!(end.end, StepEnd::Done(_)), "{event}");
        }
    }
}

#[test]
fn it_tells_what_it_does_while_it_runs() {
    let mut program = Codex::new(&writer(), &place());
    assert_eq!(program.now(), AgentNow::default());
    let now = BUILD.lines().map(|line| {
        program.read(line.as_bytes());
        // Its lines only tell the commands, and those are no answers of the model.
        let act = program.now().act;
        assert_eq!(
            program.now(),
            AgentNow {
                act,
                ..AgentNow::default()
            }
        );
        act.expect("it has begun")
    });
    let now: Vec<_> = now.collect();

    let expected = [
        Act::Thinks,
        Act::Thinks,
        Act::Does(Deed::Run),
        Act::Thinks,
        Act::Does(Deed::Change),
        Act::Thinks,
        Act::Thinks,
        Act::Thinks,
    ];
    assert_eq!(now, expected);
    program.read(b"half a line");
    assert_eq!(program.now().act, None);
}

#[tokio::test]
async fn it_tells_how_often_it_has_asked_the_model_so_far() {
    let sessions = TempDir::new().expect("temp dir");
    let mut meter = Meter::new(sessions.path().into(), None, 9);
    let mut program = Codex::new(&writer(), &place());
    program.count_from(Some(UsedTokens::NOTHING));
    program.follow(&meter);
    let answer = |tokens: u64| {
        let total = json!({"input_tokens": tokens, "output_tokens": 5});
        let about = json!({"type": "token_count", "info": {"total_token_usage": total}});
        format!("{}\n", json!({"type": "event_msg", "payload": about}))
    };
    let day = sessions.path().join("2026/12/27");
    fs::create_dir_all(&day).expect("create");
    let file = day.join("rollout-2026-12-27T13-19-03-x.jsonl");
    fs::write(file, answer(10) + &answer(20) + &answer(30)).expect("write");

    meter.look().await;

    let now = program.now();
    assert_eq!((now.turns, now.tokens), (Some(3), Some(35)));
    // Nobody knows how many of them are from this step.
    program.count_from(None);
    assert_eq!((program.now().turns, program.now().tokens), (Some(3), None));
}
