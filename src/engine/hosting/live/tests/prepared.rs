//! What happens in the folder before an agent starts there, and when none starts for that.

use std::fs;
use std::time::Duration;

use tokio::time::timeout;

use super::stage::*;
use crate::agent::{TestEnd, TestStop};
use crate::blocking::Repeated;
use crate::config::Prepare;
use crate::domain::work::{HandOver, TestsEnd, WorkRequest};
use crate::domain::{AgentAnswer, CopiedFile, Preparing};
use crate::engine::hosting::folders::{AgreedSetup, Look, NotReady};
use crate::engine::works::{Prepared, TestRun};
use crate::git::Harmless;
use crate::protocol::ActionOutcome;
use crate::store::TrialSecrets;

const REMARK: &str = "There are other Git repos in its folder.";
const PREPARE: &str = "setup = \"npm ci\"\nsetup_minutes = 7\ncopy_files = [\".env.test\"]\n";

pub(super) fn run(code: i32) -> TestRun {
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
            left: Some("The setup changed total.rs".into()),
        }));
        now.lost = Some("All changes in a.rs are gone.".into());
        now.about_files = vec!["Not copied: .env.test.".into()];
        now.notes = vec!["The branch was on GitHub already.".into()];
        now.looks = Ok(Look {
            commit: None,
            remarks: vec![REMARK.into()],
        });
    }

    let answer = stage.begin_with(start.clone()).await;

    let AgentAnswer::NotPrepared {
        run: seen,
        lost,
        notes,
    } = answer
    else {
        panic!("{answer:?}");
    };
    assert_eq!(lost.as_deref(), Some("All changes in a.rs are gone."));
    assert_eq!(seen.command.as_deref(), Some("npm ci"));
    assert_eq!(seen.how, TestsEnd::Code(1));
    assert_eq!(seen.output, "no such package");
    assert_eq!(seen.blocked, run(1).end.blocked);
    let expected = [
        "The branch was on GitHub already.",
        "Not copied: .env.test.",
        "The setup changed total.rs.",
        REMARK,
    ];
    assert_eq!(notes, expected);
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
        tries_app: false,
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
    stage.fake.now().lost = Some("All changes in a.rs are gone.".into());
    let mut starting = std::pin::pin!(stage.begin_with(start));
    let is_early = timeout(Duration::from_millis(100), &mut starting).await;
    assert!(is_early.is_err(), "it didn't wait");

    let (answer, ()) = tokio::join!(starting, stage.stop());

    let why = failed(answer);
    let ending = "The engine is ending, so no agent has started.";
    assert_eq!(why, format!("All changes in a.rs are gone. {ending}"));
    assert_eq!(stage.fake.did().last(), Some(&"leave".into()));
    assert!(!stage.fake.has_job());
}

/// The folder is made first, and the settings can change meanwhile.
#[tokio::test]
async fn the_folder_gets_only_what_was_on_the_form() {
    let stage = Stage::new().await;
    let more = PREPARE.replace(".env.test\"", ".env.test\", \"plain.toml\"");
    set(&stage, &more);
    let file = stage.dir.path().join("billing/plain.toml");
    fs::write(file, "a = 1").expect("write");
    let start = stage.seen().await;
    stage.fake.now().notes = vec!["The branch was on GitHub already.".into()];

    stage.fake.now().not_ready = Some(NotReady::OtherSettings);
    let why = failed(stage.begin_with(start.clone()).await);
    let note = "The branch was on GitHub already.";
    let changed = "Your settings changed, so no agent has started. Look at the story again first.";
    assert_eq!(why, format!("{changed} {note}"));
    let agreed = AgreedSetup {
        prepare: Prepare {
            setup: Some("npm ci".into()),
            minutes: 7,
            files: vec![".env.test".into(), "plain.toml".into()],
        },
        harmless: Harmless::Named(vec!["plain.toml".into()]),
    };
    let seen = stage.fake.agreed.lock().expect("no panic").clone();
    assert_eq!(seen, Some(agreed));

    stage.fake.now().not_ready = Some(NotReady::MayBeSecret("plain.toml".into()));
    let why = failed(stage.begin_with(start.clone()).await);
    let secret = "No agent has started, because this may hold secrets by now: plain.toml. Look at \
                  the story again first.";
    assert_eq!(why, format!("{secret} {note}"));

    stage.fake.now().not_ready = Some(failure("The disk is full").into());
    let why = failed(stage.begin_with(start).await);
    assert_eq!(why, format!("The disk is full. {note}"));
    assert!(!stage.fake.has_job());
    assert_eq!(stage.fake.looks(), 0, "nothing ran there");
}

/// The user can have read the form an hour ago.
#[tokio::test]
async fn a_story_is_handed_over_only_with_the_setup_and_the_files_that_the_user_has_seen() {
    let seen =
        "setup = \"npm ci\"\nsetup_minutes = 7\ncopy_files = [\"plain.toml\", \"key.txt\"]\n";
    let mut stage = Stage::new().await;
    set(&stage, seen);
    stage.run().await;
    let folder = stage.dir.path().join("billing");
    // Put together, or scanners take this file for one with a key.
    let key = format!("-----BEGIN {}-----\n", "PRIVATE KEY");
    let write = |name: &str, text: &str| fs::write(folder.join(name), text).expect("write");
    write("plain.toml", "a = 1");
    write("key.txt", &key);
    write("other.toml", "a = 1");
    let offer = stage.look().await;
    let repo = &offer.repos[0];
    let order = HandOver {
        prepare: repo.prepare.clone(),
        setup: None,
        ..stage.handing_over(repo.branch.as_ref().expect("a branch"))
    };
    let hand_over = async || {
        stage
            .engine
            .work(WorkRequest::Start(Box::new(order.clone())))
            .await
    };
    let other = "Something on the form is different by now, so no agent has begun. Close it and \
                 press s to see it again.";

    for (from, to) in [
        ("npm ci", "npm install"),
        ("= 7", "= 8"),
        ("plain", "other"),
        (", \"key.txt\"", ""),
        ("\"key.txt\"", "\"key.txt\", \"more.txt\""),
        ("setup = \"npm ci\"\n", ""),
        // Then a second agent reads the files too.
        ("setup =", "start = \"npm start\"\nsetup ="),
    ] {
        set(&stage, &seen.replace(from, to));
        let refused = hand_over().await;
        assert_eq!(refused, ActionOutcome::Failed(other.into()), "{to}");
    }
    set(&stage, seen);
    write("plain.toml", &key);
    assert_eq!(hand_over().await, ActionOutcome::Failed(other.into()));
    write("plain.toml", "a = 2");
    // Whoever took it for a secret misses nothing.
    write("key.txt", "a = 1");

    let done = hand_over().await;

    assert!(matches!(done, ActionOutcome::Done(_)), "{done:?}");
    let states = stage.engine.host().expect("a host").works.states();
    let beside = states[0].saved.beside.clone();
    stage.stop().await;
    assert_eq!(beside.known_secrets, ["key.txt"]);
    assert_eq!(beside.trial_secrets, None);
}

/// Whoever saw more than is open now misses nothing.
#[tokio::test]
async fn a_story_is_handed_over_only_if_the_user_knows_that_localhost_is_open() {
    let mut stage = Stage::new().await;
    stage.fake.share_localhost(true);
    let open = "localhost_on_macos = true\n";
    set(&stage, "");
    stage.run().await;
    let order_now = async |stage: &Stage| {
        let offer = stage.look().await;
        let repo = &offer.repos[0];
        HandOver {
            opened: repo.opened.clone(),
            ..stage.handing_over(repo.branch.as_ref().expect("a branch"))
        }
    };
    let without = order_now(&stage).await;
    assert_eq!(without.opened, None);
    set(&stage, open);
    let hand_over = async |order: HandOver| {
        let request = WorkRequest::Start(Box::new(order));
        stage.engine.work(request).await
    };

    let refused = hand_over(without).await;

    let ActionOutcome::Failed(why) = refused else {
        panic!("{refused:?}");
    };
    assert!(
        why.starts_with("Something on the form is different"),
        "{why}"
    );
    let with = order_now(&stage).await;
    assert!(with.opened.is_some());
    set(&stage, "");
    let done = hand_over(with).await;
    assert!(matches!(done, ActionOutcome::Done(_)), "{done:?}");
    stage.stop().await;
}

/// It isn't asked about them again when that agent is about to begin.
#[tokio::test]
async fn the_user_has_heard_that_the_second_agent_can_read_the_files_too() {
    let mut stage = Stage::new().await;
    set(&stage, &format!("{PREPARE}start = \"npm start\"\n"));
    stage.run().await;
    fs::write(stage.dir.path().join("billing/.env.test"), "A=1").expect("write");
    let offer = stage.look().await;
    let repo = &offer.repos[0];
    assert!(repo.prepare.tries_app);
    let order = HandOver {
        prepare: repo.prepare.clone(),
        setup: None,
        ..stage.handing_over(repo.branch.as_ref().expect("a branch"))
    };
    let reviewer = order.reviewer.clone();

    let request = WorkRequest::Start(Box::new(order));
    let done = stage.engine.work(request).await;

    assert!(matches!(done, ActionOutcome::Done(_)), "{done:?}");
    let states = stage.engine.host().expect("a host").works.states();
    let heard = states[0].saved.beside.trial_secrets.clone();
    stage.stop().await;
    let expected = TrialSecrets {
        reader: reviewer.id,
        files: vec![".env.test".into()],
    };
    assert_eq!(heard, Some(expected));
}

/// The window can be closed before the answer is there. The session stays.
#[tokio::test]
async fn lost_changes_are_said_until_a_session_has_them() {
    let stage = Stage::new().await;
    let start = stage.seen().await;
    let lost = "All changes in a.rs are gone.";
    let copy = "Not copied: .env.test.";
    stage.fake.now().lost = Some(lost.into());
    stage.fake.now().about_files = vec![copy.into()];
    stage.fake.now().prepared = Some(Ok(Prepared::Failed {
        run: run(1),
        left: None,
    }));
    stage.begin_with(start).await;
    assert!(!stage.fake.did().contains(&"told".into()));

    stage.fake.now().prepared = Some(Ok(Prepared::Now(run(0))));
    let session = stage.start().await;
    let has_both = |notes: &[String]| notes.contains(&lost.into()) && notes.contains(&copy.into());
    stage.until_session(session, |x| has_both(&x.notes)).await;
    assert!(!stage.fake.did().contains(&"told".into()));
    stage.engine.terminals().stop(session).expect("runs");
    let over = stage.until_put_away(session).await;
    assert_eq!(over.notes[0], lost, "{over:?}");
    while !stage.fake.did().contains(&"told".into()) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    // Without such a note, there is nothing to tell.
    let session = stage.start().await;
    stage.engine.terminals().stop(session).expect("runs");
    stage.until_put_away(session).await;
    stage.stop().await;
    let told = stage.fake.did().into_iter().filter(|what| what == "told");
    assert_eq!(told.count(), 1);
}

#[tokio::test]
async fn a_second_start_hears_that_a_setup_still_runs() {
    let stage = Stage::new().await;
    set(&stage, "setup = \"npm ci\"\nsetup_minutes = 7\n");
    let start = stage.seen().await;
    stage.fake.now().prepared = None;
    let mut first = std::pin::pin!(stage.begin_with(start.clone()));
    let is_early = timeout(Duration::from_millis(200), &mut first).await;
    assert!(is_early.is_err(), "it didn't wait");

    let why = failed(stage.begin_with(start.clone()).await);

    let expected = format!(
        "The setup still runs for another agent on {STORY} or on the branch {}, for 7 min at most. \
         That agent starts afterwards. To end the setup sooner, run \"cruisectl stop\", which \
         also ends everything else that runs in cruisectl.",
        start.branch
    );
    assert_eq!(why, expected);
    // Also if the story is to be handed over.
    let order = HandOver {
        prepare: start.prepare.clone(),
        ..stage.handing_over(&start.branch)
    };
    let request = WorkRequest::Start(Box::new(order));
    let handed = format!("{:?}", stage.engine.work(request).await);
    assert!(handed.contains("The setup still runs"), "{handed}");
    let (_, ()) = tokio::join!(first, stage.stop());
}

#[tokio::test]
async fn once_the_setup_is_over_a_second_start_hears_of_the_agent() {
    let stage = Stage::new().await;
    set(&stage, "setup = \"npm ci\"\nsetup_minutes = 7\n");
    let start = stage.seen().await;
    stage.fake.now().prepared = Some(Ok(Prepared::Now(run(0))));
    stage.start().await;

    let why = failed(stage.begin_with(start).await);

    assert!(why.contains("Another agent still works on"), "{why}");
    stage.stop().await;
}

#[tokio::test]
async fn nobody_waits_long_for_a_look_into_the_files() {
    // Enough that no computer reads them all at once.
    let names: Vec<String> = (0..300).map(|at| format!("plain-{at}.toml")).collect();
    for (patience, is_unknown) in [(Duration::from_secs(60), false), (Duration::ZERO, true)] {
        let stage = Stage::without_agents().await;
        for name in &names {
            fs::write(stage.dir.path().join("billing").join(name), "a = 1").expect("write");
        }
        set(&stage, &format!("copy_files = {names:?}\n"));
        let mut live = stage.live();
        live.patience = patience;
        stage.begin_with_live(live);
        let files = files(&stage).await;
        assert_eq!(files.len(), names.len());
        assert!(files.iter().all(|(_, may_be)| *may_be == is_unknown));
    }
}
