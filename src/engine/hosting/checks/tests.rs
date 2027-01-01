use tokio::sync::Notify;
use tokio::time::timeout;

use super::*;
use crate::agent::{TestEnd, TestStop};
use crate::domain::repo_check::{OtherChecks, RepoNeed, RepoPoint, RepoPointState, RepoWay};
use crate::domain::work::TestsEnd;
use crate::domain::{Content, RepoRoot, Subject};
use crate::engine::hosting::live::tests::stage::{REPO, Stage, of_repo};
use crate::engine::works::Failure;
use crate::ports::PortError;
use crate::service::Service;

const PATIENCE: Duration = Duration::from_secs(60);
const TESTS: &str = "test = \"npm test\"\n";

/// Runs nothing, and says what the test wants.
struct FakeTests {
    sandbox: Mutex<Result<(), String>>,
    settings: Arc<Mutex<String>>,
    home: PathBuf,
    commit: Mutex<&'static str>,
    code: Mutex<i32>,
    failure: Mutex<Option<Failure>>,
    ran: Mutex<Vec<String>>,
    /// Lets a run come to its end, if it has to wait.
    go_on: Notify,
    waits: Mutex<bool>,
    /// The run ends while the page is being made.
    ends_meanwhile: Mutex<bool>,
}

#[async_trait::async_trait]
impl MainTests for FakeTests {
    async fn sandbox(&self) -> Result<(), String> {
        let ends = std::mem::take(&mut *self.ends_meanwhile.lock().expect("no panic"));
        if ends {
            // By then, the page has read the last run.
            tokio::time::sleep(Duration::from_millis(200)).await;
            self.go_on.notify_one();
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        self.sandbox.lock().expect("no panic").clone()
    }

    async fn run_main(&self, repo: &str, stop: CancellationToken) -> Result<Cut<MainRan>, Failure> {
        self.ran.lock().expect("no panic").push(repo.into());
        let waits = *self.waits.lock().expect("no panic");
        if waits {
            tokio::select! {
                () = stop.cancelled() => return Ok(Cut::Stopped),
                () = self.go_on.notified() => {}
            }
        }
        if let Some(failure) = self.failure.lock().expect("no panic").take() {
            return Err(failure);
        }
        let text = self.settings.lock().expect("no panic").clone();
        let config = Config::parse(&text, Some(&self.home)).expect("settings");
        let run = TestRun {
            command: "npm test".into(),
            is_setup: false,
            end: TestEnd {
                how: TestStop::Ended,
                code: Some(*self.code.lock().expect("no panic")),
                output: "all good".into(),
                tests: Vec::new(),
                is_whole: true,
                is_memory_open: false,
                blocked: Vec::new(),
            },
        };
        Ok(Cut::Done(MainRan {
            commit: Sha((*self.commit.lock().expect("no panic")).into()),
            repo: config.repos[0].clone(),
            config,
            setup: None,
            tests: Some((run, Duration::from_secs(7))),
        }))
    }
}

struct Lab {
    stage: Stage,
    tests: Arc<FakeTests>,
    /// Goes on only if a test wants that.
    time: Arc<Mutex<Duration>>,
}

impl Lab {
    async fn new() -> Self {
        let stage = Stage::without_agents().await;
        *stage.settings.lock().expect("no panic") = of_repo(TESTS);
        let tests = Arc::new(FakeTests {
            sandbox: Mutex::new(Ok(())),
            settings: stage.settings.clone(),
            home: stage.dir.path().to_path_buf(),
            commit: Mutex::new("c1"),
            code: Mutex::new(0),
            failure: Mutex::default(),
            ran: Mutex::default(),
            go_on: Notify::new(),
            waits: Mutex::new(false),
            ends_meanwhile: Mutex::new(false),
        });
        let time = Arc::new(Mutex::new(Duration::from_secs(1000)));
        let clock = time.clone();
        let clock = Box::new(move || *clock.lock().expect("no panic"));
        let checks = RepoChecks::new(tests.clone()).with_clock(clock);
        stage.engine.set_host(stage.host().with_checks(checks));
        let lab = Self { stage, tests, time };
        lab.pushed("c1");
        lab.stage.fake.now().rules = Ok(BranchRules {
            branch: String::new(),
            required: vec!["build".into()],
            others: OtherChecks::No,
            stops_pushes: Some(true),
            stops_overwriting: Some(true),
        });
        lab
    }

    /// The newest commit on the main branch.
    fn pushed(&self, commit: &str) {
        self.stage.fake.now().root = Some(Ok(RepoRoot {
            files: vec!["package-lock.json".into()],
            guides: RepoGuides {
                texts: vec!["Run `just check` before you finish, and format the code.".into()],
                ..RepoGuides::default()
            },
            head: Some(RepoHead {
                branch: "trunk".into(),
                commit: Sha(commit.into()),
            }),
            ..RepoRoot::default()
        }));
    }

    fn wait(&self, time: Duration) {
        *self.time.lock().expect("no panic") += time;
    }

    /// GitHub is asked again.
    fn later(&self) {
        self.wait(FRESH);
    }

    /// How often GitHub was asked for the files and for the rules.
    fn asked(&self) -> [usize; 2] {
        [&self.stage.fake.asked, &self.stage.fake.asked_rules]
            .map(|asked| asked.lock().expect("no panic").len())
    }

    async fn page(&self) -> RepoPage {
        let at = Subject::Repo(REPO.into());
        let content = self.stage.engine.look_at(at).await.expect("a page");
        let Content::Repo(page) = *content else {
            panic!("{content:?}");
        };
        *page
    }

    async fn state(&self, what: RepoNeed) -> RepoPointState {
        point(&self.page().await, what).state
    }

    async fn ask(&self, request: RepoRequest) -> ActionOutcome {
        self.stage.engine.ask_of_repo(request).await
    }

    async fn run(&self) -> ActionOutcome {
        self.ask(RepoRequest::RunTests(REPO.into())).await
    }

    /// Runs the tests, and returns once they have ended.
    async fn run_through(&self) -> RepoPage {
        assert!(matches!(self.run().await, ActionOutcome::Done(_)));
        self.ended().await
    }

    async fn ended(&self) -> RepoPage {
        let ended = async {
            loop {
                let page = self.page().await;
                if page.runs.now.is_none() {
                    return page;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(PATIENCE, ended).await.expect("it ends")
    }

    fn times(&self) -> usize {
        self.tests.ran.lock().expect("no panic").len()
    }
}

fn point(page: &RepoPage, what: RepoNeed) -> RepoPoint {
    let mut points = page.points.iter();
    points.find(|point| point.what == what).expect("it").clone()
}

fn why_not(outcome: ActionOutcome) -> String {
    match outcome {
        ActionOutcome::Failed(why) => why,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn the_page_knows_what_each_source_says() {
    let lab = Lab::new().await;

    let page = lab.page().await;

    assert_eq!(page.repo, REPO);
    assert_eq!(page.runs, RepoRuns::default());
    let state = |what| point(&page, what).state;
    for what in [
        RepoNeed::Sandbox,
        RepoNeed::Guide,
        RepoNeed::Tests,
        RepoNeed::RequiredChecks,
        RepoNeed::Protection,
    ] {
        assert_eq!(state(what), RepoPointState::Fine, "{what:?}");
    }
    assert_eq!(state(RepoNeed::Setup), RepoPointState::Gap);
    assert_eq!(state(RepoNeed::MainRun), RepoPointState::NotRun);
}

#[tokio::test]
async fn a_run_of_the_tests_is_shown_and_kept() {
    let lab = Lab::new().await;

    let page = lab.run_through().await;

    assert_eq!(point(&page, RepoNeed::MainRun).state, RepoPointState::Fine);
    let last = page.runs.last.expect("a run");
    assert_eq!(last.commit, Sha("c1".into()));
    let tests = last.tests.expect("they ran");
    assert_eq!((tests.seconds, tests.seen.how), (7, TestsEnd::Passed));
    assert_eq!(tests.seen.command.as_deref(), Some("npm test"));
    let saved = lab.stage.engine.last_run("SHOP/Billing-API").await;
    assert!(saved.expect("read").is_some());
}

/// The answer of GitHub before the run can be some minutes old.
#[tokio::test]
async fn a_run_on_a_commit_that_came_meanwhile_is_not_old() {
    let lab = Lab::new().await;
    lab.page().await;
    lab.pushed("c2");
    *lab.tests.commit.lock().expect("no panic") = "c2";

    let page = lab.run_through().await;

    assert_eq!(point(&page, RepoNeed::MainRun).state, RepoPointState::Fine);
}

/// The same for an answer that was still on its way when the run ended.
#[tokio::test]
async fn an_answer_from_before_the_end_of_a_run_is_not_kept() {
    let lab = Lab::new().await;
    let host = lab.stage.engine.host().expect("a host");
    let checks = host.checks.as_ref().expect("checks");
    let before = checks.lock().outdated;
    let login = *lab.stage.engine.github_logins().borrow();
    let old = RootOnGitHub {
        guides: RepoGuides::default(),
        lock_files: Vec::new(),
        head: Some(RepoHead {
            branch: "trunk".into(),
            commit: Sha("c1".into()),
        }),
    };
    let old = Said {
        at: Moment::now(&checks.clock),
        answer: Ok(old),
        is_whole: true,
    };
    lab.pushed("c2");
    *lab.tests.commit.lock().expect("no panic") = "c2";
    assert!(matches!(lab.run().await, ActionOutcome::Done(_)));
    let ended = async {
        while checks.lock().running.is_some() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(PATIENCE, ended).await.expect("it ends");

    checks.keep(REPO, before, login, |told| told.root = Some(old));

    assert_eq!(lab.state(RepoNeed::MainRun).await, RepoPointState::Fine);
}

/// Otherwise the page would say that nothing runs and that nothing ran.
#[tokio::test]
async fn a_run_that_ends_during_a_look_is_not_lost() {
    let lab = Lab::new().await;
    *lab.tests.waits.lock().expect("no panic") = true;
    lab.run().await;
    *lab.tests.ends_meanwhile.lock().expect("no panic") = true;

    let runs = lab.page().await.runs;

    assert!(runs.now.is_some() || runs.last.is_some());
    assert!(lab.page().await.runs.last.is_some());
}

#[tokio::test]
async fn a_new_commit_makes_it_old() {
    let lab = Lab::new().await;
    lab.run_through().await;

    lab.pushed("c2");
    lab.later();

    assert_eq!(lab.state(RepoNeed::MainRun).await, RepoPointState::Old);
}

#[tokio::test]
async fn other_settings_make_it_old() {
    let changes = [
        "setup = \"npm ci\"\ntest = \"npm test\"\n",
        "test = \"npm run all\"\n",
        "test = \"npm test\"\ncopy_files = [\".env.test\"]\n",
        "test = \"npm test\"\npackage_servers = [\"registry.npmjs.org\"]\n",
        "test = \"npm test\"\nlocal_port = 5432\n",
        "test = \"npm test\"\nlocalhost_on_macos = true\n",
    ];
    let lab = Lab::new().await;
    lab.run_through().await;
    for change in changes {
        *lab.stage.settings.lock().expect("no panic") = of_repo(change);
        let state = lab.state(RepoNeed::MainRun).await;
        assert_eq!(state, RepoPointState::Old, "{change}");
    }
    *lab.stage.settings.lock().expect("no panic") = of_repo(TESTS);
    assert_eq!(lab.state(RepoNeed::MainRun).await, RepoPointState::Fine);
}

#[tokio::test]
async fn github_away_leaves_the_rest_readable() {
    let lab = Lab::new().await;
    lab.run_through().await;
    let away = || PortError::Refused("GitHub is away.".into());
    lab.stage.fake.now().root = Some(Err(away()));
    lab.later();

    let page = lab.page().await;

    let state = |what| point(&page, what).state;
    for what in [RepoNeed::Sandbox, RepoNeed::Tests] {
        assert_eq!(state(what), RepoPointState::Fine, "{what:?}");
    }
    for what in [
        RepoNeed::Guide,
        RepoNeed::MainRun,
        RepoNeed::RequiredChecks,
        RepoNeed::Protection,
    ] {
        let RepoPointState::NotRead(why) = state(what) else {
            panic!("{what:?}: {:?}", state(what));
        };
        assert!(why.contains("GitHub is away."), "{why}");
    }
    assert!(page.runs.last.is_some(), "the run is still there");
}

/// Only the rules are missing then, and they are asked for again after a while.
#[tokio::test]
async fn rules_that_github_did_not_tell_are_asked_for_again() {
    let lab = Lab::new().await;
    let rules = lab.stage.fake.now().rules.clone();
    lab.stage.fake.now().rules = Err(PortError::Refused("Not now.".into()));
    let page = lab.page().await;
    assert_eq!(point(&page, RepoNeed::Guide).state, RepoPointState::Fine);
    let state = point(&page, RepoNeed::Protection).state;
    assert!(matches!(state, RepoPointState::NotRead(_)), "{state:?}");

    lab.stage.fake.now().rules = rules;
    lab.wait(FRESH_WITH_GAPS);

    assert_eq!(lab.state(RepoNeed::Protection).await, RepoPointState::Fine);
    assert_eq!(lab.asked(), [1, 2], "the files were known");
}

#[tokio::test]
async fn a_page_that_asks_again_and_again_does_not_reach_github_each_time() {
    let lab = Lab::new().await;
    for _ in 0..3 {
        lab.page().await;
    }
    assert_eq!(*lab.stage.fake.asked.lock().expect("no panic"), [REPO]);

    // After a while, it can have changed.
    lab.wait(FRESH.saturating_sub(Duration::from_secs(1)));
    lab.page().await;
    assert_eq!(lab.asked(), [1, 1]);
    lab.wait(Duration::from_secs(1));
    lab.page().await;
    assert_eq!(lab.asked(), [2, 2]);

    // Another person may not see the repo.
    lab.stage.engine.login_changed(Service::Github);
    for _ in 0..2 {
        lab.page().await;
        assert_eq!(lab.asked(), [3, 3]);
    }
}

#[tokio::test]
async fn a_repo_without_commits_is_not_one_without_rules() {
    let lab = Lab::new().await;
    lab.stage.fake.now().root = Some(Ok(RepoRoot::default()));
    for what in [RepoNeed::Guide, RepoNeed::RequiredChecks] {
        let state = lab.state(what).await;
        let said = matches!(&state, RepoPointState::NotRead(why) if why.contains("no commits"));
        assert!(said, "{what:?}: {state:?}");
    }
}

#[tokio::test]
async fn one_run_at_a_time() {
    let lab = Lab::new().await;
    *lab.tests.waits.lock().expect("no panic") = true;
    assert!(matches!(lab.run().await, ActionOutcome::Done(_)));

    let why = why_not(lab.run().await);

    assert!(
        why.contains("only one repo can be tested at a time"),
        "{why}"
    );
    let now = lab.page().await.runs.now.expect("it runs");
    assert_eq!(now.repo, REPO);
    lab.tests.go_on.notify_one();
    assert!(lab.ended().await.runs.last.is_some());
    assert_eq!(lab.times(), 1);
}

#[tokio::test]
async fn a_stopped_run_is_not_a_failed_one() {
    let lab = Lab::new().await;
    let before = lab.run_through().await;
    *lab.tests.waits.lock().expect("no panic") = true;
    lab.run().await;

    let other = RepoRequest::StopTests("shop/web".into());
    assert!(why_not(lab.ask(other).await).contains("No tests run"));
    let stop = RepoRequest::StopTests(REPO.to_uppercase());
    assert!(matches!(lab.ask(stop).await, ActionOutcome::Done(_)));

    assert_eq!(lab.ended().await, before);
}

#[tokio::test]
async fn a_run_that_could_not_begin_says_why_and_keeps_the_last_one() {
    let lab = Lab::new().await;
    let before = lab.run_through().await.runs.last;
    let failure = Failure {
        why: "The remote can't be reached".into(),
        again: true,
    };
    *lab.tests.failure.lock().expect("no panic") = Some(failure);

    let page = lab.run_through().await;

    assert_eq!(
        page.runs.problem.as_deref(),
        Some("The remote can't be reached.")
    );
    assert_eq!(page.runs.last, before);
    assert_eq!(lab.run_through().await.runs.problem, None, "it is over");
}

/// The next person may not see the repo.
#[tokio::test]
async fn a_result_after_the_logout_is_not_saved() {
    let lab = Lab::new().await;
    *lab.tests.waits.lock().expect("no panic") = true;
    lab.run().await;
    lab.stage.engine.logged_out(Service::Github);
    lab.tests.go_on.notify_one();

    let page = lab.ended().await;

    assert_eq!(page.runs.last, None);
    let why = page.runs.problem.expect("a reason");
    assert!(why.contains("Run the tests again."), "{why}");
}

#[tokio::test]
async fn a_repo_that_the_settings_do_not_have_is_not_tested() {
    let lab = Lab::new().await;
    let request = RepoRequest::RunTests("shop/other".into());
    let why = why_not(lab.ask(request).await);
    assert_eq!(why, "Your settings have no repo shop/other.");
    let at = Subject::Repo("shop/other".into());
    assert!(lab.stage.engine.look_at(at).await.is_err());
    assert_eq!(lab.times(), 0);
}

#[tokio::test]
async fn a_missing_folder_is_not_a_missing_command() {
    let lab = Lab::new().await;
    std::fs::remove_dir(lab.stage.dir.path().join("billing")).expect("remove");
    for what in [RepoNeed::Setup, RepoNeed::Tests] {
        let state = lab.state(what).await;
        assert!(matches!(state, RepoPointState::NotRead(_)), "{state:?}");
    }
    assert!(why_not(lab.run().await).contains("billing"));
    assert_eq!(lab.times(), 0);
}

#[tokio::test]
async fn a_run_ends_with_the_engine() {
    let lab = Lab::new().await;
    *lab.tests.waits.lock().expect("no panic") = true;
    lab.run().await;

    let closing = lab.stage.engine.close_works();

    timeout(PATIENCE, closing).await.expect("it ends");
    assert!(lab.page().await.runs.now.is_none());
    assert_eq!(why_not(lab.run().await), CLOSING);
}

#[tokio::test]
async fn a_saved_run_that_cannot_be_read_is_not_none() {
    let lab = Lab::new().await;
    lab.run_through().await;
    let file = rusqlite::Connection::open(lab.stage.dir.path().join("data.db")).expect("open");
    let damage = "UPDATE cache SET json = '{}' WHERE kind = 'main_run'";
    assert_eq!(file.execute(damage, []).expect("break"), 1);

    let page = lab.page().await;

    let run = point(&page, RepoNeed::MainRun);
    assert!(matches!(run.state, RepoPointState::NotRead(_)), "{run:?}");
    assert_eq!(run.way, Some(RepoWay::RunTests));
    assert_eq!(
        page.runs.problem.as_deref(),
        Some("The last run of these tests can't be read any more.")
    );
    // Another one takes its place, but only in the sandbox.
    *lab.tests.sandbox.lock().expect("no panic") = Err("no".into());
    let run = point(&lab.page().await, RepoNeed::MainRun);
    assert_eq!(run.way, None);
    assert!(run.help.expect("help").contains("sandbox"));
    *lab.tests.sandbox.lock().expect("no panic") = Ok(());
    let page = lab.run_through().await;
    assert_eq!(point(&page, RepoNeed::MainRun).state, RepoPointState::Fine);
}

/// Some answers never come. A page asks every few seconds, and the sync needs the same limits.
#[tokio::test]
async fn what_github_refuses_is_not_asked_for_at_each_look() {
    let refused = || PortError::Refused("Upgrade first.".into());
    let away = || Some(Err(refused()));
    let no_commits = || Some(Ok(RepoRoot::default()));
    for (what, root, asked) in [
        ("away", away(), [1, 0]),
        ("no commits", no_commits(), [1, 0]),
    ] {
        let lab = Lab::new().await;
        lab.stage.fake.now().root = root;
        for _ in 0..5 {
            lab.page().await;
        }
        assert_eq!(lab.asked(), asked, "{what}");
        lab.wait(FRESH_WITH_GAPS);
        lab.page().await;
        assert_eq!(lab.asked(), [2, 0], "{what}");
    }
    let lab = Lab::new().await;
    lab.stage.fake.now().rules = Err(refused());
    for _ in 0..5 {
        lab.page().await;
    }
    assert_eq!(lab.asked(), [1, 1]);
}

/// The default branch of a repo can become another one.
#[tokio::test]
async fn the_rules_of_another_branch_do_not_count() {
    let lab = Lab::new().await;
    lab.page().await;
    let mut root = lab
        .stage
        .fake
        .now()
        .root
        .clone()
        .expect("one")
        .expect("read");
    root.head.as_mut().expect("a head").branch = "next".into();
    lab.stage.fake.now().root = Some(Ok(root));
    // The files are asked for anew, and the rules came a little later.
    let host = lab.stage.engine.host().expect("a host");
    let checks = host.checks.as_ref().expect("checks");
    checks.lock().told.values_mut().next().expect("one").root = None;

    lab.page().await;

    let asked = lab.stage.fake.asked_rules.lock().expect("no panic").clone();
    assert_eq!(asked, ["trunk", "next"]);
}

/// Whoever has just added a rule on GitHub doesn't want to wait for some minutes.
#[tokio::test]
async fn whoever_looks_again_gets_a_new_answer() {
    let lab = Lab::new().await;
    lab.page().await;

    let done = lab.ask(RepoRequest::LookAgain(REPO.to_uppercase())).await;

    assert!(matches!(done, ActionOutcome::Done(_)), "{done:?}");
    lab.page().await;
    assert_eq!(lab.asked(), [2, 2]);
}

/// Otherwise the window would offer a restart in the middle of it.
#[tokio::test]
async fn a_run_counts_as_work_until_it_is_over() {
    let lab = Lab::new().await;
    let is_at_work = || lab.stage.snapshot().is_at_work;
    let over = async || {
        let over = async {
            while is_at_work() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(PATIENCE, over).await.expect("it ends");
        assert!(lab.page().await.runs.now.is_none());
    };
    *lab.tests.waits.lock().expect("no panic") = true;
    assert!(!is_at_work());

    for end in ["passed", "failed", "stopped"] {
        assert!(matches!(lab.run().await, ActionOutcome::Done(_)));
        assert!(is_at_work(), "{end}");
        match end {
            "stopped" => {
                lab.ask(RepoRequest::StopTests(REPO.into())).await;
            }
            "failed" => {
                *lab.tests.failure.lock().expect("no panic") = Some(Failure {
                    why: "No way there".into(),
                    again: true,
                });
                lab.tests.go_on.notify_one();
            }
            _ => lab.tests.go_on.notify_one(),
        }
        over().await;
    }
}

#[tokio::test]
async fn a_run_that_cannot_begin_is_refused_at_once() {
    let lab = Lab::new().await;
    *lab.tests.sandbox.lock().expect("no panic") = Err("bubblewrap isn't installed.".into());
    let why = why_not(lab.run().await);
    assert!(
        why.contains("sandbox") && why.contains("bubblewrap"),
        "{why}"
    );

    *lab.tests.sandbox.lock().expect("no panic") = Ok(());
    *lab.stage.settings.lock().expect("no panic") = of_repo("");
    let why = why_not(lab.run().await);
    assert!(why.contains("\"test\" in your settings"), "{why}");

    assert_eq!(lab.times(), 0);
    assert!(lab.page().await.runs.now.is_none());
}

/// It can have the words of Git or a path in it.
#[tokio::test]
async fn why_a_run_has_no_result_is_safe_to_show() {
    let lab = Lab::new().await;
    *lab.tests.failure.lock().expect("no panic") = Some(Failure {
        why: "remote: \u{1b}[2J\u{202e}evil\nnext".into(),
        again: true,
    });
    let problem = lab.run_through().await.runs.problem.expect("a reason");
    assert!(problem.contains("evil next."), "{problem}");
    assert!(
        !problem.contains(['\u{1b}', '\u{202e}', '\n']),
        "{problem:?}"
    );
}

/// Another run doesn't tell whether the main branch is still the same, however often it runs.
#[tokio::test]
async fn while_github_is_away_nobody_is_told_to_run_the_tests_again() {
    let lab = Lab::new().await;
    let away = PortError::Refused("GitHub is away.".into());
    lab.stage.fake.now().root = Some(Err(away));

    let run = point(&lab.run_through().await, RepoNeed::MainRun);

    assert!(matches!(run.state, RepoPointState::NotRead(_)), "{run:?}");
    assert_eq!(run.way, None);
    assert!(run.help.expect("help").contains("once GitHub answers"));
}

async fn names(lab: &Lab) -> Result<Vec<String>, String> {
    match *lab.stage.engine.look_at(Subject::Repos).await? {
        Content::Repos(names) => Ok(names),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn each_repo_of_the_settings_is_named_once() {
    let lab = Lab::new().await;
    let other = "[[repos]]\npath = \"~/gone\"\ngithub = \"shop/gone\"\n";
    let again = other.replace("gone\"\ngithub", "gone-too\"\ngithub");
    let same = "[[repos]]\npath = \"~/copy\"\ngithub = \"SHOP/billing-api\"\n";
    std::fs::create_dir(lab.stage.dir.path().join("copy")).expect("a folder");
    *lab.stage.settings.lock().expect("no panic") =
        format!("{}{same}{other}{again}", of_repo(TESTS));

    assert_eq!(names(&lab).await, Ok(vec![REPO.into(), "shop/gone".into()]));
}

#[tokio::test]
async fn settings_that_cannot_be_read_are_not_settings_without_repos() {
    let lab = Lab::new().await;
    *lab.stage.settings.lock().expect("no panic") = "repos = 3".into();

    let why = names(&lab).await.expect_err("nobody knows them");

    assert!(!why.is_empty());
}

#[tokio::test]
async fn the_page_names_the_github_of_the_settings() {
    let lab = Lab::new().await;
    let text = format!("[github]\nhost = \"example.ghe.com\"\n\n{}", of_repo(TESTS));
    *lab.stage.settings.lock().expect("no panic") = text;
    let address = lab.page().await.address;
    assert_eq!(address, Some(format!("https://example.ghe.com/{REPO}")));
}

/// It has no settings and no sandbox, and makes both up.
#[tokio::test]
async fn in_the_demo_the_repos_are_made_up_and_no_tests_run() {
    let stage = Stage::without_agents().await;
    let Content::Repos(names) = *stage.engine.look_at(Subject::Repos).await.expect("names") else {
        panic!("other content");
    };
    assert!(names.len() > 1, "{names:?}");
    for name in names {
        let at = Subject::Repo(name.clone());
        assert!(stage.engine.look_at(at).await.is_ok(), "{name}");
        let request = RepoRequest::RunTests(name.clone());
        let why = why_not(stage.engine.ask_of_repo(request).await);
        assert_eq!(why, NOT_IN_DEMO);
        let again = stage.engine.ask_of_repo(RepoRequest::LookAgain(name)).await;
        // Nobody asks GitHub about them.
        assert_eq!(again, ActionOutcome::Done(MADE_UP.into()));
    }
}

/// No question comes before a run.
#[tokio::test]
async fn whoever_starts_a_run_hears_what_is_done_with_the_settings() {
    let started = async |more: &str| {
        let lab = Lab::new().await;
        *lab.stage.settings.lock().expect("no panic") = of_repo(&format!("{TESTS}{more}"));
        match lab.run().await {
            ActionOutcome::Done(text) => text,
            other => panic!("{other:?}"),
        }
    };
    let alone =
        "The tests of shop/billing-api run now in the sandbox, on a copy of its main branch.";
    assert_eq!(started("").await, alone);
    let more = "setup = \"npm ci\"\ncopy_files = [\".env.test\", \"local.json\"]\n";
    let text = started(more).await;
    assert!(
        text.starts_with("The setup and the tests of shop/billing-api"),
        "{text}"
    );
    assert!(
        text.ends_with(", with your .env.test, local.json."),
        "{text}"
    );
}

#[test]
fn on_macos_it_says_that_localhost_is_open() {
    let home = tempfile::tempdir().expect("folder");
    std::fs::create_dir(home.path().join("billing")).expect("folder");
    let said = |more: &str, is_macos: bool| {
        let config = Config::parse(&of_repo(&format!("{TESTS}{more}")), Some(home.path()));
        what_runs(REPO, &config.expect("settings").repos[0], is_macos)
    };
    let open = "localhost_on_macos = true\n";
    let told = said(open, true);
    assert!(told.contains("Others in your network"), "{told}");
    assert!(told.contains("all servers on your Mac"), "{told}");
    assert_eq!(said(open, false), said("", true));
}
