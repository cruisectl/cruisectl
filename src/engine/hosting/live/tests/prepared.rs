//! What happens in the folder before an agent starts there, and when none starts for that.

use std::fs;
use std::time::Duration;

use tokio::time::timeout;

use super::stage::*;
use crate::agent::{TestEnd, TestStop};
use crate::domain::work::TestsEnd;
use crate::domain::{AgentAnswer, CopiedFile, Preparing};
use crate::engine::blocking::Repeated;
use crate::engine::hosting::folders::Look;
use crate::engine::works::{Prepared, TestRun};

const REMARK: &str = "There are other Git repos in its folder.";
const PREPARE: &str = "setup = \"npm ci\"\nsetup_minutes = 7\ncopy_files = [\".env.test\"]\n";

fn run(code: i32) -> TestRun {
    TestRun {
        command: "npm ci".into(),
        is_setup: true,
        end: TestEnd {
            how: TestStop::Ended,
            code: Some(code),
            output: "no such package".into(),
            tests: Vec::new(),
            is_whole: true,
            is_memory_open: false,
            blocked: vec!["example.com isn't on the list of allowed hosts".into()],
        },
    }
}

fn set(stage: &Stage, more: &str) {
    *stage.settings.lock().expect("no panic") = of_repo(more);
}

fn failed(answer: AgentAnswer) -> String {
    match answer {
        AgentAnswer::Failed(why) => why,
        other => panic!("{other:?}"),
    }
}

/// `true` for those that may be secret.
async fn files(stage: &Stage) -> Vec<(String, bool)> {
    let offer = stage.look().await;
    let files = offer.repos[0].prepare.files.iter();
    files
        .map(|file| (file.path.clone(), file.may_be_secret))
        .collect()
}

#[tokio::test]
async fn no_agent_starts_after_a_failed_setup() {
    let stage = Stage::new().await;
    set(&stage, PREPARE);
    let start = stage.seen().await;
    {
        let mut now = stage.fake.now();
        now.prepared = Some(Ok(Prepared::Failed {
            run: run(1),
            left: Some("The setup undid all changes in total.rs".into()),
        }));
        now.notes = vec!["The branch was on GitHub already.".into()];
        now.looks = Ok(Look {
            commit: None,
            remarks: vec![REMARK.into()],
        });
    }

    let answer = stage.begin_with(start.clone()).await;

    let AgentAnswer::NotPrepared { run: seen, notes } = answer else {
        panic!("{answer:?}");
    };
    assert_eq!(seen.command.as_deref(), Some("npm ci"));
    assert_eq!(seen.how, TestsEnd::Code(1));
    assert_eq!(seen.output, "no such package");
    assert_eq!(seen.blocked, run(1).end.blocked);
    let undid = "The setup undid all changes in total.rs.";
    assert_eq!(notes, ["The branch was on GitHub already.", undid, REMARK]);
    let place = format!("{REPO} {}", start.branch);
    let did = [format!("open {place}"), format!("prepare {place}")];
    assert_eq!(stage.fake.did()[..2], did);
    assert_eq!(stage.fake.did()[2..], ["leave"]);
    assert_eq!(stage.fake.looks(), 1);
    assert!(!stage.fake.has_job());

    // Nobody keeps the folder.
    for worked in [Prepared::Now(run(0)), Prepared::Already] {
        stage.fake.now().prepared = Some(Ok(worked));
        let session = stage.start().await;
        stage.engine.terminals().stop(session).expect("runs");
        stage.until_put_away(session).await;
    }
}

#[tokio::test]
async fn what_keeps_a_setup_from_running_is_said_once() {
    let stage = Stage::new().await;
    let start = stage.seen().await;
    stage.fake.now().prepared = Some(Err(failure("The disk is nearly full")));
    stage.fake.now().looks = Err(failure("The disk is nearly full"));
    let why = failed(stage.begin_with(start.clone()).await);
    assert_eq!(why, "The disk is nearly full.");
    assert_eq!(stage.fake.did().last(), Some(&"leave".into()));

    stage.fake.now().looks = Err(failure("Nobody could look there"));
    let why = failed(stage.begin_with(start).await);
    assert_eq!(why, "The disk is nearly full. Nobody could look there.");
    assert!(!stage.fake.has_job());
}

#[tokio::test]
async fn the_user_sees_the_setup_and_which_files_may_hold_secrets() {
    let stage = Stage::new().await;
    assert_eq!(stage.look().await.repos[0].prepare.setup, None);
    set(
        &stage,
        "setup = \"npm ci\"\nsetup_minutes = 7\n\
         copy_files = [\".env.test\", \"plain.toml\", \"key.txt\", \"gone.toml\"]\n",
    );
    let folder = stage.dir.path().join("billing");
    // Put together, or scanners take this file for one with a key.
    let key = format!("-----BEGIN {}-----\n", "PRIVATE KEY");
    for (name, text) in [
        (".env.test", "A=1"),
        ("plain.toml", "a = 1"),
        ("key.txt", &key),
    ] {
        fs::write(folder.join(name), text).expect("write");
    }

    let offer = stage.look().await;

    let file = |path: &str, may_be_secret| CopiedFile {
        path: path.into(),
        may_be_secret,
    };
    let expected = Preparing {
        setup: Some("npm ci".into()),
        minutes: 7,
        files: vec![
            file(".env.test", true),
            file("plain.toml", false),
            file("key.txt", true),
            // Nobody can say it.
            file("gone.toml", true),
        ],
    };
    assert_eq!(offer.repos[0].prepare, expected);
}

/// The folder of the user can be on another disk.
#[tokio::test]
async fn files_that_nobody_can_look_into_may_hold_secrets() {
    let stage = Stage::new().await;
    set(&stage, "copy_files = [\"plain.toml\"]\n");
    fs::write(stage.dir.path().join("billing/plain.toml"), "a = 1").expect("write");
    assert_eq!(files(&stage).await, [("plain.toml".into(), false)]);

    let stage = Stage::without_agents().await;
    set(&stage, "copy_files = [\"plain.toml\"]\n");
    fs::write(stage.dir.path().join("billing/plain.toml"), "a = 1").expect("write");
    let live = stage.live();
    let (owner, unlocked) = std::sync::mpsc::channel::<()>();
    let calls: &Repeated<Vec<bool>> = &live.files;
    let hangs = move || {
        let _ = unlocked.recv();
        Vec::new()
    };
    assert!(calls.within(Duration::from_millis(20), hangs).is_err());
    stage.begin_with_live(live);

    assert_eq!(files(&stage).await, [("plain.toml".into(), true)]);
    drop(owner);
}

#[tokio::test]
async fn nothing_runs_that_the_user_has_not_seen() {
    let stage = Stage::new().await;
    set(&stage, PREPARE.replace(".env.test", "plain.toml").as_str());
    let file = stage.dir.path().join("billing/plain.toml");
    fs::write(&file, "a = 1").expect("write");
    let start = stage.seen().await;

    let mut changed = Vec::new();
    for (from, to) in [
        ("npm ci", "npm install"),
        ("= 7", "= 8"),
        ("plain", "other"),
    ] {
        let more = PREPARE.replace(".env.test", "plain.toml").replace(from, to);
        set(&stage, &more);
        changed.push(stage.begin_with(start.clone()).await);
    }
    set(&stage, &PREPARE.replace(".env.test", "plain.toml"));
    fs::write(&file, format!("-----BEGIN {}-----\n", "PRIVATE KEY")).expect("write");
    changed.push(stage.begin_with(start).await);

    for answer in changed {
        assert!(matches!(answer, AgentAnswer::Changed(_)), "{answer:?}");
    }
    assert_eq!(stage.fake.did(), [""; 0]);
}

/// The agent would have the file until its end.
#[tokio::test]
async fn an_agent_does_not_start_with_a_file_that_is_taken_out_meanwhile() {
    let stage = Stage::new().await;
    set(&stage, PREPARE);
    let start = stage.seen().await;
    stage.take_out_meanwhile("copy_files = [\".env.test\"]\n");

    let why = failed(stage.begin_with(start).await);

    assert!(why.starts_with("Your settings changed, so"), "{why}");
    assert_eq!(stage.fake.did()[1..], ["login", "login back", "leave"]);
}

#[tokio::test]
async fn the_end_of_the_engine_stops_a_setup() {
    let stage = Stage::new().await;
    let start = stage.seen().await;
    stage.fake.now().prepared = None;
    let mut starting = std::pin::pin!(stage.begin_with(start));
    let is_early = timeout(Duration::from_millis(100), &mut starting).await;
    assert!(is_early.is_err(), "it didn't wait");

    let (answer, ()) = tokio::join!(starting, stage.stop());

    let why = failed(answer);
    assert_eq!(why, "The engine is ending, so no agent has started.");
    assert_eq!(stage.fake.did().last(), Some(&"leave".into()));
    assert!(!stage.fake.has_job());
}
