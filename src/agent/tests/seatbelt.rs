//! The same agents in a terminal as in `live`, in the sandbox of macOS. Nothing here tries to get
//! out.

#[path = "look.rs"]
mod look;

use super::*;
use crate::agent::agent_programs;
use crate::agent::live::{LiveAgents, NotOpened};
use crate::ai::Program;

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
async fn no_agent_works_by_itself() {
    let stage = Stage::new();
    stage.play_only("touch \"$TMPDIR/asked\"");
    let end = stage.run(job()).await;
    let StepEnd::Failed { why, again: false } = end.end else {
        panic!("{:?}", end.end);
    };
    assert!(why.contains("Start one in a terminal"), "{why}");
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
