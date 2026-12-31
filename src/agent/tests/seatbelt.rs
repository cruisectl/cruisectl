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

use super::*;
use crate::agent::agent_programs;
use crate::agent::live::{LiveAgents, NotOpened};
use crate::ai::Program;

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
