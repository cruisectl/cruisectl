//! What has to be true before an agent gets a story.

use serde_json::json;

use super::*;
use crate::domain::samples::account_on_github;
use crate::domain::work::{OwnWords, Telling};
use crate::engine::works::Book;
use crate::ports::AccountNow;

const OTHER_OFFER: &str = "Something on the form is different by now, so no agent has begun. Close it and press s to see it again.";

#[tokio::test(start_paused = true)]
async fn a_story_that_is_handed_over_is_shown_and_built() {
    let office = Office::open(Plan::default()).await;

    office.begin().await;

    let [work] = &office.works()[..] else {
        panic!("one work");
    };
    assert_eq!((&work.story, &*work.repo), (&key(STORY), REPO));
    assert_eq!(work.account, office.t.now().account);
    assert_eq!(work.agent.as_deref(), Some("claude"));
    // Nobody has told whether the repo is public.
    assert_eq!(work.branch, "feat/PAY-155");

    let work = office.until_phase(Phase::Clean).await;
    assert!(work.pr.is_some());
    let list = crate::domain::work_list(&office.t.now());
    let reasons = list.needs_you.iter().map(|item| &*item.reason);
    assert!(
        reasons
            .into_iter()
            .any(|reason| reason == "ready for the team")
    );
}

/// The story can leave the board before its pull request gets its title.
#[tokio::test(start_paused = true)]
async fn a_work_knows_the_kind_of_its_story_from_the_start() {
    let office = Office::open(Plan::default()).await;
    let board = office.t.now();
    let mut stories = board.stories.iter();
    let story = stories.find(|it| it.key == key(STORY)).expect("a story");
    assert!(!story.kind.is_empty());

    office.begin().await;

    let book: StoreBook = office.t.engine.book();
    let saved = book.works().await.expect("works").items;
    assert_eq!(saved[0].beside.kind.as_ref(), Some(&story.kind));
}

#[tokio::test(start_paused = true)]
async fn a_work_knows_what_the_user_told_its_agent() {
    let words = |text: &str| serde_json::from_value(json!(text)).expect("words");
    for (sent, saved) in [
        (None, None),
        (
            Some(words("Only Visa.\n\u{202e}No form. ")),
            Some("Only Visa.\nNo form."),
        ),
        (Some(words(" \u{1b}\n")), None),
    ] {
        let office = Office::open(Plan::default()).await;
        let order = HandOver {
            words: sent,
            ..office.handing_over()
        };

        let outcome = office
            .t
            .engine
            .work(WorkRequest::Start(Box::new(order)))
            .await;

        assert_eq!(outcome, done(&format!("{STORY} is handed to claude.")));
        let book: StoreBook = office.t.engine.book();
        let works = book.works().await.expect("works").items;
        let known = works[0].beside.words.as_ref().map(OwnWords::as_str);
        assert_eq!(known, saved);
    }
}

#[tokio::test(start_paused = true)]
async fn a_work_remembers_that_its_code_stays_on_this_computer() {
    for only_here in [true, false] {
        let office = Office::open(Plan::default()).await;
        // As if the user had switched it on afterwards.
        office.set(Ok("copilot_review = \"lite\""));
        let order = HandOver {
            only_here,
            asks_copilot: true,
            ..office.handing_over()
        };

        office
            .t
            .engine
            .work(WorkRequest::Start(Box::new(order)))
            .await;

        let book: StoreBook = office.t.engine.book();
        let works = book.works().await.expect("works").items;
        assert_eq!(works[0].beside.only_here, only_here);
        // Then the user can't have Copilot asked either.
        assert_eq!(office.works()[0].copilot.is_none(), only_here);
    }
}

/// The handover of an issue of `shop/web` whose code is in the usual repo. The settings allow
/// only this model on this computer there, and these agents for the issue.
async fn hand_over_issue(of_issue: &str, asks_copilot: bool) -> (Office, ActionOutcome) {
    let office = Office::open(Plan::default()).await;
    *office.t.fake.is_public.lock().expect("lock") = Some(false);
    let here = "ollama/qwen3:8b";
    let agents = format!("[\"opencode: {here}\"]");
    let of_code = of_repo("copilot_review = \"lite\"").replace("[\"claude\"]", &agents);
    let web = "[[repos]]\npath = \"~/web\"\ngithub = \"shop/web\"";
    let settings = format!("{of_code}{web}\nagents = {of_issue}\n");
    *office.settings.lock().expect("no panic") = Ok(settings);
    let issue = "shop/web#12";
    office.t.engine.change(|state| {
        let mut stories = state.board.stories.iter();
        let other = stories.find(|story| story.key == key(STORY));
        let other = other.expect("the story").clone();
        let key = key(issue);
        state.board.stories.push(Story { key, ..other });
    });
    let order = HandOver {
        agent: Some("opencode".into()),
        model: Some(here.into()),
        reviewer: Reviewer {
            id: "opencode".into(),
            name: "OpenCode".into(),
            model: Some(here.into()),
        },
        asks_copilot,
        ..office.handing_over_of(issue)
    };
    let request = WorkRequest::Start(Box::new(order));
    let outcome = office.t.engine.work(request).await;
    (office, outcome)
}

/// Its own repo can be stricter than the one with the code.
#[tokio::test(start_paused = true)]
async fn an_issue_is_handed_over_only_to_an_agent_that_its_own_repo_allows() {
    let (office, refused) = hand_over_issue("[\"claude\"]", true).await;
    let why = "This story is an issue of shop/web, and your settings don't allow opencode: \
               ollama/qwen3:8b there. Add it to \"agents\" of that repo too.";
    assert_eq!(refused, ActionOutcome::Failed(why.into()));
    assert!(office.works().is_empty());
}

/// The user hears it for the repo of the issue, so it has to hold wherever the code is.
#[tokio::test(start_paused = true)]
async fn a_work_for_an_issue_that_stays_here_remembers_that() {
    for (of_issue, stays) in [("[]", false), ("[\"opencode: ollama/*\"]", true)] {
        let (office, outcome) = hand_over_issue(of_issue, !stays).await;
        assert_eq!(outcome, done("shop/web#12 is handed to opencode."));
        let book: StoreBook = office.t.engine.book();
        let works = book.works().await.expect("works").items;
        assert_eq!(works[0].beside.only_here, stays, "{of_issue}");
        assert_eq!(office.works()[0].copilot.is_none(), stays, "{of_issue}");
    }
}

/// Otherwise the work would wait again and again for a review that is never asked for.
#[tokio::test(start_paused = true)]
async fn copilot_is_off_once_the_repo_of_the_issue_allows_only_this_computer() {
    let (office, outcome) = hand_over_issue("[]", true).await;
    assert_eq!(outcome, done("shop/web#12 is handed to opencode."));
    assert!(office.works()[0].copilot.is_some());

    {
        let mut settings = office.settings.lock().expect("no panic");
        let now = settings.clone().expect("settings");
        *settings = Ok(now.replace("agents = []", "agents = [\"opencode: ollama/*\"]"));
    }
    sleep(Duration::from_secs(600)).await;

    assert_eq!(office.works()[0].copilot, None);
}

/// The settings can change later, and the story goes on as it began.
#[tokio::test(start_paused = true)]
async fn a_work_remembers_whether_its_checks_are_planned() {
    for (setting, skips_checks) in [("", false), ("plan_checks = false", true)] {
        let office = Office::open(Plan::default()).await;
        office.set(Ok(setting));

        office.begin().await;

        let book: StoreBook = office.t.engine.book();
        let works = book.works().await.expect("works").items;
        assert_eq!(works[0].beside.skips_checks, skips_checks, "{setting}");
    }
}

/// The form never sends so many.
#[tokio::test(start_paused = true)]
async fn nothing_begins_with_words_that_are_too_long() {
    let office = Office::open(Plan::default()).await;
    let text = "x".repeat(OwnWords::MOST + 1);
    let order = HandOver {
        words: Some(serde_json::from_value(json!(text)).expect("words")),
        ..office.handing_over()
    };

    let outcome = office
        .t
        .engine
        .work(WorkRequest::Start(Box::new(order)))
        .await;

    let why = "What you tell the agent has at most 10,000 characters. Make it shorter.";
    assert_eq!(outcome, ActionOutcome::Failed(why.into()));
    assert_eq!(office.works(), []);
}

/// Everybody can write one, and nobody would look at what the agent does with it.
#[tokio::test(start_paused = true)]
async fn an_issue_can_not_be_handed_over() {
    let office = Office::open(Plan::default()).await;
    let order = office.handing_over();
    let on_github = AccountNow::Known(account_on_github());
    office.t.engine.lock().note_service(&on_github);

    let outcome = office
        .t
        .engine
        .work(WorkRequest::Start(Box::new(order)))
        .await;

    let why = "cruisectl can't start agents for issues yet.";
    assert_eq!(outcome, ActionOutcome::Failed(why.into()));
    assert_eq!(office.works(), []);
}

/// Everybody can read the name of a branch in a public repo.
#[tokio::test(start_paused = true)]
async fn a_public_branch_does_not_tell_the_title_of_the_story() {
    let pattern = "branch = \"{type}/{key}-{title}\"";
    for (settings, is_public, tells) in [
        (pattern, Some(true), false),
        (pattern, None, false),
        (pattern, Some(false), true),
        ("public_story = true", Some(true), true),
        ("branch = \"{title}\"", Some(true), false),
    ] {
        let office = Office::open(Plan::default()).await;
        *office.t.fake.is_public.lock().expect("lock") = is_public;
        office.set(Ok(settings));

        office.begin().await;

        let branch = office.works()[0].branch.clone();
        if tells {
            assert!(branch.starts_with("feat/PAY-155-"), "{branch}");
        } else {
            assert_eq!(branch, "feat/PAY-155", "{settings}");
        }
    }
}

/// The name of a private repo can be a secret too.
#[tokio::test(start_paused = true)]
async fn a_branch_tells_of_an_issue_only_what_everybody_can_read_anyway() {
    let web = ["shop/web".to_string()];
    for (settings, is_public, open, issue, telling) in [
        (
            "",
            Some(true),
            &[][..],
            "shop/billing-api#12",
            Telling::Issue,
        ),
        ("", None, &[], "shop/billing-api#12", Telling::Issue),
        ("", Some(true), &web, "shop/web#12", Telling::Issue),
        ("", None, &web, "shop/web#12", Telling::Issue),
        ("", None, &[], "shop/web#12", Telling::Nothing),
        ("", Some(false), &[], "shop/web#12", Telling::All),
        (
            "public_story = true",
            None,
            &[],
            "shop/web#12",
            Telling::All,
        ),
        ("", None, &[], STORY, Telling::Key),
    ] {
        let office = Office::open(Plan::default()).await;
        *office.t.fake.is_public.lock().expect("lock") = is_public;
        *office.t.fake.public_repos.lock().expect("lock") = open.to_vec();
        let config = Config::parse(&of_repo(settings), Some(office.home.path())).expect("settings");

        let found = office
            .t
            .engine
            .telling_in(&config, &key(issue), &[REPO])
            .await;

        assert_eq!(
            found[REPO], telling,
            "{settings} {is_public:?} {open:?} {issue}"
        );
    }
}

/// Without an answer of GitHub, the repo counts as public.
#[tokio::test(start_paused = true)]
async fn a_story_does_not_wait_long_for_github() {
    let office = Office::open(Plan::default()).await;
    *office.t.fake.is_public.lock().expect("lock") = Some(false);
    *office.t.fake.about_takes.lock().expect("lock") = Duration::from_secs(60 * 60);
    office.set(Ok("branch = \"{type}/{key}-{title}\""));
    let began = tokio::time::Instant::now();

    office.begin().await;

    assert!(began.elapsed() < Duration::from_secs(15));
    assert_eq!(office.works()[0].branch, "feat/PAY-155");
}

/// An agent may only do what the user has seen and allowed.
#[tokio::test(start_paused = true)]
async fn nothing_begins_if_something_is_in_the_way() {
    let office = Office::open(Plan::default()).await;
    let right = office.handing_over();
    let cases = [
        (
            HandOver {
                account: Some(crate::domain::samples::account()),
                ..right.clone()
            },
            "The account changed, so no agent has begun. Close the form and press s to see it again.",
        ),
        (
            HandOver {
                me: Some("somebody".into()),
                ..right.clone()
            },
            "You are logged in to GitHub as somebody else now. Look at it again first.",
        ),
        (
            HandOver {
                story: key("PAY-1"),
                ..right.clone()
            },
            "Can't find PAY-1 on your board. Look for it in Jira.",
        ),
        (
            HandOver {
                repo: "shop/other".into(),
                ..right.clone()
            },
            "Your settings have no repo shop/other. Add it with the agents that may see its code.",
        ),
        (
            HandOver {
                agent: Some("copilot".into()),
                ..right.clone()
            },
            "Your settings don't allow copilot in shop/billing-api. Add it to \"agents\" there.",
        ),
        (
            HandOver {
                model: Some("opus".into()),
                ..right.clone()
            },
            OTHER_OFFER,
        ),
        (
            HandOver {
                branch: "feat/PAY-155-title".into(),
                ..right.clone()
            },
            OTHER_OFFER,
        ),
        (
            HandOver {
                reviewer: Reviewer {
                    model: Some("opus".into()),
                    ..right.reviewer.clone()
                },
                ..right.clone()
            },
            OTHER_OFFER,
        ),
        (
            HandOver {
                asks_copilot: true,
                ..right.clone()
            },
            OTHER_OFFER,
        ),
        (
            HandOver {
                prepare: Preparing {
                    setup: Some("npm ci".into()),
                    ..Preparing::default()
                },
                ..right.clone()
            },
            OTHER_OFFER,
        ),
    ];
    for (wrong, text) in cases {
        let outcome = office
            .t
            .engine
            .work(WorkRequest::Start(Box::new(wrong)))
            .await;
        assert_eq!(outcome, failed(text));
    }

    office.set(Ok("agents = []"));
    let broken = office
        .t
        .engine
        .work(WorkRequest::Start(Box::new(right.clone())))
        .await;
    assert!(
        matches!(&broken, Failed(why) if why.contains("line ")),
        "{broken:?}"
    );
    assert_eq!(office.works(), []);
    assert_eq!(office.world.truth().runs, []);
}

#[tokio::test(start_paused = true)]
async fn with_several_agents_the_settings_have_to_name_one() {
    let office = Office::open(Plan::default()).await;
    let several = |rest: &str| of_repo(rest).replace("[\"claude\"]", "[\"copilot\", \"claude\"]");
    *office.settings.lock().expect("no panic") = Ok(several(""));
    let request = || WorkRequest::Start(Box::new(office.handing_over()));
    let text = "Your settings allow several agents in shop/billing-api. Name one there, like \
        agent = \"claude\".";
    assert_eq!(office.t.engine.work(request()).await, failed(text));

    *office.settings.lock().expect("no panic") = Ok(several("agent = \"claude\""));
    office.begin().await;
}

/// Otherwise the first step would stop with it, maybe much later.
#[tokio::test(start_paused = true)]
async fn a_story_is_not_handed_over_where_a_company_stops_its_agent() {
    let office = Office::open(Plan {
        company_stops: Some(Program::Claude),
        ..Plan::default()
    })
    .await;

    let request = WorkRequest::Start(Box::new(office.handing_over()));

    let why = "Your company stops Claude Code.";
    assert_eq!(office.t.engine.work(request).await, failed(why));
    assert_eq!(office.works(), []);
}

/// It comes only after the push. One that doesn't work on the story stops nothing.
#[tokio::test(start_paused = true)]
async fn a_story_is_not_handed_over_where_a_company_stops_its_reviewer() {
    let office = Office::open(Plan {
        company_stops: Some(Program::OpenCode),
        ..Plan::default()
    })
    .await;
    let both = |rest: &str| {
        let agents = "[\"claude\", \"opencode: openai/gpt-5\"]";
        Ok(of_repo(&format!("agent = \"claude\"\n{rest}")).replace("[\"claude\"]", agents))
    };
    *office.settings.lock().expect("no panic") = both("");
    let reviewer = Reviewer {
        id: "opencode".into(),
        name: "OpenCode".into(),
        model: Some("openai/gpt-5".into()),
    };

    let request = WorkRequest::Start(Box::new(HandOver {
        reviewer,
        ..office.handing_over()
    }));

    let why = "Your company stops OpenCode. OpenCode would review this story. To let another program \
        do that, name it as the \"reviewer\" in your settings.";
    assert_eq!(office.t.engine.work(request).await, failed(why));
    assert_eq!(office.works(), []);

    *office.settings.lock().expect("no panic") = both("reviewer = \"claude\"");
    office.begin().await;
}

/// The review comes after the push, which would be late to hear of it.
#[tokio::test(start_paused = true)]
async fn a_reviewer_that_can_not_work_is_told_before_the_work_begins() {
    let office = Office::open(Plan::default()).await;
    for (reviewer, text) in [(
        "opencode",
        "Your settings name no single model of opencode for shop/billing-api. Name the same \
             one in all folders of it, like agents = [\"opencode: anthropic/claude-sonnet-5\"].",
    )] {
        let rest = format!("agent = \"claude\"\nreviewer = \"{reviewer}\"");
        let agents = format!("[\"claude\", \"{reviewer}\"]");
        let settings = of_repo(&rest).replace("[\"claude\"]", &agents);
        *office.settings.lock().expect("no panic") = Ok(settings);
        let request = WorkRequest::Start(Box::new(office.handing_over()));
        assert_eq!(office.t.engine.work(request).await, failed(text));
    }
    assert_eq!(office.world.truth().runs, []);
    assert!(office.works().is_empty());
}

/// Its title can change, and with it the name of the branch.
#[tokio::test(start_paused = true)]
async fn a_story_has_one_agent_at_a_time() {
    let office = Office::open(Plan::default()).await;
    let id = office.begin().await;
    office.set(Ok("branch = \"other/{key}\""));

    let request = || WorkRequest::Start(Box::new(office.handing_over()));
    let text = "PAY-155 is with an agent already. Finish or drop that first.";
    assert_eq!(office.t.engine.work(request()).await, failed(text));

    assert_eq!(office.tell(id, UserWish::Drop).await, done(""));
    let again = office.t.engine.work(request()).await;
    assert_eq!(again, done("PAY-155 is handed to claude."));
    assert_eq!(office.works().len(), 2);
}
