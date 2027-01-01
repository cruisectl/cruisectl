//! The recorded lines come from the real GitHub Copilot CLI 1.0.129, which got them from a
//! made-up GitHub without a network. The errors are those that it wrote for answers of that one.

use std::ffi::OsString;
use std::fs;
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::meter::{Conversations, Meter, Used};
use super::start::{command, tools};
use super::step::Copilot;
use crate::agent::lines::{Lines, MOST_LINE};
use crate::agent::program::{Call, Program as _};
use crate::agent::samples::{CONVERSATION, job};
use crate::agent::{AgentEnd, Rights, Sign, StepJob};
use crate::ai::Program;
use crate::domain::work::{Act, AgentNow, Deed, LimitKind, StepEnd, Yield};
use crate::pty::AgentHome;

const TOOK: Duration = Duration::from_millis(95_900);
const BUILD: &str = include_str!("lines/build.jsonl");
const EVENTS: &str = include_str!("lines/events.jsonl");

fn writer() -> StepJob {
    let mut job = job();
    job.choice.program = Program::Copilot;
    job.choice.allowed = vec![Program::Copilot];
    job
}

fn with_rights(rights: Rights) -> StepJob {
    StepJob {
        rights,
        shape: Some(json!({
            "type": "object",
            "required": ["steps"],
            "properties": {"steps": {"type": "array"}},
        })),
        ..writer()
    }
}

fn reader() -> StepJob {
    with_rights(Rights::Read)
}

fn going_on() -> StepJob {
    let mut job = writer();
    job.conversation.is_started = true;
    job
}

fn feed(program: &mut Copilot, output: &str) -> Vec<Sign> {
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
    let mut program = Copilot::new(job);
    let signs = feed(&mut program, output);
    (signs, program.end(code, TOOK))
}

fn end(output: &str) -> AgentEnd {
    read(&writer(), output, Some(0)).1
}

/// What it writes until the model is asked for the first time.
fn begun() -> String {
    let is_before = |line: &&str| !line.contains("\"assistant.turn_start\"");
    let lines = BUILD.lines().take_while(is_before);
    lines.map(|line| format!("{line}\n")).collect()
}

fn result(code: i32) -> Value {
    json!({"type": "result", "exitCode": code, "usage": {"premiumRequests": 1}})
}

fn asks() -> Value {
    json!({"type": "assistant.turn_start", "data": {"turnId": "0"}})
}

fn says(text: &str) -> Value {
    json!({"type": "assistant.message", "data": {"content": text, "toolRequests": []}})
}

/// A run with these events, up to its end.
fn run(events: &[Value], code: i32) -> String {
    let events: String = events.iter().map(|event| format!("{event}\n")).collect();
    format!("{}{events}{}\n", begun(), result(code))
}

fn saying(text: &str) -> String {
    run(&[asks(), says(text)], 0)
}

/// The agent uses this tool, and that works or not.
fn using(tool: &str, success: bool) -> String {
    let used = json!({"toolCallId": "x", "toolName": tool, "arguments": {}});
    let done = json!({"toolCallId": "x", "success": success});
    let events = [
        asks(),
        says(""),
        json!({"type": "tool.execution_start", "data": used}),
        json!({"type": "tool.execution_complete", "data": done}),
        asks(),
        says("Done."),
    ];
    run(&events, 0)
}

/// How it ends if the service can't go on.
fn failing(error: &Value) -> String {
    let error = json!({"type": "session.error", "data": error});
    run(&[asks(), error], 1)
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
    assert_eq!((end.spent.seconds, end.spent.turns), (95, Some(4)));
}

/// It writes the last one down a moment late, and by then it can be ended already.
#[test]
fn an_answer_that_the_file_lacks_leaves_the_price_open() {
    let mut program = Copilot::new(&writer());
    feed(&mut program, BUILD);
    let answers = EVENTS.lines();
    let answers = answers.filter(|line| line.contains("session.usage_record"));
    let three: Vec<_> = answers.take(3).collect();
    program.measure(0, used(&three.join("\n")), None);

    let spent = program.end(None, TOOK).spent;

    assert_eq!((spent.turns, spent.tokens), (Some(4), Some(3150)));
    assert!(!spent.is_price_complete);
}

/// It tells the price of the whole conversation, and perhaps the agent has changed its file.
#[test]
fn the_price_is_that_of_the_step_alone() {
    let price = |nano_before, owed| {
        let mut program = Copilot::new(&writer());
        feed(&mut program, BUILD);
        program.measure(nano_before, None, owed);
        let spent = program.end(Some(0), TOOK).spent;
        (spent.micro_dollars, spent.is_price_complete)
    };
    assert_eq!(price(0, None), (Some(80_000), false));
    assert_eq!(price(6_000_000_000, None), (Some(20_000), false));
    assert_eq!(price(8_000_000_000, None), (None, false), "nobody knows");
}

#[test]
fn the_file_of_the_conversation_makes_the_price_complete() {
    let mut program = Copilot::new(&writer());
    feed(&mut program, BUILD);
    program.measure(0, used(EVENTS), None);

    let spent = program.end(Some(0), TOOK).spent;

    assert_eq!(spent.micro_dollars, Some(80_000));
    assert!(spent.is_price_complete);
    assert_eq!((spent.tokens, spent.cached), (Some(4200), Some(1600)));
}

/// An agent can write there. Copilot tells its own sum only at its end.
#[test]
fn a_price_that_only_the_file_tells_is_not_complete() {
    let (cut, _) = BUILD
        .split_once("{\"type\":\"session.usage_checkpoint\"")
        .expect("a sum");
    let spent = |output, owed| {
        let mut program = Copilot::new(&writer());
        feed(&mut program, output);
        program.measure(0, used(EVENTS), owed);
        let spent = program.end(Some(0), TOOK).spent;
        (spent.micro_dollars, spent.is_price_complete)
    };
    assert_eq!(spent(cut, None), (Some(80_000), false));
    // What a step before took that ended together with cruisectl.
    assert_eq!(spent(BUILD, used(EVENTS)), (Some(160_000), false));
}

/// It can write into the output of Copilot too, but not give it the exit code of a good end.
/// After Ctrl+C, the real one ends with 130.
#[test]
fn an_agent_can_not_hide_what_a_step_cost() {
    let low = EVENTS.replace("2000000000", "1");
    assert_ne!(low, EVENTS);
    let forged = json!({"type": "session.usage_checkpoint", "data": {"totalNanoAiu": 5}});
    let forged = format!("{forged}\n{}\n", result(0));
    let spent = |output: &str, code| {
        let mut program = Copilot::new(&writer());
        feed(&mut program, output);
        program.measure(0, used(&low), None);
        let spent = program.end(code, TOOK).spent;
        (spent.micro_dollars, spent.is_price_complete)
    };
    let (cut, _) = BUILD
        .split_once("{\"type\":\"session.usage_checkpoint\"")
        .expect("a sum");
    for code in [None, Some(130)] {
        assert_eq!(spent(&format!("{cut}{forged}"), code), (Some(1), false));
    }
    // Its own sum counts, even if something else comes after it.
    let after = format!("{BUILD}{forged}");
    assert_eq!(spent(&after, Some(0)), (Some(80_000), true));
}

/// Else it would look as if that answer was free.
#[test]
fn an_answer_without_a_price_leaves_the_price_open() {
    let status = "\"aiCreditsStatus\":\"complete\"";
    let events = EVENTS.replacen(status, "\"aiCreditsStatus\":\"missing\"", 1);
    assert_ne!(events, EVENTS);
    let mut program = Copilot::new(&writer());
    feed(&mut program, BUILD);
    program.measure(0, used(&events), None);

    assert!(!program.end(Some(0), TOOK).spent.is_price_complete);
}

#[test]
fn the_user_sees_what_it_does() {
    let (signs, _) = read(&writer(), BUILD, Some(0));

    let shown = signs.into_iter().filter(|sign| *sign != Sign::Alive);
    let tool = |name: &str| Sign::Tool(name.into());
    let expected = [
        Sign::Words("I look at the total.".into()),
        tool("view"),
        tool("apply_patch"),
        tool("bash"),
        tool("glob"),
        Sign::Words("The total now has the discount.".into()),
    ];
    assert_eq!(shown.collect::<Vec<_>>(), expected);
}

#[test]
fn it_tells_what_it_does_while_it_runs() {
    let mut program = Copilot::new(&writer());
    assert_eq!(program.now(), AgentNow::default());
    let mut acts = Vec::new();
    for line in BUILD.lines() {
        program.read(line.as_bytes());
        let act = program.now().act.expect("it has begun");
        if acts.last() != Some(&act) {
            acts.push(act);
        }
    }
    let expected = [
        Act::Thinks,
        Act::Does(Deed::Read),
        Act::Thinks,
        Act::Does(Deed::Change),
        Act::Thinks,
    ];
    assert_eq!(acts[..5], expected);
    assert_eq!(acts.last(), Some(&Act::Thinks));
    assert_eq!(program.now().turns, Some(4));
    program.read(b"half a line");
    assert_eq!(program.now().act, None);
}

/// Else the user would only read that it uses a tool.
#[test]
fn every_tool_that_does_something_has_words_for_the_user() {
    let only_look_after = ["read_bash", "stop_bash", "list_bash"];
    for tool in tools(Rights::Write).filter(|tool| !only_look_after.contains(tool)) {
        assert_ne!(Deed::of_tool(tool), Deed::Other, "{tool}");
    }
}

/// Copilot has no such limit itself.
#[test]
fn it_is_stopped_before_it_asks_the_model_too_often() {
    let mut job = writer();
    job.limits.turns = 3;
    // It can still write until it is gone.
    let (signs, end) = read(&job, BUILD, None);
    assert!(signs.contains(&Sign::Over));
    assert_eq!(end.end, StepEnd::Limit(LimitKind::Turns));
    assert_eq!(end.spent.turns, Some(3));

    job.limits.turns = 4;
    let (signs, end) = read(&job, BUILD, Some(0));
    assert!(!signs.contains(&Sign::Over));
    assert_eq!(end.end, StepEnd::Done(Yield::Nothing));
}

/// That one no longer tells why it ended.
#[test]
fn a_problem_before_the_last_turn_is_not_shown_as_the_reason() {
    let mut job = writer();
    job.limits.turns = 1;
    let error = json!({"type": "session.error", "data": {"message": "Execution failed"}});
    let output = run(&[asks(), says("I begin."), error, asks()], 1);

    let (_, end) = read(&job, &output, Some(1));

    assert_eq!(end.end, StepEnd::Limit(LimitKind::Turns));
    assert_eq!(end.words, "I begin.");
}

#[test]
fn a_reader_gives_its_answer() {
    let output = saying("```json\n{\"steps\": [\"a\"]}\n```");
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
        let (_, end) = read(&reader(), &saying(text), Some(0));
        assert!(matches!(end.end, StepEnd::WrongForm { .. }));
        assert_eq!(failure(&end), (true, why), "{text}");
        assert_eq!(end.answer, None);
    }
    // The answer could have been in the line that nobody can read.
    let answer = says("{\"steps\": []}");
    let long = "x".repeat(MOST_LINE + 1);
    let output = format!("{}{}\n{answer}\n{long}\n{}\n", begun(), asks(), result(0));
    let (_, end) = read(&reader(), &output, Some(0));
    assert_eq!(end.answer, None);
}

#[test]
fn an_answer_counts_only_if_the_step_is_done() {
    let (_, end) = read(&reader(), &saying("{\"steps\": []}"), Some(1));

    assert_eq!(end.answer, None);
    assert_eq!(failure(&end), (true, "Copilot CLI failed (exit code 1)"));
}

#[test]
fn a_tool_that_should_not_be_there_stops_it() {
    for (rights, tool) in [
        (Rights::Write, "web_fetch"),
        (Rights::Write, "github-mcp-server-push_files"),
        (Rights::Write, "task"),
        (Rights::Read, "bash"),
        (Rights::Read, "apply_patch"),
        (Rights::Try, "edit"),
        (Rights::Try, "create"),
    ] {
        let (signs, end) = read(&with_rights(rights), &using(tool, true), Some(0));
        let strange = signs.iter().filter(|sign| matches!(sign, Sign::Strange(_)));
        assert_eq!(strange.count(), 1, "{tool}");
        let why = format!("Copilot CLI used the tool \"{tool}\"");
        assert_eq!(failure(&end), (false, &*why));
        assert!(end.words.contains("Update cruisectl"), "{}", end.words);
    }
    for (rights, tool) in [(Rights::Write, "edit"), (Rights::Try, "bash")] {
        let (signs, _) = read(&with_rights(rights), &using(tool, true), Some(0));
        assert!(!signs.iter().any(|sign| matches!(sign, Sign::Strange(_))));
    }
}

/// The model can ask for any name, also for one that isn't there.
#[test]
fn what_was_refused_is_named() {
    let refused = end(&using("web_fetch", false));
    assert_eq!(refused.end, StepEnd::Done(Yield::Nothing));
    assert_eq!(refused.refused, ["web_fetch"]);
    // That is only a file that isn't there, or a tool that this model doesn't have.
    assert!(end(&using("view", false)).refused.is_empty());
}

#[test]
fn a_run_without_its_end_is_a_failure() {
    let until_end = BUILD.trim_end().rsplit_once('\n').expect("lines").0;
    for (output, code, why) in [
        (
            until_end.to_string(),
            None,
            "Copilot CLI stopped without a result",
        ),
        (
            String::new(),
            Some(1),
            "Copilot CLI stopped without a result (exit code 1)",
        ),
        (
            format!("{until_end}\nno JSON\n"),
            Some(0),
            "Copilot CLI wrote a line that cruisectl can't read, and then no result (exit code 0)",
        ),
        (
            run(&[], 0),
            Some(0),
            "Copilot CLI ended without doing anything",
        ),
        (
            format!("{BUILD}{}\n", says("More")),
            Some(0),
            "Copilot CLI stopped without a result (exit code 0)",
        ),
    ] {
        let (_, end) = read(&writer(), &output, code);
        assert_eq!(failure(&end), (true, why));
    }
}

/// The code is there for a reason, and that nothing was done isn't it.
#[test]
fn a_bad_exit_code_counts_more_than_that_nothing_was_done() {
    for output in [run(&[], 0), BUILD.into()] {
        for (code, why) in [
            (Some(1), "Copilot CLI failed (exit code 1)"),
            (None, "Copilot CLI failed"),
        ] {
            let (_, end) = read(&writer(), &output, code);
            assert_eq!(failure(&end), (true, why));
        }
    }
}

/// Of a conversation in this folder, which has nothing in it.
fn meter(folder: &TempDir) -> Meter {
    Meter::new(Conversations {
        this: (folder.path().join("events.jsonl"), folder.path().into()),
        others: Vec::new(),
    })
}

/// What the file of a conversation with these lines tells about a step.
fn used(lines: &str) -> Option<Used> {
    let folder = tempfile::tempdir().expect("a folder");
    let meter = meter(&folder);
    fs::write(folder.path().join("events.jsonl"), lines).expect("write");
    meter.end()
}

/// The options of a call, without those that are always there.
fn options(call: &Call) -> Vec<&str> {
    let all = call.arguments.iter().map(String::as_str);
    all.skip_while(|option| !option.starts_with("--available-tools"))
        .collect()
}

fn call(job: &StepJob) -> Call {
    let home = AgentHome::new("/home".into());
    let folder = tempfile::tempdir().expect("a folder");
    command(job, &home, &meter(&folder)).ok().expect("a call")
}

/// Each of them keeps something away that a repo, an agent or the setup of the user could start.
/// If one is missing, nothing else would show it.
#[test]
fn every_step_has_all_of_our_options_and_variables() {
    let call = call(&reader());

    let fixed = call.arguments.iter().map(String::as_str);
    let fixed = fixed.take_while(|option| !option.starts_with("--available-tools"));
    let expected = [
        "--output-format=json",
        "--stream=off",
        "--no-ask-user",
        "--no-custom-instructions",
        "--no-auto-update",
        "--sync-session=off",
        "--log-level=none",
        "--disable-client-telemetry",
        "--disable-builtin-mcps",
        "--disable-mcp-server=computer-use",
        "--no-color",
        "--allow-all-tools",
        "--allow-all-paths",
        "--allow-all-urls",
    ];
    assert_eq!(fixed.collect::<Vec<_>>(), expected);
    let of_all: [(&str, OsString); 5] = [
        ("COPILOT_HOME", "/home".into()),
        ("COPILOT_CACHE_HOME", "/home/cache".into()),
        ("COPILOT_AUTO_UPDATE", "false".into()),
        ("COPILOT_PLUGIN_DIR_ONLY", "true".into()),
        ("COPILOT_DISABLE_LOGIN_SHELL_ENV", "1".into()),
    ];
    // The branch could name files that its search then leaves out.
    let of_readers: [(&str, OsString); 2] = [
        ("RIPGREP_CONFIG_PATH", "/home/ripgreprc".into()),
        ("USE_TGREP", "false".into()),
    ];
    assert_eq!(call.environment, [&of_all[..], &of_readers].concat());
    assert_eq!(self::call(&writer()).environment, of_all);
}

#[test]
fn each_step_only_has_the_tools_that_it_may_use() {
    let reads = "--available-tools=view,rg,grep,glob";
    let runs = "bash,read_bash,write_bash,stop_bash,list_bash";
    let session = format!("--session-id={CONVERSATION}");
    for (rights, expected) in [
        (Rights::Read, reads.to_string()),
        (Rights::Try, format!("{reads},{runs}")),
        (
            Rights::Write,
            format!("{reads},{runs},apply_patch,edit,create"),
        ),
    ] {
        let call = call(&with_rights(rights));
        assert_eq!(options(&call), [&*expected, &session]);
        let has_file = |(name, _): &(&str, _)| *name == "RIPGREP_CONFIG_PATH";
        let has_file = call.environment.iter().any(has_file);
        assert_eq!(has_file, rights != Rights::Write);
        // Nothing else tells the form of the answer.
        assert!(call.input.contains("JSON Schema"));
    }
}

#[test]
fn a_step_that_goes_on_names_its_conversation_and_model() {
    let mut job = going_on();
    job.choice.model = Some("--allow-all".into());

    let call = call(&job);

    assert_eq!(call.program, "copilot");
    let resume = format!("--resume={CONVERSATION}");
    assert_eq!(options(&call)[1..], [&*resume, "--model=--allow-all"]);
    assert!(call.input.contains("Build this story."));
    assert!(!call.input.contains("JSON Schema"));
}

#[test]
fn how_hard_it_thinks_is_an_option_of_each_step() {
    for mut job in [writer(), going_on()] {
        job.choice.model = Some("gpt-6-sol#medium".into());

        let call = call(&job);

        let expected = ["--model=gpt-6-sol", "--reasoning-effort=medium"];
        assert_eq!(options(&call)[2..], expected);
    }
}

/// GitHub's own server, its telemetry and `github.com` with its Git are not among them.
#[test]
fn a_step_reaches_only_the_service_of_copilot() {
    let call = call(&writer());
    let expected = [
        "api.github.com",
        "api.githubcopilot.com",
        "api.individual.githubcopilot.com",
        "api.business.githubcopilot.com",
        "api.enterprise.githubcopilot.com",
    ];
    assert_eq!(call.hosts, expected);
}

#[test]
fn the_limit_for_the_money_is_told_in_credits() {
    let mut job = writer();
    job.limits.dollars = Some(2.5);

    let call = call(&job);

    assert_eq!(options(&call).last(), Some(&"--max-ai-credits=250"));
}

#[test]
fn its_errors_say_what_helps() {
    let login = || StepEnd::Login(Program::Copilot.login_command().into());
    let failed = |why: &str, again| StepEnd::Failed {
        why: format!("Copilot CLI {why}"),
        again,
    };
    for (error, expected) in [
        (
            json!({"errorType": "authorization", "statusCode": 401, "message": "x"}),
            login(),
        ),
        (
            json!({"errorType": "quota", "errorCode": "quota_exceeded", "statusCode": 402,
                "message": "You have exceeded your monthly quota"}),
            StepEnd::UsageLimit { until: None },
        ),
        (
            json!({"errorType": "rate_limit", "errorCode": "user_weekly_rate_limited",
                "statusCode": 429, "message": "You've reached your weekly rate limit."}),
            StepEnd::UsageLimit { until: None },
        ),
        (
            json!({"errorType": "session_limits", "errorCode": "ai_credit_soft_cap_exhausted",
                "message": "Session limit reached (36/30 AI credits used)."}),
            StepEnd::Limit(LimitKind::Price),
        ),
        (
            json!({"errorType": "query", "providerErrorCode": "model_max_prompt_tokens_exceeded",
                "statusCode": 400, "message": "Execution failed"}),
            failed(
                "stopped, because the conversation got too long for the model",
                false,
            ),
        ),
        (
            json!({"errorType": "query", "errorCode": "invalid_request_body", "statusCode": 400,
                "message": "Execution failed: 400"}),
            failed("sent a request that was refused", false),
        ),
        (
            json!({"errorType": "query", "statusCode": 500, "message": "Execution failed"}),
            failed("got no answer, because its service has a problem", true),
        ),
        (
            json!({"errorType": "query", "errorCode": "empty_turn", "message": "No response"}),
            failed("got an empty answer from the model", true),
        ),
        (
            json!({"errorType": "query",
                "message": "Execution failed: Model \"nope-1\" is not available."}),
            failed("can't use the model in your settings", false),
        ),
        (
            json!({"message": "Something new"}),
            failed("stopped with an error", true),
        ),
    ] {
        let (signs, end) = read(&writer(), &failing(&error), Some(1));
        let is_limit = matches!(expected, StepEnd::UsageLimit { .. });
        assert_eq!(end.end, expected, "{error}");
        assert_eq!(Some(&*end.words), error["message"].as_str());
        assert_eq!(signs.contains(&Sign::Limit { until: None }), is_limit);
    }
}

/// Copilot calls this end a success, and says it in place of the model.
#[test]
fn an_answer_that_its_service_blocks_is_no_success() {
    let text = "The model returned no content because the response was blocked by content \
                filtering.";
    let end = end(&saying(text));

    let why = "Copilot CLI got no answer, because its service has blocked it";
    assert_eq!(failure(&end), (true, why));
}

#[test]
fn a_problem_that_it_got_over_is_no_failure() {
    let error = json!({"type": "session.error", "data": {"errorType": "query"}});
    let retry = json!({"type": "assistant.turn_retry", "data": {"reason": "rate_limit"}});
    let output = run(&[asks(), retry, error, asks(), says("Done.")], 0);

    let (signs, end) = read(&writer(), &output, Some(0));

    assert!(signs.contains(&Sign::Retry { at: None }));
    assert_eq!(end.end, StepEnd::Done(Yield::Nothing));
}

#[test]
fn the_words_of_an_error_can_not_change_the_terminal() {
    let error = json!({"message": "a\u{1b}[31m\u{202e}b"});
    let (_, end) = read(&writer(), &failing(&error), Some(1));

    assert_eq!(end.words, "a[31mb");
}

/// Copilot writes that only to its standard error, where an agent can write too.
#[test]
fn a_refused_token_is_a_login_only_before_the_model_was_asked() {
    let refused = |status: &str| {
        format!(
            "Error: Authentication token found but could not be validated.\n\n  Failed to fetch \
             PAT user login ({status}): GitHub returned: x\n\nYour token may still be valid."
        )
    };
    let before = run(&[], 1);
    let is_login = |output: &str, errors: &str| {
        let mut program = Copilot::new(&writer());
        feed(&mut program, output);
        program.has_bad_login(errors)
    };
    for status in ["401", "403", "404"] {
        assert!(is_login(&before, &refused(status)), "{status}");
        assert!(!is_login(BUILD, &refused(status)), "{status}");
    }
    assert!(is_login(
        &before,
        "Error: No authentication information found."
    ));
    // The model was asked, and a command of the agent ran, but nobody could read the answer.
    let events = [asks(), json!("x".repeat(MOST_LINE))];
    assert!(!is_login(&run(&events, 1), &refused("401")));
    assert!(!is_login(&before, &refused("500")));
    assert!(!is_login(&before, "Error: something else"));
}

/// It says that only on its standard error too.
#[test]
fn a_refused_level_is_one_only_before_the_model_was_asked() {
    let is_level = |output: &str, errors: &str| {
        let mut program = Copilot::new(&writer());
        feed(&mut program, output);
        program.has_bad_level(errors)
    };
    let before = run(&[], 1);
    for errors in [
        "Error: Reasoning effort \"max\" is not supported for model \"gpt-5.6-sol\".",
        "Warning: x\nError: Model \"auto\" does not support reasoning effort configuration \
         (requested: \"high\").",
    ] {
        assert!(is_level(&before, errors), "{errors}");
        assert!(!is_level(BUILD, errors), "{errors}");
    }
    assert!(!is_level(&before, "Error: something else"));
}

/// GitHub answers that with 403 too, and another token wouldn't help.
#[test]
fn too_many_requests_are_no_refused_token() {
    for limit in [
        "API rate limit exceeded for user ID 1",
        "You have exceeded a secondary rate limit",
    ] {
        let errors = format!("  Failed to fetch PAT user login (403): GitHub returned: {limit}\n");
        let mut program = Copilot::new(&writer());
        feed(&mut program, &run(&[], 1));

        assert!(!program.has_bad_login(&errors), "{limit}");
        let end = program.end(Some(1), TOOK);
        assert_eq!(failure(&end), (true, "Copilot CLI failed (exit code 1)"));
    }
}

/// It says that it goes on once it could read it.
#[test]
fn a_conversation_that_can_not_go_on_is_forgotten() {
    let state = |job: &StepJob, output: &str| {
        let mut program = Copilot::new(job);
        feed(&mut program, output);
        (program.has_lost(""), program.is_stuck())
    };
    let resumed = "{\"type\": \"session.resume\", \"data\": {}}\n";
    assert_eq!(state(&going_on(), ""), (true, false));
    assert_eq!(state(&going_on(), resumed), (false, false));
    assert_eq!(state(&writer(), ""), (false, false));
    let long = json!({"providerErrorCode": "model_max_prompt_tokens_exceeded"});
    assert_eq!(state(&writer(), &failing(&long)), (false, true));
}

/// Only its start arrives here, and that can look like a whole event.
#[test]
fn a_line_that_is_too_long_is_not_read() {
    let long = format!("{}{}", result(0), " ".repeat(MOST_LINE));
    let output = format!("{}{}\n{}\n{long}\n", begun(), asks(), says("Done."));

    let why =
        "Copilot CLI wrote a line that cruisectl can't read, and then no result (exit code 0)";
    assert_eq!(failure(&end(&output)), (true, why));
}

#[test]
fn odd_events_are_no_end() {
    for line in [
        "{}",
        "{\"type\": 5}",
        "{\"type\": \"tool.execution_complete\"}",
        "{\"type\": \"session.usage_checkpoint\", \"data\": []}",
    ] {
        let end = |output: &str| end(output).end;
        let begun = format!("{}{}\n{line}\n", begun(), asks());
        assert!(!matches!(end(&begun), StepEnd::Done(_)), "{line}");
        let whole = format!("{begun}{}\n{}\n", says("Done."), result(0));
        assert_eq!(end(&whole), StepEnd::Done(Yield::Nothing), "{line}");
    }
}
