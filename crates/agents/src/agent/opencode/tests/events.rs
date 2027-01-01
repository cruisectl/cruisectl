use jiff::SignedDuration;

use super::*;
use crate::agent::lines::MOST_LINE;
use crate::agent::opencode::command::tools;
use crate::domain::work::{Act, AgentNow, Deed};

/// All that isn't only a sign of life.
fn shown(signs: Vec<Sign>) -> Vec<Sign> {
    let alive = |sign: &Sign| *sign != Sign::Alive;
    signs.into_iter().filter(alive).collect()
}

#[test]
fn it_tells_what_the_agent_does() {
    let words = |text: &str| Sign::Words(text.into());
    let tool = |name: &str| Sign::Tool(name.into());

    let expected = [
        words("I look at the total first."),
        tool("read"),
        tool("edit"),
        tool("read"),
        tool("shell"),
        words("The total now has the discount."),
    ];
    assert_eq!(shown(signs(BUILD)), expected);
}

#[test]
fn unknown_events_are_skipped() {
    let new = "\n{\"type\":\"background_wait\",\"jobs\":[]}\n{\"type\":\"new\",\"part\":7}\n{}\n";
    let output = BUILD.replace('\n', new);

    let (some, end) = read(&writer(), output.as_bytes(), Some(0));

    assert_eq!(shown(some), shown(signs(BUILD)));
    assert!(matches!(end.end, StepEnd::Done(_)), "{end:?}");
}

#[test]
fn half_a_line_waits() {
    let (first, second) = BUILD.split_at(BUILD.len() / 2);
    let mut program = program(&writer());
    let mut lines = Lines::default();

    for part in [first, second] {
        for line in lines.take(part.as_bytes()) {
            program.read(&line);
        }
    }

    assert!(matches!(program.end(Some(0), TOOK).end, StepEnd::Done(_)));
}

#[test]
fn a_huge_line_is_cut() {
    let huge = |size: usize| {
        let output = "x".repeat(size);
        json!({"type": "tool_use", "part": {"tool": "read", "state": {"output": output}}})
    };
    let (turn, rest) = BUILD.split_once('\n').expect("lines");
    let within = format!("{turn}\n{}\n{rest}", huge(2 * MOST_LINE));
    assert!(matches!(end(&within, 0).end, StepEnd::Done(_)));

    // It could have been an error.
    let after = format!("{BUILD}{}\n", huge(2 * MOST_LINE));
    let end = end(&after, 0);
    let (again, why) = failure(&end);
    assert!(again && why.contains("can't read"), "{why}");
}

#[test]
fn an_unknown_tool_ends_it() {
    let used = |tool: &str, status: &str| {
        with(BUILD, "tool_use", |event| {
            event["part"]["tool"] = json!(tool);
            event["part"]["state"]["status"] = json!(status);
        })
    };
    for tool in ["jira_delete", "webfetch", "subagent", "a b\u{1b}[31m", ""] {
        let output = used(tool, "completed");
        let (signs, end) = read(&writer(), output.as_bytes(), Some(0));

        assert!(signs.iter().any(|sign| matches!(sign, Sign::Strange(_))));
        let (again, why) = failure(&end);
        assert!(!again && why.starts_with("OpenCode used the tool"), "{why}");
        assert!(!why.contains('\u{1b}') && end.words.contains("Update cruisectl"));
    }

    // `OpenCode` 2.6.7 says these if it doesn't run a tool. The model may have made up its name.
    let failed = |error: Value| {
        with(&used("made_up", "error"), "tool_use", |event| {
            event["part"]["state"]["error"] = error.clone();
        })
    };
    for error in [
        "No tool named \"made_up\" is currently available. Please use a tool from the available \
         tool list.",
        "Permission denied: made_up",
        "The tool input could not be parsed as JSON, so the call was not executed. Reissue the \
         call with valid JSON arguments.",
        "The tool call was not executed because the output token limit (stop reason: length) was \
         reached before you could complete the arguments.",
        "Tool call arguments were not completed and were not executed.",
        "Tools are disabled on the last step.",
    ] {
        let end = end(&failed(json!(error)), 0);
        assert!(matches!(end.end, StepEnd::Done(_)), "{error}");
    }
    // But this one has tried it, and nobody knows how far it came.
    let tried = "Unable to remove /work: it is not a worktree of this project.";
    for error in [json!(tried), json!(""), json!(null)] {
        let end = end(&failed(error.clone()), 0);
        assert!(!failure(&end).0, "{error}");
    }

    // What only a writer may use.
    let output = used("shell", "completed");
    let (_, end) = read(
        &StepJob {
            shape: None,
            ..reader()
        },
        output.as_bytes(),
        Some(0),
    );
    assert!(!failure(&end).0);
    // The recorded step also changes a file.
    let trying = |tool: &str| {
        let output = used(tool, "completed").replace("\"tool\":\"edit\"", "\"tool\":\"read\"");
        let job = StepJob {
            shape: None,
            ..trier()
        };
        read(&job, output.as_bytes(), Some(0)).1
    };
    assert!(matches!(trying("shell").end, StepEnd::Done(_)));
    for tool in ["write", "patch"] {
        assert!(!failure(&trying(tool)).0, "{tool}");
    }
}

/// `OpenCode` then asks the model again.
#[test]
fn a_call_that_broke_off_with_the_connection_ends_nothing() {
    let broken = |about: Value| {
        let output = with(BUILD, "tool_use", |event| {
            event["part"]["tool"] = json!("made_up");
            event["part"]["state"] = json!({
                "status": "error", "input": {}, "error": "overloaded_error: Overloaded",
                "metadata": about.clone(),
            });
        });
        end(&output, 0)
    };
    let no = json!({"executed": false});

    // OpenCode 2.6.7 and 2.2.6 write this one.
    let uncalled = broken(json!({"providerResult": no, "rawInput": "{\"a\": "}));
    assert!(matches!(uncalled.end, StepEnd::Done(_)));

    let called = json!({"providerCall": no, "providerResult": no});
    for about in [called, json!({}), json!(null)] {
        assert!(!failure(&broken(about.clone())).0, "{about}");
    }
}

#[test]
fn it_says_when_it_tries_again() {
    let retry = json!({
        "type": "retry", "messageID": "msg_3", "attempt": 2, "nextRetryAt": 1_798_030_060_000_i64,
        "error": {"type": "provider.rate-limit", "message": "Slow down"},
    });
    let (first, last) = BUILD.trim_end().rsplit_once('\n').expect("lines");
    let output = format!("{first}\n{retry}\n{last}\n");

    let (signs, end) = read(&writer(), output.as_bytes(), Some(0));

    let at = Timestamp::from_second(1_798_030_060).ok();
    assert!(signs.contains(&Sign::Retry { at }));
    // It went on, so that is over.
    assert!(matches!(end.end, StepEnd::Done(_)), "{end:?}");
    // Otherwise it explains the end.
    let cut = format!("{first}\n{retry}\n");
    let (_, end) = read(&writer(), cut.as_bytes(), None);
    assert_eq!(end.end, StepEnd::UsageLimit { until: None });
}

/// `OpenCode` 2.6.7 asks again after 15 minutes at the latest.
#[test]
fn a_limit_that_is_longer_than_its_wait_ends_the_step() {
    let after = |kind: &str, wait: i64| {
        let retry = json!({
            "type": "retry", "messageID": "msg_3", "attempt": 2,
            "nextRetryAt": (NOW + SignedDuration::from_mins(15)).as_millisecond(),
            "error": {"type": kind, "message": "Slow down", "status": 429, "retryAfterMs": wait},
        });
        let (first, _) = BUILD.trim_end().rsplit_once('\n').expect("lines");
        read(&writer(), format!("{first}\n{retry}\n").as_bytes(), None)
    };

    let (signs, end) = after("provider.rate-limit", 7_200_000);
    assert_eq!(signs.last(), Some(&Sign::Over));
    let until = Some(NOW + SignedDuration::from_hours(2));
    assert_eq!(end.end, StepEnd::UsageLimit { until });

    // Two minutes longer than its wait.
    let (signs, _) = after("provider.rate-limit", 1_020_000);
    assert_eq!(signs.last(), Some(&Sign::Over));

    // Nobody waits nine days, or for ever, but asking again is in vain all the same.
    for wait in [9 * 24 * 3_600_000, i64::MAX] {
        let (signs, end) = after("provider.rate-limit", wait);
        assert_eq!(signs.last(), Some(&Sign::Over), "{wait}");
        assert_eq!(end.end, StepEnd::UsageLimit { until: None });
    }

    // It can still go on by itself after these.
    for (kind, wait) in [
        ("provider.rate-limit", 900_000),
        // The two programs didn't look at the clock in the same moment.
        ("provider.rate-limit", 905_000),
        ("provider.rate-limit", 1000),
        ("provider.internal", 7_200_000),
    ] {
        let (signs, _) = after(kind, wait);
        assert!(matches!(signs.last(), Some(Sign::Retry { .. })), "{kind}");
    }
}

/// Models often know the tool by this name. `OpenCode` then runs its own shell and tells
/// the name that the model used.
#[test]
fn a_command_under_another_name_is_one_of_the_shell() {
    for tool in ["bash", "Bash"] {
        let output = with(BUILD, "tool_use", |event| {
            event["part"]["tool"] = json!(tool);
            event["part"]["state"]["status"] = json!("completed");
        });
        assert!(matches!(end(&output, 0).end, StepEnd::Done(_)), "{tool}");

        // Who may only read has no shell, whatever it is called.
        let (signs, _) = read(&reader(), output.as_bytes(), Some(0));
        let is_strange = |sign: &Sign| *sign == Sign::Tool(tool.into());
        let at = signs.iter().position(is_strange).expect("the tool");
        assert!(matches!(signs[at + 1], Sign::Strange(_)), "{tool}");
    }
}

/// It tells of a tool only when that has ended.
#[test]
fn it_tells_what_it_has_done_while_it_runs() {
    let mut program = program(&writer());
    assert_eq!(program.now(), AgentNow::default());
    let now = BUILD.lines().take(6).map(|line| {
        program.read(line.as_bytes());
        let now = program.now();
        assert_eq!(now.tokens.is_some(), now.micro_dollars.is_some());
        (now.act.expect("it has begun"), now.turns, now.micro_dollars)
    });
    let now: Vec<_> = now.collect();

    let expected = [
        (Act::ThinksOrDoes, Some(1), None),
        (Act::ThinksOrDoes, Some(1), None),
        (Act::Did(Deed::Read), Some(1), None),
        (Act::Did(Deed::Read), Some(1), Some(12_500)),
        (Act::ThinksOrDoes, Some(2), Some(12_500)),
        (Act::Did(Deed::Change), Some(2), Some(12_500)),
    ];
    assert_eq!(now, expected);
}

#[test]
fn it_says_when_it_waits_for_a_tool_and_when_nobody_can_know() {
    let mut program = program(&writer());
    let mut after = |line: &[u8]| {
        program.read(line);
        program.now().act
    };
    let waits = br#"{"type":"background_wait","jobs":[{"title":"tests"}]}"#;
    assert_eq!(after(waits), Some(Act::Does(Deed::Other)));
    assert_eq!(after(b"half a line"), None);
    let next = BUILD.lines().next().expect("a start");
    assert_eq!(after(next.as_bytes()), Some(Act::ThinksOrDoes));
}

/// Else it would look as if that was all.
#[test]
fn a_price_with_a_gap_is_not_told() {
    let mut program = program(&writer());
    for line in BUILD.replace("\"cost\":0.0125", "\"cost\":0").lines() {
        program.read(line.as_bytes());
    }

    let now = program.now();

    assert!(now.tokens.is_some());
    assert_eq!(now.micro_dollars, None);
}

/// Else the user would only read that it uses a tool.
#[test]
fn every_tool_has_words_for_the_user() {
    for tool in tools(Rights::Write) {
        assert_ne!(Deed::of_tool(tool), Deed::Other, "{tool}");
    }
}
