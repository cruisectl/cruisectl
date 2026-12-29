//! How a step begins, goes on and ends.

use std::sync::Arc;
use std::time::Instant;

use tokio::time::sleep;

use super::*;
use crate::ai::Program;
use crate::domain::work::{Act, AgentNow, Deed, LimitKind};
use crate::pty::network_tests::{HOST, ask, echo};
use crate::pty::tests::fake::{SECRET, wait_until};
use crate::pty::{Internet, start_piped_with};

const LONG: Duration = Duration::from_secs(3600);

#[tokio::test]
async fn no_secret_is_in_the_environment() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Stage::playing("env >\"$TMPDIR/env\"");
    let own = [
        "ANTHROPIC_API_KEY",
        "GH_TOKEN",
        "SSH_AUTH_SOCK",
        "CLAUDE_CONFIG_DIR",
        "MADE_UP",
    ];
    let own = own.map(|name| (name.to_string(), SECRET.to_string()));
    stage.runner.env.extend(own);
    let proxy = format!("http://sam:{SECRET}@proxy.example");
    stage.runner.env.push(("HTTPS_PROXY".into(), proxy));
    // Also if the settings name one for other uses.
    let mut job = job();
    job.choice.variables.push("ANTHROPIC_API_KEY".into());

    let end = stage.run(job).await;

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    let env = stage.note("env");
    assert!(!env.contains(SECRET), "{env}");
    assert!(env.contains("CLAUDE_CONFIG_DIR=") && env.contains("DISABLE_AUTOUPDATER=1"));
    assert_eq!(end.left_out, ["HTTPS_PROXY"]);
}

#[tokio::test]
async fn it_gets_its_task_and_tells_what_it_did() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::new();
    stage.play_only(&format!(
        "cat >\"$TMPDIR/task\"; echo \"$*\" >\"$TMPDIR/options\"; echo done >made; pwd >\"$TMPDIR/pwd\"\n{}",
        good()
    ));
    let end = stage.run(job()).await;
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    assert_eq!(end.words, "The total now has the discount.");
    assert!(stage.note("task").contains("Build this story."));
    assert!(stage.note("options").contains("--safe-mode"));
    assert_eq!(
        stage.note("pwd").trim(),
        stage.fake.folder.to_str().expect("text")
    );
    assert!(stage.fake.folder.join("made").exists());
    assert_eq!(stage.running(), 0);
}

#[tokio::test]
async fn who_may_only_read_can_not_change_the_files() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::playing("echo bad >file; echo bad >new; echo fine >\"$TMPDIR/note\"");
    let mut job = job();
    job.rights = Rights::Read;
    stage.run(job).await;
    assert_eq!(stage.note("note"), "fine\n");
    let file = fs::read_to_string(stage.fake.folder.join("file")).expect("a file");
    assert_eq!(file, "one\n");
    assert!(!stage.fake.folder.join("new").exists());
}

/// Plays a step that has a shell, but no tool for changing files.
fn trying(body: &str) -> (Stage, StepJob) {
    let mut stage = Stage::new();
    let lines = good().replace("\"Edit\", \"Write\", ", "");
    stage.play_only(&format!("cat >/dev/null\n{body}\n{lines}"));
    stage.is_copy = true;
    let mut job = job();
    job.rights = Rights::Try;
    (stage, job)
}

/// What programs write there would otherwise get into the pull request.
#[tokio::test]
async fn what_it_writes_never_reaches_the_work_folder() {
    if !has_sandbox() {
        return;
    }
    let (mut stage, job) = trying("echo built >made && echo fine >\"$TMPDIR/note\"");
    stage.is_copy = false;
    let end = stage.run(job.clone()).await;
    let StepEnd::Failed { why, again: false } = &end.end else {
        panic!("{:?}", end.end);
    };
    assert!(why.contains("only in a copy"), "{why}");
    assert!(!stage.fake.folder.join("made").exists() && !stage.fake.temp.join("note").exists());

    stage.is_copy = true;
    let end = stage.run(job).await;
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    // A build has to write there.
    assert!(stage.fake.folder.join("made").exists());
    assert_eq!(stage.note("note"), "fine\n");
}

#[tokio::test]
async fn it_cannot_change_what_git_has() {
    if !has_sandbox() {
        return;
    }
    let (stage, job) = trying(
        "git log --format=%s >\"$TMPDIR/log\"; echo two >file; git status --short >\"$TMPDIR/status\"
         { git commit -qam two; echo \"$?\"; git branch new; echo \"$?\"
         git config made.up x; echo \"$?\"; echo x >.git/hooks/pre-commit; echo \"$?\"
         } 2>/dev/null >\"$TMPDIR/ends\"",
    );
    let branches = |stage: &Stage| {
        let fake = &stage.fake;
        let heads = ["log", "--all", "--format=%s %D"];
        [&fake.git, &fake.store].map(|git| fake.git(git, &heads))
    };
    let before = branches(&stage);
    let end = stage.run(job).await;
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);

    // It can still look.
    assert_eq!(stage.note("log"), "one\n");
    assert_eq!(stage.note("status"), " M file\n");
    let ends = stage.note("ends");
    assert!(
        ends.lines().count() == 4 && !ends.lines().any(|end| end == "0"),
        "{ends}"
    );
    assert_eq!(branches(&stage), before);
}

#[tokio::test]
async fn time_up_keeps_the_files() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::new();
    stage.play_only(
        "trap 'echo more >>made; exit 130' INT; echo half >made; echo '{\"type\":\"x\"}'
         while :; do sleep 0.05; done",
    );
    let end = stage.run(with_limits(Duration::from_secs(1), LONG)).await;
    assert_eq!(end.end, StepEnd::Limit(LimitKind::Time));
    assert!(end.spent.seconds >= 1);
    let made = fs::read_to_string(stage.fake.folder.join("made")).expect("a file");
    assert_eq!(made, "half\nmore\n");
    assert_eq!(stage.running(), 0);
}

#[tokio::test]
async fn children_are_gone_after_the_end() {
    if !has_sandbox() {
        return;
    }
    // The last one keeps the output open.
    let stage = Stage::playing(
        "(trap '' HUP INT TERM; setsid sleep 1000 >/dev/null 2>&1 &) ; nohup sleep 1000 &",
    );
    let begun = Instant::now();
    let end = stage.run(job()).await;
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    assert_eq!(stage.running(), 0);
    assert!(begun.elapsed() < Duration::from_secs(8));
}

#[tokio::test]
async fn a_stop_ends_everything() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::new();
    stage.play_only("(setsid sleep 1000 &); echo half >made; exec sleep 1000");
    let stop = CancellationToken::new();
    let place = stage.place();
    let running = stage
        .runner
        .run(&WORK, &place, job(), stop.clone(), &|_, _| {});
    let stopping = async {
        wait_until(|| stage.fake.folder.join("made").exists()).await;
        stop.cancel();
    };
    let (end, ()) = tokio::join!(running, stopping);
    assert_eq!(end.end, StepEnd::Stopped);
    assert_eq!(stage.running(), 0);

    // It doesn't even start.
    fs::remove_file(stage.fake.folder.join("made")).expect("remove");
    let end = stage
        .runner
        .run(&WORK, &place, job(), stop, &|_, _| {})
        .await;
    assert_eq!(end.end, StepEnd::Stopped);
    assert!(!stage.fake.folder.join("made").exists());
}

/// The most memory that this process ever had, in kB.
fn most_memory() -> u64 {
    let status = fs::read_to_string("/proc/self/status").expect("Linux");
    let line = status.lines().find(|line| line.starts_with("VmHWM:"));
    let number = line.and_then(|line| line.split_whitespace().nth(1));
    number.expect("a number").parse().expect("a number")
}

#[tokio::test]
async fn a_flood_of_output_stays_small() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::playing(
        "head -c 400000000 /dev/zero | tr '\\0' x; echo
         head -c 100000000 /dev/zero | tr '\\0' x >&2
         yes '{\"type\":\"x\"}' | head -c 50000000; echo",
    );
    let end = stage.run(job()).await;
    assert!(is_done(&end), "{:?}", end.end);
    assert!(end.words.len() < 100_000);
    let most = most_memory();
    assert!(most < 200_000, "{most} kB");
}

#[tokio::test]
async fn quiet_with_changing_files_is_not_stalled() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::playing(
        "mkdir -p deep/er; for n in 0 1 2 3 4 5 6 7 8 9 10 11 12; do echo $n >deep/er/file; sleep 0.5; done",
    );
    let end = stage.run(with_limits(LONG, Duration::from_secs(3))).await;
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
}

#[tokio::test]
async fn quiet_without_any_change_is_stalled() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::new();
    // A line without an end is no sign of life.
    stage.play_only("echo half >made; (while :; do printf x; sleep 0.05; done) & wait");
    let begun = Instant::now();
    let end = stage.run(with_limits(LONG, Duration::from_secs(1))).await;
    assert_eq!(end.end, StepEnd::Stalled);
    assert!(begun.elapsed() < Duration::from_secs(20));
    assert!(stage.fake.folder.join("made").exists());
    assert_eq!(stage.running(), 0);
}

#[tokio::test]
async fn without_a_sandbox_nothing_starts() {
    let mut stage = Stage::playing("touch \"$TMPDIR/started\"; touch started");
    stage.runner.start =
        Arc::new(|launch, input| start_piped_with(launch, input, None, Arc::new(Internet)));

    let end = stage.run(job()).await;
    let (why, again) = failure(&end);
    assert!(
        why.contains("sandbox") && !why.ends_with('.') && !again,
        "{why}"
    );
    assert!(end.words.contains("bubblewrap") || cfg!(not(target_os = "linux")));
    assert_eq!(stage.copies(), 0);

    let stop = CancellationToken::new();
    let place = stage.place();
    let tests = stage.runner.run_test(&place, "touch started", LONG, stop);
    assert!(tests.await.err().expect("refused").contains("sandbox"));
    assert!(!stage.fake.temp.join("started").exists());
    assert!(!stage.fake.folder.join("started").exists());
}

/// It would run with tools that nobody allowed.
#[tokio::test]
async fn one_that_runs_in_another_way_is_stopped_at_once() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::new();
    let first = GOOD.lines().next().expect("a line");
    let strange = first.replace(
        "\"mcp_servers\": []",
        "\"mcp_servers\": [{\"name\":\"x\",\"status\":\"connected\"}]",
    );
    assert_ne!(first, strange);
    stage.play_only(&format!(
        "trap '' INT TERM; echo '{strange}'; sleep 1; echo bad >made; exec sleep 1000"
    ));
    let begun = Instant::now();
    let end = stage.run(job()).await;
    assert!(!failure(&end).1);
    assert!(begun.elapsed() < Duration::from_secs(5));
    assert!(!stage.fake.folder.join("made").exists());
    assert_eq!(stage.running(), 0);
}

#[tokio::test]
async fn a_wrong_job_does_not_start() {
    let stage = Stage::playing("touch \"$TMPDIR/started\"");
    let not_allowed = {
        let mut job = job();
        job.choice.allowed = vec![Program::Copilot];
        job
    };
    let other_program = {
        let mut job = job();
        job.choice.program = Program::Copilot;
        job.choice.allowed = vec![Program::Copilot];
        job
    };
    let bad_model = {
        let mut job = job();
        job.choice.model = Some("--dangerously".into());
        job
    };
    let too_large = {
        let mut job = job();
        job.data = "a".repeat(10_000_000).into();
        job
    };
    for (job, part) in [
        (not_allowed, "allow"),
        (
            other_program,
            "Copilot CLI can't work on a story by itself yet",
        ),
        (bad_model, "model"),
        (too_large, "10 MB"),
    ] {
        let end = stage.run(job).await;
        let (why, again) = failure(&end);
        assert!(why.contains(part) && !again && !why.ends_with('.'), "{why}");
        assert!(why.len() <= 100, "{why}");
    }
    assert!(!stage.fake.temp.join("started").exists());
}

#[tokio::test]
async fn a_failure_comes_with_the_last_errors() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::new();
    stage.play_only("echo 'a \u{1b}[31mpolicy forbids this' >&2; exit 1");
    let end = stage.run(job()).await;
    assert!(failure(&end).0.contains("exit code 1"));
    assert!(end.words.contains("policy forbids this"), "{}", end.words);
    assert!(!end.words.contains('\u{1b}') && !end.is_conversation_lost);
}

/// Nothing goes on when nobody waits for the end any more.
#[tokio::test]
async fn giving_up_ends_the_agent() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::new();
    stage.play_only("echo half >made; exec sleep 1000");
    let place = stage.place();
    let running = stage
        .runner
        .run(&WORK, &place, job(), CancellationToken::new(), &|_, _| {});
    tokio::select! {
        _ = running => panic!("it should go on"),
        () = wait_until(|| stage.fake.folder.join("made").exists()) => {}
    }
    wait_until(|| stage.running() == 0).await;
    sleep(Duration::from_millis(10)).await;
}

/// Its service is always there. What the settings name is only for those that work,
/// and the port only for tests and for one that tries the app.
#[tokio::test]
async fn an_agent_reaches_its_service_and_not_much_else() {
    if !has_sandbox() {
        return;
    }
    let hosts = [
        "api.anthropic.com",
        "platform.claude.com",
        HOST,
        "evil.example",
    ];
    let asks = hosts.map(|host| ask(host, host)).join("\n");
    let port = echo().await.port();
    let mut stage = Stage::new();
    stage.play(&format!(
        "bash >\"$TMPDIR/answers\" 2>&1 <<'SCRIPT'\n{asks}
         head -n 1 </dev/tcp/127.0.0.1/{port}\nSCRIPT"
    ));
    let internet = stage.with_internet().await;
    stage.network = Network {
        hosts: vec![HOST.into()],
        local_port: Some(port),
        model: None,
    };
    for (rights, reached) in [(Rights::Write, 3), (Rights::Read, 2)] {
        let mut job = job();
        job.rights = rights;
        // The lines of the program tell of more rights than the second one has.
        let end = stage.run(job).await;
        let answers = stage.note("answers");
        assert_eq!(answers.matches("welcome").count(), reached, "{answers}");
        assert!(answers.contains("Connection refused"), "{answers}");
        let missed = "evil.example isn't on the list of allowed hosts";
        assert_eq!(end.blocked.last().map(String::as_str), Some(missed));
        assert_eq!(end.blocked.len(), hosts.len() - reached);
    }
    assert_eq!(internet.connected().len(), 5);
    // An app can need both, such as a database on this computer.
    let mut job = job();
    job.rights = Rights::Try;
    stage.is_copy = true;
    let end = stage.run(job).await;
    let answers = stage.note("answers");
    assert_eq!(answers.matches("welcome").count(), 4, "{answers}");
    assert_eq!(end.blocked.len(), 1);
}

#[tokio::test]
async fn it_tells_what_the_agent_does_before_the_end() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::new();
    let using = r#"{"type":"assistant","message":{"id":"msg_1","content":[{"type":"tool_use","id":"a","name":"Bash","input":{}}]}}"#;
    let retry = r#"{"type":"system","subtype":"api_retry","retry_delay_ms":4000}"#;
    stage.play(&format!(
        "echo '{using}'; sleep 0.3; echo '{retry}'; sleep 0.3"
    ));
    let told = std::sync::Mutex::new(Vec::new());
    let tell = |now: AgentNow, _| told.lock().expect("no panic").push(now.act);
    let place = stage.place();
    let stop = CancellationToken::new();

    let end = stage.runner.run(&WORK, &place, job(), stop, &tell).await;

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    let told = told.into_inner().expect("no panic");
    let first = [Some(Act::Does(Deed::Run)), Some(Act::Waits)];
    assert_eq!(told[..2], first, "{told:?}");
    assert!(told.len() > 2 && told[2..].iter().all(|act| *act != Some(Act::Waits)));
}
