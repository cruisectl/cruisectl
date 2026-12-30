//! What the settings and the user's promises say about the stories behind the comments counts
//! as long as the comments do.

use super::super::hints::{moves, only_codex_for};
use super::*;
use crate::domain::JiraAccount;
use crate::engine::works::Book as _;

/// The first of them is of a pull request that names PAY-142.
fn with_named() -> Vec<KeptComment> {
    let mut comments = three();
    comments[0].from.pr.number = 88;
    comments
}

/// GitHub's list has only open ones, and the whole list can be missing.
fn leaves_the_list(r: &Reviewed) {
    let engine = &r.a.w.t.engine;
    engine.change(|state| state.github.data.prs.retain(|pr| pr.id.number != 88));
}

#[tokio::test(start_paused = true)]
async fn a_promise_still_counts_once_the_pull_request_is_merged() {
    let r = reviewed(&with_named()).await;
    r.a.hands_over("PAY-142", |saved| {
        saved.work.repo = "shop/other".into();
        saved.work.pr = None;
        saved.beside.only_here = true;
    });
    leaves_the_list(&r);

    let why = failed(r.asks().await);

    assert!(why.contains("When you handed over PAY-142"), "{why}");
    assert!(r.a.sent().is_empty());
}

/// PAY belongs to another repo, whose settings say more than those of this one.
#[tokio::test(start_paused = true)]
async fn the_settings_for_a_story_that_a_pull_request_names_count() {
    for agents in [r#""opencode: ollama/qwen3:8b""#, r#""codex""#] {
        for is_merged in [false, true] {
            let settings = format!(
                "[ai]\nprograms = [\"claude\", \"opencode: ollama/qwen3:8b\"]\n{}[[repos]]\n\
                 path = \"/other\"\ngithub = \"shop/web\"\njira_projects = [\"PAY\"]\n\
                 agents = [{agents}]\n",
                repo("/nowhere", "\"claude\"")
            );
            let r = reviewed_with(&settings, &with_named()).await;
            if is_merged {
                leaves_the_list(&r);
            }

            let why = failed(r.asks().await);

            let says = "stories of PAY, which pull requests of these comments name";
            assert!(why.contains(says), "{agents}: {why}");
            assert!(r.a.sent().is_empty(), "{agents}");
        }
    }
}

/// The list of works loses them after 30 days, and the comments stay for a year.
#[tokio::test(start_paused = true)]
async fn a_promise_stays_with_the_comments_after_its_work_is_forgotten() {
    type Change = fn(&mut crate::store::SavedWork);
    let cases: [(&str, u32, Change); 2] = [
        ("its own pull request", 1, |saved| {
            let pr = saved.work.pr.as_mut().expect("a pull request");
            (pr.repo, pr.number) = (REPO.into(), 1);
        }),
        ("one that names the story", 88, |saved| {
            saved.work.repo = "shop/other".into();
            saved.work.pr = None;
        }),
    ];
    for (which, number, change) in cases {
        let mut comments = three();
        comments[0].from.pr.number = number;
        let r = reviewed(&comments).await;
        r.a.hands_over("PAY-142", |saved| {
            change(saved);
            saved.beside.only_here = true;
        });
        let store = open_store(&r.a.w.t.dir);
        let id = store.works().expect("works").items[0].work.id;
        let book = r.a.w.t.engine.book();
        book.forget(id, Vec::new()).await.expect("forget");

        let why = failed(r.asks().await);

        assert!(
            why.contains("When you handed over PAY-142"),
            "{which}: {why}"
        );
        assert!(r.a.sent().is_empty(), "{which}");
    }
}

/// Only what it was about stays here, or a repo could never get rules again.
#[tokio::test(start_paused = true)]
async fn other_comments_of_the_repo_are_free_once_the_work_is_forgotten() {
    for only_here in [true, false] {
        let r = reviewed(&three()).await;
        r.a.hands_over("PAY-142", |saved| {
            let pr = saved.work.pr.as_mut().expect("a pull request");
            (pr.repo, pr.number) = (REPO.into(), if only_here { 9 } else { 1 });
            saved.beside.only_here = only_here;
            saved.beside.me = Some(r.me());
        });
        let store = open_store(&r.a.w.t.dir);
        let id = store.works().expect("works").items[0].work.id;
        let book = r.a.w.t.engine.book();
        book.forget(id, Vec::new()).await.expect("forget");
        if only_here {
            let known = open_store(&r.a.w.t.dir).commented_prs(&r.me(), REPO);
            let mut known = known.expect("load").items.into_iter();
            assert!(known.any(|known| !known.stays_here.is_empty()), "of 9");
        }

        assert_eq!(r.asks().await, done(LOOKED));
    }
}

/// Such as those that an older version has kept.
#[tokio::test(start_paused = true)]
async fn comments_do_not_count_if_nobody_knows_what_their_pull_request_names() {
    let r = reviewed(&three()).await;
    let keep = |number, words, is_rejected| {
        let comment = KeptComment {
            is_rejected,
            ..comment(number, words, known(person("anna")))
        };
        let read = CommentsOfPr {
            whose: r.me(),
            pr: comment.from.pr.clone(),
            comments: vec![comment],
            is_whole: false,
            named: None,
            read_at: Timestamp::now(),
        };
        let mut store = open_store(&r.a.w.t.dir);
        store.keep_comments(&read).expect("keep");
    };
    keep(7, "Nobody knows its story.", false);
    keep(8, "This one is wrong.", true);
    keep(88, "It is in the list.", false);

    assert_eq!(r.asks().await, done(LOOKED));

    let sent = r.a.sent()[0].to_string();
    assert!(!sent.contains("Nobody knows its story"), "{sent}");
    assert_eq!(r.sent_comments().len(), 4);
    let gaps = r.page().await.rules.answer.expect("an answer").gaps;
    assert_eq!((gaps.unnamed, gaps.unknown), (1, 0));
}

/// Damages what is known about this many pull requests.
pub(super) fn damages(r: &Reviewed, which: &str, many: usize) {
    let disk = rusqlite::Connection::open(database(&r.a.w.t.dir)).expect("open");
    let sql = format!("UPDATE commented_prs SET json = '{{}}' WHERE {which}");
    assert_eq!(disk.execute(&sql, []).expect("damage"), many);
}

/// It can have held a promise, also about one that is still on the list.
#[tokio::test(start_paused = true)]
async fn comments_do_not_count_if_what_is_known_about_their_pull_request_is_damaged() {
    let r = reviewed(&with_named()).await;
    r.a.hands_over("PAY-142", |saved| {
        saved.work.repo = "shop/other".into();
        saved.work.pr = None;
        saved.beside.only_here = true;
    });
    let id = open_store(&r.a.w.t.dir).works().expect("works").items[0]
        .work
        .id;
    let book = r.a.w.t.engine.book();
    book.forget(id, Vec::new()).await.expect("forget");
    damages(&r, "number = 88", 1);

    let why = failed(r.asks().await);

    let says = "Could not read 1 pull request with comments, so it was skipped.";
    assert!(why.contains(says), "{why}");
    assert!(!why.contains("Look at the pull request again"), "{why}");
    assert!(r.a.sent().is_empty());

    r.keep(&three());
    assert_eq!(r.asks().await, done(LOOKED));
    assert_eq!(r.sent_comments().len(), 3);
    let gaps = r.page().await.rules.answer.expect("an answer").gaps;
    assert_eq!((gaps.unread, gaps.unnamed), (vec![says.into()], 0));
}

#[tokio::test(start_paused = true)]
async fn the_user_hears_why_such_comments_are_too_few() {
    let r = reviewed(&three()).await;
    let disk = rusqlite::Connection::open(database(&r.a.w.t.dir)).expect("open");
    let sql = "DELETE FROM commented_prs";
    assert_eq!(disk.execute(sql, []).expect("delete"), 3);

    let why = failed(r.asks().await);

    let says = "3 comments don't count, because cruisectl doesn't know which issues";
    assert!(why.contains(says), "{why}");
    let page = r.page().await;
    assert_eq!((page.new_comments, page.unnamed), (0, 3));
    assert!(r.a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_user_hears_every_reason_why_they_are_too_few() {
    let mut comments = three();
    comments[0].hands = known(person("ghost"));
    let r = reviewed(&comments).await;
    let mut store = open_store(&r.a.w.t.dir);
    let unnamed = comment(7, "Nobody knows its story.", known(person("anna")));
    let read = CommentsOfPr {
        whose: r.me(),
        pr: unnamed.from.pr.clone(),
        comments: vec![unnamed],
        is_whole: false,
        named: None,
        read_at: Timestamp::now(),
    };
    store.keep_comments(&read).expect("keep");

    let why = failed(r.asks().await);

    for says in [
        "1 comment doesn't count, because cruisectl couldn't find out",
        "1 comment doesn't count, because cruisectl doesn't know",
    ] {
        assert!(why.contains(says), "{why}");
    }
}

/// Only the pull requests of what the AI would get count.
#[tokio::test(start_paused = true)]
async fn a_comment_that_does_not_go_along_promises_nothing() {
    let mut comments = three();
    comments.push(comment(88, "Hm.", known(person("eve"))));
    let r = reviewed(&comments).await;
    r.a.w.t.fake.may_write("eve", Ok(false));
    r.a.hands_over("PAY-142", |saved| {
        saved.work.repo = "shop/other".into();
        saved.work.pr = None;
        saved.beside.only_here = true;
    });

    assert_eq!(r.asks().await, done(LOOKED));

    assert_eq!(r.sent_comments().len(), 3);
}

/// In a public repo, everybody can name such a story.
#[tokio::test(start_paused = true)]
async fn a_comment_that_does_not_go_along_takes_no_program_away() {
    let settings = "[ai]\nprograms = [\"claude\", \"opencode: ollama/qwen3:8b\"]\n".to_string()
        + &repo("/nowhere", "\"claude\", \"opencode: ollama/qwen3:8b\"");
    let cases = [
        ("eve", true),
        ("eve", false),
        ("anna", true),
        ("anna", false),
    ];
    for (author, has_agreed) in cases {
        let mut comments = three();
        comments.push(comment(88, "Hm.", known(person(author))));
        let r = reviewed_with(&settings, &comments).await;
        if !has_agreed {
            let path = r.a.w.t.dir.path().join("consents.json");
            std::fs::remove_file(path).expect("no yes");
        }
        r.a.w.t.fake.may_write("eve", Ok(false));
        r.a.hands_over("PAY-142", |saved| {
            saved.work.repo = "shop/other".into();
            saved.work.pr = None;
            saved.beside.only_here = true;
        });
        runs_at(&r.a, here());
        r.a.ai.is(ready(Program::Claude));

        let answer = r.asks().await;

        if author == "eve" && has_agreed {
            assert_eq!(answer, done(LOOKED));
            continue;
        }
        let (question, target) = consent(answer);
        let is_promised = question.contains("handed over PAY-142");
        let expected = match author {
            "eve" => ("claude", false),
            _ => ("opencode", true),
        };
        assert_eq!(
            (target.program.as_str(), is_promised),
            expected,
            "{question}"
        );
    }
}

/// Nobody can tell any more which issue a merged pull request was about, so all that it named
/// count, also one of a repo that no entry in the settings names.
#[tokio::test(start_paused = true)]
async fn an_issue_of_a_repo_that_the_settings_do_not_name_counts() {
    let settings = repo("/nowhere", "\"claude\"")
        + "[[repos]]\npath = \"/app\"\nagents = [\"opencode: ollama/*\"]\n";
    for (issue, may_go) in [("shop/pay#1", false), ("UTF-8", true)] {
        let r = reviewed_with(&settings, &three()).await;
        let read = CommentsOfPr {
            whose: r.me(),
            pr: PrId {
                repo: REPO.into(),
                number: 1,
            },
            comments: Vec::new(),
            is_whole: false,
            named: Some(vec![StoryKey(issue.into())]),
            read_at: Timestamp::now(),
        };
        open_store(&r.a.w.t.dir).keep_comments(&read).expect("keep");

        let answer = r.asks().await;

        if may_go {
            assert_eq!(answer, done(LOOKED));
        } else {
            let why = failed(answer);
            assert!(why.contains("don't say which repo is shop/pay"), "{why}");
            assert!(r.a.sent().is_empty());
        }
    }
}

/// The AI reads what the comments say about other stories.
#[tokio::test(start_paused = true)]
async fn an_issue_that_only_a_comment_names_counts() {
    let mut comments = three();
    comments.push(comment(4, "Same as in PAY-9", known(person("anna"))));
    let r = reviewed(&comments).await;
    r.a.hands_over("PAY-9", |saved| {
        saved.work.repo = "shop/other".into();
        saved.work.pr = None;
        saved.beside.only_here = true;
    });
    let why = failed(r.asks().await);
    assert!(why.contains("When you handed over PAY-9"), "{why}");
    assert!(r.a.sent().is_empty());

    let r = reviewed_with(&only_codex_for("PAY"), &comments).await;
    let why = failed(r.asks().await);
    let says = "stories of PAY, which these comments or rules name";
    assert!(why.contains(says), "{why}");
    assert!(r.a.sent().is_empty());
}

/// Before the user says yes to a service, they hear if none may have it.
#[tokio::test(start_paused = true)]
async fn an_issue_in_a_comment_counts_before_the_first_question() {
    let mut comments = three();
    comments.push(comment(4, "Same as in PAY-9", known(person("anna"))));
    let r = reviewed_with(&only_codex_for("PAY"), &comments).await;
    let path = r.a.w.t.dir.path().join("consents.json");
    std::fs::remove_file(path).expect("no yes");

    let why = failed(r.asks().await);

    assert!(why.contains("stories of PAY"), "{why}");
}

/// A pull request goes on naming the old key.
#[tokio::test(start_paused = true)]
async fn the_new_key_of_a_story_that_moved_counts_too() {
    // The work has the new key, and the pull request the old one.
    let r = reviewed(&with_named()).await;
    moves(&r.a, "PAY-142", "PAY-9");
    r.a.hands_over("PAY-9", |saved| {
        saved.work.repo = "shop/other".into();
        saved.work.pr = None;
        saved.beside.only_here = true;
    });
    let why = failed(r.asks().await);
    assert!(why.contains("When you handed over PAY-9"), "{why}");
    assert!(r.a.sent().is_empty());

    // The other way round.
    let r = reviewed(&with_named()).await;
    moves(&r.a, "OLD-1", "PAY-142");
    r.a.hands_over("OLD-1", |saved| {
        saved.work.repo = "shop/other".into();
        saved.work.pr = None;
        saved.beside.only_here = true;
    });
    let why = failed(r.asks().await);
    assert!(why.contains("When you handed over OLD-1"), "{why}");
    assert!(r.a.sent().is_empty());

    // Its new project has other rules.
    let settings = only_codex_for("OPS");
    let r = reviewed_with(&settings, &with_named()).await;
    moves(&r.a, "PAY-142", "OPS-9");
    let why = failed(r.asks().await);
    assert!(why.contains("stories of OPS"), "{why}");
    assert!(r.a.sent().is_empty());
}

/// The agents' work is somewhere else, so only its story can tell.
fn hands_over_elsewhere(r: &Reviewed, story: &str, account: Option<JiraAccount>) {
    r.a.hands_over(story, |saved| {
        saved.work.repo = "shop/other".into();
        saved.work.pr = None;
        saved.beside.only_here = true;
        saved.beside.account = account;
    });
}

async fn forgets_the_work(r: &Reviewed) {
    let works = open_store(&r.a.w.t.dir).works().expect("works").items;
    let book = r.a.w.t.engine.book();
    book.forget(works[0].work.id, Vec::new())
        .await
        .expect("forget");
}

/// In each case, the first of the comments is of a pull request that names PAY-142.
#[tokio::test(start_paused = true)]
async fn both_keys_of_a_story_count_as_long_as_the_comments_do() {
    for (work, from, to) in [
        ("OLD-1", "OLD-1", "PAY-142"),
        ("PAY-9", "PAY-142", "PAY-9"),
        ("PAY-142", "PAY-1", "PAY-2"),
    ] {
        let r = reviewed(&with_named()).await;
        moves(&r.a, from, to);
        hands_over_elsewhere(&r, work, None);
        forgets_the_work(&r).await;

        let why = failed(r.asks().await);

        let says = format!("When you handed over {work}");
        assert!(why.contains(&says), "{why}");
        assert!(r.a.sent().is_empty(), "{work}");
    }
}

/// Jira can't tell its key any more, and nobody had read the pull request before.
#[tokio::test(start_paused = true)]
async fn a_story_that_is_gone_still_counts_for_the_comments() {
    let r = reviewed(&three()).await;
    hands_over_elsewhere(&r, "GONE-1", None);
    forgets_the_work(&r).await;
    let read = CommentsOfPr {
        whose: r.me(),
        pr: three()[0].from.pr.clone(),
        comments: Vec::new(),
        is_whole: false,
        named: Some(vec![StoryKey("gone-1".into())]),
        read_at: Timestamp::now(),
    };
    open_store(&r.a.w.t.dir).keep_comments(&read).expect("keep");

    let why = failed(r.asks().await);

    assert!(why.contains("When you handed over GONE-1"), "{why}");
    assert!(r.a.sent().is_empty());
}

/// Another site can have a story with the same key.
#[tokio::test(start_paused = true)]
async fn a_story_of_another_site_does_not_count_for_the_comments() {
    let ours = samples::account();
    let other = JiraAccount {
        site: "other.atlassian.net".into(),
        ..ours.clone()
    };
    for (account, may_go) in [(ours.clone(), false), (other, true)] {
        let r = reviewed(&with_named()).await;
        let engine = &r.a.w.t.engine;
        engine.lock().whose.account = Some(ours.clone());
        let agreed =
            json!([{"account": ours, "target": target(Program::Claude), "purpose": "Rules"}]);
        let path = r.a.w.t.dir.path().join("consents.json");
        std::fs::write(path, agreed.to_string()).expect("write");
        moves(&r.a, "PAY-142", "PAY-9");
        hands_over_elsewhere(&r, "PAY-9", Some(account));
        forgets_the_work(&r).await;

        let rules = AiRequest::Rules {
            id: RUN,
            repo: REPO.into(),
            agreed: None,
        };
        let answer = engine.new_story(Some(ours.clone()), StoryRequest::Ai(rules));
        let answer = answer.await;

        if may_go {
            assert_eq!(answer, done(LOOKED));
        } else {
            let why = failed(answer);
            assert!(why.contains("When you handed over PAY-9"), "{why}");
        }
        assert_eq!(r.a.sent().is_empty(), !may_go);
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_goes_out_if_nobody_knows_the_key_of_a_forgotten_story() {
    let r = reviewed(&with_named()).await;
    hands_over_elsewhere(&r, "OPS-7", None);
    forgets_the_work(&r).await;
    let late = std::time::Duration::from_secs(60);
    *r.a.w.t.fake.slow.lock().expect("lock") = Some((StoryKey("OPS-7".into()), late));

    let why = failed(r.asks().await);

    assert!(why.contains("OPS-7 was handed over"), "{why}");
    assert!(r.a.sent().is_empty());
}

/// The question is read twice, before and after the wait for its turn.
#[tokio::test(start_paused = true)]
async fn jira_is_asked_only_once_about_a_forgotten_story() {
    let r = reviewed(&with_named()).await;
    // One is still there, and one is gone.
    moves(&r.a, "OPS-7", "OPS-8");
    for story in ["OPS-7", "GONE-1"] {
        hands_over_elsewhere(&r, story, None);
        forgets_the_work(&r).await;
    }
    r.a.w.t.fake.details_of.lock().expect("lock").clear();

    assert_eq!(r.asks().await, done(LOOKED));

    let mut asked = r.a.w.t.fake.details_of.lock().expect("lock").clone();
    asked.sort();
    let keys = ["GONE-1", "OPS-7", "PAY-142"];
    assert_eq!(asked, keys.map(|key| StoryKey(key.into())));
}

/// Whoever names it in a comment knows only its new key.
#[tokio::test(start_paused = true)]
async fn the_new_key_of_a_story_counts_in_a_comment_too() {
    let mut comments = three();
    comments.push(comment(4, "Same as in PAY-9", known(person("anna"))));
    let r = reviewed(&comments).await;
    moves(&r.a, "OLD-1", "PAY-9");
    hands_over_elsewhere(&r, "OLD-1", None);

    let why = failed(r.asks().await);

    assert!(why.contains("When you handed over OLD-1"), "{why}");
    assert!(r.a.sent().is_empty());
}

/// Whoever writes a comment could stop every question with it.
#[tokio::test(start_paused = true)]
async fn an_issue_of_an_unknown_repo_in_a_comment_stops_nothing() {
    let settings = repo("/nowhere", "\"claude\"")
        + "[[repos]]\npath = \"/app\"\nagents = [\"opencode: ollama/*\"]\n";
    let mut comments = three();
    comments.push(comment(4, "Same as in shop/pay#1", known(person("anna"))));
    let r = reviewed_with(&settings, &comments).await;

    assert_eq!(r.asks().await, done(LOOKED));
}

/// The number means an issue of the repo that the pull request names.
#[tokio::test(start_paused = true)]
async fn a_number_in_a_comment_counts_for_the_repos_that_the_pull_requests_name() {
    let mut comments = three();
    comments.push(comment(1, "Same as in #12", known(person("anna"))));
    let r = reviewed(&comments).await;
    let read = CommentsOfPr {
        whose: r.me(),
        pr: comments[0].from.pr.clone(),
        comments: Vec::new(),
        is_whole: false,
        named: Some(vec![StoryKey("shop/pay#1".into())]),
        read_at: Timestamp::now(),
    };
    open_store(&r.a.w.t.dir).keep_comments(&read).expect("keep");
    hands_over_elsewhere(&r, "shop/pay#12", None);

    let why = failed(r.asks().await);

    assert!(why.contains("When you handed over shop/pay#12"), "{why}");
    assert!(r.a.sent().is_empty());
}
