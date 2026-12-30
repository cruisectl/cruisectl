//! What a repo needs before an agent or the tests, with real commands in the sandbox.

use super::super::live::{AgreedSetup, LiveFolders, LiveStart, Next, NotReady, given_in};
use super::super::prepare::{give, place as place_for, setup_of};
use super::*;
use crate::config::Prepare;
use crate::engine::works::{Prepared, Readied, TestRun};
use crate::git::{Had, Harmless};

pub(super) const ENV: &str = ".env.test";

/// Main ignores logs, `.env*` and the folder `deps`.
pub(super) async fn site(more: &str) -> Option<Site> {
    let site = Site::with(more).await;
    if !has_sandbox(&site.world.git) {
        return None;
    }
    site.main_moves(".gitignore", "*.log\n.env*\n/deps\n");
    site.world.write(&format!("repo/{ENV}"), "of the user\n");
    site.make().await;
    Some(site)
}

/// The files that may hold secrets, as the user has heard.
pub(super) fn known() -> [String; 1] {
    [ENV.into()]
}

pub(super) async fn ready(site: &Site) -> Readied {
    let stop = CancellationToken::new();
    let readied = FolderHands::prepare(&site.folders, &place(), &known(), stop).await;
    readied.expect("a folder")
}

async fn prepare(site: &Site) -> Result<Prepared, Failure> {
    let stop = CancellationToken::new();
    match FolderHands::prepare(&site.folders, &place(), &known(), stop)
        .await?
        .how?
    {
        Cut::Done(prepared) => Ok(prepared),
        Cut::Stopped => panic!("nobody stopped it"),
    }
}

/// As the user has seen it on the form, where none of the files may hold secrets.
fn agreed(setup: Option<&str>, files: &[&str]) -> AgreedSetup {
    let files: Vec<String> = files.iter().map(ToString::to_string).collect();
    AgreedSetup {
        harmless: Harmless::Named(files.clone()),
        prepare: Prepare {
            setup: setup.map(Into::into),
            files,
            ..Prepare::default()
        },
    }
}

async fn as_agreed(site: &Site, agreed: &AgreedSetup) -> Result<Readied, NotReady> {
    let stop = CancellationToken::new();
    LiveFolders::prepare(&site.folders, &place(), agreed, stop).await
}

pub(super) async fn worked(site: &Site) -> String {
    match prepare(site).await {
        Ok(Prepared::Now(run)) => run.end.output,
        Ok(Prepared::Failed { run, .. }) => panic!("{}", run.end.output),
        other => panic!("should run: {other:?}"),
    }
}

async fn run_of(site: &Site) -> TestRun {
    tested(site).await.run.expect("a run")
}

/// Writes settings for the same repo.
fn set(site: &Site, more: &str) {
    site.write_settings(settings(&site.world, more));
}

#[tokio::test]
async fn the_setup_sees_the_copied_files_and_what_it_makes_stays() {
    let more = "setup = \"mkdir -p deps && cat .env.test | tee deps/made\"\n\
                copy_files = [\".env.test\"]";
    let Some(site) = site(more).await else { return };
    assert_eq!(worked(&site).await, "of the user\n");
    assert_eq!(site.read("deps/made").await, "of the user\n");
    assert_eq!(prepare(&site).await, Ok(Prepared::Already));

    set(&site, "setup = \"cat .env.test || echo gone\"");
    let output = worked(&site).await;
    assert!(output.ends_with("gone\n"), "{output}");
    assert_eq!(site.temps(), 0, "nothing is left");
}

#[tokio::test]
async fn without_a_setup_only_files_are_copied() {
    let Some(site) = site("").await else { return };
    assert_eq!(prepare(&site).await, Ok(Prepared::Nothing));
    assert!(!site.folder().await.join(ENV).exists());
    set(&site, "copy_files = [\".env.test\"]");
    assert_eq!(prepare(&site).await, Ok(Prepared::Nothing));
    assert_eq!(site.read(ENV).await, "of the user\n");
    set(&site, "");
    assert_eq!(prepare(&site).await, Ok(Prepared::Nothing));
    assert!(!site.folder().await.join(ENV).exists());
}

/// "Go on" opens the folder anew, and what it was asked about before still counts.
#[tokio::test]
async fn after_a_missing_rule_the_newest_main_decides() {
    let Some(site) = site("copy_files = [\".env.test\"]").await else {
        return;
    };
    let why = async || prepare(&site).await.expect_err("a question").why;
    site.write(".gitignore", "*.log\n").await;
    let first = why().await;
    assert!(
        first.contains("Add them to .gitignore in the work folder"),
        "{first}"
    );

    site.world.write("repo/.gitignore", "*.log\n");
    let commit = ["commit", "--quiet", "-m", "Other rules", ".gitignore"];
    site.world.git_in("repo", &commit);
    let push = ["push", "--quiet", "origin", "main"];
    site.world.git_in("repo", &push);
    site.write(".gitignore", "*.log\n.env*\n").await;
    let second = why().await;
    assert!(
        second.contains("Add them to .gitignore on the main branch"),
        "{second}"
    );
    assert!(!site.folder().await.join(ENV).exists());

    site.main_moves(".gitignore", "*.log\n.env*\n");
    assert_eq!(prepare(&site).await, Ok(Prepared::Nothing));
    assert_eq!(site.read(ENV).await, "of the user\n");
}

#[tokio::test]
async fn a_failed_setup_runs_again() {
    let Some(site) = site("setup = \"echo no luck; exit 3\"").await else {
        return;
    };
    for _ in 0..2 {
        let Ok(Prepared::Failed { run, left }) = prepare(&site).await else {
            panic!("should fail");
        };
        assert_eq!(left, None);
        assert_eq!((run.end.code, &*run.end.output), (Some(3), "no luck\n"));
    }
    let stop = CancellationToken::new();
    stop.cancel();
    let stopped = FolderHands::prepare(&site.folders, &place(), &known(), stop).await;
    assert_eq!(stopped.expect("a folder").how, Ok(Cut::Stopped));
    assert_eq!(site.temps(), 0);
}

#[tokio::test]
async fn a_setup_that_changes_a_known_file_is_a_question() {
    let Some(site) = site("setup = \"echo more >> total.rs\"").await else {
        return;
    };
    let before = site.read("total.rs").await;
    let folder = site.folder().await.display().to_string();
    let why = format!(
        "The setup changed files that Git sees, so they would get into the pull request: \
         total.rs. Use a command that leaves them as they are, such as npm ci. Then undo these \
         changes in {folder} and try again"
    );
    for _ in 0..2 {
        let failure = prepare(&site).await.expect_err("a question");
        assert_eq!((&*failure.why, failure.again), (&*why, false));
    }
    assert_eq!(site.read("total.rs").await, format!("{before}more\n"));
    assert_eq!(site.temps(), 0);
}

/// The user has dropped a work, and hands the story over again.
#[tokio::test]
async fn an_earlier_folder_with_only_a_setup_makes_room() {
    let more = "setup = \"mkdir -p deps && touch deps/made\"\ncopy_files = [\".env.test\"]";
    let Some(site) = site(more).await else { return };
    worked(&site).await;

    site.folders.make(&place()).await.expect("a new one");

    assert!(!site.folder().await.join("deps").exists());
    assert!(!site.folder().await.join(ENV).exists());
    worked(&site).await;
    site.write(ENV, "of the agent\n").await;
    let failure = site.folders.make(&place()).await.expect_err("a question");
    assert!(
        failure.why.contains("files that Git ignores"),
        "{failure:?}"
    );
}

/// Which changes are gone, and where to write them again.
fn gone(folder: &std::path::Path) -> String {
    format!(
        "Since the setup ran, all changes in total.rs are gone. Write them again in {} if you need \
         them, and use a command that leaves such files as they are, such as npm ci.",
        folder.display()
    )
}

/// No later run finds them again, so it is said until somebody has heard it.
#[tokio::test]
async fn lost_changes_are_named_until_the_user_knows() {
    let more = "setup = \"git checkout --quiet HEAD -- total.rs; exit 1\"";
    let Some(site) = site(more).await else { return };
    let folder = site.folder().await;
    site.write("total.rs", "of the agent\n").await;
    for _ in 0..2 {
        let Readied { how, lost, .. } = ready(&site).await;
        let Ok(Cut::Done(Prepared::Failed { run, left })) = how else {
            panic!("should fail: {how:?}");
        };
        assert_eq!((run.end.code, left), (Some(1), None));
        assert_eq!(lost, Some(gone(&folder)));
    }
    // Also once it works, and without one.
    set(&site, "setup = \"true\"");
    let readied = ready(&site).await;
    assert!(
        matches!(readied.how, Ok(Cut::Done(Prepared::Now(_)))),
        "{readied:?}"
    );
    assert_eq!(readied.lost, Some(gone(&folder)));
    set(&site, "");
    assert_eq!(ready(&site).await.lost, Some(gone(&folder)));

    let told = LiveFolders::told_of_lost(&site.folders, &place()).await;
    told.expect("a note");
    assert_eq!(ready(&site).await.lost, None);
}

#[tokio::test]
async fn what_a_stopped_setup_undid_is_named() {
    // Git deletes the file before it writes it again, so `total.rs` itself can't tell
    // when that is done.
    let more = "setup = \"git checkout --quiet HEAD -- total.rs; echo > done.log; sleep 60\"";
    let Some(site) = site(more).await else { return };
    let (before, folder) = (site.read("total.rs").await, site.folder().await);
    site.write("total.rs", "of the agent\n").await;
    let stop = CancellationToken::new();
    let place = place();
    let stopping = async {
        wait_until(|| folder.join("done.log").exists()).await;
        stop.cancel();
    };
    let preparing = FolderHands::prepare(&site.folders, &place, &[], stop.clone());
    let (stopped, ()) = tokio::join!(preparing, stopping);
    let stopped = stopped.expect("a folder");
    assert_eq!(stopped.how, Ok(Cut::Stopped));
    assert_eq!(site.read("total.rs").await, before);
    assert_eq!(stopped.lost, Some(gone(&folder)));

    set(&site, "setup = \"true\"");
    assert_eq!(ready(&site).await.lost, Some(gone(&folder)));
}

/// What helps is different for each of them.
#[tokio::test]
async fn new_files_and_lost_changes_are_named_as_what_they_are() {
    let more = "setup = \"git checkout --quiet HEAD -- total.rs; echo 1 > made.txt\"";
    let Some(site) = site(more).await else { return };
    let (total, folder) = (site.read("total.rs").await, site.folder().await);
    site.write("total.rs", "of the agent\n").await;
    let readied = ready(&site).await;
    let why = format!(
        "The setup changed files that Git sees, so they would get into the pull request: \
         made.txt. Use a command that leaves them as they are, such as npm ci, or add new ones to \
         .gitignore: made.txt. Then undo these changes in {} and try again",
        folder.display()
    );
    assert_eq!(readied.how.expect_err("a question").why, why);
    assert_eq!(readied.lost, Some(gone(&folder)));
    assert_eq!(site.read("total.rs").await, total);

    fs::remove_file(folder.join("made.txt")).expect("delete");
    site.write("total.rs", "of the agent\n").await;
    set(&site, "setup = \"git checkout --quiet HEAD -- total.rs\"");
    let readied = ready(&site).await;
    let failure = readied.how.expect_err("a question");
    let why = "No agent has started there. Write them again first, or try again without them";
    assert_eq!((&*failure.why, failure.again), (why, false));
    assert_eq!(readied.lost, Some(gone(&folder)));
}

/// To make the folder can take minutes, and the user can change the settings meanwhile.
#[tokio::test]
async fn only_what_the_user_agreed_to_is_copied_and_runs() {
    let seen = "setup = \"echo seen >>which.log\"";
    let Some(site) = site(seen).await else { return };
    let yes = agreed(Some("echo seen >>which.log"), &[]);
    for other in [
        format!("{seen}\ncopy_files = [\".env.test\"]"),
        "setup = \"echo another >>which.log\"".into(),
        format!("{seen}\nsetup_minutes = 60"),
        String::new(),
    ] {
        set(&site, &other);
        let refused = as_agreed(&site, &yes).await;
        assert_eq!(refused, Err(NotReady::OtherSettings), "{other}");
    }
    let folder = site.folder().await;
    assert!(!folder.join(ENV).exists());
    assert!(!folder.join("which.log").exists());

    set(&site, seen);
    let readied = as_agreed(&site, &yes).await.expect("the same");
    assert!(matches!(readied.how, Ok(Cut::Done(Prepared::Now(_)))));
    assert_eq!(site.read("which.log").await, "seen\n");
}

#[tokio::test]
async fn no_setup_runs_with_a_file_that_may_hold_a_secret_by_now() {
    let more = "setup = \"cat plain.log >which.log\"\ncopy_files = [\"./plain.log\"]";
    let Some(site) = site(more).await else { return };
    // Put together, or scanners take this file for one with a key.
    let key = format!("-----BEGIN {}-----\n", "PRIVATE KEY");
    site.world.write("repo/plain.log", &key);
    let mut yes = agreed(Some("cat plain.log >which.log"), &["./plain.log"]);

    let refused = as_agreed(&site, &yes).await;

    assert_eq!(refused, Err(NotReady::MayBeSecret("plain.log".into())));
    let folder = site.folder().await;
    assert!(!folder.join("which.log").exists());
    assert!(!folder.join("plain.log").exists(), "nothing is copied");
    // Also if the same is there already.
    site.write("plain.log", &key).await;
    assert_eq!(as_agreed(&site, &yes).await, refused);
    yes.harmless = Harmless::Named(Vec::new());
    let readied = as_agreed(&site, &yes).await.expect("the user knows it");
    assert!(matches!(readied.how, Ok(Cut::Done(Prepared::Now(_)))));
}

/// A story can wait for days until its turn comes.
#[tokio::test]
async fn a_work_asks_before_it_copies_a_secret_that_the_user_has_not_heard_of() {
    let more = "setup = \"touch deps\"\ncopy_files = [\"./plain.log\", \".env.test\"]";
    let Some(site) = site(more).await else { return };
    // Put together, or scanners take this file for one with a key.
    let key = format!("-----BEGIN {}-----\n", "PRIVATE KEY");
    site.world.write("repo/plain.log", &key);
    let folder = site.folder().await;
    let with = async |known: &[String]| {
        let stop = CancellationToken::new();
        let readied = FolderHands::prepare(&site.folders, &place(), known, stop).await;
        readied.expect("a folder")
    };

    for (known, new) in [
        (vec![], vec!["plain.log", ENV]),
        (vec![ENV.into()], vec!["plain.log"]),
        (vec!["./plain.log".into()], vec![ENV]),
    ] {
        let readied = with(&known).await;

        let failure = readied.how.expect_err("a question");
        let why = format!(
            "This may hold secrets by now, so nothing was copied: {}. Go on if the agent may read \
             it, or take it out of \"copy_files\" in your settings first",
            new.join(", ")
        );
        assert_eq!((failure.why, failure.again), (why, false));
        assert_eq!(readied.new_secrets, new);
        for name in ["plain.log", ENV, "deps"] {
            assert!(!folder.join(name).exists(), "{name}");
        }
    }

    // As it names them itself.
    let readied = with(&["plain.log".into(), ENV.into()]).await;
    assert!(matches!(readied.how, Ok(Cut::Done(Prepared::Now(_)))));
    assert_eq!(readied.new_secrets, Vec::<String>::new());
    assert_eq!(site.read("plain.log").await, key);
}

/// The yes counts for each of them.
#[tokio::test]
async fn a_question_names_every_file_that_may_hold_a_secret() {
    let names: Vec<String> = (1..=5).map(|number| format!("k{number}.log")).collect();
    let listed: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
    let more = format!("copy_files = [{}]", listed.join(", "));
    let Some(site) = site(&more).await else {
        return;
    };
    // Put together, or scanners take these files for some with a key.
    let key = format!("-----BEGIN {}-----\n", "PRIVATE KEY");
    for name in &names {
        site.world.write(&format!("repo/{name}"), &key);
    }

    let stop = CancellationToken::new();
    let readied = FolderHands::prepare(&site.folders, &place(), &[], stop).await;

    let readied = readied.expect("a folder");
    assert_eq!(readied.new_secrets, names);
    let why = readied.how.expect_err("a question").why;
    assert!(
        why.contains("k1.log, k2.log, k3.log, k4.log, k5.log. Go on"),
        "{why}"
    );
}

/// Then a commit would have it, and nobody has written it.
#[tokio::test]
async fn what_a_setup_changed_before_a_takeover_is_asked_about_after_it() {
    let more = "setup = \"echo more >> total.rs; sleep 60\"";
    let Some(site) = site(more).await else { return };
    let base = site.folders.newest(&place()).await.expect("newest").commit;
    let before = site.read("total.rs").await;
    let stop = CancellationToken::new();
    let place = place();
    let stopping = async {
        while site.read("total.rs").await == before {
            sleep(Duration::from_millis(20)).await;
        }
        stop.cancel();
    };
    let preparing = FolderHands::prepare(&site.folders, &place, &[], stop.clone());
    let (stopped, ()) = tokio::join!(preparing, stopping);
    assert_eq!(stopped.expect("a folder").how, Ok(Cut::Stopped));
    site.write("own.rs", "of the user\n").await;
    let back = site.folders.given_back(&place, &base).await;
    back.expect("nothing is open there");
    set(&site, "setup = \"true\"");

    let failure = prepare(&site).await.expect_err("a question");

    assert!(
        failure.why.contains("pull request: total.rs."),
        "{failure:?}"
    );
    site.write("total.rs", &before).await;
    worked(&site).await;
    assert_eq!(site.read("own.rs").await, "of the user\n");
}

/// Then nobody is shown a form, so only the copy tells what the user knew.
#[tokio::test]
async fn an_agent_that_goes_on_gets_no_new_secret() {
    let key = format!("-----BEGIN {}-----\n", "PRIVATE KEY");
    let refused = Err(NotReady::MayBeSecret("plain.log".into()));
    for setup in [None, Some("true")] {
        let line = setup.map_or(String::new(), |setup| format!("setup = \"{setup}\"\n"));
        let more = format!("{line}copy_files = [\"plain.log\", \".env.test\"]");
        let Some(site) = site(&more).await else {
            return;
        };
        site.world.write("repo/plain.log", "of the user\n");
        let files = ["plain.log", ENV];
        let first = agreed(setup, &files);
        let first = AgreedSetup {
            harmless: Harmless::Named(vec!["plain.log".into()]),
            ..first
        };
        let readied = as_agreed(&site, &first).await.expect("as on the form");
        assert!(readied.how.is_ok(), "{readied:?}");
        let goes_on = AgreedSetup {
            harmless: Harmless::AsCopied,
            ..first.clone()
        };

        // The form has said that these may be secrets, whatever is in them.
        site.world.write(&format!("repo/{ENV}"), &key);
        fs::remove_file(site.folder().await.join(ENV)).expect("delete");
        site.world.write("repo/plain.log", "changed\n");
        let readied = as_agreed(&site, &goes_on).await.expect("nothing new");
        assert!(readied.how.is_ok(), "{readied:?}");
        assert_eq!(site.read(ENV).await, key);
        assert_eq!(site.read("plain.log").await, "changed\n");

        site.world.write("repo/plain.log", &key);
        site.world.write(&format!("repo/{ENV}"), "not copied\n");
        // Also after a new agent was refused.
        for agreed in [&goes_on, &first, &goes_on] {
            assert_eq!(as_agreed(&site, agreed).await, refused);
            assert_eq!(site.read("plain.log").await, "changed\n");
            assert_eq!(site.read(ENV).await, key, "all or nothing");
        }
        // Without the copy, nobody can tell what the user knew.
        let copy = site.folder().await.join("plain.log");
        fs::remove_file(&copy).expect("delete");
        assert_eq!(as_agreed(&site, &goes_on).await, refused);
        assert!(!copy.exists());

        // Once the user knows it, it goes on, also if the agent has deleted it.
        let knows = AgreedSetup {
            harmless: Harmless::Named(Vec::new()),
            ..first
        };
        as_agreed(&site, &knows).await.expect("as on the form");
        assert_eq!(site.read("plain.log").await, key);
        for (is_deleted, text) in [
            (false, key.clone()),
            (true, key.clone()),
            (false, format!("{key}more\n")),
        ] {
            if is_deleted {
                fs::remove_file(&copy).expect("delete");
            }
            site.world.write("repo/plain.log", &text);
            as_agreed(&site, &goes_on).await.expect("known");
            assert_eq!(site.read("plain.log").await, text);
        }
    }
}

/// It stays there, so the agent sees nothing of the user in it.
#[tokio::test]
async fn a_secret_that_the_agent_wrote_itself_stops_no_setup() {
    let more = "setup = \"true\"\ncopy_files = [\"plain.log\"]";
    let Some(site) = site(more).await else { return };
    site.world.write("repo/plain.log", "of the user\n");
    let key = format!("-----BEGIN {}-----\n", "PRIVATE KEY");
    site.write("plain.log", &key).await;

    let readied = as_agreed(&site, &agreed(Some("true"), &["plain.log"])).await;

    let readied = readied.expect("the user agreed to all of it");
    assert!(matches!(readied.how, Ok(Cut::Done(Prepared::Now(_)))));
    assert!(readied.notes[0].contains("Not copied"), "{readied:?}");
    site.world
        .write("repo/plain.log", &format!("{key}of the user\n"));
    let readied = as_agreed(&site, &agreed(Some("true"), &["plain.log"])).await;
    readied.expect("still nothing of the user");
    assert_eq!(site.read("plain.log").await, key);
}

/// Nobody is shown anything when an agent goes on.
#[tokio::test]
async fn it_is_known_what_a_folder_has_had() {
    let Some(site) = site("").await else { return };
    let had = async |setup: Option<&str>, files: &[&str]| {
        let prepare = agreed(setup, files).prepare;
        let had = LiveFolders::had(&site.folders, &place(), &prepare).await;
        had.expect("a look")
    };
    assert_eq!(had(None, &[]).await, Had::All);
    assert_eq!(had(Some("true"), &[]).await, Had::NotAll);
    assert_eq!(had(None, &[ENV]).await, Had::NotAll);

    set(&site, "setup = \"true\"\ncopy_files = [\".env.test\"]");
    prepare(&site).await.expect("fine");
    for command in [None, Some("true")] {
        assert_eq!(had(command, &[ENV]).await, Had::All);
    }
    assert_eq!(had(Some("false"), &[ENV]).await, Had::NotAll);
    assert_eq!(had(Some("true"), &[ENV, "more.log"]).await, Had::NotAll);
    // Without one of the files, the setup may do something else.
    assert_eq!(had(Some("true"), &[]).await, Had::RunsAgain);

    site.world.write(&format!("repo/{ENV}"), "changed\n");
    assert_eq!(had(Some("true"), &[ENV]).await, Had::RunsAgain);
    assert_eq!(site.read(ENV).await, "of the user\n", "it only looks");

    let bad = "grep changed .env.test";
    set(
        &site,
        &format!("setup = \"{bad}\"\ncopy_files = [\".env.test\"]"),
    );
    prepare(&site).await.expect("fine");
    assert_eq!(had(Some(bad), &[ENV]).await, Had::All);
    site.world.write(&format!("repo/{ENV}"), "bad\n");
    let failed = prepare(&site).await;
    assert!(matches!(failed, Ok(Prepared::Failed { .. })), "{failed:?}");
    assert_eq!(
        had(Some(bad), &[ENV]).await,
        Had::RunsAgain,
        "it has failed"
    );
    assert_eq!(had(Some("true"), &[ENV]).await, Had::NotAll);

    // Something else in its place stays, so nobody gets to see the one of the user.
    site.world.write("repo/more.log", "of the user\n");
    site.write("more.log", "of the agent\n").await;
    assert_eq!(had(None, &["more.log"]).await, Had::All);
}

#[tokio::test]
async fn the_user_hears_which_files_are_others_than_they_think() {
    let more = "setup = \"cat .env.test\"\ncopy_files = [\".env.test\"]";
    let Some(site) = site(more).await else { return };
    site.write(ENV, "of the agent\n").await;
    let readied = ready(&site).await;
    let Ok(Cut::Done(Prepared::Now(run))) = readied.how else {
        panic!("{readied:?}");
    };
    assert_eq!(run.end.output, "of the agent\n");
    let [note] = &readied.notes[..] else {
        panic!("{:?}", readied.notes);
    };
    assert!(
        note.contains("Not copied") && note.contains(ENV) && note.contains("Move that one away"),
        "{note}"
    );

    fs::remove_file(site.folder().await.join(ENV)).expect("delete");
    assert_eq!(ready(&site).await.notes, [""; 0]);
    // The user takes it out of the settings, but the agent has changed its copy.
    site.write(ENV, "of the user and the agent\n").await;
    set(&site, "setup = \"exit 1\"");
    let readied = ready(&site).await;
    assert!(matches!(
        readied.how,
        Ok(Cut::Done(Prepared::Failed { .. }))
    ));
    let [note] = &readied.notes[..] else {
        panic!("{:?}", readied.notes);
    };
    assert!(
        note.contains("still in the work folder: .env.test")
            && note.contains("The agent can read it"),
        "{note}"
    );
}

/// Both matter to the user: what the command wrote, and that nobody knows what it changed.
#[tokio::test]
async fn a_failed_setup_whose_changes_nobody_can_look_for_says_both() {
    let more = "setup = \"touch begun.log; while [ ! -e go.log ]; do sleep 0.05; done; echo no \
                luck; exit 3\"";
    let Some(site) = site(more).await else { return };
    let folder = site.folder().await;
    let breaking = async {
        wait_until(|| folder.join("begun.log").exists()).await;
        let git = PathBuf::from(
            site.world
                .git_in(&folder, &["rev-parse", "--absolute-git-dir"]),
        );
        fs::write(git.join("cruisectl-setup.json"), "{").expect("write");
        site.write("go.log", "").await;
    };
    let (readied, ()) = tokio::join!(ready(&site), breaking);
    let Ok(Cut::Done(Prepared::Failed { run, left })) = readied.how else {
        panic!("{readied:?}");
    };
    assert_eq!((run.end.code, &*run.end.output), (Some(3), "no luck\n"));
    let left = left.expect("nobody knows it");
    assert!(left.contains("cruisectl-setup.json"), "{left}");
}

#[test]
fn a_setup_has_its_own_time_limit() {
    let home = TempDir::new().expect("temp dir");
    fs::create_dir_all(home.path().join("pay/.git")).expect("create");
    let of = |more: &str| {
        let text = format!("[loop]\nminutes = 7\n[[repos]]\npath = \"~/pay\"\n{more}");
        let config = Config::parse(&text, Some(home.path())).expect("valid");
        let command = setup_of(&config.repos[0]);
        command.map(|command| (command.text.to_string(), command.limit))
    };
    let limit = Duration::from_secs(180);
    let command = of("setup = \"npm ci\"\nsetup_minutes = 3\n");
    assert_eq!(command, Some(("npm ci".into(), limit)));
    assert_eq!(of(""), None);
}

/// It runs code of the agent too, such as the scripts of its packages.
#[tokio::test]
async fn a_setup_and_the_tests_get_the_port_but_no_login() {
    let show = "env | grep -ciE 'token|api_key|oauth' || env | grep -E '^CRUISECTL_(PORT|STORY)=' | sort; git log \
                --oneline | wc -l";
    let more = format!("setup = \"{show}\"\ntest = \"{show}\"");
    let Some(site) = site(&more).await else {
        return;
    };
    let output = worked(&site).await;
    let lines: Vec<&str> = output.lines().collect();
    let [logins, port, story, commits] = lines[..] else {
        panic!("{output}");
    };
    assert_eq!(logins, "0");
    assert!(port.starts_with("CRUISECTL_PORT=2"), "{output}");
    assert!(story.starts_with("CRUISECTL_STORY="), "{output}");
    assert_ne!(commits.trim(), "0");
    assert_eq!(run_of(&site).await.end.output, output);
    let agent = site.folders.agent_place(&place()).await.expect("a place");
    let agents: Vec<String> = agent
        .variables
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    assert!(agents.contains(&port.to_string()) && agents.contains(&story.to_string()));
}

/// In the sandbox, that port leads to a program of this computer.
#[tokio::test]
async fn the_port_of_a_story_is_never_the_local_one() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    let port = async || {
        let agent = site.folders.agent_place(&place()).await.expect("a place");
        let mut all = agent.variables.into_iter();
        let port = all.find(|(name, _)| name == "CRUISECTL_PORT");
        port.expect("a port").1
    };
    let before = port().await;
    set(&site, &format!("local_port = {before}"));
    assert_ne!(port().await, before);
}

#[tokio::test]
async fn a_commit_of_the_setup_stays_nowhere() {
    let Some(site) = site("setup = \"git commit --quiet --allow-empty -m setup\"").await else {
        return;
    };
    let before = site.folders.newest(&place()).await;
    worked(&site).await;
    assert_eq!(site.folders.newest(&place()).await, before);
}

/// Nothing that the agent has left in its folder can help them.
#[tokio::test]
async fn the_setup_runs_before_the_tests_with_the_files_of_the_user() {
    let more = "setup = \"mkdir deps && cp .env.test deps/made\"\ntest = \"cat deps/made\"\n\
                copy_files = [\".env.test\"]";
    let Some(site) = site(more).await else { return };
    worked(&site).await;
    site.write(ENV, "of the agent\n").await;
    site.write("deps/made", "of the agent\n").await;
    let run = run_of(&site).await;
    assert_eq!(
        (&*run.command, &*run.end.output),
        ("cat deps/made", "of the user\n")
    );
    assert!(!run.is_setup);
    assert_eq!(site.read(ENV).await, "of the agent\n");
}

#[tokio::test]
async fn a_failed_setup_in_the_copy_is_a_failed_test() {
    let more = "setup = \"echo no network; exit 1\"\ntest = \"echo ran\"";
    let Some(site) = site(more).await else { return };
    let tested = tested(&site).await;
    assert!(!tested.is_fine());
    assert_eq!(site.folders.tree(&place()).await, Ok(tested.tree));
    let run = tested.run.expect("a run");
    assert_eq!(run.command, "echo no network; exit 1");
    assert!(run.is_setup);
    assert_eq!(run.end.output, "no network\n");
    let stop = CancellationToken::new();
    stop.cancel();
    assert_eq!(site.folders.test(&place(), stop).await, Ok(Cut::Stopped));
}

/// Else they would pass here and fail for everybody else.
#[tokio::test]
async fn the_tests_get_no_file_that_git_sees() {
    let more = "test = \"cat notes.txt\"\ncopy_files = [\"notes.txt\"]";
    let Some(site) = site(more).await else { return };
    site.world.write("repo/notes.txt", "of the user\n");
    let stop = CancellationToken::new();
    let test = site.folders.test(&place(), stop).await;
    let failure = test.expect_err("a question");
    assert!(failure.why.contains("notes.txt"), "{failure:?}");
    assert!(!failure.again);
    assert_eq!(site.temps(), 0);
}

#[tokio::test]
async fn a_script_that_only_the_setup_runs_is_a_check() {
    let site = Site::with("setup = \"sh install.sh\"\ntest = \"true\"").await;
    site.main_moves("install.sh", "set -e\nmake check\n");
    let base = site.make().await;
    site.write("install.sh", "true\n").await;
    site.commit(&base).await;
    let changes = site.inspect().await.expect("a look");
    assert_eq!(changes.len(), 1, "{changes:?}");
    set(&site, "test = \"true\"");
    assert_eq!(site.inspect().await, Ok(vec![]));
}

/// Nothing lies in the work folder, but the agent has read what the tests printed.
#[tokio::test]
async fn what_the_tests_had_never_gets_into_a_commit_or_a_push() {
    // Nothing about this name looks like a login, so nothing else would leave it out.
    const FILE: &str = "values.log";
    let more = "test = \"cat values.log\"\ncopy_files = [\"values.log\"]";
    let Some(site) = site(more).await else { return };
    let text = "VALUE=made up 4711 4711\n";
    site.world.write(&format!("repo/{FILE}"), text);
    let base = site.folders.newest(&place()).await.expect("newest").commit;
    let printed = run_of(&site).await.end.output;
    assert_eq!(printed, text);
    let commit = async || {
        let tree = site.folders.tree(&place()).await.expect("a tree");
        let committed = site
            .folders
            .commit(&place(), &base, &tree, "Round", &[])
            .await;
        let failure = committed.expect_err("a copy");
        assert!(!failure.again && failure.why.contains(FILE), "{failure:?}");
    };

    site.write("settings.txt", &printed).await;
    commit().await;
    // Also at its own path, with other text.
    fs::remove_file(site.folder().await.join("settings.txt")).expect("delete");
    site.write(FILE, "VALUE=another one, 4712\n").await;
    site.write(".gitignore", ".env*\n/deps\n").await;
    commit().await;

    // Whoever makes the commit.
    let folder = site.folder().await;
    fs::remove_file(folder.join(FILE)).expect("delete");
    site.write("settings.txt", &printed).await;
    let git = |words: &[&str]| site.world.git_in(&folder, words);
    git(&["add", "settings.txt"]);
    git(&["commit", "--quiet", "-m", "by hand"]);
    let head = Sha(git(&["rev-parse", "HEAD"]));
    let failure = site.folders.push(&place(), &head).await;
    let failure = failure.expect_err("a copy");
    assert!(failure.why.contains(FILE), "{failure:?}");

    // After an agent in a terminal, the user pushes.
    let (folders, folder) = site.folders.open(&place()).await.expect("open");
    let told = async |commit: &Sha| {
        let commit = commit_of(commit).expect("a commit");
        given_in(&folders, &folder, &commit, Next::Push).await
    };
    let text = told(&head).await.expect("a warning");
    assert!(
        text.contains("Don't push them yet") && text.contains("(settings.txt)"),
        "{text}"
    );
    assert_eq!(told(&base).await, None);
    let nowhere = Sha("1".repeat(40));
    let text = told(&nowhere).await.expect("nobody could look");
    assert!(
        text.contains("look yourself before you push them"),
        "{text}"
    );
    let commit = commit_of(&head).expect("a commit");
    let text = given_in(&folders, &folder, &commit, Next::Merge).await;
    let text = text.expect("a warning");
    assert!(text.starts_with("Don't merge them yet"), "{text}");
}

/// Then nobody would run a command that could tell.
#[tokio::test]
async fn what_a_setup_left_is_a_question_without_a_setup_too() {
    let Some(site) = site("setup = \"echo more >> total.rs\"").await else {
        return;
    };
    let before = site.read("total.rs").await;
    prepare(&site).await.expect_err("a question");
    set(&site, "");
    let failure = prepare(&site).await.expect_err("still one");
    assert!(failure.why.contains("total.rs"), "{failure:?}");
    site.write("total.rs", &before).await;
    assert_eq!(prepare(&site).await, Ok(Prepared::Nothing));
}

#[tokio::test]
async fn without_a_sandbox_no_file_is_copied() {
    let site = Site::with("copy_files = [\".env.test\"]").await;
    site.main_moves(".gitignore", "*.log\n.env*\n/deps\n");
    site.world.write(&format!("repo/{ENV}"), "of the user\n");
    site.make().await;
    // The engine looks for one again each time, so it would find that of this computer.
    let git = site.world.git.clone().without_sandbox();
    let store = site.folders.open(&place()).await.expect("open").0;
    let folders = WorkFolders::new(store.store().clone().with_git(git));
    let folder = folders.find(BRANCH).await.expect("a look").expect("one");
    let prepare = async || {
        let settings = site.folders.linked.settings_of(&place()).await;
        let (_, repo) = settings.expect("settings");
        give((&folders, &folder), &repo, &Harmless::AsCopied).await
    };
    let failure = prepare().await.expect_err("no sandbox");
    assert_eq!(failure, GitError::NoSandbox);
    assert!(!site.folder().await.join(ENV).exists());
    // Who needs neither has nothing to do with it.
    set(&site, "");
    assert_eq!(prepare().await, Ok(crate::git::Given::default()));
}

/// The sandbox names the way to them in the variables for a proxy.
#[tokio::test]
async fn the_setup_and_the_tests_reach_the_servers_of_the_settings() {
    let show = "env | grep -ci ^https_proxy= || true";
    let more = format!("setup = \"{show}\"\ntest = \"{show}\"");
    let Some(site) = site(&more).await else {
        return;
    };
    assert_eq!(worked(&site).await, "0\n");
    assert_eq!(run_of(&site).await.end.output, "0\n");
    // Another command, or the setup wouldn't run again.
    let servers = more.replace("setup = \"", "setup = \"true; ");
    set(
        &site,
        &format!("{servers}\npackage_servers = [\"pypi.org\"]"),
    );
    assert_ne!(worked(&site).await, "0\n");
    assert_ne!(run_of(&site).await.end.output, "0\n");
}

/// The branch can get one between the look at the names and the copy.
#[tokio::test]
async fn a_file_of_the_branch_in_the_copy_is_a_question() {
    let Some(site) = site("copy_files = [\".env.test\"]").await else {
        return;
    };
    let (folders, folder) = site.folders.open(&place()).await.expect("open");
    let (_, repo) = site.folders.linked.settings_of(&place()).await.expect("ok");
    let [copy, git, temp] = ["copy", "copy-git", "copy-temp"].map(|name| site.world.path(name));
    for folder in [&copy, &git, &temp] {
        fs::create_dir(folder).expect("folder");
    }
    let copied = folders.copy(&folder, &copy, &git).await.expect("a copy");
    fs::write(copy.join(ENV), "of the branch\n").expect("write");
    let place = place_for(&repo, vec![], vec![], &copied.git, &temp);
    let stop = CancellationToken::new();
    let both = (&folders, &folder);
    let prepared = site.folders.prepare_copy(both, &repo, &place, stop).await;
    let failure = prepared.err().expect("a question");
    assert!(
        failure.why.contains("the branch has one of its own"),
        "{failure:?}"
    );
    let text = fs::read_to_string(copy.join(ENV)).expect("read");
    assert_eq!(text, "of the branch\n");
}

/// Such as one of which something still runs.
#[tokio::test]
async fn a_setup_that_nobody_could_follow_counts_as_cut_off() {
    let Some(site) = site("setup = \"true\"").await else {
        return;
    };
    let (folders, folder) = site.folders.open(&place()).await.expect("open");
    let (_, repo) = site.folders.linked.settings_of(&place()).await.expect("ok");
    let git = site.world.path("setup-git");
    fs::create_dir(&git).expect("folder");
    let command = setup_of(&repo).expect("a command");
    let begun = folders.begin_setup(&folder, command.text, &git).await;
    let Ok(crate::git::Setup::Ready(git)) = begun else {
        panic!("should begin: {begun:?}");
    };
    let nowhere = site.world.path("gone/temp");
    let place = place_for(&repo, vec![], vec![], &git, &nowhere);
    let both = (&folders, &folder);
    let stop = CancellationToken::new();
    let ran = site.folders.run_begun(both, command, &place, stop).await;
    assert!(ran.expect_err("it can't start").again);

    // Nobody has looked yet what it has left.
    let folder = folder.path().to_owned();
    stays_although_main_moves_on(&site, &folder).await;

    site.write("total.rs", "of what still runs\n").await;
    let failure = prepare(&site).await.expect_err("a question");
    assert!(failure.why.contains("total.rs"), "{failure:?}");
}

async fn stays_although_main_moves_on(site: &Site, folder: &Path) {
    let had = site.world.commit_of(folder, "HEAD");
    let main = site.main_moves("other.rs", "other\n");
    let start = LiveStart::New { fresh: None };
    let opened = LiveFolders::open(&site.folders, &place(), &start).await;
    let opened = opened.expect("opens");
    assert_ne!(opened.commit, main);
    assert_eq!(site.world.commit_of(folder, "HEAD"), had);
}

const UNDOES: &str = "setup = \"git checkout --quiet HEAD -- total.rs; exit 1\"";

/// The answer never got to them, for example because the engine ended.
#[tokio::test]
async fn a_folder_with_lost_changes_that_the_user_has_not_heard_of_does_not_begin_again() {
    let Some(site) = site(UNDOES).await else {
        return;
    };
    site.write("total.rs", "of the user\n").await;
    let lost = ready(&site).await.lost;
    assert!(lost.is_some());

    stays_although_main_moves_on(&site, &site.folder().await).await;

    assert_eq!(ready(&site).await.lost, lost);
}

/// The user has dropped a work before they could read it, and hands the story over again.
#[tokio::test]
async fn a_work_that_begins_again_still_tells_of_lost_changes() {
    let Some(site) = site(UNDOES).await else {
        return;
    };
    let folder = site.folder().await;
    site.write("total.rs", "of the user\n").await;
    assert!(ready(&site).await.lost.is_some());
    let main = site.main_moves("other.rs", "other\n");

    let start = site.folders.make(&place()).await.expect("a new one");

    assert_eq!(start.base, main);
    set(&site, "");
    let readied = ready(&site).await;
    assert_eq!(readied.how, Ok(Cut::Done(Prepared::Nothing)));
    assert_eq!(readied.lost, Some(gone(&folder)));

    let told = LiveFolders::told_of_lost(&site.folders, &place()).await;
    told.expect("a note");
    site.folders.make(&place()).await.expect("a new one");
    assert_eq!(ready(&site).await.lost, None);
}

/// The disk was full, or the engine ended.
#[tokio::test]
async fn lost_changes_are_told_although_the_new_folder_could_not_be_made_at_first() {
    let Some(site) = site(UNDOES).await else {
        return;
    };
    site.write("total.rs", "of the user\n").await;
    let lost = ready(&site).await.lost;
    assert!(lost.is_some());
    let (folders, folder) = site.folders.open(&place()).await.expect("open");
    let removed = folders.remove(&folder, &Agreed::default(), None).await;
    let trashed = removed.expect("in the trash");

    site.folders.make(&place()).await.expect("a new one");

    assert_eq!(ready(&site).await.lost, lost);
    // Whoever changes something there keeps it from being deleted.
    let later = trashed.stays_until();
    assert_eq!(folders.clean_up(later).await, Ok(1));
}

/// Such as with the engine, so nobody has looked yet what it has undone.
#[tokio::test]
async fn a_work_that_begins_again_tells_what_a_setup_undid_that_was_cut_off() {
    let Some(site) = site("setup = \"true\"").await else {
        return;
    };
    let before = site.read("total.rs").await;
    site.write("total.rs", "of the user\n").await;
    let (folders, folder) = site.folders.open(&place()).await.expect("open");
    let git = site.world.path("setup-git");
    fs::create_dir(&git).expect("folder");
    let begun = folders.begin_setup(&folder, "true", &git).await;
    assert!(
        matches!(begun, Ok(crate::git::Setup::Ready(_))),
        "{begun:?}"
    );
    site.write("total.rs", &before).await;

    site.folders.make(&place()).await.expect("a new one");

    assert_eq!(ready(&site).await.lost, Some(gone(folder.path())));
}
