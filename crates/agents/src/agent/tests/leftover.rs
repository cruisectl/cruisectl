//! Logins of steps that nobody ended, such as after a crash.

use super::*;
use crate::agent::copy::StepCopy;
use crate::agent::home::prepare;
use crate::ai::Program;

impl Stage {
    fn copy(&self) -> StepCopy {
        let folders = prepare(&self.data, Program::Claude).expect("folders");
        StepCopy::new(&folders, WORK).expect("a copy").0
    }

    fn crashed_with(&self, login: &str) {
        let copy = self.copy();
        write(&copy.home().join(".credentials.json"), login);
        crash(copy);
    }
}

/// The engine ended without ending this step.
fn crash(copy: StepCopy) {
    copy.lock().let_go().expect("unlock");
    drop(copy);
}

#[tokio::test]
async fn copies_that_nobody_ended_are_deleted_at_the_next_start() {
    if !has_sandbox() {
        return;
    }
    let stage = Stage::playing("");
    let (running, old) = (stage.copy(), stage.copy());
    let kept = running.home();
    crash(old);
    stage.crashed_with(&a_login("another"));
    write(&stage.data.join("agent-homes/claude/steps/no folder"), "x");

    let end = stage.run(job()).await;

    assert!(is_done(&end) && said(&end).is_none());
    // Nothing of them comes back.
    assert_eq!(stage.counts(), a_login("the first login"));
    // One that still runs keeps its own.
    assert!(kept.exists() && stage.copies() == 1);
}

/// The engine may have no step for a long time.
#[tokio::test]
async fn left_logins_can_be_deleted_without_a_step() {
    let stage = Stage::new();
    stage.crashed_with(&a_login("another"));
    stage.runner.settle_all_logins().await;
    assert_eq!(stage.counts(), a_login("the first login"));
    assert_eq!(stage.copies(), 0);
}

#[tokio::test]
async fn nothing_is_made_for_agents_that_nobody_uses() {
    let stage = Stage::new();
    fs::remove_dir_all(stage.data.join("agent-homes")).expect("remove");
    stage.runner.settle_logins(Program::Claude).await;
    assert!(!stage.data.join("agent-homes").exists());
}

/// Nobody has seen it there, and it can be in what the step made.
#[tokio::test]
async fn a_left_token_counts_for_its_work() {
    let stage = Stage::new();
    stage.crashed_with(&a_login("another"));
    stage.runner.settle_logins(Program::Claude).await;
    assert_eq!(stage.copies(), 0);
    assert!(stage.holds(WORK, &a_token("another")));
    assert!(!stage.holds(OTHER, &a_token("another")));
}

/// Too many open files give the same error, and the step may still run.
#[tokio::test]
async fn what_can_not_be_looked_at_is_not_deleted() {
    let stage = Stage::new();
    for name in ["lock", "work"] {
        let copy = stage.copy();
        let folder = copy.home().parent().expect("a folder").to_path_buf();
        fs::remove_file(folder.join(name)).expect("remove");
        fs::create_dir(folder.join(name)).expect("create");
        if name != "lock" {
            crash(copy);
        }
        stage.runner.settle_logins(Program::Claude).await;
        assert!(folder.join("home").exists(), "{name}");
    }
    // It keeps nobody else out.
    if has_sandbox() {
        stage.play("");
        assert!(is_done(&stage.run(job()).await));
    }
}

/// An agent can leave that, and it would stay for good.
#[tokio::test]
async fn a_login_that_nobody_can_ever_read_keeps_no_copy() {
    let stage = Stage::new();
    let copy = stage.copy();
    let login = copy.home().join(".credentials.json");
    fs::remove_file(&login).expect("remove");
    std::os::unix::fs::symlink("/nowhere", &login).expect("link");
    crash(copy);
    stage.runner.settle_logins(Program::Claude).await;
    assert_eq!(stage.copies(), 0);
}
