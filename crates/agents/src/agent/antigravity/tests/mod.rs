//! The recorded lines come from the real Antigravity CLI 1.6.6, which got them from a made-up
//! model without a network. Only its list of all tools is shorter here. The errors are those
//! that it wrote for answers of a made-up service.

use std::time::Duration;

use serde_json::{Value, json};

use super::start::{command, parts};
use super::step::Antigravity;
use crate::agent::lines::{Lines, MOST_LINE};
use crate::agent::program::Program as _;
use crate::agent::samples::{CONVERSATION, job, place};
use crate::agent::{AgentEnd, Rights, Sign, StepJob};
use crate::ai::Program;
use crate::domain::work::{Act, AgentNow, Deed, LimitKind, Spent, StepEnd, Yield};

const TOOK: Duration = Duration::from_millis(95_900);
const BUILD: &str = include_str!("lines/build.jsonl");
/// Where it was started for them.
const EMPTY: &str = "/home/empty";

fn writer() -> StepJob {
    let mut job = job();
    job.choice.program = Program::Antigravity;
    job.choice.allowed = vec![Program::Antigravity];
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

fn started(job: &StepJob) -> Antigravity {
    let mut program = Antigravity::new(job, &place());
    program.starts_in(EMPTY.into());
    program
}

fn feed(program: &mut Antigravity, output: &str) -> Vec<Sign> {
    let mut lines = Lines::default();
    let mut signs = Vec::new();
    for part in output.as_bytes().chunks(100) {
        let found = lines.take(part);
        signs.extend(found.iter().flat_map(|line| program.read(line)));
    }
    signs.extend(lines.last().iter().flat_map(|line| program.read(line)));
    signs
}

/// Reads the output and returns all signs, and the end with this exit code.
fn read(job: &StepJob, output: &str, code: Option<i32>) -> (Vec<Sign>, AgentEnd) {
    let mut program = started(job);
    let signs = feed(&mut program, output);
    (signs, program.end(code, TOOK))
}

fn end(output: &str) -> AgentEnd {
    read(&writer(), output, Some(0)).1
}

/// The first lines of a run, without its end.
fn begun(count: usize) -> String {
    let lines = BUILD.lines().take(count);
    lines.map(|line| format!("{line}\n")).collect()
}

fn last() -> &'static str {
    BUILD.lines().last().expect("an end")
}

fn step(number: u64, state: &str, kind: &str, more: &Value) -> String {
    let mut step = json!({"step_index": number, "state": state, "step_type": kind});
    let more = more.as_object().expect("an object").clone();
    step.as_object_mut().expect("an object").extend(more);
    format!("{}\n", json!({"event": "step_update", "step_update": step}))
}

fn answer(number: u64, text: &str) -> String {
    step(
        number,
        "DONE",
        "agent_response",
        &json!({"text_delta": text}),
    )
}

fn tool(number: u64, state: &str, name: &str) -> String {
    step(number, state, "tool", &json!({"tool_name": name}))
}

/// The run says this last.
fn saying(pieces: &[&str]) -> String {
    let piece = |text: &&str| {
        let text = json!({"text_delta": text});
        step(9, "ACTIVE", "agent_response", &text)
    };
    let pieces: String = pieces.iter().map(piece).collect();
    let done = answer(9, "\n");
    format!("{}{pieces}{done}{}\n", begun(2), last())
}

/// The agent uses this tool, and it ends like this.
fn using(name: &str, state: &str) -> String {
    let used = tool(2, "ACTIVE", name) + &tool(2, state, name);
    format!("{}{used}{}{}\n", begun(2), answer(3, "Done."), last())
}

fn result(result: &Value) -> String {
    format!("{}\n", json!({"event": "result", "result": result}))
}

/// How it ends if the service can't go on.
fn failing(message: &str) -> String {
    let result = result(&json!({"status": "ERROR", "error": message}));
    let error = step(1, "DONE", "error_message", &json!({}));
    format!("{}{error}{result}", begun(2))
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
    let spent = Spent {
        seconds: 95,
        turns: Some(4),
        tokens: Some(4 * (65 + 40)),
        cached: Some(4 * 40),
        micro_dollars: None,
        is_price_complete: false,
        unpriced: None,
    };
    assert_eq!(end(BUILD).spent, spent);
}

/// Its own sum has those of all steps before this one too.
#[test]
fn only_the_tokens_of_this_step_count() {
    let sum = json!({"total_tokens": 9_000, "cache_read_tokens": 9_000});
    let output = begun(12) + &result(&json!({"status": "SUCCESS", "usage": sum}));
    assert_eq!(end(&output).spent.tokens, Some(420));
    // Also of one that is cut off.
    let (_, end) = read(&writer(), &begun(6), None);
    assert_eq!(end.spent.tokens, Some(210));
}

/// It can write to the output of Antigravity CLI, also before Antigravity CLI does.
#[test]
fn an_agent_can_not_hide_what_it_took() {
    let made_up = |number: u64| {
        let usage = json!({"usage": {"input_tokens": 0, "output_tokens": 0, "total_tokens": 0}});
        step(number, "DONE", "agent_response", &usage)
    };
    let real: Vec<_> = BUILD.lines().skip(2).collect();
    let before = begun(2) + &made_up(1) + &made_up(3) + &made_up(7) + &real.join("\n");
    let after = begun(12) + &made_up(3) + &made_up(7) + &begun(12) + last();
    for output in [before, after] {
        let spent = end(&output).spent;
        assert_eq!((spent.tokens, spent.turns), (Some(420), Some(4)));
    }
}

/// Seen with the real Antigravity CLI 1.6.6: it holds them back while a command still runs. The
/// file of the conversation has told all of them by then.
#[test]
fn events_that_come_late_do_not_end_a_step_that_kept_its_limit() {
    let mut job = writer();
    job.limits.turns = 4;
    let mut program = started(&job);
    for number in [1, 3, 5, 7] {
        program.answered(number);
    }
    assert_eq!(program.now().turns, Some(4));

    let signs = feed(&mut program, BUILD);

    assert!(!signs.contains(&Sign::Over));
    assert_eq!(
        program.end(Some(0), TOOK).end,
        StepEnd::Done(Yield::Nothing)
    );
}

#[test]
fn what_has_no_number_can_not_be_counted() {
    let output = BUILD.replace("\"step_index\"", "\"index\"");
    let (signs, end) = read(&writer(), &output, Some(0));

    // The first is the task, and the second the first answer.
    assert!(matches!(signs[2], Sign::Strange(_)));
    let why = "Antigravity CLI did something without a number";
    assert_eq!(failure(&end), (false, why));
}

#[test]
fn the_user_sees_what_it_does() {
    let (signs, _) = read(&writer(), BUILD, Some(0));

    let shown: Vec<_> = signs
        .into_iter()
        .filter(|sign| *sign != Sign::Alive)
        .collect();
    let tool = |name: &str| Sign::Tool(name.into());
    assert_eq!(
        shown,
        [
            tool("read_file"),
            Sign::Words("The discount is missing.".into()),
            tool("edit_file"),
            tool("run_command"),
            Sign::Words("The total now has the discount.".into()),
        ]
    );
}

/// They come as the model writes them, so a word can be in two of them.
#[test]
fn pieces_of_one_text_are_shown_together() {
    let output = saying(&["The to", "tal is", " right."]);
    let (signs, end) = read(&writer(), &output, Some(0));

    let words = signs.iter().filter(|sign| matches!(sign, Sign::Words(_)));
    assert_eq!(
        words.collect::<Vec<_>>(),
        [&Sign::Words("The total is right.".into())]
    );
    assert_eq!(end.words, "The total is right.");
    assert_eq!(end.spent.turns, Some(1));
}

#[test]
fn what_was_said_before_it_was_ended_is_not_lost() {
    let piece = step(
        1,
        "ACTIVE",
        "agent_response",
        &json!({"text_delta": "I am"}),
    );
    let (_, end) = read(&writer(), &(begun(2) + &piece), None);

    assert_eq!(end.words, "I am");
}

#[test]
fn it_ends_after_its_last_turn() {
    let mut job = writer();
    job.limits.turns = 3;
    let (signs, end) = read(&job, BUILD, None);
    assert_eq!(signs.last(), Some(&Sign::Over));
    assert_eq!(end.end, StepEnd::Limit(LimitKind::Turns));
    assert_eq!(end.spent.turns, Some(3));

    job.limits.turns = 4;
    let (_, end) = read(&job, BUILD, Some(0));
    assert_eq!(end.end, StepEnd::Done(Yield::Nothing));
}

/// Seen with the real Antigravity CLI 1.6.6: it asked 600 times in 50 seconds.
#[test]
fn a_model_that_says_nothing_is_not_asked_for_ever() {
    let nothing: String = (1..=6).map(|number| answer(number, "")).collect();
    let interrupted = result(&json!({"status": "ERROR", "error": "interrupted"}));
    let output = begun(2) + &nothing + &interrupted;

    let (signs, end) = read(&writer(), &output, None);

    assert_eq!(signs.last(), Some(&Sign::Over));
    let why = "Antigravity CLI got only empty answers from the model";
    assert_eq!(failure(&end), (true, why));
}

#[test]
fn a_reader_gives_its_answer() {
    let output = saying(&["```json\n{\"steps\": ", "[\"a\"]}\n```"]);
    let (_, end) = read(&reader(), &output, Some(0));

    assert_eq!(end.end, StepEnd::Done(Yield::Nothing));
    assert_eq!(end.answer, Some(json!({"steps": ["a"]})));
    assert_eq!(end.words, "steps:\n- a");
}

#[test]
fn another_answer_than_the_form_is_a_failure() {
    for (text, why) in [
        ("Done.", "The agent's answer has no JSON"),
        (
            "{\"steps\": 1}",
            "The agent's answer has a number in `steps` instead of a list",
        ),
    ] {
        let (_, end) = read(&reader(), &saying(&[text]), Some(0));
        assert!(matches!(end.end, StepEnd::WrongForm { .. }));
        assert_eq!(failure(&end), (true, why), "{text}");
        assert_eq!(end.answer, None);
    }
}

/// The end that looks like the answer could belong to something else.
#[test]
fn an_answer_that_is_not_whole_is_no_answer() {
    let long = "x".repeat(MOST_LINE / 2);
    let answer = "\n{\"steps\": []}";
    let (_, end) = read(&reader(), &saying(&[&long, answer]), Some(0));
    assert!(end.answer.is_some());
    let cut = saying(&[&long, answer, &long, &long]);
    let (_, end) = read(&reader(), &cut, Some(0));
    assert_eq!(end.answer, None);
    let unreadable = format!(
        "{}{}no JSON\n{}\n",
        begun(2),
        self::answer(1, answer),
        last()
    );
    let (_, end) = read(&reader(), &unreadable, Some(0));
    assert_eq!(end.answer, None);
}

#[test]
fn an_answer_counts_only_if_the_step_is_done() {
    let (_, end) = read(&reader(), &saying(&["{\"steps\": []}"]), Some(1));

    assert_eq!(end.answer, None);
    let why = "Antigravity CLI gave a result, but then failed (exit code 1)";
    assert_eq!(failure(&end), (true, why));
}

/// In another folder, hooks and servers of the repo could run.
#[test]
fn it_is_stopped_at_once_if_it_did_not_start_as_we_asked() {
    let other_folder = BUILD.replace(EMPTY, "/work");
    let other_agent = BUILD.replace("\"cruisectl\"", "\"default\"");
    let no_name = BUILD.replacen("\"conversation_id\"", "\"id\"", 1);
    let (_, no_start) = BUILD.split_once('\n').expect("lines");
    for (output, why) in [
        (&*other_folder, "Antigravity CLI started in another folder"),
        (&*other_agent, "Antigravity CLI started another agent"),
        (&*no_name, "Antigravity CLI didn't name its conversation"),
        (
            no_start,
            "Antigravity CLI didn't say which agent it started",
        ),
    ] {
        let (signs, end) = read(&writer(), output, Some(0));
        assert!(matches!(signs[0], Sign::Strange(_)), "{why}");
        assert_eq!(failure(&end), (false, why));
    }
}

#[test]
fn a_tool_that_should_not_be_there_stops_it() {
    for tool in ["search_web", "call_mcp_tool"] {
        let (signs, end) = read(&writer(), &using(tool, "DONE"), Some(0));
        let is_strange = |sign: &&Sign| matches!(sign, Sign::Strange(_));
        assert_eq!(signs.iter().filter(is_strange).count(), 1, "{tool}");
        let why = format!("Antigravity CLI used the tool \"{tool}\"");
        assert_eq!(failure(&end), (false, &*why));
        assert!(end.words.contains("Update cruisectl"), "{}", end.words);
    }
    for tool in ["write_file", "run_command", "manage_task"] {
        assert_eq!(end(&using(tool, "DONE")).end, StepEnd::Done(Yield::Nothing));
    }
}

/// It has the tools in every step, so only what it does with them can be looked at.
#[test]
fn a_step_that_tries_something_ends_when_it_changes_a_file() {
    let mut job = writer();
    job.rights = Rights::Try;
    let (signs, end) = read(&job, BUILD, None);

    assert!(signs.iter().any(|sign| matches!(sign, Sign::Strange(_))));
    let why = "Antigravity CLI changed a file, but in this step it only tries the app";
    assert_eq!(failure(&end), (false, why));
    assert!(end.words.contains("It was a copy"), "{}", end.words);

    let changing = |tool: &str, state: &str, about: Value| {
        let about = json!({"tool_name": tool, "tool_info": {"parameters": about}});
        let output = begun(2) + &step(2, state, "tool", &about) + &answer(3, "Done.") + last();
        !matches!(read(&job, &output, Some(0)).1.end, StepEnd::Done(_))
    };
    let at = |path: &str| json!({"Path": path});
    for tool in ["edit_file", "write_file"] {
        for about in [
            at("/work/new"),
            at("/git/config"),
            at("/temp/../work/new"),
            at("new"),
            json!({}),
        ] {
            assert!(changing(tool, "DONE", about.clone()), "{tool}: {about}");
        }
        assert!(!changing(tool, "DONE", at("/temp/notes.md")));
        assert!(!changing(tool, "ERROR", at("/work/new")));
    }
    assert!(!changing("read_file", "DONE", at("/work/new")));
}

/// The sandbox prevents it, so something is wrong if it worked.
#[test]
fn a_reading_step_that_changed_a_file_is_stopped() {
    let (_, end) = read(&reader(), BUILD, None);

    let why = "Antigravity CLI used the tool \"edit_file\"";
    assert_eq!(failure(&end), (false, why));
}

/// The model can ask for any name, also for one that isn't there.
#[test]
fn what_was_refused_is_named() {
    let refused = end(&using("search_web", "ERROR"));
    assert_eq!(refused.end, StepEnd::Done(Yield::Nothing));
    assert_eq!(refused.refused, ["search_web"]);
    let failed = end(&using("read_file", "ERROR"));
    assert!(failed.refused.is_empty());
}

/// It ends then, and calls that a success.
#[test]
fn a_step_that_was_not_allowed_something_is_not_done() {
    let denied = json!([{"action": "command", "display_name": "rm a"}]);
    let denied = json!({"status": "SUCCESS", "denied_actions": denied});
    let output = begun(2) + &answer(1, "I delete it.") + &result(&denied);

    let end = end(&output);

    let why = "Antigravity CLI wanted to do something that its rules don't allow, and stopped \
               there";
    assert_eq!(failure(&end), (false, why));
    assert_eq!(end.refused, ["command"]);
}

/// Seen with the real Antigravity CLI 1.6.6, when its service failed once.
#[test]
fn a_success_without_a_last_answer_is_none() {
    let success = format!("{}\n", last());
    let used = tool(2, "ACTIVE", "run_command") + &tool(2, "DONE", "run_command");
    let error = step(3, "DONE", "error_message", &json!({}));
    for middle in [
        String::new(),
        answer(1, ""),
        answer(1, "I will look.") + &used,
        answer(1, "I will look.") + &error,
    ] {
        let end = end(&(begun(2) + &middle + &success));
        let why = "Antigravity CLI ended without an answer of the model";
        assert_eq!(failure(&end), (true, why), "{middle}");
    }
    let went_on = begun(2) + &error + &answer(4, "Done.") + &success;
    assert_eq!(end(&went_on).end, StepEnd::Done(Yield::Nothing));
}

#[test]
fn a_run_without_its_end_is_a_failure() {
    for (output, code, why) in [
        (begun(9), None, "Antigravity CLI stopped without a result"),
        (
            String::new(),
            Some(1),
            "Antigravity CLI stopped without a result (exit code 1)",
        ),
        (
            format!("{}no JSON\n", begun(9)),
            Some(0),
            "Antigravity CLI wrote a line that cruisectl can't read, and then no result (exit \
             code 0)",
        ),
        (
            format!("{BUILD}{}", answer(20, "More")),
            Some(0),
            "Antigravity CLI stopped without a result (exit code 0)",
        ),
    ] {
        let (_, end) = read(&writer(), &output, code);
        assert_eq!(failure(&end), (true, why));
    }
}

/// Its start alone would look like a whole one.
#[test]
fn a_line_that_is_too_long_is_not_read() {
    let long = format!("{}{}x\n", last(), " ".repeat(MOST_LINE));
    let (_, end) = read(&writer(), &(begun(12) + &long), Some(0));

    let why = "Antigravity CLI wrote a line that cruisectl can't read, and then no result (exit \
               code 0)";
    assert_eq!(failure(&end), (true, why));
}

#[test]
fn a_step_reaches_only_the_service_of_google() {
    let mut job = writer();
    job.choice.model = Some("--yolo".into());

    let call = command(&job, Some(CONVERSATION));

    assert_eq!(call.hosts, ["generativelanguage.googleapis.com"]);
    let options = [
        "--agent=cruisectl",
        "--output-format=stream-json",
        "--disable-slash-commands",
        &format!("--conversation={CONVERSATION}"),
        "--model=--yolo",
    ];
    assert_eq!(call.arguments, options);
    // The answer has to fit this, and nothing else tells it.
    assert!(!call.input.contains("JSON Schema"));
    let call = command(&reader(), None);
    assert!(call.input.contains("JSON Schema"));
    assert!(!call.arguments.concat().contains("--conversation"));
}

#[test]
fn how_hard_it_thinks_is_an_option_of_each_step() {
    let mut job = writer();
    job.choice.model = Some("gemini-4-neon#low".into());
    for goes_on in [None, Some(CONVERSATION)] {
        let arguments = command(&job, goes_on).arguments;
        assert!(arguments.ends_with(&["--model=gemini-4-neon".into(), "--effort=low".into()]));
    }
}

#[test]
fn a_long_task_is_cut_into_parts_with_nothing_left_out() {
    // The first cut would be in the middle of an é.
    let task = "1é234\n".repeat(20_000);
    let parts = parts(&task);
    assert_eq!(parts.len(), 4);
    assert!(parts.iter().all(|part| part.len() <= 40_000));
    assert_eq!(parts.concat(), task);
}

/// As the real one writes the errors of its service.
fn of_service(code: u16, message: &str, status: &str) -> String {
    format!(
        "agent executor error: generating and executing: Error {code}, Message: {message}, \
         Status: {status}, Details: []"
    )
}

#[test]
fn a_refused_key_is_a_login() {
    let command = Program::Antigravity.login_command();
    for (code, message, status) in [
        (
            400,
            "API key not valid. Please pass a valid API key.",
            "INVALID_ARGUMENT",
        ),
        (
            400,
            "API key expired. Please renew the API key.",
            "INVALID_ARGUMENT",
        ),
        (
            403,
            "Your API key was reported as leaked. Please use another API key.",
            "PERMISSION_DENIED",
        ),
    ] {
        let output = failing(&of_service(code, message, status));
        let (_, end) = read(&writer(), &output, Some(3));
        assert_eq!(end.end, StepEnd::Login(command.into()), "{message}");
    }
}

#[test]
fn a_limit_of_the_service_asks() {
    for message in [
        "You exceeded your current quota.",
        "Your project has exceeded its monthly spending cap.",
    ] {
        let message = of_service(429, message, "RESOURCE_EXHAUSTED");
        let (signs, end) = read(&writer(), &failing(&message), Some(3));
        assert!(signs.contains(&Sign::Limit { until: None }));
        assert_eq!(end.end, StepEnd::UsageLimit { until: None });
        assert_eq!(end.words, message);
    }
}

#[test]
fn other_errors_say_what_helps() {
    let own = |text: &str| format!("agent executor error: generating and executing: {text}");
    for (message, again, why) in [
        (
            of_service(404, "models/gemini-9 is not found", "NOT_FOUND"),
            false,
            "can't use the model in your settings",
        ),
        (
            of_service(
                400,
                "The input token count (9) exceeds the maximum number of tokens allowed (8).",
                "INVALID_ARGUMENT",
            ),
            false,
            "stopped, because the conversation got too long for the model",
        ),
        (
            of_service(403, "Your project has been denied access.", "x"),
            false,
            "may not use its service with this key",
        ),
        (
            "invalid model selection (--model \"gemini-4-neon\" --effort \"max\"): gemini-4-neon has \
             no \"max\" effort (available: low, medium, high, xhigh)"
                .into(),
            false,
            "can't use this model with the thinking level in your settings",
        ),
        (
            of_service(400, "User location is not supported for the API use.", "x"),
            false,
            "sent a request that was refused",
        ),
        (
            of_service(503, "The model is overloaded.", "UNAVAILABLE"),
            true,
            "got no answer, because its service has a problem",
        ),
        (
            own("A response attempt was blocked by content safety filters"),
            true,
            "got no answer, because its service has blocked it",
        ),
        (
            own("the model exceeded the output token limit"),
            true,
            "stopped, because an answer of the model got too long",
        ),
        ("interrupted".into(), true, "stopped with an error"),
    ] {
        let (_, end) = read(&writer(), &failing(&message), Some(3));
        let why = format!("Antigravity CLI {why}");
        assert_eq!(failure(&end), (again, &*why), "{message}");
        assert_eq!(end.words, message);
    }
}

#[test]
fn the_words_of_an_error_can_not_change_the_terminal() {
    let (_, end) = read(&writer(), &failing("a\u{1b}[31m\u{202e}b"), Some(1));

    assert_eq!(end.words, "a[31mb");
}

#[test]
fn a_conversation_that_can_not_go_on_is_forgotten() {
    let stuck = |output: &str| {
        let mut program = started(&writer());
        feed(&mut program, output);
        (program.has_lost(""), program.is_stuck())
    };
    let unknown = format!("conversation \"{CONVERSATION}\" not found");
    let unknown = result(&json!({"status": "ERROR", "error": unknown}));
    assert_eq!(stuck(&unknown), (true, true));
    // Once it runs, the words can be from anywhere.
    assert_eq!(stuck(&(begun(2) + &unknown)), (false, false));
    assert_eq!(stuck(""), (false, false), "it was ended");
    assert_eq!(stuck(BUILD), (false, false));
    let long = failing("Error 400, Message: it exceeds the maximum number of tokens allowed");
    assert_eq!(stuck(&long), (false, true));
}

#[test]
fn odd_events_are_no_end() {
    for line in [
        "{}",
        "{\"event\": 5}",
        "{\"event\": \"step_update\"}",
        "{\"event\": \"step_update\", \"step_update\": {\"step_type\": \"new\"}}",
        "{\"event\": \"new\"}",
    ] {
        let output = format!("{}{line}\n", begun(12));
        assert!(!matches!(end(&output).end, StepEnd::Done(_)), "{line}");
        let output = format!("{}{line}\n{}\n", begun(12), last());
        assert_eq!(end(&output).end, StepEnd::Done(Yield::Nothing), "{line}");
    }
}

#[test]
fn it_tells_what_it_does_while_it_runs() {
    let mut program = started(&writer());
    assert_eq!(program.now(), AgentNow::default());
    let now = BUILD.lines().map(|line| {
        program.read(line.as_bytes());
        let now = program.now();
        // A step doesn't tell a price, so its user looks at these.
        assert_eq!(now.tokens, now.turns.map(|turns| turns * 105));
        assert_eq!(
            (now.cached, now.micro_dollars),
            (now.turns.map(|turns| turns * 40), None)
        );
        (now.act.expect("it has begun"), now.turns)
    });
    let now: Vec<_> = now.collect();

    let expected = [
        (Act::Thinks, None),
        (Act::Thinks, None),
        (Act::Thinks, Some(1)),
        (Act::Does(Deed::Read), Some(1)),
        (Act::Thinks, Some(1)),
        (Act::Thinks, Some(2)),
        (Act::Does(Deed::Change), Some(2)),
        (Act::Thinks, Some(2)),
        (Act::Thinks, Some(3)),
        (Act::Does(Deed::Run), Some(3)),
        (Act::Thinks, Some(3)),
        (Act::Thinks, Some(4)),
        (Act::Thinks, Some(4)),
    ];
    assert_eq!(now, expected);
    program.read(b"half a line");
    assert_eq!(program.now().act, None);
}

/// Else the user would only read that it uses a tool.
#[test]
fn every_tool_has_words_for_the_user() {
    for tool in super::settings::TOOLS {
        assert_ne!(Deed::of_tool(tool), Deed::Other, "{tool}");
    }
}
