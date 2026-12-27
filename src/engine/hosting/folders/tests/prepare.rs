//! What a repo needs before an agent or the tests, with real commands in the sandbox.

use super::*;
use crate::engine::works::{Prepared, TestRun};

const ENV: &str = ".env.test";

/// Main ignores logs, `.env*` and the folder `deps`.
async fn site(more: &str) -> Option<Site> {
    let site = Site::with(more).await;
    if !has_sandbox(&site.world.git) {
        return None;
    }
    site.main_moves(".gitignore", "*.log\n.env*\n/deps\n");
    site.world.write(&format!("repo/{ENV}"), "of the user\n");
    site.make().await;
    Some(site)
}

async fn prepare(site: &Site) -> Result<Prepared, Failure> {
    let stop = CancellationToken::new();
    match site.folders.prepare(&place(), stop).await? {
        Cut::Done(prepared) => Ok(prepared),
        Cut::Stopped => panic!("nobody stopped it"),
    }
}

async fn worked(site: &Site) -> String {
    match prepare(site).await {
        Ok(Prepared::Now(run)) => run.end.output,
        Ok(Prepared::Failed(run)) => panic!("{}", run.end.output),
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

#[tokio::test]
async fn a_failed_setup_runs_again() {
    let Some(site) = site("setup = \"echo no luck; exit 3\"").await else {
        return;
    };
    for _ in 0..2 {
        let Ok(Prepared::Failed(run)) = prepare(&site).await else {
            panic!("should fail");
        };
        assert_eq!((run.end.code, &*run.end.output), (Some(3), "no luck\n"));
    }
    let stop = CancellationToken::new();
    stop.cancel();
    let stopped = site.folders.prepare(&place(), stop).await;
    assert_eq!(stopped, Ok(Cut::Stopped));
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
         total.rs. Use a command that leaves them as they are, such as npm ci, or add them to \
         .gitignore. Then undo these changes in {folder} and go on"
    );
    for _ in 0..2 {
        let failure = prepare(&site).await.expect_err("a question");
        assert_eq!((&*failure.why, failure.again), (&*why, false));
    }
    assert_eq!(site.read("total.rs").await, format!("{before}more\n"));
    assert_eq!(site.temps(), 0);
}

#[test]
fn a_setup_has_its_own_time_limit() {
    let home = TempDir::new().expect("temp dir");
    fs::create_dir_all(home.path().join("pay/.git")).expect("create");
    let text = "[loop]\nminutes = 7\n[[repos]]\npath = \"~/pay\"\nsetup_minutes = 3\n";
    let config = Config::parse(text, Some(home.path())).expect("valid");
    let limit = super::super::prepare::limit(&config.repos[0]);
    assert_eq!(limit, Duration::from_secs(180));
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
