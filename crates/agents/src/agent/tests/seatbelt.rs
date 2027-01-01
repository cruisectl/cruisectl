//! The same agents as on Linux, in the sandbox of macOS. They have names of their own, so that they
//! can run where that sandbox works.

#[path = "leftover.rs"]
mod leftover;
#[path = "limits.rs"]
mod limits;
#[path = "planted.rs"]
mod planted;
#[path = "renewal.rs"]
mod renewal;
#[path = "results.rs"]
pub(super) mod results;
#[path = "run.rs"]
mod run;
#[path = "test_run.rs"]
mod test_run;

#[path = "look.rs"]
mod look;

use super::*;
use crate::agent::agent_programs;
use crate::agent::live::{LiveAgents, NotOpened};
use crate::ai::Program;
use crate::domain::work::CLOSED_LOCALHOST;

fn has_sandbox() -> bool {
    crate::pty::played_helper::is_needed_from_now_on();
    true
}

/// Not even to be asked for its version.
#[tokio::test]
async fn no_other_program_starts_in_a_terminal() {
    for program in agent_programs().filter(|program| *program != Program::Claude) {
        let stage = Stage::new();
        let played = stage.fake.root.join("bin").join(program.command());
        script(&played, "#!/bin/sh\ntouch \"$TMPDIR/asked\"\n");
        let mut job = live::live_job();
        job.choice.program = program;
        job.choice.allowed = vec![program];

        let opened = stage.runner.open(&stage.place(), job).await;

        let why = match opened.map(drop) {
            Err(NotOpened::Failed(why)) => why,
            other => panic!("{}: {other:?}", program.name()),
        };
        assert!(why.contains("only Claude Code"), "{why}");
        assert!(!stage.fake.temp.join("asked").exists());
    }
}

#[tokio::test]
async fn no_other_program_works_by_itself() {
    for program in agent_programs().filter(|program| *program != Program::Claude) {
        let stage = Stage::new();
        let played = stage.fake.root.join("bin").join(program.command());
        script(&played, "#!/bin/sh\ntouch \"$TMPDIR/asked\"\n");
        let mut job = job();
        job.choice.program = program;
        job.choice.allowed = vec![program];
        let end = stage.run(job).await;
        let (why, again) = failure(&end);
        assert!(why.contains("only Claude Code") && !again, "{why}");
        assert!(!stage.fake.temp.join("asked").exists());
    }
}

/// Otherwise an agent would look for the reason in the code.
#[tokio::test]
async fn a_test_hears_why_its_server_at_localhost_was_refused() {
    let mut stage = Stage::new();
    let server = "perl -MIO::Socket::INET -e '
        IO::Socket::INET->new(Listen => 1, LocalAddr => q(127.0.0.1)) or die $!'";
    for (is_open, script, named) in [
        (false, server, &[CLOSED_LOCALHOST][..]),
        (false, "echo another reason; exit 1", &[]),
        (true, server, &[]),
    ] {
        stage.network.open_localhost = is_open;
        let stop = CancellationToken::new();
        let place = stage.place();
        let run = stage
            .runner
            .run_test(&place, script, Duration::from_secs(60), stop);
        let end = run.await.expect("should run");
        assert_eq!(end.blocked, named, "{}", end.output);
        assert_eq!(end.code == Some(0), is_open, "{}", end.output);
    }
}

/// The script for it needs what only Linux tells.
#[tokio::test]
async fn no_app_is_tried_yet() {
    let mut stage = Stage::new();
    stage.play_only("touch \"$TMPDIR/asked\"");
    stage.is_copy = true;
    let mut job = job();
    job.rights = Rights::Try;
    let end = stage.run(job).await;
    let (why, again) = failure(&end);
    assert!(why.contains("can't start an app") && !again, "{why}");
    assert!(!stage.fake.temp.join("asked").exists());

    let app = crate::config::AppSettings {
        start: "touch \"$TMPDIR/asked\"".into(),
        ready: None,
        limit: Duration::from_secs(60),
    };
    let stop = CancellationToken::new();
    let why = stage.runner.try_start(&stage.place(), &app, stop).await;
    let why = why.err().expect("should be refused");
    assert!(why.contains("can't start an app"), "{why}");
    assert!(!stage.fake.temp.join("asked").exists());
}

#[tokio::test]
async fn an_agent_in_a_terminal_gets_its_task_its_login_and_no_secret() {
    live::gets_its_task_its_login_and_no_secret().await;
}

#[tokio::test]
async fn a_program_in_a_terminal_has_no_first_run() {
    live::has_no_first_run().await;
}

#[tokio::test]
async fn a_login_that_a_live_agent_renews_is_kept_while_it_still_runs() {
    live::renews_its_login().await;
}

#[tokio::test]
async fn the_login_of_somebody_else_ends_the_watch_with_the_reason() {
    live::gets_the_login_of_somebody_else().await;
}
