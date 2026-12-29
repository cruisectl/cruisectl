//! What a step gets to know about its story and the settings, each time anew.

use crate::domain::Effort;
use tokio::time::timeout;

use super::super::fake::{Reply, after, failing};
use super::super::login::{Two, other_site};
use super::*;
use crate::ai::Program;
use crate::domain::fixtures::at;
use crate::domain::own_task::tests::own_task;
use crate::domain::work::{Need, Step, Work};
use crate::domain::{BoardId, JiraAccount, OwnTaskKind, samples};
use crate::engine::hosting::Now;
use crate::engine::works::{Failure, Means, PrMeans, Sources};
use crate::store::{Beside, SavedWork};

fn failure<T>(why: &str, again: bool) -> Result<T, Failure> {
    let why = why.into();
    Err(Failure { why, again })
}

fn saved(account: Option<JiraAccount>) -> SavedWork {
    let work = Work::new(
        WorkId(Uuid::from_u128(1)),
        key(STORY),
        REPO.into(),
        "feat/x".into(),
        at(1),
    );
    let beside = Beside {
        account,
        agent: Some("claude".into()),
        ..Beside::default()
    };
    SavedWork { work, beside }
}

/// With these settings of the repo, whose folder is there or not.
async fn means(settings: &str, has_folder: bool, saved: &SavedWork) -> Result<Means, Failure> {
    means_for(Step::Build, settings, has_folder, saved).await
}

async fn means_for(
    step: Step,
    settings: &str,
    has_folder: bool,
    saved: &SavedWork,
) -> Result<Means, Failure> {
    let ask = async |now: Now| now.means(saved, step).await;
    in_settings(settings, has_folder, ask).await
}

async fn in_settings<T>(
    settings: &str,
    has_folder: bool,
    ask: impl AsyncFnOnce(Now) -> Result<T, Failure>,
) -> Result<T, Failure> {
    let home = tempfile::tempdir().expect("temp dir");
    if has_folder {
        for folder in ["billing", "billing-2"] {
            std::fs::create_dir(home.path().join(folder)).expect("create");
        }
    }
    let (text, folder) = (settings.to_string(), home.path().to_path_buf());
    let read = move |are_there: bool| {
        assert!(are_there, "there is a work, so there were settings");
        let config = Config::parse(&text, Some(&folder));
        config.map_err(|problems| problems[0].to_string())
    };
    let t = new_engine();
    let answer = ask(Now::new(&t.engine, Arc::new(read))).await;
    answer.map_err(|failure| Failure {
        why: failure.why.replace(&*home.path().to_string_lossy(), "~"),
        ..failure
    })
}

fn now(engine: &Engine) -> Now {
    Now::new(engine, Arc::new(|_| Ok(Config::default())))
}

#[tokio::test(start_paused = true)]
async fn each_step_gets_the_story_of_now() {
    let two = Two::new().await;
    let sources = now(&two.t.engine);
    let saved = saved(Some(samples::account()));
    let before = sources.story(&saved).await.expect("a story");
    assert_eq!(before.key, key(STORY));

    two.t.fake.blank_details(true);
    let after = sources.story(&saved).await.expect("a story");
    assert_ne!(before.title, after.title);
}

/// Nobody has to wait for it.
#[tokio::test(start_paused = true)]
async fn a_story_that_is_gone_is_a_question_at_once() {
    let two = Two::new().await;
    let gone = "Jira can't find this. It may be deleted, or you may not see it.";
    two.t
        .fake
        .on_story(failing(PortError::Refused(gone.into())));
    let start = Instant::now();

    let result = now(&two.t.engine)
        .story(&saved(Some(samples::account())))
        .await;

    let text = "The story can't be read from Jira: Jira can't find this. It may be deleted, \
        or you may not see it";
    assert_eq!(result, failure(text, false));
    assert!(start.elapsed() < Duration::from_secs(1));
    // A window asks again: whoever reads it can be about to repair it.
    let unread = two.t.engine.details(key(STORY), None).await;
    assert!(!unread.expect_err("no story").is_final);
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_can_not_be_read_is_a_question_about_github() {
    let two = Two::new().await;
    let of = |account| {
        let mut saved = saved(account);
        saved.work.story = key("shop/web#12");
        saved
    };

    let gone = now(&two.t.engine)
        .story(&of(Some(samples::account())))
        .await;
    let text = "The story can't be read from GitHub: shop/web#12 doesn't exist. Look at the board \
        again";
    assert_eq!(gone, failure(text, false));

    let nobodys = "Nobody knows with which login shop/web#12 was read. Drop this work";
    let unknown = now(&two.t.engine).story(&of(None)).await;
    assert_eq!(unknown, failure(nobodys, false));
}

/// The settings say whether stories come from Jira or from GitHub, and no login changes that.
#[tokio::test(start_paused = true)]
async fn an_issue_needs_the_settings_for_issues_again() {
    let two = Two::new().await;
    let mut ours = saved(Some(JiraAccount {
        site: "github.com".into(),
        board: BoardId::of_issues(None),
        ..samples::account()
    }));
    ours.work.story = key("shop/web#12");

    let story = now(&two.t.engine).story(&ours).await;

    let text = "shop/web#12 is on GitHub, but your stories come from Jira now. Choose GitHub again \
        with \"cruisectl setup\", then go on";
    assert_eq!(story, failure(text, false));
}

/// Another site can have a story with the same key.
#[tokio::test(start_paused = true)]
async fn a_story_of_another_site_is_never_taken_for_it() {
    let two = Two::new().await;
    let sources = now(&two.t.engine);
    let ours = saved(Some(samples::account()));
    let text = "PAY-155 is a story on example.atlassian.net, but you are logged in to \
        other.atlassian.net. Log in to example.atlassian.net again, then go on";

    // Nobody has told the engine yet.
    two.edit_settings();
    assert_eq!(sources.story(&ours).await, failure(text, false));
    two.change();
    assert_eq!(sources.story(&ours).await, failure(text, false));

    assert!(sources.story(&saved(Some(other_site()))).await.is_ok());
    let nobodys = "Nobody knows on which Jira site PAY-155 is. Drop this work";
    assert_eq!(sources.story(&saved(None)).await, failure(nobodys, false));
}

#[tokio::test(start_paused = true)]
async fn another_board_or_email_on_the_same_site_changes_nothing() {
    let two = Two::new().await;
    let account = JiraAccount {
        board: BoardId::Jira(99),
        email: "other@example.com".into(),
        ..samples::account()
    };
    assert!(
        now(&two.t.engine)
            .story(&saved(Some(account)))
            .await
            .is_ok()
    );
}

#[tokio::test(start_paused = true)]
async fn a_step_waits_some_minutes_for_jira() {
    let two = Two::new().await;
    let sources = now(&two.t.engine);
    let saved = saved(Some(samples::account()));
    two.t.fake.on_story(failing(PortError::Offline));

    let away = async {
        sleep(3 * MINUTE).await;
        two.t.fake.on_story(Reply::default());
    };
    let (story, ()) = tokio::join!(sources.story(&saved), away);
    assert!(story.is_ok(), "{story:?}");

    two.t.fake.on_story(failing(PortError::Offline));
    let start = Instant::now();
    let result = sources.story(&saved).await;
    let text = "The story can't be read from Jira: You're offline";
    assert_eq!(result, failure(text, true));
    let took = start.elapsed();
    assert!(took > 4 * MINUTE && took < 10 * MINUTE, "{took:?}");
}

/// Only the user can help there.
#[tokio::test(start_paused = true)]
async fn a_story_that_the_login_may_not_read_is_a_question_at_once() {
    let two = Two::new().await;
    two.t.fake.on_story(failing(PortError::Login {
        problem: crate::ports::LoginProblem::MissingScope,
        text: "Jira refused.".into(),
    }));
    let start = Instant::now();
    let result = now(&two.t.engine)
        .story(&saved(Some(samples::account())))
        .await;
    let Err(Failure { why, again: false }) = result else {
        panic!("{result:?}");
    };
    assert!(why.contains("read:jira-work"), "{why}");
    assert!(start.elapsed() < MINUTE);
}

#[tokio::test(start_paused = true)]
async fn the_sources_keep_no_engine_alive() {
    let two = Two::new().await;
    two.t.fake.on_story(after(1));
    let sources = now(&two.t.engine);
    drop(two);
    // What still runs in the engine holds it for a moment.
    sleep(FOREVER).await;
    let ended = timeout(MINUTE, sources.story(&saved(Some(samples::account())))).await;
    assert_eq!(
        ended.expect("no wait"),
        failure("cruisectl is stopping", true)
    );
}

#[tokio::test(start_paused = true)]
async fn the_settings_of_now_say_what_an_agent_may_use() {
    let limits = "[loop]\nturns = 7\nminutes = 5\ndollars = 3\n";
    let repo = of_repo("test = \"just test\"").replace("claude", "claude: opus");

    let means = means(&format!("{limits}{repo}"), true, &saved(None)).await;

    let means = means.expect("means");
    let choice = &means.choice;
    assert_eq!(
        (choice.program, &*choice.allowed),
        (Program::Claude, &[Program::Claude][..])
    );
    assert_eq!(choice.model.as_deref(), Some("opus"));
    assert!(choice.services.is_empty() && choice.variables.is_empty());
    assert_eq!((means.turns, means.rules.step_seconds), (7, 5 * 60));
    assert_eq!(means.rules.micro_dollars, 3_000_000);
    assert_eq!(means.test.as_deref(), Some("just test"));
}

/// Each review can cost money, so the most careful folder of a repo counts.
#[tokio::test(start_paused = true)]
async fn copilot_reviews_only_what_all_folders_of_the_repo_allow() {
    let work = saved(None);
    let of =
        async |settings: &str| in_settings(settings, true, async |now| now.pr(&work).await).await;
    let first = of_repo("copilot_review = \"balanced\"");
    let second = first.replace("~/billing", "~/billing-2");
    let lite = second.replace("balanced", "lite");
    let off = second.replace("balanced", "off");
    let away = first.replace("~/billing", "~/away");
    let balanced = Some(Effort::Balanced);
    for (settings, expected) in [
        (of_repo(""), None),
        (first.clone(), balanced),
        (format!("{first}{second}"), balanced),
        (format!("{first}{lite}"), Some(Effort::Lite)),
        (format!("{lite}{first}"), Some(Effort::Lite)),
        (format!("{first}{off}"), None),
        (format!("{first}{away}"), None),
    ] {
        let means = of(&settings).await.expect("settings");
        assert_eq!(means.copilot, expected, "{settings}");
        let means = in_settings(&settings, true, async |now| {
            now.means(&work, Step::Plan).await
        });
        let rules = means.await.expect("settings").rules;
        assert_eq!(rules.copilot, expected.is_some(), "{settings}");
    }
}

/// Settings of the repo with the code, and of the one that the issue belongs to.
fn with_issues_of(agents: &str, code: &str) -> String {
    let issues = of_repo("").replace("~/billing", "~/billing-2");
    let issues = issues.replace(REPO, "shop/web");
    let issues = issues.replace("[\"claude\"]", agents);
    let of_code = of_repo("").replace("[\"claude\"]", code);
    assert!(issues.contains(agents) && of_code.contains(code));
    format!("{of_code}{issues}")
}

fn saved_issue(agent: &str) -> SavedWork {
    let mut saved = saved(None);
    saved.work.story = key("shop/web#12");
    saved.beside.agent = Some(agent.into());
    saved
}

const HERE: &str = "opencode: ollama/qwen3:8b";

/// Its text goes to the agent too, and the code can be in a repo that allows more.
#[tokio::test(start_paused = true)]
async fn an_issue_goes_only_to_agents_that_its_own_repo_allows_too() {
    let not_there = |agent: &str| {
        format!(
            "This story is an issue of shop/web, and your settings don't allow {agent} there. \
             Add it to \"agents\" of that repo too"
        )
    };
    let cloud = "opencode: ollama/qwen3:480b-cloud";
    for (of_issue, of_code, agent, refused) in [
        (r#"["claude"]"#, r#"["claude"]"#, "claude", None),
        (r#"["codex", "claude"]"#, r#"["claude"]"#, "claude", None),
        ("[]", r#"["claude"]"#, "claude", None),
        (r#"["codex"]"#, r#"["claude"]"#, "claude", Some("claude")),
        (
            r#"["claude: haiku"]"#,
            r#"["claude"]"#,
            "claude",
            Some("claude"),
        ),
        (
            r#"["claude: haiku"]"#,
            r#"["claude: opus"]"#,
            "claude",
            Some("claude: opus"),
        ),
        (
            &format!("[\"{HERE}\"]"),
            r#"["claude"]"#,
            "claude",
            Some("claude"),
        ),
        (
            &format!("[\"{HERE}\"]"),
            &format!("[\"{HERE}\"]"),
            "opencode",
            None,
        ),
        // The star stands for every model, but the others there are all on this computer.
        (
            r#"["opencode: ollama/*"]"#,
            &format!("[\"{cloud}\"]"),
            "opencode",
            Some(cloud),
        ),
    ] {
        let settings = with_issues_of(of_issue, of_code);
        let means = means(&settings, true, &saved_issue(agent)).await;
        match refused {
            None => assert!(means.is_ok(), "{settings}: {means:?}"),
            Some(shown) => assert_eq!(means, failure(&not_there(shown), false), "{settings}"),
        }
    }
}

/// Its entry can be gone, or have another name by now, and with it the limit.
#[tokio::test(start_paused = true)]
async fn an_issue_of_an_unknown_repo_goes_only_to_agents_that_every_repo_allows() {
    let mut work = saved_issue("claude");
    work.work.story = key("shop/old-web#12");
    let same = with_issues_of(r#"["claude", "codex"]"#, r#"["claude"]"#);
    assert!(means(&same, true, &work).await.is_ok());

    let other = with_issues_of(r#"["codex"]"#, r#"["claude"]"#);
    let why = means(&other, true, &work)
        .await
        .expect_err("a question")
        .why;
    let expected = "Your settings don't say which repo is shop/old-web, so its issues may only go \
        to an agent that every repo allows. claude isn't one. Add shop/old-web under [[repos]], or \
        write github = \"shop/old-web\" in its entry";
    assert_eq!(why, expected);
}

/// Whoever changes another one would wonder why nothing gets better.
#[tokio::test(start_paused = true)]
async fn the_folder_that_does_not_allow_an_agent_for_an_issue_is_named() {
    let both = r#"["claude", "codex"]"#;
    let here = format!("[\"{HERE}\"]");
    for (first, second) in [(both, r#"["codex"]"#), ("[]", &*here)] {
        let settings = with_issues_of(first, both);
        let second =
            format!("[[repos]]\npath = \"~/gone\"\ngithub = \"Shop/Web\"\nagents = {second}\n");
        let means = means(
            &format!("{settings}\n{second}"),
            true,
            &saved_issue("claude"),
        )
        .await;
        let why = means.expect_err("a question").why;
        let start = "This story is an issue of shop/web, and your settings don't allow claude in \
            its folder ";
        assert!(why.starts_with(start), "{why}");
        let end = "gone. Add it to \"agents\" there too";
        assert!(why.ends_with(end), "{why}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_review_of_an_issue_is_by_somebody_that_its_own_repo_allows() {
    let both = r#"["claude", "codex"]"#;
    for (of_issue, reviewer) in [(both, Program::Codex), (r#"["claude"]"#, Program::Claude)] {
        let settings = with_issues_of(of_issue, both);
        let means = means_for(Step::Review, &settings, true, &saved_issue("claude")).await;
        assert_eq!(means.expect("means").choice.program, reviewer, "{of_issue}");
    }

    let named = with_issues_of(r#"["claude"]"#, both);
    let named = named.replacen("[[repos]]\n", "[[repos]]\nreviewer = \"codex\"\n", 1);
    let why = means_for(Step::Review, &named, true, &saved_issue("claude")).await;
    let why = why.expect_err("a question").why;
    assert!(why.contains("don't allow codex there"), "{why}");
    assert!(
        why.ends_with("Your settings name codex as the \"reviewer\""),
        "{why}"
    );
}

/// Copilot reads the pull request, which tells about the issue.
#[tokio::test(start_paused = true)]
async fn copilot_reviews_nothing_for_an_issue_that_stays_on_this_computer() {
    for (of_issue, asks) in [("[]", true), (&*format!("[\"{HERE}\"]"), false)] {
        let settings = with_issues_of(of_issue, &format!("[\"{HERE}\"]"));
        let review = "[[repos]]\ncopilot_review = \"lite\"\n";
        let settings = settings.replacen("[[repos]]\n", review, 1);
        let work = saved_issue("opencode");
        let pr = in_settings(&settings, true, async |now| now.pr(&work).await).await;
        assert_eq!(pr.expect("means").copilot.is_some(), asks, "{of_issue}");
        let means = means(&settings, true, &work).await.expect("means");
        assert_eq!(means.rules.copilot, asks, "{of_issue}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_settings_of_now_say_what_a_pull_request_looks_like() {
    let work = saved(None);
    let of =
        async |settings: &str| in_settings(settings, true, async |now| now.pr(&work).await).await;
    let lines = "pr_title = \"{key} {title}\"\npr_template = \"docs/pr.md\"\npublic_story = true";
    let repo = of_repo(lines).replace("claude", "claude: opus");
    let expected = PrMeans {
        pattern: Some("{key} {title}".into()),
        template: Some("docs/pr.md".into()),
        public_story: true,
        hides_key: false,
        copilot: None,
        model: Some("opus".into()),
    };
    assert_eq!(of(&repo).await, Ok(expected));
    assert_eq!(of(&of_repo("")).await, Ok(PrMeans::default()));

    // Another folder of the repo says no, or could if it weren't missing right now.
    let second = repo.replace("~/billing", "~/billing-2");
    let away = repo.replace("~/billing", "~/away");
    let silent = second.replace("public_story = true", "");
    for (other, tells) in [(second, true), (silent, false), (away, false)] {
        let both = of(&format!("{repo}{other}")).await.expect("means");
        assert_eq!(both.public_story, tells, "{other}");
    }
}

/// Also one that is missing right now, whose settings can still be read.
#[tokio::test(start_paused = true)]
async fn one_folder_of_a_repo_is_enough_to_leave_out_the_keys() {
    let work = saved(None);
    let of =
        async |settings: &str| in_settings(settings, true, async |now| now.pr(&work).await).await;
    let (tells, hides) = (of_repo(""), of_repo("story_key = false"));
    let of_second = |repo: &str, folder: &str| repo.replace("~/billing", folder);
    for (settings, expected) in [
        (tells.clone(), false),
        (hides.clone(), true),
        (format!("{tells}{}", of_second(&hides, "~/billing-2")), true),
        (format!("{tells}{}", of_second(&hides, "~/away")), true),
        (format!("{tells}{}", of_second(&tells, "~/away")), false),
    ] {
        let means = of(&settings).await.expect("means");
        assert_eq!(means.hides_key, expected, "{settings}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_settings_of_now_name_the_ais_of_the_user() {
    let of = async |settings: &str| {
        in_settings(settings, true, async |now| now.ai_reviewers().await).await
    };
    let named = format!("[github]\nai_reviewers = [\"helper\"]\n{}", of_repo(""));
    assert_eq!(of(&named).await, Ok(vec!["helper".into()]));
    assert_eq!(of(&of_repo("")).await, Ok(Vec::new()));
}

/// The form shows the user those of the folder for the project of the story.
#[tokio::test(start_paused = true)]
async fn of_two_folders_of_a_repo_the_one_for_the_story_says_what_counts() {
    let first = of_repo("test = \"first\"\npr_title = \"first {title}\"");
    let second = of_repo("test = \"second\"\npr_title = \"second {title}\"");
    let second = second.replace("~/billing", "~/billing-2");
    let work = saved(None);
    for (projects, expected) in [
        (["OPS", "PAY"], "second"),
        (["PAY", "PAY"], "first"),
        (["OPS", "OPS"], "first"),
    ] {
        let [one, two] = projects.map(|project| format!("jira_projects = [\"{project}\"]\n"));
        let both = format!("{first}{one}{second}{two}");
        let found = means(&both, true, &work).await.expect("means");
        assert_eq!(found.test.as_deref(), Some(expected), "{projects:?}");
        let pr = in_settings(&both, true, async |now| now.pr(&work).await).await;
        let pattern = pr.expect("means").pattern;
        assert_eq!(pattern, Some(format!("{expected} {{title}}")));
    }
}

/// The type of the pull request follows it.
#[tokio::test(start_paused = true)]
async fn the_kind_of_a_story_is_known_from_the_board() {
    let Two { t, .. } = Two::new().await;
    let board = t.now();
    let mut stories = board.stories.iter();
    let story = stories.find(|it| it.key == key(STORY)).expect("a story");
    let sources = now(&t.engine);
    let ours = saved(board.account.clone());
    assert_eq!(sources.kind(&ours).await, Ok(story.kind.clone()));

    let start = Instant::now();
    let mut gone = ours.clone();
    gone.work.story = key("PAY-9999");
    for nowhere in [gone, saved(Some(other_site())), saved(None)] {
        assert_eq!(sources.kind(&nowhere).await, Ok(String::new()));
    }
    assert!(start.elapsed() < Duration::from_secs(1));
}

/// A bug that somebody has moved to another board is still a bug.
#[tokio::test(start_paused = true)]
async fn a_story_that_left_the_board_keeps_the_kind_it_was_handed_over_with() {
    let Two { t, .. } = Two::new().await;
    let sources = now(&t.engine);
    let with_kind = |account| {
        let mut saved = saved(account);
        saved.beside.kind = Some("Bug".into());
        saved
    };
    let mut gone = with_kind(t.now().account.clone());
    gone.work.story = key("PAY-9999");
    for nowhere in [gone, with_kind(Some(other_site())), with_kind(None)] {
        assert_eq!(sources.kind(&nowhere).await, Ok("Bug".into()));
    }
}

#[tokio::test(start_paused = true)]
async fn a_kind_that_was_changed_in_jira_wins_over_the_saved_one() {
    let Two { t, .. } = Two::new().await;
    let board = t.now();
    let mut stories = board.stories.iter();
    let story = stories.find(|it| it.key == key(STORY)).expect("a story");
    let mut ours = saved(board.account.clone());
    ours.beside.kind = Some("Something else".into());

    let kind = now(&t.engine).kind(&ours).await;

    assert_eq!(kind, Ok(story.kind.clone()));
}

/// The board of now can still say something else, so it's worth a wait. But nobody is
/// asked about what is known.
#[tokio::test(start_paused = true)]
async fn without_a_board_the_saved_kind_counts_only_after_a_wait() {
    let t = new_engine();
    let sources = now(&t.engine);
    let mut ours = saved(Some(samples::account()));
    ours.beside.kind = Some("Bug".into());

    assert_eq!(sources.kind(&ours).await, Ok("Bug".into()));

    let later = async {
        sleep(MINUTE).await;
        t.engine.sync().await;
    };
    let (kind, ()) = tokio::join!(sources.kind(&ours), later);
    let board = t.now();
    let mut stories = board.stories.iter();
    let story = stories.find(|it| it.key == key(STORY)).expect("a story");
    assert_ne!(story.kind, "Bug");
    assert_eq!(kind, Ok(story.kind.clone()));
}

/// Right after a start, with a new cache. A bug would become a new feature.
#[tokio::test(start_paused = true)]
async fn nobody_guesses_the_kind_of_a_story_before_the_board_is_there() {
    let t = new_engine();
    let sources = now(&t.engine);
    let ours = saved(Some(samples::account()));

    let later = async {
        sleep(3 * MINUTE).await;
        t.engine.sync().await;
    };
    let (kind, ()) = tokio::join!(sources.kind(&ours), later);

    let board = t.now();
    let mut stories = board.stories.iter();
    let story = stories.find(|it| it.key == key(STORY)).expect("a story");
    assert_eq!(kind, Ok(story.kind.clone()));
}

#[tokio::test(start_paused = true)]
async fn a_board_that_never_comes_is_no_reason_to_guess() {
    let t = new_engine();
    let start = Instant::now();

    let mut ours = saved(Some(samples::account()));
    // As if the board had said nothing at the handover either.
    ours.beside.kind = Some(String::new());
    let kind = now(&t.engine).kind(&ours).await;

    let text = "Jira hasn't told the type of the story yet. Check your connection and your login \
        to Jira";
    assert_eq!(kind, failure(text, true));
    let question = Need::StepFailed {
        step: Step::Commit,
        why: kind.expect_err("a reason").why,
    };
    let question = question.to_string();
    assert!(question.contains(text), "cut off: {question}");
    let took = start.elapsed();
    assert!(took > 4 * MINUTE && took < 10 * MINUTE, "{took:?}");

    ours.work.story = key("shop/web#12");
    let kind = now(&t.engine).kind(&ours).await;
    assert_eq!(kind, failure(&text.replace("Jira", "GitHub"), true));
}

#[tokio::test(start_paused = true)]
async fn whoever_waits_for_the_board_keeps_no_engine_alive() {
    let t = new_engine();
    let sources = now(&t.engine);
    let ours = saved(Some(samples::account()));
    let end = async {
        sleep(MINUTE).await;
        drop(t);
    };
    let (kind, ()) = tokio::join!(timeout(2 * MINUTE, sources.kind(&ours)), end);
    assert_eq!(
        kind.expect("no wait"),
        failure("cruisectl is stopping", true)
    );
}

#[tokio::test(start_paused = true)]
async fn a_work_of_opencode_runs_in_opencode() {
    let model = "anthropic/claude-sonnet-5";
    let repo = of_repo("").replace("\"claude\"", &format!("\"claude\", \"opencode: {model}\""));
    let mut saved = saved(None);
    saved.beside.agent = Some("opencode".into());

    let choice = means(&repo, true, &saved).await.expect("means").choice;

    assert_eq!(choice.program, Program::OpenCode);
    assert_eq!(choice.allowed, [Program::OpenCode]);
    assert_eq!(choice.model.as_deref(), Some(model));
}

#[tokio::test(start_paused = true)]
async fn another_program_that_the_settings_allow_does_the_review() {
    let model = "anthropic/claude-sonnet-5";
    let repo = of_repo("").replace("\"claude\"", &format!("\"claude\", \"opencode: {model}\""));

    for step in [Step::Agree, Step::Review] {
        let means = means_for(step, &repo, true, &saved(None)).await;

        let choice = means.expect("means").choice;
        assert_eq!(choice.program, Program::OpenCode);
        assert_eq!(choice.allowed, [Program::OpenCode]);
        assert_eq!(choice.model.as_deref(), Some(model));
    }
    let writes = means_for(Step::Reply, &repo, true, &saved(None)).await;
    assert_eq!(writes.expect("means").choice.program, Program::Claude);

    // Its own program would be allowed.
    let unclear = repo.replace(&format!(": {model}"), "") + "reviewer = \"opencode\"\n";
    let refused = means_for(Step::Review, &unclear, true, &saved(None)).await;
    let refused = refused.expect_err("nobody else gets the code");
    assert!(refused.why.contains("no single model of opencode") && !refused.again);
}

/// The form has said that no AI service gets the code. A folder can come back later, or the
/// user can allow another agent for something else.
#[tokio::test(start_paused = true)]
async fn a_story_for_models_on_this_computer_goes_to_nobody_else() {
    let agents = |agents: &str| of_repo("").replace("\"claude\"", agents);
    let local = agents("\"opencode: ollama/qwen3:8b\"");
    let and_claude = agents("\"opencode: ollama/qwen3:8b\", \"claude: opus\"");
    let online = agents("\"opencode: anthropic/claude-sonnet-5\"");
    let mut promised = saved(None);
    promised.beside.agent = Some("opencode".into());
    promised.beside.only_here = true;
    let mut free = promised.clone();
    free.beside.only_here = false;

    for step in [
        Step::Readiness,
        Step::Plan,
        Step::Agree,
        Step::Reply,
        Step::Build,
        Step::Fix,
        Step::Review,
    ] {
        let found = means_for(step, &local, true, &promised).await;
        let model = found.expect("it stays here").choice.model;
        assert_eq!(model.as_deref(), Some("ollama/qwen3:8b"));
        let refused = means_for(step, &online, true, &promised).await;
        let refused = refused.expect_err("another place");
        assert!(!refused.again && refused.why.contains("OpenCode, model anthropic/"));
        assert!(means_for(step, &online, true, &free).await.is_ok());
    }
    assert!(means(&and_claude, true, &promised).await.is_ok());
    let why = "You handed this story over while only models on this computer would get your code. \
        By your settings of now, Claude Code, model opus would get it too. Change that in your \
        settings, or drop this work and hand the story over again";
    let review = means_for(Step::Review, &and_claude, true, &promised).await;
    assert_eq!(review, failure(why, false));
    let review = means_for(Step::Review, &and_claude, true, &free).await;
    assert_eq!(review.expect("allowed").choice.program, Program::Claude);

    let copilot = local + "copilot_review = \"lite\"\n";
    for (work, expected) in [(&promised, None), (&free, Some(Effort::Lite))] {
        let of = async |now: Now| now.pr(work).await;
        let of_pr = in_settings(&copilot, true, of).await.expect("settings");
        assert_eq!(of_pr.copilot, expected);
        let rules = means(&copilot, true, work).await.expect("settings").rules;
        assert_eq!(rules.copilot, expected.is_some());
    }
}

/// The user can have changed them hours after they handed the story over.
#[tokio::test(start_paused = true)]
async fn an_agent_that_the_settings_do_not_allow_any_more_gets_nothing() {
    let claude = saved(None);
    let copilot = of_repo("").replace("claude", "copilot");
    let refusal =
        "Your settings don't allow claude in shop/billing-api. Add it to \"agents\" there";
    assert_eq!(
        means(&copilot, true, &claude).await,
        failure(refusal, false)
    );

    let gone = "Your settings have no repo shop/billing-api any more, or its folder is missing. \
        Bring it back, or drop this work";
    assert_eq!(means("", true, &claude).await, failure(gone, false));

    let away = means(&of_repo(""), false, &claude)
        .await
        .expect_err("no folder");
    assert!(away.why.contains("Connect its disk"), "{away:?}");
    assert!(away.again);

    let broken = means("agents = 1", true, &claude)
        .await
        .expect_err("broken");
    assert!(broken.why.contains("line 1") && broken.again, "{broken:?}");

    let mut nobody = saved(None);
    nobody.beside.agent = None;
    let text = "Nobody knows which agent has this work. Drop it, and hand the story over again";
    assert_eq!(
        means(&of_repo(""), true, &nobody).await,
        failure(text, false)
    );
}

/// The one for the project of the story is on a disk that isn't connected.
#[tokio::test(start_paused = true)]
async fn settings_of_another_folder_never_count_for_a_missing_one() {
    let first = of_repo("pr_title = \"first {title}\"\njira_projects = [\"OPS\"]");
    let away =
        of_repo("test = \"second\"\njira_projects = [\"PAY\"]").replace("~/billing", "~/away");
    let both = format!("{first}{away}");
    let missing = means(&both, true, &saved(None)).await;
    let missing = missing.expect_err("it goes on with the other folder");
    assert!(
        missing
            .why
            .contains("The folder ~/away of shop/billing-api is missing"),
        "{missing:?}"
    );
    assert!(missing.again, "the disk can be there the next time");
    // The one that is named has to be the one that matters.
    let another = of_repo("jira_projects = [\"QA\"]").replace("~/billing", "~/another");
    let missing = means(&format!("{first}{another}{away}"), true, &saved(None)).await;
    let missing = missing.expect_err("it goes on with the other folder");
    assert!(missing.why.contains("The folder ~/away "), "{missing:?}");
    // A missing folder of another repo is no reason.
    let elsewhere = away.replace("shop/billing-api", "shop/other");
    let found = means(&format!("{first}{elsewhere}"), true, &saved(None)).await;
    assert!(found.is_ok(), "{found:?}");

    // Without the project of the story, a missing one changes nothing.
    for (first, away) in [("PAY", "PAY"), ("OPS", "QA")] {
        let first = of_repo(&format!("test = \"first\"\njira_projects = [\"{first}\"]"));
        let away = of_repo(&format!("jira_projects = [\"{away}\"]")).replace("~/billing", "~/away");
        for both in [format!("{first}{away}"), format!("{away}{first}")] {
            let found = means(&both, true, &saved(None)).await.expect("means");
            assert_eq!(found.test.as_deref(), Some("first"), "{both}");
        }
    }
}

/// Another site can have a story with the same key.
#[tokio::test(start_paused = true)]
async fn criteria_of_a_story_that_the_board_does_not_have_are_not_known() {
    let Two { t, .. } = Two::new().await;
    let sources = now(&t.engine);
    let ours = saved(t.now().account.clone());
    assert!(sources.criteria(&ours).await.is_ok());

    let mut gone = ours.clone();
    gone.work.story = key("PAY-9999");
    for nowhere in [gone, saved(Some(other_site())), saved(None)] {
        let why = sources.criteria(&nowhere).await;
        let expected =
            "The story isn't on this board now, so nobody knows its acceptance criteria.";
        assert_eq!(why, Err(expected.into()));
    }
}

/// With nobody logged in to Jira, and a Jira that would refuse.
#[tokio::test(start_paused = true)]
async fn a_work_without_a_story_asks_no_service() {
    let two = Two::new().await;
    two.t.fake.on_story(failing(PortError::Offline));
    let sources = now(&two.t.engine);
    let mut saved = saved(None);
    saved.work.story = OwnTaskKind::TidyUp.key(Uuid::nil());
    let task = own_task();
    saved.beside.own_task = Some(Box::new(task.clone()));
    let start = Instant::now();

    let story = sources.story(&saved).await.expect("a task");
    assert_eq!(*story, task.details(&saved.work.story));
    assert_eq!(sources.criteria(&saved).await, Ok(story.criteria));
    assert_eq!(sources.kind(&saved).await, Ok("Chore".into()));
    assert!(start.elapsed() < Duration::from_secs(1));
}

/// The user hears that, and not that they should log in to Jira.
#[tokio::test(start_paused = true)]
async fn a_task_that_is_lost_is_a_question_at_once() {
    let two = Two::new().await;
    let sources = now(&two.t.engine);
    let mut saved = saved(Some(samples::account()));
    saved.work.story = OwnTaskKind::Rule.key(Uuid::nil());
    let start = Instant::now();

    let why = "What this work is about can't be read any more. Drop it";
    assert_eq!(sources.story(&saved).await, failure(why, false));
    assert_eq!(sources.criteria(&saved).await, Err(format!("{why}.")));
    assert!(start.elapsed() < Duration::from_secs(1));
}

/// A story stays one, whatever is saved beside it.
#[tokio::test(start_paused = true)]
async fn the_key_tells_whether_there_is_a_story() {
    let two = Two::new().await;
    let mut saved = saved(Some(samples::account()));
    saved.beside.own_task = Some(Box::new(own_task()));

    let story = now(&two.t.engine).story(&saved).await.expect("a story");

    assert_eq!(story.key, key(STORY));
    assert_ne!(story.title, own_task().title());
}

/// Its subtasks and links are of PAY.
#[tokio::test(start_paused = true)]
async fn an_agent_gets_no_titles_of_stories_that_it_may_not_read() {
    let two = Two::new().await;
    let mut saved = saved(Some(samples::account()));
    saved.work.story = key("OPS-4");
    *two.t.fake.issue.lock().expect("lock") = Some((key("OPS-4"), key("PAY-142")));
    let story_with = async |settings: String| {
        let read = move |_| Config::parse(&settings, None).map_err(|all| all[0].to_string());
        let story = Now::new(&two.t.engine, Arc::new(read)).story(&saved).await;
        story.map(|story| {
            let all = story.subtasks.iter().chain(&story.links);
            let titles = all.map(|one| one.title.is_empty()).collect::<Vec<_>>();
            assert_eq!(titles.len(), 4);
            titles
        })
    };
    let settings = |ours: &str, theirs: &str| {
        format!(
            "[[repos]]\npath = \"/ops\"\ngithub = \"{REPO}\"\nagents = [{ours}]\n\
             [[repos]]\npath = \"/pay\"\njira_projects = [\"PAY\"]\nagents = [{theirs}]\n"
        )
    };

    let claude = "\"claude\"";
    assert_eq!(
        story_with(settings(claude, claude)).await,
        Ok(vec![false; 4])
    );
    assert_eq!(
        story_with(settings(claude, "\"codex\"")).await,
        Ok(vec![true; 4])
    );
    // A reviewer could be the other one.
    let both = "\"claude\", \"codex\"";
    assert_eq!(story_with(settings(both, claude)).await, Ok(vec![true; 4]));
    // Nobody knows who may read what.
    let wrong = story_with("wrong".into()).await.expect_err("a mistake");
    assert!(wrong.again, "{wrong:?}");
}

/// It was OPS-900 at the handover and is PAY-142 now, as its links are of PAY.
#[tokio::test(start_paused = true)]
async fn the_titles_beside_a_story_that_moved_need_the_limits_of_their_project() {
    for (theirs, is_told) in [("claude", true), ("codex", false)] {
        let two = Two::new().await;
        let mut saved = saved(Some(samples::account()));
        saved.work.story = key("OPS-900");
        let moved = Some((key("OPS-900"), key("PAY-142")));
        *two.t.fake.new_key.lock().expect("lock") = moved;
        let settings = format!(
            "[[repos]]\npath = \"/ops\"\ngithub = \"{REPO}\"\njira_projects = [\"OPS\"]\n\
             agents = [\"claude\"]\n\
             [[repos]]\npath = \"/pay\"\njira_projects = [\"PAY\"]\nagents = [\"{theirs}\"]\n"
        );
        let read = move |_| Config::parse(&settings, None).map_err(|all| all[0].to_string());

        let story = Now::new(&two.t.engine, Arc::new(read)).story(&saved).await;

        let story = story.expect("a story");
        let mut all = story.links.iter().chain(&story.subtasks);
        assert!(all.all(|one| one.title.is_empty() != is_told), "{story:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_settings_say_whether_an_agent_may_still_get_a_title() {
    let two = Two::new().await;
    let saved = saved(Some(samples::account()));
    let ask = async |theirs: &str, projects: &[&str]| {
        let settings = format!(
            "[[repos]]\npath = \"/pay\"\ngithub = \"{REPO}\"\nagents = [\"claude\"]\n\
             [[repos]]\npath = \"/ops\"\njira_projects = [\"OPS\"]\nagents = [\"{theirs}\"]\n"
        );
        let read = move |_| Config::parse(&settings, None).map_err(|all| all[0].to_string());
        let projects: Vec<_> = projects.iter().map(|one| String::from(*one)).collect();
        let now = Now::new(&two.t.engine, Arc::new(read));
        now.may_tell(&saved, &projects).await
    };

    assert_eq!(ask("claude", &["OPS"]).await, Ok(true));
    assert_eq!(ask("codex", &["OPS"]).await, Ok(false));
    assert_eq!(ask("claude", &["OPS", "NEW"]).await, Ok(false));
    assert_eq!(ask("codex", &[]).await, Ok(true));
}

/// It is an issue of shop/web at the handover and of shop/new-web now.
#[tokio::test(start_paused = true)]
async fn an_issue_that_moved_needs_what_its_new_repo_allows() {
    let story_with = async |new: &str| {
        let two = Two::new().await;
        let moved = key("shop/new-web#3");
        *two.t.fake.new_key.lock().expect("lock") = Some((key("shop/web#12"), moved.clone()));
        *two.t.fake.issue.lock().expect("lock") = Some((moved, key("PAY-142")));
        let settings = format!(
            "{}[[repos]]\npath = \"/new-web\"\ngithub = \"shop/new-web\"\nagents = {new}\n",
            with_issues_of(r#"["claude"]"#, r#"["claude"]"#)
        );
        let home = tempfile::tempdir().expect("temp dir");
        std::fs::create_dir(home.path().join("billing")).expect("create");
        let folder = home.path().to_path_buf();
        let read = move |_| {
            let config = Config::parse(&settings, Some(&folder));
            config.map_err(|all| all[0].to_string())
        };
        let mut saved = saved_issue("claude");
        saved.beside.account = Some(samples::account());
        let story = Now::new(&two.t.engine, Arc::new(read)).story(&saved).await;
        story.map(|story| story.key)
    };

    assert_eq!(story_with(r#"["claude"]"#).await, Ok(key("shop/new-web#3")));
    let refused = story_with(r#"["codex"]"#).await.expect_err("a question");
    let start = "shop/web#12 is shop/new-web#3 by now. This story is an issue of shop/new-web, and \
        your settings don't allow claude there";
    assert!(refused.why.starts_with(start), "{refused:?}");
    assert!(!refused.again);
}
