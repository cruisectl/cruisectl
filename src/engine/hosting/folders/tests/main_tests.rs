//! The tests of the main branch before any agent, with real commands in the sandbox.

use super::*;

/// With this in the settings, or `None` without a sandbox.
async fn site(more: &str) -> Option<Site> {
    let site = Site::with(more).await;
    has_sandbox(&site.world.git).then_some(site)
}

async fn run_with(folders: &GitFolders) -> Result<MainRan, Failure> {
    let ran = folders.run_main("Shop/Pay", CancellationToken::new());
    match ran.await? {
        Cut::Done(ran) => Ok(ran),
        Cut::Stopped => panic!("nobody stopped it"),
    }
}

async fn run(site: &Site) -> MainRan {
    match run_with(&site.folders).await {
        Ok(ran) => ran,
        Err(failure) => panic!("{}", failure.why),
    }
}

fn output(part: Option<&(TestRun, Duration)>) -> &str {
    &part.expect("it ran").0.end.output
}

/// Neither the folder of the user nor that of an agent counts, only what everybody has.
#[tokio::test]
async fn it_runs_on_the_main_branch_only() {
    let test = "test = \"git log -1 --format=%s && ls && cat total.rs\"";
    let Some(site) = site(test).await else { return };
    let main = site.main_moves("shared.rs", "of all\n");
    site.make().await;
    site.write("of_the_agent.rs", "new\n").await;
    site.write("total.rs", "changed by the agent\n").await;
    site.world.write("repo/of_the_user.rs", "new\n");
    site.world.write("repo/total.rs", "changed by the user\n");

    let ran = run(&site).await;

    assert_eq!(ran.commit, main);
    let text = output(ran.tests.as_ref());
    assert!(text.starts_with("main moves\n"), "{text}");
    assert!(text.contains("shared.rs"), "{text}");
    for other in ["of_the_agent", "of_the_user", "changed by"] {
        assert!(!text.contains(other), "{other}: {text}");
    }
    assert!(ran.setup.is_none());
}

#[tokio::test]
async fn a_commit_that_nobody_here_has_yet_is_tested() {
    let Some(site) = site("test = \"cat late.rs\"").await else {
        return;
    };
    site.make().await;
    let main = site.main_moves("late.rs", "late\n");
    site.world
        .git_in("repo", &["reset", "--quiet", "--hard", "HEAD~1"]);

    let ran = run(&site).await;

    assert_eq!((ran.commit, output(ran.tests.as_ref())), (main, "late\n"));
}

/// The folder and the branch of a work are as before, and so is everything else.
#[tokio::test]
async fn nothing_of_it_stays() {
    let command = "echo changed > total.rs && git commit --quiet -am test && git tag tested";
    let Some(site) = site(&format!("test = \"{command}\"")).await else {
        return;
    };
    site.make().await;
    let folders = site.folders.linked.folders("shop/pay").await;
    let folders = folders.expect("the folders");
    let refs = || ["repo", "remote"].map(|repo| site.world.git_in(repo, &["for-each-ref"]));
    let (before, works) = (refs(), folders.list().await.expect("a list"));
    assert_eq!(works.len(), 1);
    let tree = site.folders.tree(&place()).await;

    let ran = run(&site).await;

    assert!(ran.tests.as_ref().expect("a run").0.has_passed());
    assert_eq!(refs(), before);
    assert_eq!(folders.list().await, Ok(works));
    let stores = fs::read_dir(site.world.path("works/git/stores")).expect("stores");
    assert_eq!(
        stores.count(),
        1,
        "it is the same repo, however it is written"
    );
    assert_eq!(site.folders.tree(&place()).await, tree);
    assert_eq!(site.temps(), 0, "nothing is left");
}

#[tokio::test]
async fn the_setup_runs_before_the_tests_and_both_are_told() {
    let more = "setup = \"cat .env.test > made.log\"\ntest = \"cat made.log\"\n\
                copy_files = [\".env.test\"]";
    let Some(site) = site(more).await else { return };
    site.main_moves(".gitignore", "*.log\n.env*\n");
    site.world.write("repo/.env.test", "of the user\n");

    let ran = run(&site).await;

    let (setup, _) = ran.setup.as_ref().expect("a setup");
    assert!(setup.is_setup && setup.has_passed(), "{}", setup.end.output);
    assert_eq!(output(ran.tests.as_ref()), "of the user\n");
    assert_eq!(site.temps(), 0, "no copy of the file is left");
}

#[tokio::test]
async fn after_a_failed_setup_no_test_runs() {
    let more = "setup = \"echo no luck; exit 3\"\ntest = \"echo tested\"";
    let Some(site) = site(more).await else { return };

    let ran = run(&site).await;

    let (setup, _) = ran.setup.as_ref().expect("a setup");
    assert_eq!((setup.end.code, &*setup.end.output), (Some(3), "no luck\n"));
    assert!(ran.tests.is_none());
    assert_eq!(site.temps(), 0, "nothing is left");
}

#[tokio::test]
async fn each_part_has_its_own_time() {
    let more = "setup = \"sleep 1.2\"\ntest = \"true\"";
    let Some(site) = site(more).await else { return };
    let ran = run(&site).await;
    let took = |part: Option<(TestRun, Duration)>| part.expect("it ran").1;
    assert!(took(ran.setup) >= Duration::from_secs(1));
    assert!(took(ran.tests) < Duration::from_secs(60));
}

#[tokio::test]
async fn a_stopped_run_leaves_nothing() {
    let Some(site) = site("test = \"sleep 600\"").await else {
        return;
    };
    let stop = CancellationToken::new();
    let running = site.folders.run_main("shop/pay", stop.clone());
    let begun = async {
        while site.temps() == 0 {
            sleep(Duration::from_millis(20)).await;
        }
        stop.cancel();
    };
    let (ran, ()) = tokio::join!(running, begun);
    assert!(matches!(ran, Ok(Cut::Stopped)));
    assert_eq!(site.temps(), 0, "nothing is left");
}

/// The way to the remote and the copy can take minutes, so it doesn't begin with them.
#[tokio::test]
async fn what_the_settings_lack_is_said_before_anything_else() {
    let no_folder = "test = \"true\"\ntools = [\"/there/is/no/such/tool\"]";
    let no_command = super::super::main_tests::NO_COMMAND;
    for (more, expected) in [("", no_command), (no_folder, "/there/is/no/such/tool")] {
        let site = Site::with(more).await;
        std::fs::remove_dir_all(site.world.path("remote")).expect("delete");
        let why = run_with(&site.folders).await.map(drop);
        let why = why.expect_err("refused").why;
        assert!(why.contains(expected), "{why}");
        assert_eq!(site.temps(), 0);
    }
}

/// Without it, the tests would run with all rights of the user.
#[tokio::test]
async fn without_a_sandbox_nothing_runs() {
    let site = Site::with("test = \"true\"").await;
    // The engine looks for one again each time, so it would find that of this computer.
    let git = site.world.git.clone().without_sandbox();
    let newest = site.folders.linked.newest("shop/pay").await;
    let store = newest.expect("a fetch").store().clone().with_git(git);
    let folders = WorkFolders::new(store);
    let temps = site.folders.temps.several().await.expect("temps");

    let copy = site.folders.copy_main((&folders, "shop/pay"), &temps);
    let why = copy.await.map(drop).expect_err("refused").why;

    assert!(why.contains("bubblewrap"), "{why}");
    assert!(temps.iter().all(|temp| !temp.join("work").exists()));
}

#[tokio::test]
async fn what_is_taken_out_while_the_copy_is_made_is_not_run() {
    let Some(site) = site("").await else { return };
    let folders = site.with_a_change_during_the_copy("test = \"echo meters\"", "");
    let why = run_with(&folders).await.map(drop).expect_err("gone").why;
    assert_eq!(why, super::super::main_tests::NO_COMMAND);
    assert_eq!(site.temps(), 0);
}

/// Or a database for each of them would be left on the computer of the user.
#[tokio::test]
async fn each_run_has_the_same_name_and_no_story_has_it() {
    let Some(site) = site("test = \"echo $CRUISECTL_STORY\"").await else {
        return;
    };
    let first = output(run(&site).await.tests.as_ref()).to_owned();
    assert!(first.starts_with("cruisectl_check_"), "{first}");

    let second = output(run(&site).await.tests.as_ref()).to_owned();

    assert_eq!(first, second);
}

/// Everybody who may push can make one, also by mistake.
#[tokio::test]
async fn a_branch_with_the_name_of_the_check_is_not_in_the_way() {
    let Some(site) = site("test = \"true\"").await else {
        return;
    };
    let name = ["branch", "cruisectl-check", "main"];
    site.world.git_in("remote", &name);
    assert!(run(&site).await.tests.expect("a run").0.has_passed());
}

/// Stops the run, and tells how it ended if that took only a moment.
async fn stopped(folders: &GitFolders, stop: CancellationToken) {
    let ran = folders.run_main("shop/pay", stop);
    let ran = tokio::time::timeout(Duration::from_secs(20), ran).await;
    assert!(matches!(ran, Ok(Ok(Cut::Stopped))), "{:?}", ran.is_ok());
}

/// Another program can keep the store for minutes, and the first way to the remote takes as long.
#[tokio::test]
async fn a_stop_does_not_wait_for_the_way_to_the_remote() {
    let site = Site::with("test = \"true\"").await;
    site.folders
        .linked
        .newest("shop/pay")
        .await
        .expect("a fetch");
    let entries = |folder: PathBuf| {
        let entries = fs::read_dir(folder).expect("a folder");
        entries.map(|one| one.expect("an entry").path())
    };
    let stores = entries(site.world.path("works/git/stores"));
    let mut files = stores.filter(|store| store.is_dir()).flat_map(entries);
    let lock = files.find(|file| file.extension().is_some_and(|end| end == "lock"));
    let held = fs::File::open(lock.expect("a lock")).expect("open");
    held.lock().expect("nobody has it");
    let stop = CancellationToken::new();
    let later = async {
        sleep(Duration::from_millis(300)).await;
        stop.cancel();
    };
    tokio::join!(stopped(&site.folders, stop.clone()), later);
    drop(held);
    assert_eq!(site.temps(), 0, "nothing is left");
}

#[tokio::test]
async fn a_stop_does_not_wait_for_the_copy() {
    let Some(site) = site("test = \"true\"").await else {
        return;
    };
    let stop = CancellationToken::new();
    let (go_on, waits) = std::sync::mpsc::channel::<()>();
    let (waits, in_copy) = (Mutex::new(waits), stop.clone());
    let (text, temps) = (
        settings(&site.world, "test = \"true\""),
        site.world.path("works/agent-temp"),
    );
    // The settings are read at the end of the copy, which waits there.
    let folders = folders_with(&site.world, move || {
        let mut all = fs::read_dir(&temps).into_iter().flatten().flatten();
        if all.any(|one| one.path().join("work").exists()) {
            in_copy.cancel();
            let _ = waits.lock().expect("no panic").recv();
        }
        text.clone()
    });
    stopped(&folders, stop).await;
    assert_eq!(site.temps(), 0, "nothing is left");
    drop(go_on);
}

/// Git gets a moment to end by itself, and can still write something in it.
#[tokio::test]
async fn what_a_stopped_step_still_writes_goes_too() {
    let site = Site::with("test = \"true\"").await;
    let temps = &site.folders.temps;
    let folder = temps.create().await.expect("a folder");
    let writes = async {
        for _ in 0..30 {
            // The deletion can take the folder away in the middle of it.
            let _ = fs::create_dir_all(folder.join("work"));
            sleep(Duration::from_millis(20)).await;
        }
    };
    let folders = [folder.clone()];
    tokio::join!(temps.delete_cut_off(&folders), writes);
    assert_eq!(site.temps(), 0, "nothing is left");
}

/// Git may be in the middle of something then.
#[tokio::test]
async fn whenever_it_is_stopped_nothing_is_left() {
    let Some(site) = site("test = \"sleep 600\"").await else {
        return;
    };
    for step in 0..12 {
        let stop = CancellationToken::new();
        let later = async {
            sleep(Duration::from_millis(step * 40)).await;
            stop.cancel();
        };
        tokio::join!(stopped(&site.folders, stop.clone()), later);
        assert_eq!(site.temps(), 0, "after {step} steps");
    }
    let folders = site.folders.linked.folders("shop/pay").await;
    assert_eq!(folders.expect("still good").list().await, Ok(Vec::new()));
}

/// Nobody can drop it, since there is only the check.
#[tokio::test]
async fn no_reason_speaks_of_a_work() {
    let site = Site::with("test = \"true\"").await;
    let text = settings(&site.world, "test = \"true\"");
    let reads = std::sync::atomic::AtomicUsize::new(0);
    // The repo is taken out right after the first look.
    let folders = folders_with(&site.world, move || {
        let read = reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if read == 0 {
            text.clone()
        } else {
            String::new()
        }
    });
    let why = run_with(&folders).await.map(drop).expect_err("gone").why;
    assert!(why.contains("Bring it back"), "{why}");
    assert!(!why.contains("drop"), "{why}");
}
