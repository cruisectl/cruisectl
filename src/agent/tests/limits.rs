//! What holds whatever an agent does or says.

use std::num::NonZeroU64;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use super::*;
use crate::agent::TestStop;
use crate::agent::disks::Space;
use crate::agent::follow::{Cut, Followed};
use crate::agent::watch::Limit;
use crate::ai::Program;
use crate::domain::work::{LimitKind, OutOfMemory};
use crate::pty::{Access, Limits, MemoryFull, Network, start_piped};

const LONG: Duration = Duration::from_secs(3600);

/// Something of it is always left, whatever we do.
fn with_leftovers(stage: &mut Stage) {
    stage.runner.start = Arc::new(|launch, input| Ok(start_piped(launch, input)?.pretend_left()));
}

#[tokio::test]
async fn what_can_not_be_ended_fails_the_step() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Stage::playing("");
    with_leftovers(&mut stage);
    let end = stage.run(job()).await;
    let (why, again) = failure(&end);
    assert!(why.contains("could not be ended") && !again, "{why}");

    let stop = CancellationToken::new();
    let place = stage.place();
    let tests = stage.runner.run_test(&place, "echo fine", LONG, stop);
    let why = tests.await.err().expect("it says so");
    assert!(why.contains("could not be ended"), "{why}");
}

/// Otherwise the user would only see that the time was up.
#[test]
fn a_strange_start_counts_more_than_a_limit() {
    let stage = Stage::new();
    let strange = StepEnd::Failed {
        why: "strange".into(),
        again: false,
    };
    let followed = Followed {
        cut: Some(Cut::Limit(Limit::Time)),
        code: None,
        is_left: false,
    };
    let how = |is_strange| {
        let end = strange.clone();
        stage.runner.how(end, &followed, is_strange, &job())
    };
    assert_eq!(how(true), strange);
    assert_eq!(how(false), StepEnd::Limit(LimitKind::Time));
}

#[tokio::test]
async fn a_step_that_we_cut_has_no_answer() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::new();
    let plan = include_str!("../claude/tests/lines/plan.jsonl");
    let mut job = with_limits(LONG, LONG);
    job.rights = Rights::Read;
    job.shape = Some(serde_json::json!({"type": "object"}));
    // The shell of macOS needs a folder that it can change for the lines.
    stage.play_only(&format!(
        "cat >/dev/null; cd \"$TMPDIR\"; cat <<'LINES'\n{plan}\nLINES"
    ));
    let end = stage.run(job.clone()).await;
    assert!(
        is_done(&end) && end.answer.is_some(),
        "{:?}: {}",
        end.end,
        end.words
    );

    stage.play_only(&format!(
        "trap 'exit 0' INT; cat >/dev/null; cd \"$TMPDIR\"; cat <<'LINES'\n{plan}\nLINES
         while :; do sleep 0.05; done"
    ));
    job.limits.time = Duration::from_secs(2);
    let end = stage.run(job).await;
    assert_eq!(end.end, StepEnd::Limit(LimitKind::Time));
    assert!(end.answer.is_none());
}

#[tokio::test]
async fn a_nearly_full_disk_ends_everything_at_once() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Stage::new();
    stage.runner.room = |_| {
        Some(Space {
            free: 1000,
            all: 1_000_000,
            free_files: 1000,
            files: 1000,
        })
    };
    // It would not end if somebody asked.
    let stubborn = "trap '' INT; echo half >made; while :; do sleep 0.05; done";
    stage.play_only(stubborn);
    let begun = Instant::now();
    let end = stage.run(with_limits(LONG, LONG)).await;
    let (why, again) = failure(&end);
    assert!(why.contains("disk") && !again && why.len() <= 100, "{why}");

    let stop = CancellationToken::new();
    let end = stage
        .runner
        .run_test(&stage.place(), stubborn, LONG, stop)
        .await;
    assert_eq!(
        end.map(|end| (end.how, end.code)),
        Ok((TestStop::DiskFull, None))
    );
    assert!(begun.elapsed() < Duration::from_secs(9));
    assert_eq!(stage.running(), 0);
}

/// Only the length of the file is set here, so nothing fills the disk.
#[tokio::test]
async fn a_single_file_has_a_limit() {
    if !has_bubblewrap() {
        return;
    }
    let stage = Stage::new();
    let stop = CancellationToken::new();
    let script = "ulimit -f; truncate -s 1G fine && echo small
         (truncate -s 100G large) || echo refused; (ulimit -f unlimited) || echo stays";
    let place = stage.place();
    let end = stage.runner.run_test(&place, script, LONG, stop);
    let output = end.await.map(|end| end.output).unwrap_or_default();
    for part in ["small", "refused", "stays"] {
        assert!(output.contains(part), "{part}: {output}");
    }
}

#[tokio::test]
async fn it_says_when_nothing_limits_the_memory() {
    if !has_bubblewrap() {
        return;
    }
    // Without the way to systemd in its environment.
    let stage = Stage::playing("");
    assert!(stage.run(job()).await.is_memory_open);
    let stop = CancellationToken::new();
    let end = stage.runner.run_test(&stage.place(), ":", LONG, stop).await;
    assert_eq!(end.map(|end| end.is_memory_open), Ok(true));
}

/// The system ended a compiler, for example, and the command only says that it failed.
#[tokio::test]
async fn tests_that_failed_without_enough_memory_say_so() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Stage::playing("");
    let full = MemoryFull::Own {
        most: 16 * 1024 * 1024 * 1024,
        can_grow: true,
    };
    stage.runner.start =
        Arc::new(move |launch, input| Ok(start_piped(launch, input)?.pretend_full(full)));
    let expected = OutOfMemory::Own {
        most_mb: 16 * 1024,
        can_grow: true,
    };
    let second = Duration::from_secs(1);
    for (script, limit, how, code) in [
        ("exit 101", LONG, TestStop::OutOfMemory(expected), None),
        ("sleep 1000", second, TestStop::OutOfMemory(expected), None),
        // It could do without what was ended.
        ("exit 0", LONG, TestStop::Ended, Some(0)),
    ] {
        let place = stage.place();
        let end = stage
            .runner
            .run_test(&place, script, limit, CancellationToken::new());
        let end = end.await.expect("it runs");
        assert_eq!((end.how, end.code), (how, code), "{script}");
    }
    // An agent can go on, but the user should know.
    assert_eq!(stage.run(job()).await.out_of_memory, Some(expected));
}

/// The program can't say itself why it is gone, and another try right after it would most likely
/// end the same way.
#[tokio::test]
async fn an_agent_that_ended_without_enough_memory_says_so() {
    if !has_sandbox() {
        return;
    }
    let full = MemoryFull::Own {
        most: 2 * 1024 * 1024 * 1024,
        can_grow: true,
    };
    // Only the system ends it with this signal. If it gives up by itself, it may be for something
    // else that has passed by then.
    for (script, is_again) in [("exit 137", false), ("exit 1", true)] {
        let mut stage = Stage::playing(script);
        let end = stage.run(job()).await;
        let (before, again) = failure(&end);
        let before = before.to_string();
        assert!(!before.contains("memory"), "{before}");
        assert!(again, "{script}");

        stage.runner.start =
            Arc::new(move |launch, input| Ok(start_piped(launch, input)?.pretend_full(full)));
        let end = stage.run(job()).await;
        let (why, again) = failure(&end);
        let more = why.strip_prefix(&before).expect("the reason itself stays");
        assert!(
            more.contains("The memory ran out") && more.contains("2 GB"),
            "{more}"
        );
        assert_eq!(again, is_again, "{script}");
    }
}

/// Whoever reads why there is no answer needs all that is known about it.
#[tokio::test]
async fn an_answer_without_the_form_is_explained_like_any_failure() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Stage::new();
    let said = r#"{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"I am done."}"#;
    stage.play_only(&format!("echo '{said}'; echo '{LOST}' >&2"));
    let full = MemoryFull::Own {
        most: 2 * 1024 * 1024 * 1024,
        can_grow: true,
    };
    stage.runner.start =
        Arc::new(move |launch, input| Ok(start_piped(launch, input)?.pretend_full(full)));
    let mut job = job();
    job.shape = Some(serde_json::json!({"type": "object"}));
    job.conversation.is_started = true;
    job.conversation.id = Uuid::from_u128(9);

    let end = stage.run(job).await;

    let StepEnd::WrongForm { why, again: true } = &end.end else {
        panic!("{:?}", end.end);
    };
    assert!(why.contains("The memory ran out"), "{why}");
    assert!(end.words.contains(LOST), "{}", end.words);
    assert!(end.is_conversation_lost);
}

/// Its programs show it the memory of the whole computer, and say nothing about the limit.
#[tokio::test]
async fn an_agent_that_runs_programs_knows_how_much_memory_they_may_take() {
    const GB: u64 = 1024 * 1024 * 1024;
    if !has_sandbox() {
        return;
    }
    let mut stage = Stage::playing("");
    let (tell, told) = mpsc::channel();
    stage.runner.start = Arc::new(move |launch, input| {
        let Limits::Agent { most_memory, .. } = &launch.limits else {
            panic!("no agent");
        };
        let most = most_memory.map(NonZeroU64::get);
        let words = String::from_utf8_lossy(&input).into_owned();
        tell.send((words, most)).expect("told");
        start_piped(launch, input)
    });
    for (limit, rights, is_told) in [
        (Some(20 * GB), Rights::Write, true),
        (Some(20 * GB), Rights::Read, false),
        // Nothing limits it here.
        (None, Rights::Write, false),
    ] {
        stage.runner.most_memory = Arc::new(move |_, _, _| limit);
        stage.run(StepJob { rights, ..job() }).await;
        let (words, most) = told.try_recv().expect("a start");
        assert_eq!(words.contains("at most 20 GB of memory"), is_told);
        // What it hears is what it gets.
        assert_eq!(most, limit);
    }
}

/// A model on this computer needs memory as well, and nobody sees that before it is loaded.
#[tokio::test]
async fn only_who_builds_without_a_model_here_may_take_more_than_the_half() {
    let mut stage = Stage::new();
    let (tell, told) = mpsc::channel();
    stage.runner.most_memory = Arc::new(move |_, wanted, may_grow| {
        tell.send((wanted, may_grow)).expect("told");
        None
    });
    let mut place = stage.place();
    place.most_memory = Some(7);
    for (program, model, rights, may_grow) in [
        (Program::Claude, None, Rights::Write, true),
        (Program::Claude, None, Rights::Try, true),
        (Program::Claude, None, Rights::Read, false),
        (
            Program::OpenCode,
            Some("ollama/qwen3:8b"),
            Rights::Write,
            false,
        ),
        (
            Program::OpenCode,
            Some("opencode/some"),
            Rights::Write,
            true,
        ),
    ] {
        let mut job = StepJob { rights, ..job() };
        job.choice.program = program;
        job.choice.model = model.map(Into::into);
        stage.runner.with_memory_rule(&place, job).await;
        assert_eq!(
            told.try_recv(),
            Ok((Some(7), may_grow)),
            "{model:?} {rights:?}"
        );
    }
}

/// The limit of the settings reaches the sandbox.
#[test]
fn a_place_can_have_its_own_limit_for_the_memory() {
    let stage = Stage::new();
    for most in [None, Some(5)] {
        let place = AgentPlace {
            most_memory: most,
            ..stage.place()
        };
        let limits = place.limits(None, Access::Write, Network::default());
        let Limits::Agent { most_memory, .. } = limits else {
            panic!("no agent");
        };
        assert_eq!(most_memory.map(NonZeroU64::get), most);
    }
}

/// A command of the agent can write to the output of its program.
#[tokio::test]
async fn forged_events_move_no_limit() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::new();
    let far = 250_000_000_000_u64;
    stage.play_only(&format!(
        "while :; do
             echo '{{\"type\":\"system\",\"subtype\":\"api_retry\",\"usage_limit\":{{\"resets_at\":{far}}}}}'
             echo '{{\"type\":\"rate_limit_event\",\"rate_limit_info\":{{\"status\":\"rejected\",\"resetsAt\":{far}}}}}'
             sleep 0.1
         done"
    ));
    let end = stage.run(with_limits(Duration::from_secs(2), LONG)).await;
    assert_eq!(end.end, StepEnd::Limit(LimitKind::Time));
    // One that misses the first signal has ten more seconds to end.
    assert!((2..60).contains(&end.spent.seconds));
}

const LOST: &str = "No conversation found with session ID: x";

#[tokio::test]
async fn only_a_missing_conversation_is_lost() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::playing(&format!(
        "mkdir -p \"$CLAUDE_CONFIG_DIR/projects/shop\"
         echo said >\"$CLAUDE_CONFIG_DIR/projects/shop/{CONVERSATION}.jsonl\""
    ));
    assert!(is_done(&stage.run(job()).await));
    // It is there, whoever says something else.
    stage.play_only(&format!("echo '{LOST}' >&2; exit 1"));
    let mut job = job();
    job.conversation.is_started = true;
    assert!(!stage.run(job.clone()).await.is_conversation_lost);

    job.conversation.id = Uuid::from_u128(9);
    assert!(stage.run(job.clone()).await.is_conversation_lost);
    let error = format!(
        r#"{{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["{LOST}"]}}"#
    );
    stage.play_only(&format!("echo '{error}'; exit 1"));
    assert!(stage.run(job.clone()).await.is_conversation_lost);

    // The agent only talks about it, and then its program crashes.
    let words = format!(
        r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{LOST}"}}]}}}}"#
    );
    let fine =
        format!(r#"{{"type":"result","subtype":"success","is_error":false,"result":"{LOST}"}}"#);
    for script in [
        format!("echo '{fine}'; exit 1"),
        format!("echo '{words}'; exit 1"),
        format!("echo '{words}'; echo '{LOST}' >&2; exit 1"),
        format!("echo '{words}'; echo '{error}'; exit 1"),
        format!(
            "{}; echo '{LOST}' >&2; exit 1",
            "echo '{\"type\":\"system\",\"subtype\":\"init\"}'"
        ),
    ] {
        stage.play_only(&script);
        assert!(
            !stage.run(job.clone()).await.is_conversation_lost,
            "{script}"
        );
    }
}
