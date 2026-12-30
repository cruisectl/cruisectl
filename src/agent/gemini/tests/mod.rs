//! The recorded lines come from the real Gemini CLI 0.74.1, which got them from a made-up model
//! without a network. The errors are those that it wrote for answers of a made-up service.

use std::time::Duration;

use serde_json::{Value, json};

use super::start::command;
use super::step::Gemini;
use crate::agent::lines::{Lines, MOST_LINE};
use crate::agent::program::{Call, Program as _};
use crate::agent::samples::{CONVERSATION, job};
use crate::agent::{AgentEnd, Rights, Sign, StepJob};
use crate::ai::Program;
use crate::domain::work::{Act, AgentNow, Deed, LimitKind, Spent, StepEnd, Yield};
use crate::pty::AgentHome;

const TOOK: Duration = Duration::from_millis(95_900);
const BUILD: &str = include_str!("lines/build.jsonl");

fn writer() -> StepJob {
    let mut job = job();
    job.choice.program = Program::Gemini;
    job.choice.allowed = vec![Program::Gemini];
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

fn trier() -> StepJob {
    StepJob {
        rights: Rights::Try,
        ..reader()
    }
}

fn going_on() -> StepJob {
    let mut job = writer();
    job.conversation.is_started = true;
    job
}

fn feed(program: &mut Gemini, output: &str) -> Vec<Sign> {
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
    let mut program = Gemini::new(job);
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

fn piece(text: &str) -> Value {
    json!({"type": "message", "role": "assistant", "content": text, "delta": true})
}

/// The run says this last.
fn saying(pieces: &[&str]) -> String {
    let pieces: String = pieces
        .iter()
        .map(|text| format!("{}\n", piece(text)))
        .collect();
    format!("{}{pieces}{}\n", begun(4), last())
}

/// The agent uses this tool, and it ends like this.
fn using(tool: &str, result: &Value) -> String {
    let used = json!({"type": "tool_use", "tool_name": tool, "tool_id": "x", "parameters": {}});
    let mut done = json!({"type": "tool_result", "tool_id": "x"});
    let result = result.as_object().expect("an object").clone();
    done.as_object_mut().expect("an object").extend(result);
    format!("{}{used}\n{done}\n{}\n", begun(2), last())
}

/// How it ends if the service can't go on.
fn failing(message: &str) -> String {
    let error = json!({"type": "Error", "message": message});
    let stats = json!({"total_tokens": 0});
    let result = json!({"type": "result", "status": "error", "error": error, "stats": stats});
    format!("{}{result}\n", begun(2))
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
        tokens: Some(60),
        cached: Some(25),
        micro_dollars: None,
        is_price_complete: false,
        unpriced: None,
    };
    assert_eq!(end(BUILD).spent, spent);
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
            tool("replace"),
            tool("run_shell_command"),
            Sign::Words("The total now has the discount.".into()),
        ]
    );
}

/// They come as the model writes them, so a word can be in two of them.
#[test]
fn pieces_of_one_text_are_shown_together() {
    let (signs, end) = read(
        &writer(),
        &saying(&["The to", "tal is", " right."]),
        Some(0),
    );

    let words = signs.iter().filter(|sign| matches!(sign, Sign::Words(_)));
    assert_eq!(
        words.collect::<Vec<_>>(),
        [&Sign::Words("The total is right.".into())]
    );
    assert_eq!(end.words, "The total is right.");
}

#[test]
fn what_was_said_before_it_was_ended_is_not_lost() {
    let output = format!("{}{}\n", begun(4), piece("I am looking"));
    let (_, end) = read(&writer(), &output, None);

    assert_eq!(end.words, "I am looking");
}

/// Tools that the model asks for at once are one answer.
#[test]
fn an_answer_with_several_tools_is_one_turn() {
    let used = |id: &str| json!({"type": "tool_use", "tool_name": "glob", "tool_id": id});
    let done = |id: &str| json!({"type": "tool_result", "tool_id": id, "status": "success"});
    let output = format!(
        "{}{}\n{}\n{}\n{}\n{}\n{}\n{}\n",
        begun(2),
        piece("I look."),
        used("a"),
        used("b"),
        done("a"),
        done("b"),
        piece("Done."),
        last(),
    );
    assert_eq!(end(&output).spent.turns, Some(2));
}

#[test]
fn its_limit_for_the_turns_ends_it() {
    let error = json!({"type": "FatalTurnLimitedError", "message": "Reached max session turns"});
    let stats = json!({"total_tokens": 45});
    let result = json!({"type": "result", "status": "error", "error": error, "stats": stats});
    let output = format!("{}{result}\n", begun(8));

    let (_, end) = read(&writer(), &output, Some(53));

    assert_eq!(end.end, StepEnd::Limit(LimitKind::Turns));
    assert_eq!((end.spent.turns, end.spent.tokens), (Some(3), Some(45)));
}

#[test]
fn a_reader_gives_its_answer() {
    let output = saying(&["```json\n{\"steps\": ", "[\"a\"]}\n```"]);
    let (_, end) = read(&reader(), &output, Some(0));

    assert_eq!(end.end, StepEnd::Done(Yield::Nothing));
    assert_eq!(end.answer, Some(json!({"steps": ["a"]})));
    assert_eq!(end.words, "steps:\n- a");
}

/// Whoever was asked for no form may have a reason to write JSON.
#[test]
fn the_words_of_a_writer_stay_as_they_are() {
    let (_, end) = read(&writer(), &saying(&["{\"steps\": [\"a\"]}"]), Some(0));

    assert_eq!(end.words, "{\"steps\": [\"a\"]}");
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
    let whole = saying(&[&long, answer]);
    let (_, end) = read(&reader(), &whole, Some(0));
    assert!(end.answer.is_some());
    let cut = saying(&[&long, answer, &long, &long]);
    let (_, end) = read(&reader(), &cut, Some(0));
    assert_eq!(end.answer, None);
    let unreadable = format!("{}{}\nno JSON\n{}\n", begun(4), piece(answer), last());
    let (_, end) = read(&reader(), &unreadable, Some(0));
    assert_eq!(end.answer, None);
}

#[test]
fn an_answer_counts_only_if_the_step_is_done() {
    let (_, end) = read(&reader(), &saying(&["{\"steps\": []}"]), Some(1));

    assert_eq!(end.answer, None);
    let why = "Gemini CLI gave a result, but then failed (exit code 1)";
    assert_eq!(failure(&end), (true, why));
}

#[test]
fn a_tool_that_should_not_be_there_stops_it() {
    let worked = json!({"status": "success", "output": "x"});
    for (job, tool) in [
        (writer(), "google_web_search"),
        (writer(), "mcp_server_tool"),
        (reader(), "run_shell_command"),
        (reader(), "write_file"),
        (trier(), "write_file"),
        (trier(), "replace"),
    ] {
        let (signs, end) = read(&job, &using(tool, &worked), Some(0));
        let is_strange = |sign: &Sign| matches!(sign, Sign::Strange(_));
        assert_eq!(
            signs.iter().filter(|sign| is_strange(sign)).count(),
            1,
            "{tool}"
        );
        let why = format!("Gemini CLI used the tool \"{tool}\"");
        assert_eq!(failure(&end), (false, &*why));
        assert!(end.words.contains("Update cruisectl"), "{}", end.words);
    }
    let (_, end) = read(&writer(), &using("write_file", &worked), Some(0));
    assert_eq!(end.end, StepEnd::Done(Yield::Nothing));
    let (signs, _) = read(&trier(), &using("run_shell_command", &worked), Some(0));
    assert!(!signs.iter().any(|sign| matches!(sign, Sign::Strange(_))));
}

/// The model can ask for any name, also for one that isn't there.
#[test]
fn what_was_refused_is_named() {
    let refused = |kind: &str| json!({"status": "error", "error": {"type": kind}});
    for (tool, kind) in [
        ("web_fetch", "tool_not_registered"),
        ("run_shell_command", "policy_violation"),
        ("read_file", "path_not_in_workspace"),
    ] {
        let end = end(&using(tool, &refused(kind)));
        assert_eq!(end.end, StepEnd::Done(Yield::Nothing), "{tool}");
        assert_eq!(end.refused, [tool]);
    }
    let end = end(&using("read_file", &refused("file_not_found")));
    assert!(end.refused.is_empty());
}

#[test]
fn the_end_of_a_tool_that_nobody_knows_is_no_other_tool() {
    let done = json!({"type": "tool_result", "tool_id": "y", "status": "success"});
    let output = format!("{}{done}\n{}\n", begun(4), last());
    assert_eq!(end(&output).end, StepEnd::Done(Yield::Nothing));
}

#[test]
fn a_run_without_its_end_is_a_failure() {
    let nothing = format!("{}{}\n", begun(2), last());
    for (output, code, why) in [
        (begun(9), None, "Gemini CLI stopped without a result"),
        (
            String::new(),
            Some(1),
            "Gemini CLI stopped without a result (exit code 1)",
        ),
        (
            format!("{}no JSON\n", begun(9)),
            Some(0),
            "Gemini CLI wrote a line that cruisectl can't read, and then no result (exit code 0)",
        ),
        (nothing, Some(0), "Gemini CLI ended without doing anything"),
        (
            format!("{BUILD}{}\n", piece("More")),
            Some(0),
            "Gemini CLI stopped without a result (exit code 0)",
        ),
    ] {
        let (_, end) = read(&writer(), &output, code);
        assert_eq!(failure(&end), (true, why));
    }
}

#[test]
fn a_step_reaches_only_the_service_of_google() {
    let mut job = going_on();
    job.choice.model = Some("--yolo".into());

    let call = command(&job, &AgentHome::new("/home/.gemini".into()))
        .ok()
        .expect("a call");

    assert_eq!(call.hosts, ["generativelanguage.googleapis.com"]);
    assert_eq!(call.environment[0], ("GEMINI_CLI_HOME", "/home".into()));
    let options = [
        "--skip-trust",
        "--admin-policy=/home/.gemini/cruisectl.toml",
        "--output-format=stream-json",
        &format!("--resume={CONVERSATION}"),
        "--model=--yolo",
    ];
    assert_eq!(call.arguments, options);
    // The answer has to fit this, and nothing else tells it.
    assert!(!call.input.contains("JSON Schema"));
    let has = |call: &Call, name: &str, value: &str| {
        let mut all = call.environment.iter();
        all.any(|(other, its)| *other == name && its == value)
    };
    let file = "/home/.gemini/ripgreprc";
    assert!(has(&call, "GEMINI_RESTRICTED_MODE", "true"));
    assert!(!has(&call, "RIPGREP_CONFIG_PATH", file));
    // The branch could name files that its search then leaves out.
    for rights in [Rights::Read, Rights::Try] {
        let job = StepJob { rights, ..reader() };
        let call = command(&job, &AgentHome::new("/home/.gemini".into()))
            .ok()
            .expect("a call");
        assert!(call.input.contains("JSON Schema"));
        assert!(has(&call, "GEMINI_RESTRICTED_MODE", "true"));
        assert!(has(&call, "RIPGREP_CONFIG_PATH", file));
    }
}

/// Seen with the real Gemini CLI 0.74.1: `@@` in our words added the file `logo@2x.md`.
#[test]
fn no_file_of_the_repo_gets_into_the_task_by_its_name() {
    let mut job = reader();
    job.instructions = "The numbers in the lines with `@@` are those of the lines.".into();
    job.data = json!({"changes": "@@ -1 +1 @@ @logo.md"});

    let call = command(&job, &AgentHome::new("/home/.gemini".into()));
    let input = call.ok().expect("a call").input;

    assert!(input.contains(r"lines with `\@\@` are"), "{input}");
    assert!(!input.replace(r"\@", "").contains('@'), "{input}");
    let (_, data) = input.split_once("# Data\n\n").expect("data");
    let data: Value = serde_json::from_str(data).expect("JSON");
    assert_eq!(data["data"], job.data);
}

#[test]
fn a_refused_key_is_a_login() {
    let command = Program::Gemini.login_command();
    for message in [
        "[API Error: API key not valid. Please pass a valid API key.]",
        "[API Error: API key expired. Please renew the API key.]",
        "[API Error: Your API key was reported as leaked. Please use another API key.]",
    ] {
        let (_, end) = read(&writer(), &failing(message), None);
        assert_eq!(end.end, StepEnd::Login(command.into()), "{message}");
    }
}

#[test]
fn a_limit_of_the_service_asks() {
    for message in [
        "[API Error: You have exhausted your daily quota on this model.]\nPlease wait",
        "[API Error: You exceeded your current quota.]",
        // It adds the second line to each answer 429.
        "[API Error: Your project has exceeded its monthly spending cap.]\nPlease wait and try \
         again later. To increase your limits, request a quota increase through AI Studio",
    ] {
        let (signs, end) = read(&writer(), &failing(message), None);
        assert!(signs.contains(&Sign::Limit { until: None }));
        assert_eq!(end.end, StepEnd::UsageLimit { until: None });
        assert_eq!(end.words, message);
    }
}

#[test]
fn other_errors_say_what_helps() {
    for (message, code, again, why) in [
        (
            "[API Error: models/gemini-9 is not found for API version v1beta]",
            Some(1),
            false,
            "Gemini CLI can't use the model in your settings",
        ),
        (
            "[API Error: The input token count (9) exceeds the maximum number of tokens allowed]",
            None,
            false,
            "Gemini CLI stopped, because the conversation got too long for the model",
        ),
        // A status such as 403 looks like a signal in the sandbox.
        (
            "[API Error: Your project has been denied access. Please contact support.]",
            None,
            false,
            "Gemini CLI sent a request that was refused",
        ),
        (
            "[API Error: User location is not supported for the API use.]",
            None,
            false,
            "Gemini CLI sent a request that was refused",
        ),
        (
            "[API Error: The model is overloaded. Please try again later.]",
            Some(503 % 256),
            true,
            "Gemini CLI got no answer, because its service has a problem",
        ),
        (
            "Something new",
            Some(1),
            true,
            "Gemini CLI stopped with an error",
        ),
    ] {
        let (_, end) = read(&writer(), &failing(message), code);
        assert_eq!(failure(&end), (again, why), "{message}");
        assert_eq!(end.words, message);
    }
}

/// Then nobody refused anything, and it can go on.
#[test]
fn one_that_somebody_has_ended_can_try_again() {
    let stopped = json!({"type": "FatalCancellationError", "message": "Operation cancelled."});
    let result = json!({"type": "result", "status": "error", "error": stopped});
    let (_, end) = read(&writer(), &format!("{}{result}\n", begun(4)), None);
    assert_eq!(failure(&end), (true, "Gemini CLI stopped with an error"));
}

/// Such as one that the service didn't want to give. Gemini CLI ends with 0 then.
#[test]
fn an_empty_answer_is_no_success() {
    let error = json!({
        "type": "error",
        "severity": "error",
        "message": "The model returned an empty response with no text or thoughts.",
    });
    let result = json!({"type": "result", "status": "error", "stats": {"total_tokens": 60}});
    let (_, end) = read(
        &writer(),
        &format!("{}{error}\n{result}\n", begun(2)),
        Some(0),
    );

    let why = "Gemini CLI got an empty answer from the model";
    assert_eq!(failure(&end), (true, why));
    assert_eq!(end.spent.tokens, Some(60));
}

/// Gemini CLI ends with these two lines and 0, wherever the agent was.
#[test]
fn an_agent_that_only_repeats_itself_is_not_done() {
    let warning = json!({
        "type": "error",
        "severity": "warning",
        "message": "Loop detected, stopping execution",
    });
    let (_, end) = read(
        &writer(),
        &format!("{}{warning}\n{}\n", begun(4), last()),
        Some(0),
    );
    let why = "Gemini CLI stopped, because the model did the same thing again and again";
    assert_eq!(failure(&end), (true, why));

    let went_on = piece("Done.");
    let output = format!("{}{warning}\n{went_on}\n{}\n", begun(4), last());
    assert_eq!(self::end(&output).end, StepEnd::Done(Yield::Nothing));
}

#[test]
fn a_problem_that_it_got_over_is_no_failure() {
    let of = |severity: &str| json!({"type": "error", "severity": severity, "message": "x"});
    for severity in ["warning", "error"] {
        let output = format!(
            "{}{}\n{}\n{}\n",
            begun(4),
            of(severity),
            piece("Done."),
            last()
        );
        assert_eq!(end(&output).end, StepEnd::Done(Yield::Nothing));
    }
    // Something else has ended it then.
    let output = format!("{}{}\n{}\n", begun(4), of("error"), piece("I go on."));
    let (_, end) = read(&writer(), &output, None);
    assert_eq!(failure(&end), (true, "Gemini CLI stopped without a result"));
}

#[test]
fn the_words_of_an_error_can_not_change_the_terminal() {
    let (_, end) = read(&writer(), &failing("a\u{1b}[31m\u{202e}b"), Some(1));

    assert_eq!(end.words, "a[31mb");
}

/// It names the conversation once it could read it.
#[test]
fn a_conversation_that_can_not_go_on_is_forgotten() {
    let stuck = |job: &StepJob, output: &str, code: Option<i32>| {
        let mut program = Gemini::new(job);
        feed(&mut program, output);
        (program.has_lost(""), program.is_stuck(code))
    };
    assert_eq!(stuck(&going_on(), "", Some(42)), (true, true));
    assert_eq!(stuck(&going_on(), "", None), (true, false), "it was ended");
    assert_eq!(stuck(&going_on(), "", Some(1)), (true, false));
    assert_eq!(stuck(&writer(), "", Some(42)), (false, false));
    assert_eq!(stuck(&going_on(), BUILD, Some(0)), (false, false));
    let long = failing("Context window will overflow (estimated: 9, remaining: 1)");
    assert_eq!(stuck(&writer(), &long, Some(1)), (false, true));
}

#[test]
fn odd_events_are_no_end() {
    for line in [
        "{}",
        "{\"type\": 5}",
        "{\"type\": \"tool_result\"}",
        "{\"type\": \"tool_use\"}",
    ] {
        let output = format!("{}{line}\n", begun(9));
        assert!(!matches!(end(&output).end, StepEnd::Done(_)), "{line}");
        let output = format!("{}{line}\n{}\n", begun(9), last());
        assert_eq!(end(&output).end, StepEnd::Done(Yield::Nothing), "{line}");
    }
}

#[test]
fn it_tells_what_it_does_while_it_runs() {
    let mut program = Gemini::new(&writer());
    assert_eq!(program.now(), AgentNow::default());
    let now = BUILD.lines().map(|line| {
        program.read(line.as_bytes());
        let now = program.now();
        assert_eq!((now.tokens, now.micro_dollars), (None, None));
        (now.act.expect("it has begun"), now.turns)
    });
    let now: Vec<_> = now.collect();

    let expected = [
        (Act::Thinks, None),
        (Act::Thinks, None),
        (Act::Does(Deed::Read), Some(1)),
        (Act::Thinks, Some(1)),
        (Act::Does(Deed::Change), Some(2)),
        (Act::Thinks, Some(2)),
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
    for tool in
        super::settings::tools(Rights::Write).filter(|tool| *tool != "list_background_processes")
    {
        assert_ne!(Deed::of_tool(tool), Deed::Other, "{tool}");
    }
}
