//! A page of the report as sentences: only by a program that may read all that is on it.

use serde_json::json;

use super::consent::consent;
use super::hints::{elsewhere, failed, here, runs_at};
use super::*;
use crate::ai::MOST_TO_TELL;
use crate::domain::report::{
    Detail, Done, Item, PageToTell, Place, Source, StoryLine, StoryToTell, To, ToldPage,
    ToldSentence, Who,
};
use crate::domain::samples::account_on_github;
use crate::domain::work::WorkId;
use crate::domain::{Link, OwnTaskKind, PrId, Sha, StoryKey};
use crate::engine::core::tests::noted::run_sql;
use crate::store::SavedWork;

const RUN: Uuid = Uuid::from_u128(13);
const SENTENCE: &str = "Payments are tried again after an error.";
const LOCAL: &str = "\"opencode: ollama/qwen3:8b\"";
const CODEX: &str = "\"codex\"";
const CLAUDE: &str = "\"claude\"";
const BOTH: &str = "\"claude\", \"opencode: ollama/qwen3:8b\"";

fn key(name: &str) -> StoryKey {
    StoryKey(name.into())
}

fn item(story: Option<&str>, done: Done) -> Item {
    Item {
        at: Some(jiff::Timestamp::UNIX_EPOCH),
        who: Who::Me,
        story: story.map(key),
        done,
        link: None,
        source: Source::Service,
    }
}

fn merged(repo: &str, number: u32, title: &str) -> Done {
    let pr = PrId {
        repo: repo.into(),
        number,
    };
    Done::Merged {
        pr,
        title: title.into(),
    }
}

/// All of it is about this story, or about none.
fn page_of(story: Option<&str>, all: Vec<Done>) -> PageToTell {
    let line = story.map(|name| StoryLine {
        key: key(name),
        title: Some("Pay by card".into()),
        link: None,
    });
    let items = all.into_iter().map(|done| item(story, done));
    PageToTell {
        detail: Detail::All,
        stories: vec![StoryToTell {
            story: line,
            items: items.collect(),
        }],
        named: Vec::new(),
        sure: Vec::new(),
        is_unsure: false,
    }
}

pub(super) fn page() -> PageToTell {
    let moved = Done::Moved(To::Status("Done".into()));
    page_of(Some("PAY-1"), vec![merged("shop/pay", 7, "Retry"), moved])
}

pub(super) fn asking(page: PageToTell) -> AiRequest {
    AiRequest::Report {
        id: RUN,
        page: Box::new(page),
        agreed: None,
    }
}

pub(super) fn said(text: &str, from: &[usize]) -> Answer {
    Answer::Checked(json!({"sentences": [{"text": text, "from": from}]}))
}

/// The settings with these entries for repos: the name on GitHub or a project, and its agents.
fn settings(repos: &[(&str, &str)]) -> String {
    let repo = |(name, agents): &(&str, &str)| {
        let name = if name.contains('/') {
            format!("github = \"{name}\"")
        } else {
            format!("jira_projects = [\"{name}\"]")
        };
        format!("[[repos]]\npath = \"/nowhere\"\n{name}\nagents = [{agents}]\n")
    };
    let repos: String = repos.iter().map(repo).collect();
    format!("[ai]\nprograms = [{BOTH}]\n{repos}")
}

async fn reporter_with(settings: &str) -> Author {
    let a = author_with(settings).await;
    a.agree_to("Report");
    a.ai.say(Ok(said(SENTENCE, &[1])));
    a
}

fn told(answer: StoryAnswer) -> ToldPage {
    match answer {
        StoryAnswer::Told(told) => told,
        other => panic!("a report, not {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn an_allowed_program_turns_the_page_into_sentences() {
    let a = reporter_with("").await;

    let told = told(a.ask(asking(page())).await);

    let expected = ToldPage {
        by: "Claude Code".into(),
        sentences: vec![ToldSentence {
            text: SENTENCE.into(),
            from: vec![1],
        }],
        left_out: 0,
    };
    assert_eq!(told, expected);
    let [sent] = &a.sent()[..] else {
        panic!("one question")
    };
    assert_eq!(sent["stories"][0]["entries"][1]["what"], "Moved to Done");
    let log = &a.w.t.now().log[0];
    assert_eq!(log.what, "write a report with Claude Code");
    assert_eq!((&log.target, &*log.result), (&None, "ok"));
}

#[tokio::test(start_paused = true)]
async fn nothing_is_sent_before_the_yes() {
    let a = author_with("").await;

    let (question, agreed) = consent(a.ask(asking(page())).await);

    assert!(
        question.starts_with("May Claude Code turn your reports into sentences?"),
        "{question}"
    );
    for part in ["keys and titles of stories", "no hours", "counts towards"] {
        assert!(question.contains(part), "{part} in {question}");
    }
    assert!(a.sent().is_empty());

    a.ai.say(Ok(said(SENTENCE, &[1])));
    let request = AiRequest::Report {
        id: RUN,
        page: Box::new(page()),
        agreed: Some(agreed),
    };
    told(a.ask(request).await);
    // From now on it counts.
    a.ai.say(Ok(said(SENTENCE, &[1])));
    told(a.ask(asking(page())).await);
}

/// Another yes was about other texts.
#[tokio::test(start_paused = true)]
async fn a_yes_for_stories_is_none_for_the_report() {
    let a = author().await;
    consent(a.ask(asking(page())).await);
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_program_that_isnt_allowed_gets_nothing() {
    for (repos, name) in [
        (vec![("PAY", CODEX), ("shop/pay", BOTH)], "PAY"),
        (vec![("shop/pay", CODEX)], "shop/pay"),
        // Each of them allows one, but nobody may read both.
        (vec![("PAY", CLAUDE), ("shop/pay", LOCAL)], "PAY"),
    ] {
        let a = reporter_with(&settings(&repos)).await;

        let why = failed(a.ask(asking(page())).await);

        let begins = format!("No AI program may read all of this page, because of {name}, so");
        assert!(why.starts_with(&begins), "{why}");
        assert!(a.sent().is_empty());
    }
    let a = reporter_with("[ai]\nprograms = []\n").await;
    let why = failed(a.ask(asking(page())).await);
    assert!(
        why.starts_with("Your settings turn off all AI programs"),
        "{why}"
    );
    assert!(a.sent().is_empty());
}

/// Whatever makes it a text of this project or repo, the board isn't asked for it.
#[tokio::test(start_paused = true)]
async fn a_limit_to_this_computer_holds_for_everything_on_the_page() {
    let retry = |title: &str| merged("shop/pay", 7, title);
    let named = PageToTell {
        named: vec![key("OPS-1")],
        ..page()
    };
    let unsure = PageToTell {
        is_unsure: true,
        ..page()
    };
    let answered = Done::Answered(Place::Pr(PrId {
        repo: "shop/ops".into(),
        number: 3,
    }));
    for (limited, page) in [
        ("OPS", page_of(Some("OPS-1"), vec![retry("Retry")])),
        ("OPS", page_of(None, vec![retry("OPS-1: Retry")])),
        ("OPS", named),
        ("OPS", unsure),
        ("shop/ops", page_of(Some("PAY-1"), vec![answered])),
        (
            "shop/ops",
            page_of(Some("shop/ops#4"), vec![retry("Retry")]),
        ),
    ] {
        let a = reporter_with(&settings(&[(limited, LOCAL), ("shop/pay", BOTH)])).await;
        a.w.t.engine.change(|state| state.board.stories.clear());
        runs_at(&a, elsewhere());

        let why = failed(a.ask(asking(page.clone())).await);

        assert!(why.contains("only models on this computer"), "{why}");
        assert!(a.sent().is_empty());
        // One that runs here may.
        runs_at(&a, here());
        let (question, asked) = consent(a.ask(asking(page)).await);
        assert_eq!(asked.program, "opencode");
        assert!(!question.contains("counts towards"), "{question}");
    }
    // Nothing on this page is of that project.
    let a = reporter_with(&settings(&[("OPS", LOCAL), ("shop/pay", BOTH)])).await;
    told(a.ask(asking(page())).await);
}

#[tokio::test(start_paused = true)]
async fn what_a_pull_request_of_the_board_names_counts_too() {
    // Its branch has the key of a story.
    let of_board = merged("shop/billing-api", 91, "Token refresh");
    let page = page_of(None, vec![of_board]);
    let a = reporter_with(&settings(&[("PAY", LOCAL), ("shop/billing-api", BOTH)])).await;
    runs_at(&a, elsewhere());

    let why = failed(a.ask(asking(page)).await);

    assert!(
        why.contains("only models on this computer for PAY"),
        "{why}"
    );
    assert!(a.sent().is_empty());
}

/// Its own story is another one.
#[tokio::test(start_paused = true)]
async fn what_a_pull_request_of_the_board_only_mentions_counts_too() {
    let page = page_of(None, vec![merged("shop/billing-api", 91, "Token refresh")]);
    let a = reporter_with(&settings(&[("OPS", LOCAL), ("shop/billing-api", BOTH)])).await;
    runs_at(&a, elsewhere());
    a.w.t.engine.change(|state| {
        let mut prs = state.github.data.prs.iter_mut();
        let pr = prs.find(|pr| pr.id.number == 91);
        pr.expect("the pull request").title = "Token refresh for OPS-1".into();
    });

    let why = failed(a.ask(asking(page)).await);

    assert!(
        why.contains("only models on this computer for OPS"),
        "{why}"
    );
    assert!(a.sent().is_empty());
}

/// Nobody can say whose limits hold for its issue. One that is only mentioned can be of any
/// library, and nothing of it is sent.
#[tokio::test(start_paused = true)]
async fn an_issue_of_an_unknown_repo_counts_if_a_pull_request_is_about_it() {
    let retry = |title| merged("shop/pay", 7, title);
    let secret = || vec![key("shop/secret#4")];
    let of_story = page_of(Some("shop/secret#4"), vec![retry("Retry")]);
    let sure = PageToTell {
        named: secret(),
        sure: secret(),
        ..page_of(None, vec![retry("Retry")])
    };
    let mentioned = PageToTell {
        named: secret(),
        ..page_of(None, vec![retry("Retry")])
    };
    let limits = settings(&[("shop/ops", LOCAL), ("shop/pay", BOTH)]);
    for (page, is_sent) in [(of_story, false), (sure, false), (mentioned, true)] {
        let a = reporter_with(&limits).await;
        a.w.t.engine.change(|state| state.board.stories.clear());
        runs_at(&a, elsewhere());

        let answer = a.ask(asking(page)).await;

        if is_sent {
            told(answer);
        } else {
            let why = failed(answer);
            assert!(why.contains("which repo is shop/secret"), "{why}");
            assert!(a.sent().is_empty());
        }
    }
}

/// The report may know nothing of this pull request.
#[tokio::test(start_paused = true)]
async fn before_the_board_is_read_all_that_a_pull_request_names_counts() {
    let limits = settings(&[("shop/ops", LOCAL), ("shop/billing-api", BOTH)]);
    let page = page_of(None, vec![merged("shop/billing-api", 91, "Token refresh")]);
    for is_read in [false, true] {
        let a = reporter_with(&limits).await;
        runs_at(&a, elsewhere());
        a.w.t.engine.change(|state| {
            let mut prs = state.github.data.prs.iter_mut();
            let pr = prs.find(|pr| pr.id.number == 91);
            let pr = pr.expect("the pull request");
            pr.issues.named = vec![(key("shop/secret#4"), Link::Closes)];
            if !is_read {
                state.empty_board();
            }
        });

        let answer = a.ask(asking(page.clone())).await;

        if is_read {
            // Its stories are in Jira, and that issue is none of them.
            told(answer);
        } else {
            let why = failed(answer);
            assert!(why.contains("which repo is shop/secret"), "{why}");
            assert!(a.sent().is_empty());
        }
    }
}

/// A commit can name it without any pull request.
#[tokio::test(start_paused = true)]
async fn an_issue_in_a_title_counts_too() {
    let committed = |title: &str| Done::Committed {
        repo: "shop/pay".into(),
        sha: Sha("4f2a9c1e07".into()),
        title: title.into(),
    };
    let limits = settings(&[("shop/ops", LOCAL), ("shop/pay", BOTH)]);
    let many: String = (1..=100).map(|n| format!("shop/web#{n} ")).collect();
    for title in [
        "Retry, see shop/ops#4",
        "Retry `Shop/Ops#4`",
        "Retry https://github.com/shop/ops/issues/4",
        "Retry https://acme.ghe.com/shop/ops/issues/4",
        &format!("Retry {many} shop/ops#4"),
    ] {
        let a = reporter_with(&limits).await;
        runs_at(&a, elsewhere());

        let why = failed(a.ask(asking(page_of(None, vec![committed(title)]))).await);

        assert!(why.contains("only models on this computer"), "{why}");
        assert!(a.sent().is_empty());
    }
}

/// Wherever it stands, the AI would get it.
#[tokio::test(start_paused = true)]
async fn each_text_of_the_page_counts() {
    let titled = |title: &str| {
        let mut page = page();
        let line = page.stories[0].story.as_mut().expect("its story");
        line.title = Some(title.into());
        page
    };
    let only_moved = |story: &str, title: &str| {
        let mut page = page_of(Some(story), vec![Done::Moved(To::Status("Done".into()))]);
        let line = page.stories[0].story.as_mut().expect("its story");
        line.title = Some(title.into());
        page
    };
    let of_agent = |name: &str| {
        let mut page = page();
        page.stories[0].items[1].who = Who::Agent(name.into());
        page
    };
    let moved_to =
        |status: &str| page_of(Some("PAY-1"), vec![Done::Moved(To::Status(status.into()))]);
    let long = "Pay ".repeat(200);
    let limits = settings(&[("shop/ops", LOCAL), ("OPS", LOCAL), ("shop/pay", BOTH)]);
    for page in [
        titled("Pay, see shop/ops#4"),
        // The story is in Jira, and its pull request in a repo beside that one.
        titled("Pay, see ops#4"),
        // Only the story itself says whose repos can be meant.
        only_moved("shop/pay#1", "Pay, see ops#4"),
        titled("Pay, see OPS-1"),
        titled(&format!("{long} OPS-1")),
        of_agent("the one of shop/ops#4"),
        of_agent("OPS-1"),
        moved_to("Waits for shop/ops#4"),
        moved_to("Waits for OPS-1"),
    ] {
        let a = reporter_with(&limits).await;
        runs_at(&a, elsewhere());

        let why = failed(a.ask(asking(page)).await);

        assert!(why.contains("only models on this computer"), "{why}");
        assert!(a.sent().is_empty());
    }
}

/// Most titles of merged pull requests end with such a number.
#[tokio::test(start_paused = true)]
async fn a_number_alone_means_an_issue_of_its_own_repo() {
    let merged_in = |repo: &str| {
        let titles = [
            merged(repo, 8, "Retry (#4)"),
            merged("shop/web", 9, "Colors"),
        ];
        page_of(None, titles.into())
    };
    for (repo, is_sent) in [("shop/pay", true), ("shop/web", false)] {
        let a = reporter_with(&settings(&[])).await;
        runs_at(&a, elsewhere());
        a.hands_over("shop/web#4", promised);

        let answer = a.ask(asking(merged_in(repo))).await;

        if is_sent {
            told(answer);
        } else {
            let why = failed(answer);
            assert!(why.contains("When you handed over shop/web#4"), "{why}");
        }
        assert_eq!(a.sent().len(), usize::from(is_sent));
    }
}

/// From somebody who can't be sure, only what everybody allows gets the page.
#[tokio::test(start_paused = true)]
async fn an_unsure_page_needs_a_program_that_every_repo_allows() {
    let a = reporter_with(&settings(&[("shop/ops", CODEX), ("shop/pay", CLAUDE)])).await;
    let unsure = PageToTell {
        is_unsure: true,
        ..page()
    };

    let why = failed(a.ask(asking(unsure)).await);

    assert!(why.contains("a program that every repo allows"), "{why}");
    assert!(a.sent().is_empty());
    told(a.ask(asking(page())).await);
}

#[tokio::test(start_paused = true)]
async fn a_promise_from_handing_over_holds_here_too() {
    let named = PageToTell {
        named: vec![key("PAY-129")],
        ..page()
    };
    let of_pr = page_of(None, vec![merged("shop/pay", 8, "Retry")]);
    let of_story = page_of(Some("PAY-129"), vec![Done::Answered(Place::Story)]);
    for page in [named, of_pr, of_story] {
        let a = reporter_with(&settings(&[])).await;
        runs_at(&a, elsewhere());
        a.hands_over("PAY-129", |saved| {
            saved.beside.only_here = true;
            saved.work.pr = Some(PrId {
                repo: "shop/pay".into(),
                number: 8,
            });
        });

        let why = failed(a.ask(asking(page)).await);

        assert!(why.contains("When you handed over PAY-129"), "{why}");
        assert!(a.sent().is_empty());
    }
}

/// GitHub doesn't tell repos apart by capital letters.
#[tokio::test(start_paused = true)]
async fn a_promise_holds_however_a_title_writes_the_repo() {
    let page = || page_of(None, vec![merged("shop/pay", 8, "Retry, see Shop/Ops#4")]);
    for is_lost in [false, true] {
        let a = reporter_with(&settings(&[])).await;
        runs_at(&a, elsewhere());
        a.hands_over("shop/ops#4", promised);
        if is_lost {
            run_sql(&a.w.t, "UPDATE works SET id = 'broken'");
        }

        let why = failed(a.ask(asking(page())).await);

        assert!(why.contains("handed over shop/ops#4"), "{why}");
        assert_eq!(why.contains("can't be read"), is_lost, "{why}");
        assert!(a.sent().is_empty());
    }

    // It was handed over as another one.
    let a = reporter_with(&settings(&[])).await;
    a.hands_over("OLD-1", promised);
    *a.w.t.fake.new_key.lock().expect("lock") = Some((key("OLD-1"), key("shop/ops#4")));
    *a.w.t.fake.issue.lock().expect("lock") = Some((key("shop/ops#4"), key("PAY-142")));

    let why = failed(a.ask(asking(page())).await);

    assert!(why.contains("When you handed over OLD-1"), "{why}");
    assert!(a.sent().is_empty());
}

fn promised(saved: &mut SavedWork) {
    saved.beside.only_here = true;
    saved.work.pr = None;
}

/// Its new key is all that the report has, and the work keeps the old one.
#[tokio::test(start_paused = true)]
async fn the_promise_holds_after_the_story_got_a_new_key() {
    let a = reporter_with(&settings(&[])).await;
    a.hands_over("OLD-1", promised);
    *a.w.t.fake.new_key.lock().expect("lock") = Some((key("OLD-1"), key("PAY-142")));
    let moved = Done::Moved(To::Status("Done".into()));
    let page = page_of(Some("PAY-142"), vec![moved]);

    let why = failed(a.ask(asking(page)).await);

    assert!(why.contains("When you handed over OLD-1"), "{why}");
    assert!(a.sent().is_empty());
}

/// Also if it isn't among the first that Jira is asked about, or if the rest of its work
/// can't be read any more.
#[tokio::test(start_paused = true)]
async fn each_promised_story_is_looked_up() {
    let page = || page_of(Some("PAY-142"), vec![Done::Answered(Place::Story)]);
    for is_lost in [false, true] {
        let a = reporter_with(&settings(&[])).await;
        for number in 1..=7 {
            a.hands_over(&format!("OLD-{number}"), |saved| {
                promised(saved);
                saved.work.id = WorkId(Uuid::from_u128(number));
                saved.work.branch = format!("feat/old-{number}");
            });
        }
        if is_lost {
            let sql = "UPDATE works SET id = 'broken' WHERE story = 'OLD-7'";
            run_sql(&a.w.t, sql);
        }
        *a.w.t.fake.new_key.lock().expect("lock") = Some((key("OLD-7"), key("PAY-142")));

        let why = failed(a.ask(asking(page())).await);

        assert!(
            why.contains("When you handed over OLD-7") != is_lost,
            "{why}"
        );
        assert!(
            why.contains("handed over OLD-7 can't be read") == is_lost,
            "{why}"
        );
        assert!(a.sent().is_empty());
    }
}

/// It can have a story with the same key.
#[tokio::test(start_paused = true)]
async fn a_promise_for_a_story_of_another_site_does_not_matter() {
    let a = reporter_with(&settings(&[])).await;
    a.hands_over("OLD-1", |saved| {
        promised(saved);
        saved.beside.account = Some(account_on_github());
    });
    *a.w.t.fake.new_key.lock().expect("lock") = Some((key("OLD-1"), key("PAY-142")));
    let page = page_of(Some("PAY-142"), vec![Done::Answered(Place::Story)]);

    told(a.ask(asking(page)).await);
}

/// Then nobody knows whether it is one of the page.
#[tokio::test(start_paused = true)]
async fn nothing_is_sent_if_the_new_key_of_a_promised_story_can_not_be_read() {
    let a = reporter_with(&settings(&[])).await;
    a.hands_over("OLD-1", promised);
    // It would be there, but not in time.
    *a.w.t.fake.new_key.lock().expect("lock") = Some((key("OLD-1"), key("PAY-142")));
    a.w.t.fake.on_story(after(60));

    let why = failed(a.ask(asking(page())).await);

    assert!(why.contains("OLD-1"), "{why}");
    assert!(why.contains("nothing was sent"), "{why}");
    assert!(a.sent().is_empty());
}

/// Jira isn't asked about these.
#[tokio::test(start_paused = true)]
async fn a_story_without_a_promise_does_not_matter() {
    let a = reporter_with(&settings(&[])).await;
    a.hands_over("OLD-1", |saved| {
        promised(saved);
        saved.beside.only_here = false;
    });
    let asked = || a.w.t.fake.details_of.lock().expect("lock").len();
    let before = asked();

    told(a.ask(asking(page())).await);

    assert_eq!(asked(), before);
}

/// A task of our own, which no service knows. The rest of its work can be lost too.
async fn reporter_with_own_task(is_lost: bool) -> (Author, StoryKey) {
    let a = reporter_with(&settings(&[])).await;
    let task = OwnTaskKind::TidyUp.key(Uuid::nil());
    a.hands_over(&task.0, promised);
    if is_lost {
        run_sql(&a.w.t, "UPDATE works SET id = 'broken'");
    }
    (a, task)
}

#[tokio::test(start_paused = true)]
async fn jira_never_hears_of_a_promised_task_of_our_own() {
    for is_lost in [false, true] {
        let (a, _) = reporter_with_own_task(is_lost).await;
        let asked = || a.w.t.fake.details_of.lock().expect("lock").len();
        let before = asked();

        told(a.ask(asking(page())).await);

        assert_eq!(asked(), before, "lost: {is_lost}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_promise_for_a_task_of_our_own_holds_for_its_page() {
    for is_lost in [false, true] {
        let (a, task) = reporter_with_own_task(is_lost).await;
        let page = page_of(Some(&task.0), vec![merged("shop/pay", 8, "Tidy up")]);

        let why = failed(a.ask(asking(page)).await);

        assert!(why.contains(&task.to_string()), "{why}");
        assert!(a.sent().is_empty());
    }
}

/// Another one may still read the page, so the settings don't turn all of them off.
#[tokio::test(start_paused = true)]
async fn a_yes_for_a_program_that_is_not_allowed_any_more_leads_to_a_new_question() {
    let a = author_with(&settings(&[])).await;
    runs_at(&a, here());
    let (question, agreed) = consent(a.ask(asking(page())).await);
    assert!(question.contains("May Claude Code turn"), "{question}");
    let file = a.w.t.dir.path().join("settings.toml");
    std::fs::write(file, settings(&[("PAY", LOCAL)])).expect("write");

    let request = AiRequest::Report {
        id: RUN,
        page: Box::new(page()),
        agreed: Some(agreed),
    };
    let (question, asked) = consent(a.ask(request).await);

    assert!(question.contains("May OpenCode turn"), "{question}");
    assert_eq!(asked.program, "opencode");
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_user_can_stop_it() {
    let a = reporter_with("").await;
    a.ai.take(30);
    let task = a.start(asking(page())).await;

    let stop = a.ask(AiRequest::Stop { id: RUN }).await;

    assert_eq!(stop, StoryAnswer::Done(String::new()));
    assert_eq!(
        failed(task.await.expect("an answer")),
        "You stopped the AI."
    );
    assert_eq!(a.w.t.now().log[0].result, "stopped");
}

#[tokio::test(start_paused = true)]
async fn a_page_that_is_empty_or_too_long_costs_nothing() {
    let a = reporter_with("").await;
    let of = |count| page_of(Some("PAY-1"), vec![Done::Answered(Place::Story); count]);

    let nothing = failed(a.ask(asking(of(0))).await);
    let too_much = failed(a.ask(asking(of(MOST_TO_TELL + 1))).await);

    assert!(nothing.starts_with("There is nothing"), "{nothing}");
    let begins = "This page has 201 entries, and an AI gets 200 at most.";
    assert!(too_much.starts_with(begins), "{too_much}");
    assert!(a.sent().is_empty());
    told(a.ask(asking(of(MOST_TO_TELL))).await);
}

#[tokio::test(start_paused = true)]
async fn an_answer_without_a_source_is_no_report() {
    let a = author_with("").await;
    a.agree_to("Report");
    a.ai.say(Ok(said(SENTENCE, &[9])));

    let why = failed(a.ask(asking(page())).await);

    assert!(why.starts_with("Nothing in the AI's answer stands on this page"));
    assert_eq!(a.w.t.now().log[0].result, "the AI said nothing of use");
    a.ai.say(Ok(Answer::Checked(json!({"text": SENTENCE}))));
    let why = failed(a.ask(asking(page())).await);
    assert!(why.starts_with("The AI's answer had no sentences"), "{why}");
}

/// While it waits for its turn, somebody else can log in.
#[tokio::test(start_paused = true)]
async fn nothing_is_sent_after_another_login() {
    let a = reporter_with("").await;
    let change = |a: &Author| {
        let mut state = a.w.t.engine.lock();
        state.whose.account = Some(account_on_github());
    };
    a.ai.check_for(5);
    let task = a.begin(asking(page()));
    wait_ms(7000).await;
    assert!(a.sent().is_empty());
    change(&a);

    let why = failed(task.await.expect("an answer"));

    assert!(why.starts_with("The login changed meanwhile"), "{why}");
    assert!(a.sent().is_empty());
}
