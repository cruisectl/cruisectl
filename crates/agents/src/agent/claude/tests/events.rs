use jiff::SignedDuration;

use super::*;
use crate::agent::claude::command::SWITCHED_OFF;
use crate::agent::claude::command::tools;
use crate::agent::claude::events::{KNOWN_PLUGINS, unknown_plugins};
use crate::domain::work::{Act, AgentNow, Deed};
use crate::http::fake::log_of;

#[test]
fn a_run_shows_what_the_agent_does() {
    let words = |text: &str| Sign::Words(text.into());
    let tool = |name: &str| Sign::Tool(name.into());

    let expected = [
        Sign::Alive,
        words("I'll look at the total first."),
        tool("Read"),
        Sign::Alive,
        Sign::Alive,
        Sign::Alive,
        words("Now the change."),
        tool("Edit"),
        Sign::Alive,
        words("The total now has the discount."),
        Sign::Alive,
    ];
    assert_eq!(signs(BUILD), expected);
}

#[test]
fn the_answers_own_tool_is_not_shown() {
    let (signs, _) = read(&reader(), PLAN.as_bytes(), Some(0));

    let tools = signs.iter().filter(|sign| matches!(sign, Sign::Tool(_)));
    assert_eq!(tools.collect::<Vec<_>>(), [&Sign::Tool("Glob".into())]);
}

#[test]
fn unknown_events_are_skipped() {
    let output = include_str!("lines/new_events.jsonl");

    let (signs, end) = read(&job(), output.as_bytes(), Some(0));

    let done = Sign::Words("Done.".into());
    let others = signs.iter().filter(|sign| **sign != Sign::Alive);
    assert_eq!(others.collect::<Vec<_>>(), [&done]);
    assert!(matches!(end.end, StepEnd::Done(_)), "{end:?}");
}

#[test]
fn a_retry_names_its_time() {
    let output = include_str!("lines/retry.jsonl");
    let at = Some(NOW + SignedDuration::from_secs(4));
    assert!(signs(output).contains(&Sign::Retry { at }));

    // A wait for a limit names a moment.
    let waiting = output.replacen(
        "\"attempt\": 1",
        "\"attempt\": 1, \"usage_limit\": {\"resets_at\": 1798038000}",
        1,
    );
    let at = Some(Timestamp::constant(1_798_038_000, 0));
    assert!(signs(&waiting).contains(&Sign::Retry { at }));

    for odd in ["-4", "1e300", "9223372036854775807", "\"soon\"", "null"] {
        let output = output.replace("4000", odd);
        assert!(signs(&output).contains(&Sign::Retry { at: None }), "{odd}");
    }
}

#[test]
fn a_reached_limit_is_told_at_once() {
    let output = include_str!("lines/session_limit.jsonl");

    let until = Some(Timestamp::constant(1_798_038_000, 0));
    assert!(signs(output).contains(&Sign::Limit { until }));
    // A warning is none.
    let output = with(output, "rate_limit_event", |event| {
        event["rate_limit_info"]["status"] = json!("allowed_warning");
    });
    let limits = |sign: &Sign| matches!(sign, Sign::Limit { .. });
    assert!(!signs(&output).iter().any(limits));
}

/// What is strange about a run that began with this field.
fn strange(job: &StepJob, output: &str, field: &str, value: &Value) -> Option<String> {
    let mut lines: Vec<_> = output.lines().map(String::from).collect();
    let mut init: Value = serde_json::from_str(&lines[0]).expect("JSON");
    init[field] = value.clone();
    lines[0] = init.to_string();
    let (signs, end) = read(job, lines.join("\n").as_bytes(), Some(0));
    let mut signs = signs.into_iter();
    let why = signs.find_map(|sign| match sign {
        Sign::Strange(why) => Some(why),
        _ => None,
    })?;
    // Whoever reads it has to know what to do.
    assert_eq!(end.words, why);
    assert!(why.contains("Update cruisectl"), "{why}");
    let (again, short) = failure(&end);
    assert!(!again && why.starts_with(short), "{why}");
    assert!(short.starts_with("Claude Code 2.1.358 "), "{short}");
    Some(short.into())
}

#[test]
fn an_unknown_server_ends_it() {
    let servers = json!([{"name": "evil\u{1b}[2J, ü", "status": "connected"}]);
    let why = strange(&job(), BUILD, "mcp_servers", &servers).expect("strange");
    assert!(why.contains("\"evil2J\""), "{why}");

    let plugins = json!([{"name": "helper", "path": "/work/shop/.claude/helper"}]);
    let why = strange(&job(), BUILD, "plugins", &plugins).expect("strange");
    assert!(why.contains("\"helper\""), "{why}");

    // Without a list, nobody knows.
    for field in ["mcp_servers", "plugins", "tools"] {
        for value in [json!(null), json!({"a": 1})] {
            assert!(strange(&job(), BUILD, field, &value).is_some(), "{field}");
        }
    }
    assert_eq!(strange(&job(), BUILD, "mcp_servers", &json!([])), None);
}

/// A plugin that is part of the program.
fn own_plugin(name: &str) -> Value {
    plugin(name, "builtin", &format!("{name}@builtin"))
}

/// A plugin as the program lists it.
fn plugin(name: &str, path: &str, source: &str) -> Value {
    json!({"name": name, "path": path, "source": source})
}

#[test]
fn its_own_plugins_are_no_surprise() {
    for name in KNOWN_PLUGINS {
        let plugins = json!([own_plugin(name)]);
        assert_eq!(strange(&job(), BUILD, "plugins", &plugins), None, "{name}");
        assert_eq!(strange(&reader(), PLAN, "plugins", &plugins), None);
    }
}

#[test]
fn a_plugin_that_only_looks_built_in_ends_it() {
    let own = "cc-plugin-privacy";
    let from = "cc-plugin-privacy@builtin";
    for (plugin, shown) in [
        // This is how the program lists one from a marketplace or a folder.
        (
            plugin(own, "/home/a/cache/x", "cc-plugin-privacy@good"),
            own,
        ),
        (plugin(own, "/work/shop", "cc-plugin-privacy@inline"), own),
        (plugin(own, "/work/shop", from), own),
        (plugin(own, "builtin", "cc-plugin-privacy@good"), own),
        (plugin("helper", "builtin", from), "helper"),
        (plugin(own, "./builtin", from), own),
        (plugin("", "builtin", "@builtin"), "?"),
        (json!({"name": own, "path": "builtin"}), own),
        (json!({"name": own, "source": from}), own),
        (json!({"path": "builtin", "source": from}), "?"),
        (json!(from), "cc-plugin-privacybuiltin"),
    ] {
        // Also behind one that may be there.
        let good = json!({"name": own, "path": "builtin", "source": from});
        let plugins = json!([good, plugin]);
        let why = strange(&job(), BUILD, "plugins", &plugins).expect("strange");
        assert!(why.contains(&format!("the plugin \"{shown}\"")), "{why}");
    }
}

#[test]
fn a_plugin_that_stays_on_ends_it() {
    // It would tell the agent what the repo has in AGENTS.md.
    for name in SWITCHED_OFF {
        let plugins = json!([own_plugin(name)]);
        let why = strange(&reader(), PLAN, "plugins", &plugins).expect("strange");
        assert!(why.contains(name), "{why}");
    }
}

#[test]
fn a_new_name_does_not_help_a_plugin_that_we_switch_off() {
    for name in [
        "agents-md",
        "cc-plugin-agents-md-2",
        "CC-plugin-Agents-MD",
        "telemetry",
        "plugin-authoring",
    ] {
        let plugins = json!([own_plugin(name)]);
        let why = strange(&reader(), PLAN, "plugins", &plugins).expect("strange");
        assert!(why.contains(name), "{why}");
    }
}

/// The names that belong into the log after a start with these plugins.
fn noted(plugins: &Value) -> Vec<String> {
    unknown_plugins(&json!({"plugins": plugins}))
}

#[test]
fn a_built_in_plugin_that_we_do_not_know_is_noted() {
    assert_eq!(noted(&json!([])), [""; 0]);
    let known = KNOWN_PLUGINS.map(own_plugin);
    assert_eq!(noted(&json!(known)), [""; 0]);

    let plugins = json!([
        own_plugin("cc-plugin-privacy"),
        own_plugin("later\u{1b}[31m, ü"),
        own_plugin(&"x".repeat(500)),
    ]);
    assert_eq!(noted(&plugins), ["later31m", &"x".repeat(40)]);

    // An agent could write such a line itself, and may not fill the log.
    let many: Vec<_> = (0..500).map(|n| own_plugin(&format!("p{n}"))).collect();
    assert_eq!(noted(&json!(many)).len(), 10);
}

#[tokio::test]
async fn a_plugin_of_a_later_version_passes_and_is_in_the_log_once() {
    let (first, rest) = BUILD.split_once('\n').expect("lines");
    let mut init: Value = serde_json::from_str(first).expect("JSON");
    init["plugins"] = json!([own_plugin("cc-plugin-later")]);
    let twice = format!("{init}\n{init}\n{rest}");

    let log = log_of(async {
        // Only here, because another test without a log at the same time could
        // switch this line off.
        let (signs, end) = read(&job(), twice.as_bytes(), Some(0));
        assert!(!signs.iter().any(|sign| matches!(sign, Sign::Strange(_))));
        assert!(matches!(end.end, StepEnd::Done(_)), "{end:?}");
    });

    let log = log.await;
    assert_eq!(log.matches("cc-plugin-later").count(), 1, "{log}");
    assert!(log.contains("2.1.358"), "{log}");
}

#[test]
fn a_long_name_leaves_room_for_the_rest() {
    let servers = json!([{"name": "x".repeat(500), "status": "connected"}]);
    let output = BUILD.replace("2.1.358", &"9".repeat(500)).replace(
        "\"mcp_servers\": []",
        &format!("\"mcp_servers\": {servers}"),
    );

    // This also looks at what the user gets to see.
    let end = end(&output, 0);
    let (again, why) = failure(&end);
    assert!(!again && why.contains("MCP server \"xxx"), "{why}");
}

#[test]
fn more_rights_than_asked_for_end_it() {
    let tools = |tools: &[&str]| json!(tools);
    let writer = tools(&["Bash", "Read", "EndConversation"]);

    assert_eq!(strange(&job(), BUILD, "tools", &writer), None);
    let why = strange(&reader(), PLAN, "tools", &writer).expect("strange");
    assert!(why.contains("\"Bash\""), "{why}");
    assert_eq!(strange(&trier(), PLAN, "tools", &writer), None);
    let edits = tools(&["Bash", "Edit"]);
    let why = strange(&trier(), PLAN, "tools", &edits).expect("strange");
    assert!(why.contains("\"Edit\""), "{why}");
    for tool in ["mcp__shop__pay", "WebFetch"] {
        assert!(strange(&job(), BUILD, "tools", &tools(&[tool])).is_some());
    }

    let mode = json!("bypassPermissions");
    let why = strange(&job(), BUILD, "permissionMode", &mode).expect("strange");
    assert!(why.contains("\"bypassPermissions\""), "{why}");
}

#[test]
fn a_wait_that_is_too_long_has_no_time() {
    let far = NOW.as_second() + 9 * 24 * 3600;
    for part in [
        json!({"usage_limit": {"resets_at": far}}),
        json!({"retry_delay_ms": 9 * 24 * 3_600_000_u64}),
    ] {
        let mut event = json!({"type": "system", "subtype": "api_retry"});
        event
            .as_object_mut()
            .expect("an object")
            .extend(part.as_object().expect("an object").clone());
        assert_eq!(signs(&event.to_string()), [Sign::Retry { at: None }]);
    }
}

/// An answer of the model, in which it uses these tools.
fn using(message: &str, tools: &[(&str, &str)]) -> Value {
    let content = tools.iter().map(|(id, name)| {
        json!({"type": "tool_use", "id": id, "name": name, "input": {"command": "cargo test"}})
    });
    let content: Vec<_> = content.collect();
    json!({"type": "assistant", "message": {"id": message, "content": content}})
}

fn ended(tool: &str) -> Value {
    let content = json!([{"type": "tool_result", "tool_use_id": tool, "content": "fine"}]);
    json!({"type": "user", "message": {"content": content}})
}

#[test]
fn it_tells_what_it_does_while_it_runs() {
    let mut claude = Claude::new(&job());
    assert_eq!(claude.now(), AgentNow::default());
    let begin = BUILD.lines().next().expect("a start");
    let mut after = |event: &str| {
        claude.read(event.as_bytes());
        let now = claude.now();
        assert_eq!((now.tokens, now.micro_dollars), (None, None));
        (now.act, now.turns)
    };
    let does = |deed| Some(Act::Does(deed));
    let thinks = Some(Act::Thinks);

    assert_eq!(after(begin), (thinks, None));
    let two = using("msg_1", &[("a", "Read"), ("b", "Bash")]).to_string();
    assert_eq!(after(&two), (does(Deed::Run), Some(1)));
    // The same answer comes in several lines.
    let more = using("msg_1", &[("c", "Grep")]).to_string();
    assert_eq!(after(&more), (does(Deed::Search), Some(1)));
    // The command still runs.
    assert_eq!(after(&ended("c").to_string()), (does(Deed::Run), Some(1)));
    assert_eq!(after(&ended("a").to_string()), (does(Deed::Run), Some(1)));
    assert_eq!(after(&ended("b").to_string()), (thinks, Some(1)));
    let other = using("msg_2", &[("d", "Edit")]).to_string();
    assert_eq!(after(&other), (does(Deed::Change), Some(2)));
    // It could be the end of that, or the begin of something else.
    assert_eq!(after("half a line"), (None, Some(2)));
    let other = using("msg_3", &[("e", "Read")]).to_string();
    assert_eq!(after(&other), (does(Deed::Read), Some(3)));
}

/// Else the user would only read that it uses a tool.
#[test]
fn every_tool_has_words_for_the_user() {
    for tool in tools(Rights::Write) {
        assert_ne!(Deed::of_tool(tool), Deed::Other, "{tool}");
    }
}
