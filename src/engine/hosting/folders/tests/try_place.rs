//! The copy in which an agent tries the app, with an app that really starts.

use super::super::try_place::{Begun, address_in_settings, asks_about, broken_app, changed_since};
use super::*;
use crate::agent::{AgentPlace, AppLog};
use crate::engine::works::{
    AppFault, AppPlace, BrokenApp, ChangedFiles, FileStamps, ReadyApp, TrialRequest,
};
use crate::git::GivenFile;
use crate::secrets::{Hidden, Secret};

const HOUR: Duration = Duration::from_secs(60 * 60);
const ENV: &str = ".env.test";
/// It looks like a secret, and the app needs it.
const WORD: &str = "Horse-battery-7";

/// The settings of an app. `start` is a script in the repo, and `more` stands below.
fn starting(more: &str) -> String {
    format!("start = \"sh app.sh\"\ncopy_files = [\"{ENV}\"]\n{more}")
}

/// A work with a commit that has this script.
async fn site(script: &str, settings: &str) -> Option<(Site, Sha)> {
    let site = Site::with(settings).await;
    if !has_sandbox(&site.world.git) {
        return None;
    }
    site.main_moves(".gitignore", "*.log\n.env*\n");
    site.world
        .write(&format!("repo/{ENV}"), &format!("APP_WORD={WORD}\n"));
    let base = site.make().await;
    site.write("app.sh", script).await;
    let commit = site.commit(&base).await;
    Some((site, commit))
}

fn request(commit: &Sha, known: &[&str]) -> TrialRequest {
    TrialRequest {
        commit: commit.clone(),
        by: "Codex".into(),
        known_secrets: known.iter().map(ToString::to_string).collect(),
        most: HOUR,
    }
}

async fn start(site: &Site, commit: &Sha, known: &[&str]) -> Result<Cut<AppPlace>, Failure> {
    let stop = CancellationToken::new();
    let folders: &dyn FolderHands = &site.folders;
    folders
        .app_place(&place(), &request(commit, known), stop)
        .await
}

async fn ready(site: &Site, commit: &Sha) -> Box<ReadyApp> {
    match start(site, commit, &[ENV]).await {
        Ok(Cut::Done(AppPlace::Ready(app))) => app,
        other => panic!("{}", told(other)),
    }
}

async fn broken(site: &Site, commit: &Sha) -> BrokenApp {
    match start(site, commit, &[ENV]).await {
        Ok(Cut::Done(AppPlace::DoesNotStart(app))) => app,
        other => panic!("{}", told(other)),
    }
}

fn told(end: Result<Cut<AppPlace>, Failure>) -> String {
    match end {
        Ok(Cut::Stopped) => "stopped".into(),
        Ok(Cut::Done(AppPlace::NoCommand)) => "no command".into(),
        Ok(Cut::Done(AppPlace::AsksFirst { why, .. })) => format!("asks: {why}"),
        Ok(Cut::Done(AppPlace::NotSetUp(run))) => format!("not set up: {}", run.end.output),
        Ok(Cut::Done(AppPlace::DoesNotStart(app))) => format!("{:?}: {}", app.fault, app.output),
        Ok(Cut::Done(AppPlace::Ready(_))) => "ready".into(),
        Err(failure) => format!("{failure:?}"),
    }
}

#[tokio::test]
async fn an_app_starts_in_a_copy_of_the_commit_with_what_the_tests_get() {
    let script = "test -f made.log && test -f .env.test && test ! -f later.rs";
    let settings = starting("setup = \"echo made > made.log\"\ntools = [\"~/bin\"]");
    let Some((site, commit)) = site(script, &settings).await else {
        return;
    };
    fs::create_dir_all(site.world.path("home/bin")).expect("folder");
    site.write("later.rs", "in no commit\n").await;

    let app = ready(&site, &commit).await;

    assert_eq!(app.app.start, "sh app.sh");
    assert!(app.left < app.app.limit);
    assert!(app.place.is_copy);
    assert_ne!(app.place.folder, site.folder().await);
    assert_eq!(app.place.tools, [site.world.path("home/bin")]);
    let names: Vec<&str> = app
        .place
        .variables
        .iter()
        .map(|(name, _)| &**name)
        .collect();
    assert!(names.contains(&"CRUISECTL_PORT"), "{names:?}");
    assert_eq!(app.given.redact(&format!("it is {WORD}.")), "it is ***.");
    site.folders.leave_place(&app.place).await;
    assert_eq!(site.temps(), 0, "nothing is left");
}

#[tokio::test]
async fn without_a_command_nothing_is_copied() {
    let Some((site, commit)) = site("", "").await else {
        return;
    };
    assert_eq!(told(start(&site, &commit, &[]).await), "no command");
    assert_eq!(site.temps(), 0);
}

#[tokio::test]
async fn an_app_that_does_not_start_shows_why_but_nothing_of_the_users_files() {
    let script = "echo no database; cat .env.test; exit 7";
    let Some((site, commit)) = site(script, &starting("")).await else {
        return;
    };

    let app = broken(&site, &commit).await;

    assert_eq!(app.fault, AppFault::Ended(Some(7)));
    assert_eq!(app.command, "sh app.sh");
    assert!(app.output.contains("no database"), "{}", app.output);
    assert!(app.output.contains("APP_WORD=***"), "{}", app.output);
    assert_eq!(site.temps(), 0, "nothing is left");
}

#[tokio::test]
async fn an_app_whose_setup_fails_does_not_start() {
    let settings = starting("setup = \"cat .env.test; exit 3\"");
    let Some((site, commit)) = site("touch started.log", &settings).await else {
        return;
    };
    let Ok(Cut::Done(AppPlace::NotSetUp(run))) = start(&site, &commit, &[ENV]).await else {
        panic!("the setup should fail");
    };
    assert!(run.is_setup);
    assert_eq!(
        (run.end.code, &*run.end.output),
        (Some(3), "APP_WORD=***\n")
    );
    assert_eq!(site.temps(), 0);
}

/// The agent that tries it can be of another service than the one that builds.
#[tokio::test]
async fn a_secret_that_the_user_has_not_heard_of_is_asked_about_first() {
    let settings = starting("setup = \"touch ran.log\"");
    let Some((site, commit)) = site("true", &settings).await else {
        return;
    };
    let Ok(Cut::Done(AppPlace::AsksFirst { why, new_secrets })) =
        start(&site, &commit, &["other"]).await
    else {
        panic!("it should ask");
    };
    assert_eq!(new_secrets, [ENV]);
    assert!(why.contains(ENV) && !why.contains(WORD), "{why}");
    // It isn't the agent that the user has read about in the form.
    assert!(why.starts_with("Codex would"), "{why}");
    assert_eq!(site.temps(), 0);
}

#[tokio::test]
async fn a_stop_ends_the_start_of_an_app() {
    let Some((site, commit)) = site("sleep 600", &starting("")).await else {
        return;
    };
    let stop = CancellationToken::new();
    let place = place();
    let request = request(&commit, &[ENV]);
    let folders: &dyn FolderHands = &site.folders;
    let starting = folders.app_place(&place, &request, stop.clone());
    let stopping = async {
        sleep(Duration::from_millis(500)).await;
        stop.cancel();
    };
    let (ended, ()) = tokio::join!(starting, stopping);
    assert_eq!(told(ended), "stopped");
    assert_eq!(site.temps(), 0);
}

/// Of the setup, the start and the agent together.
#[tokio::test]
async fn an_agent_only_begins_if_there_is_time_left() {
    const MINE: &str = "\"try_minutes\"";
    let cases = [
        ("true", 40, HOUR, MINE),
        ("sleep 600", 2, HOUR, MINE),
        ("true", 3600, Duration::from_secs(40), "[loop]"),
    ];
    for (setup, limit, most, setting) in cases {
        let settings = starting(&format!("setup = \"{setup}\""));
        let Some((site, commit)) = site("true", &settings).await else {
            return;
        };
        let (folders, folder) = site.folders.open(&place()).await.expect("open");
        let (_, repo) = site.folders.linked.settings_of(&place()).await.expect("ok");
        let mut app = repo.app.clone().expect("an app");
        app.limit = Duration::from_secs(limit);
        let copy = site.folders.review_place(&place(), &commit).await;
        let copy: AgentPlace = copy.expect("a copy");
        let begun = Begun {
            folders: &folders,
            folder: &folder,
            repo: &repo,
            app: &app,
            since: Instant::now(),
            most,
        };
        let stop = CancellationToken::new();
        let request = request(&commit, &[ENV]);

        let ended = site.folders.start_in(copy, &begun, &request, stop).await;

        let Err(failure) = ended else {
            panic!("{}", told(ended));
        };
        assert!(failure.why.contains(setting), "{failure:?}");
        assert!(!failure.again);
    }
}

/// It may only wait for what the setup has left, and that says nothing about the app.
#[tokio::test]
async fn an_app_that_had_too_little_time_is_no_finding() {
    let settings = starting("ready = \"http://localhost:4173/\"");
    let Some((site, commit)) = site("sleep 600", &settings).await else {
        return;
    };
    let (folders, folder) = site.folders.open(&place()).await.expect("open");
    let (_, repo) = site.folders.linked.settings_of(&place()).await.expect("ok");
    let mut app = repo.app.clone().expect("an app");
    app.limit = Duration::from_secs(400);
    let copy = site.folders.review_place(&place(), &commit).await;
    let nearly_over = Duration::from_secs(396);
    let begun = Begun {
        folders: &folders,
        folder: &folder,
        repo: &repo,
        app: &app,
        since: Instant::now()
            .checked_sub(nearly_over)
            .expect("a computer that runs for longer"),
        most: HOUR,
    };
    let request = request(&commit, &[ENV]);
    let start = site.folders.start_in(
        copy.expect("a copy"),
        &begun,
        &request,
        CancellationToken::new(),
    );
    let ended = tokio::time::timeout(Duration::from_secs(30), start).await;
    let Err(failure) = ended.expect("the end of the time") else {
        panic!("this isn't about the app");
    };
    assert!(failure.why.contains("\"try_minutes\""), "{failure:?}");
}

#[tokio::test]
async fn without_a_sandbox_the_app_gets_no_file_and_does_not_start() {
    let Some((site, commit)) = site("touch started.log", &starting("")).await else {
        return;
    };
    // The engine looks for one again each time, so it would find that of this computer.
    let git = site.world.git.clone().without_sandbox();
    let store = site.folders.open(&place()).await.expect("open").0;
    let folders = WorkFolders::new(store.store().clone().with_git(git));
    let folder = folders.find(BRANCH).await.expect("a look").expect("one");
    let (_, repo) = site.folders.linked.settings_of(&place()).await.expect("ok");
    let copy = site.folders.review_place(&place(), &commit).await;
    let copy: AgentPlace = copy.expect("a copy");
    let begun = Begun {
        folders: &folders,
        folder: &folder,
        repo: &repo,
        app: repo.app.as_ref().expect("an app"),
        since: Instant::now(),
        most: HOUR,
    };
    let request = request(&commit, &[ENV]);
    let files = copy.folder.clone();
    let stop = CancellationToken::new();
    let ended = site.folders.start_in(copy, &begun, &request, stop).await;
    assert!(ended.is_err(), "{}", told(ended));
    assert!(!files.join(ENV).exists());
    assert!(!files.join("started.log").exists());
}

#[tokio::test]
async fn it_is_known_which_files_of_the_commit_were_written_to_since_the_start() {
    // The app itself writes to one, and that is no news.
    let Some((site, commit)) = site("echo >> total.rs", &starting("")).await else {
        return;
    };
    let app = ready(&site, &commit).await;
    let changed = || changed_since(&app.place, &app.files);
    let these = |names: &[&str]| {
        Ok(ChangedFiles {
            names: names.iter().map(ToString::to_string).collect(),
            more: 0,
        })
    };
    assert_eq!(changed().await, these(&[]));

    let file = app.place.folder.join("app.sh");
    let same = fs::read(&file).expect("read");
    fs::write(&file, same).expect("write");
    fs::write(app.place.folder.join("new.rs"), "new\n").expect("write");
    assert_eq!(changed().await, these(&["app.sh"]));

    fs::remove_file(app.place.folder.join("total.rs")).expect("remove");
    assert_eq!(changed().await, these(&["app.sh", "total.rs"]));

    // With other settings than the user's, it is another app too.
    fs::write(app.place.folder.join(ENV), "APP_WORD=other\n").expect("write");
    let all = [ENV, "app.sh", "total.rs"];
    assert_eq!(changed().await, these(&all));
}

/// The names come from the repo, and a script can change all of them.
#[tokio::test]
async fn the_list_of_changed_files_is_short_and_safe() {
    let folder = tempfile::tempdir().expect("a folder");
    let names = (0..25).map(|number| format!("{number:02}\u{1b}[2J.rs"));
    let files: FileStamps = names.map(|name| (name.into(), None)).collect();
    for path in files.keys() {
        fs::write(folder.path().join(path), "new").expect("write");
    }
    let Some((site, commit)) = site("true", &starting("")).await else {
        return;
    };
    let app = ready(&site, &commit).await;
    let place = AgentPlace {
        folder: folder.path().into(),
        ..app.place.clone()
    };
    let changed = changed_since(&place, &files).await.expect("a look");
    assert_eq!((changed.names.len(), changed.more), (20, 5));
    let is_safe = |name: &String| !name.contains('\u{1b}');
    assert!(changed.names.iter().all(is_safe), "{:?}", changed.names);
}

/// Or an agent would begin that has a minute for all of it.
#[tokio::test]
async fn nothing_is_copied_if_the_story_has_no_time_left() {
    let Some((site, _)) = site("true", &starting("")).await else {
        return;
    };
    // Nobody even looks for the commit, or this would fail for another reason.
    let request = TrialRequest {
        most: Duration::from_secs(50),
        ..request(&Sha("0".repeat(40)), &[ENV])
    };
    let folders: &dyn FolderHands = &site.folders;
    let stop = CancellationToken::new();
    let Err(failure) = folders.app_place(&place(), &request, stop).await else {
        panic!("there is no time for it");
    };
    assert!(failure.why.contains("[loop]"), "{failure:?}");
    assert!(!failure.again);
    assert_eq!(site.temps(), 0);
}

/// A number would be wrong the next time, and nobody could find it in the settings.
#[tokio::test]
async fn an_address_with_the_port_of_the_story_keeps_the_variable() {
    let told = [
        ("http://localhost:4173/a", "http://localhost:4173/a"),
        (
            "http://localhost:$CRUISECTL_PORT/",
            "http://localhost:$CRUISECTL_PORT/",
        ),
    ];
    for (setting, address) in told {
        let site = Site::with(&starting(&format!("ready = \"{setting}\""))).await;
        site.make().await;
        let settings = site.folders.linked.settings_of(&place()).await;
        let app = settings.expect("settings").1.app.expect("an app");
        assert_eq!(address_in_settings(&app), address);
    }
}

#[test]
fn nothing_about_a_broken_app_says_what_the_files_say() {
    let given = Hidden::default();
    given.add(vec![Secret::new(WORD)]);
    let told = format!("it is {WORD}");
    let log = AppLog {
        output: told.clone(),
        blocked: vec![format!("{WORD}.example.com isn't on the list")],
    };
    let fault = AppFault::NotReady {
        address: "http://localhost:4173/".into(),
        seconds: 5,
        why: told,
    };
    let app = broken_app("sh app.sh".into(), (fault, log), &given);
    assert_eq!(app.output, "it is ***");
    assert_eq!(app.blocked, ["***.example.com isn't on the list"]);
    let AppFault::NotReady { why, .. } = app.fault else {
        panic!("another fault");
    };
    assert_eq!(why, "it is ***");
}

/// The names come from the settings of the user, but a pattern there can stand for any file.
#[test]
fn a_question_about_secrets_shows_their_names_safely() {
    let file = GivenFile {
        path: "keys/\u{1b}[2Ja.pem".into(),
        may_be_secret: true,
        is_other: false,
    };
    let request = TrialRequest {
        by: "OpenCode (openrouter)".into(),
        ..request(&Sha("0".repeat(40)), &[])
    };
    let Some(AppPlace::AsksFirst { why, new_secrets }) = asks_about(&[file], &request) else {
        panic!("it should ask");
    };
    assert!(why.starts_with("OpenCode (openrouter) would try"), "{why}");
    assert!(why.contains("a.pem") && !why.contains('\u{1b}'), "{why}");
    // The yes is about the file itself.
    assert_eq!(new_secrets, ["keys/\u{1b}[2Ja.pem"]);
}
