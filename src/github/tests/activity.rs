//! What the user did in some time, against a small GitHub that holds data.
//!
//! The report is about 23 December. Alex is the user.

use std::ops::Range;

use jiff::Timestamp;
use serde_json::Value;

use super::*;
use crate::domain::report::{Done, Facts, Item, Missing as Lacks, Place, Source, Unread, Who};
use crate::domain::{Link, PrId, PrIssues, Sha, StoryKey, Verdict};
use crate::github::cloud::GitHubCloud;
use crate::github::fake::activity::{Repo, with_repos};
use crate::github::repos::Watched;
use crate::ports::{GitHub, GitHubActivity, LOOK_LIMIT, LoginProblem, PortError};

mod merged;

const SHOP: &str = "shop/pay";
const NOON: &str = "2026-12-23T12:00:00Z";
const BEFORE: &str = "2026-12-20T12:00:00Z";
const CUT: &str =
    "Of {all} pull requests that changed since the first day of the report, only 100 were read.";
const AFTER: &str = "2026-12-25T12:00:00Z";

fn at(time: &str) -> Timestamp {
    time.parse().expect("a time")
}

/// 23 December in UTC, with two minutes more at both ends.
fn day() -> Range<Timestamp> {
    at("2026-12-22T23:58:00Z")..at("2026-12-24T00:02:00Z")
}

fn me() -> Value {
    json!({"__typename": "User", "login": "alex", "databaseId": 101})
}

fn lena() -> Value {
    json!({"__typename": "User", "login": "lena", "databaseId": 102})
}

fn bot() -> Value {
    json!({"__typename": "Bot", "login": "copilot", "databaseId": 103})
}

fn list(nodes: impl IntoIterator<Item = Value>) -> Value {
    let nodes: Vec<_> = nodes.into_iter().collect();
    json!({"totalCount": nodes.len(), "nodes": nodes})
}

/// Opened before that day, with nothing in it.
fn pr(number: u32, author: Value) -> Value {
    let pr = json!({
        "number": number,
        "title": format!("Change {number}"),
        "body": "",
        "url": format!("https://github.com/shop/pay/pull/{number}"),
        "headRefName": format!("change-{number}"),
        "isCrossRepository": false,
        "headRepositoryOwner": {"login": "shop"},
        "createdAt": BEFORE,
        "updatedAt": NOON,
        "mergedAt": null,
        "mergedBy": null,
        "mergeCommit": null,
        "commits": list(vec![]),
        "reviews": list(vec![]),
        "comments": list(vec![]),
    });
    with(pr, "author", author)
}

fn with(mut pr: Value, field: &str, value: Value) -> Value {
    pr[field] = value;
    pr
}

fn merged(pr: Value, by: Value, at: &str) -> Value {
    with(with(pr, "mergedBy", by), "mergedAt", json!(at))
}

fn made(sha: &str, by: &Value, at: &str) -> Value {
    let user = if by.is_null() {
        Value::Null
    } else {
        by.clone()
    };
    json!({
        "oid": sha,
        "url": format!("https://github.com/shop/pay/commit/{sha}"),
        "messageHeadline": format!("Commit {sha}"),
        "authoredDate": at,
        "author": {"user": user},
    })
}

fn commits(all: Vec<Value>) -> Value {
    list(all.into_iter().map(|x| json!({"commit": x})))
}

/// On the default branch, where it came with these pull requests of the repo.
fn on_main(mut commit: Value, came_with: &[(&str, u32)]) -> Value {
    commit["parents"] = json!({"totalCount": 1});
    let prs = came_with
        .iter()
        .map(|(repo, number)| json!({"number": number, "repository": {"nameWithOwner": repo}}));
    with(
        commit,
        "associatedPullRequests",
        json!({"nodes": prs.collect::<Vec<_>>()}),
    )
}

/// By me, with the button of GitHub.
fn merge_made(sha: &str, came_with: &[(&str, u32)]) -> Value {
    let commit = on_main(made(sha, &me(), NOON), came_with);
    with(commit, "parents", json!({"totalCount": 2}))
}

fn review(state: &str, body: &str, at: &str, comments: Vec<Value>) -> Value {
    json!({
        "url": format!("https://github.com/review/{state}"),
        "state": state,
        "body": body,
        "submittedAt": if state == "PENDING" { Value::Null } else { json!(at) },
        "author": me(),
        "comments": list(comments),
    })
}

/// A comment about lines, which answers the one that this person began with.
fn line(id: u32, answers: Option<Value>) -> Value {
    let answers = answers.map(|author| json!({"author": author}));
    json!({"url": format!("https://github.com/line/{id}"), "replyTo": answers})
}

fn said(id: u32, by: Value, at: &str) -> Value {
    let said = json!({"url": format!("https://github.com/said/{id}"), "createdAt": at});
    with(said, "author", by)
}

/// Of a run with this number.
fn waited(environment: &str, run: u32, since: &str, until: Option<&str>) -> Value {
    let status = |state: &str, at: &str| {
        let url = format!("https://github.com/shop/pay/actions/runs/{run}/job/5");
        json!({"state": state, "createdAt": at, "logUrl": url})
    };
    let mut statuses = vec![status("WAITING", since)];
    statuses.extend(until.map(|until| status("QUEUED", until)));
    json!({"environment": environment, "createdAt": since, "statuses": list(statuses)})
}

fn approval(state: &str, by: u64, environments: &[&str]) -> Value {
    let names = environments
        .iter()
        .map(|name| json!({"id": 1, "name": name}));
    json!({
        "state": state,
        "user": {"id": by, "login": "somebody"},
        "environments": names.collect::<Vec<_>>(),
    })
}

fn approvals_path(run: u32) -> String {
    format!("{PAY}/actions/runs/{run}/approvals")
}

fn mine(prs: Vec<Value>) -> Repo {
    Repo {
        mine: prs,
        ..Repo::default()
    }
}

async fn cloud(data: Data, repos: &[&str]) -> (Fake, GitHubCloud) {
    cloud_for(data, repos, false).await
}

async fn cloud_for(data: Data, repos: &[&str], issues: bool) -> (Fake, GitHubCloud) {
    let (fake, client) = start(data).await;
    let repos = repos.iter().map(ToString::to_string).collect();
    let watched = Watched {
        repos,
        ai_reviewers: vec!["Reviewer-AI".into()],
        issues,
        ..Watched::default()
    };
    (fake, GitHubCloud::new(client, watched))
}

async fn read_all(repos: &[(&str, Repo)]) -> GitHubActivity {
    let names: Vec<&str> = repos.iter().map(|(name, _)| *name).collect();
    let (_fake, cloud) = cloud(with_repos(alex(), repos), &names).await;
    cloud.activity(day()).await.expect("what was done")
}

async fn read_one(repo: Repo) -> Facts {
    read_all(&[(SHOP, repo)]).await.facts
}

/// Each item in a few words.
fn words(facts: &Facts) -> Vec<String> {
    let items = facts.items.iter().map(|item| match &item.done {
        Done::Committed { sha, .. } => format!("commit {}", sha.0),
        Done::Opened { pr, .. } => format!("opened {pr}"),
        Done::Merged { pr, .. } => format!("merged {pr}"),
        Done::Reviewed { pr, verdict, .. } => format!("{verdict:?} {pr}"),
        Done::Answered(Place::Pr(pr)) => format!("answer in {pr}"),
        Done::Deployed {
            run, environments, ..
        } => format!("deployed {run} to {}", environments.join(", ")),
        other => panic!("not of GitHub: {other:?}"),
    });
    items.collect()
}

/// What is missing, as pairs of its kind and its place.
fn gaps(facts: &Facts) -> Vec<(Lacks, &str)> {
    let place = |unread: &'_ Unread| unread.place.is_some();
    assert!(facts.unread.iter().all(place));
    let gaps = facts.unread.iter();
    gaps.map(|x| (x.what, x.place.as_deref().unwrap_or_default()))
        .collect()
}

fn number(number: u32) -> PrId {
    PrId {
        repo: SHOP.into(),
        number,
    }
}

#[tokio::test(start_paused = true)]
async fn a_pull_request_opened_in_the_browser_is_found() {
    let opened = with(pr(7, me()), "createdAt", json!(NOON));
    let of_lena = with(pr(8, lena()), "createdAt", json!(NOON));

    let facts = read_one(mine(vec![of_lena, opened, pr(6, me())])).await;

    let item = Item {
        at: Some(at(NOON)),
        who: Who::Me,
        story: None,
        done: Done::Opened {
            pr: number(7),
            title: "Change 7".into(),
        },
        link: Some("https://github.com/shop/pay/pull/7".into()),
        source: Source::Service,
    };
    assert_eq!(facts.items, [item]);
    assert_eq!(facts.unread, []);
}

#[tokio::test(start_paused = true)]
async fn only_what_was_done_in_that_time_is_given() {
    let times = [
        "2026-12-22T23:57:59Z",
        "2026-12-22T23:58:00Z",
        "2026-12-24T00:01:59Z",
        "2026-12-24T00:02:00Z",
    ];
    let each = |of: &dyn Fn(u32, &str) -> Value| -> Vec<Value> {
        (1..).zip(times).map(|(id, at)| of(id, at)).collect()
    };
    let opened = each(&|id, at| with(pr(id, me()), "createdAt", json!(at)));
    let closed = each(&|id, at| merged(pr(10 + id, lena()), me(), at));
    let busy = with(
        pr(20, lena()),
        "reviews",
        list(each(&|_, at| {
            review("APPROVED", "", at, vec![line(1, Some(lena()))])
        })),
    );
    let busy = with(busy, "comments", list(each(&|id, at| said(id, me(), at))));
    let busy = with(
        busy,
        "commits",
        commits(each(&|id, at| made(&format!("a{id}"), &me(), at))),
    );
    let mut repo = mine([opened, closed, vec![busy]].concat());
    repo.commits = each(&|id, at| on_main(made(&format!("b{id}"), &me(), at), &[]));

    let mut words = words(&read_one(repo).await);

    words.sort();
    let expected = [
        "Approved shop/pay#20",
        "Approved shop/pay#20",
        "answer in shop/pay#20",
        "answer in shop/pay#20",
        "answer in shop/pay#20",
        "answer in shop/pay#20",
        "commit a2",
        "commit a3",
        "commit b2",
        "commit b3",
        "merged shop/pay#12",
        "merged shop/pay#13",
        "opened shop/pay#2",
        "opened shop/pay#3",
    ];
    assert_eq!(words, expected);
}

#[tokio::test(start_paused = true)]
async fn a_review_of_a_colleagues_pull_request_is_found() {
    let says = [
        ("APPROVED", "", vec![], Verdict::Approved),
        ("CHANGES_REQUESTED", "No", vec![], Verdict::ChangesRequested),
        ("COMMENTED", "Hm", vec![], Verdict::Commented),
        ("COMMENTED", "", vec![line(1, None)], Verdict::Commented),
        ("DISMISSED", "", vec![], Verdict::Dismissed),
    ];
    for (state, body, lines, verdict) in says {
        let reviews = list(vec![review(state, body, NOON, lines)]);
        let facts = read_one(mine(vec![with(pr(7, lena()), "reviews", reviews)])).await;

        let done = Done::Reviewed {
            pr: number(7),
            title: "Change 7".into(),
            verdict,
        };
        let [item] = &facts.items[..] else {
            panic!("{state} {body}: {:?}", facts.items);
        };
        assert_eq!((item.at, &item.done), (Some(at(NOON)), &done));
        let link = format!("https://github.com/review/{state}");
        assert_eq!(item.link, Some(link));
        assert_eq!(facts.unread, []);
    }
}

#[tokio::test(start_paused = true)]
async fn what_i_have_not_sent_is_no_review() {
    let draft = review("PENDING", "Hm", NOON, vec![line(1, Some(lena()))]);
    let pr = with(pr(7, lena()), "reviews", list(vec![draft]));

    let facts = read_one(mine(vec![pr])).await;

    assert_eq!(facts, Facts::default());
}

#[tokio::test(start_paused = true)]
async fn nobody_reviews_their_own_pull_request() {
    let lines = vec![line(1, None), line(2, Some(lena()))];
    let own = review("COMMENTED", "See below", NOON, lines);
    let pr = with(pr(7, me()), "reviews", list(vec![own]));

    let facts = read_one(mine(vec![pr])).await;

    assert_eq!(words(&facts), ["answer in shop/pay#7"]);
}

#[tokio::test(start_paused = true)]
async fn an_answer_is_no_review_too() {
    let answer = review("COMMENTED", " \n", NOON, vec![line(1, Some(lena()))]);
    let pr = with(pr(7, lena()), "reviews", list(vec![answer]));

    let facts = read_one(mine(vec![pr])).await;

    assert_eq!(words(&facts), ["answer in shop/pay#7"]);
    let link = facts.items[0].link.as_deref();
    assert_eq!(link, Some("https://github.com/line/1"));
    assert_eq!(facts.items[0].at, Some(at(NOON)));
}

#[tokio::test(start_paused = true)]
async fn a_review_can_have_answers_in_it() {
    for (body, lines) in [
        ("Good", vec![line(1, Some(lena()))]),
        ("", vec![line(1, Some(lena())), line(2, None)]),
    ] {
        let review = review("COMMENTED", body, NOON, lines);
        let pr = with(pr(7, lena()), "reviews", list(vec![review]));

        let facts = read_one(mine(vec![pr])).await;

        let expected = ["Commented shop/pay#7", "answer in shop/pay#7"];
        assert_eq!(words(&facts), expected);
    }
}

#[tokio::test(start_paused = true)]
async fn an_answer_in_my_own_thread_is_none() {
    let lines = [
        line(1, Some(me())),
        line(2, Some(bot())),
        line(3, Some(Value::Null)),
    ];
    let reviews = lines.map(|line| review("COMMENTED", "", NOON, vec![line]));
    let pr = with(pr(7, me()), "reviews", list(reviews.to_vec()));

    let facts = read_one(mine(vec![pr])).await;

    let links = facts.items.iter().filter_map(|item| item.link.as_deref());
    let links: Vec<_> = links.collect();
    // Copilot asks real questions there, and a deleted account was somebody too.
    let expected = ["https://github.com/line/2", "https://github.com/line/3"];
    assert_eq!(links, expected);
}

#[tokio::test(start_paused = true)]
async fn a_comment_answers_only_a_person() {
    let read = async |author: Value, comments: Vec<Value>| {
        let pr = with(pr(7, author), "comments", list(comments));
        let facts = read_one(mine(vec![pr])).await;
        let links = facts.items.iter().filter_map(|item| item.link.clone());
        links
            .map(|link| link.replace("https://github.com/said/", ""))
            .collect::<Vec<_>>()
    };
    let by = |id: u32, who: Value| said(id, who, NOON);

    let own = vec![
        by(1, me()),
        by(2, bot()),
        by(3, me()),
        by(4, lena()),
        by(5, me()),
    ];
    assert_eq!(read(me(), own).await, ["5"]);
    assert_eq!(read(lena(), vec![by(1, me())]).await, ["1"], "it is hers");
    assert!(read(bot(), vec![by(1, me())]).await.is_empty());
    // The settings say that this ordinary account is an AI.
    let ai = json!({"__typename": "User", "login": "reviewer-ai", "databaseId": 104});
    let own = vec![by(1, ai.clone()), by(2, me())];
    assert!(read(me(), own).await.is_empty());
    assert!(read(ai, vec![by(1, me())]).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_commit_by_a_colleague_on_my_branch_is_left_out() {
    let all = vec![made("a1", &me(), NOON), made("a2", &lena(), NOON)];
    let pr = with(pr(7, me()), "commits", commits(all));

    let facts = read_one(mine(vec![pr])).await;

    let done = Done::Committed {
        repo: SHOP.into(),
        sha: Sha("a1".into()),
        title: "Commit a1".into(),
    };
    let [item] = &facts.items[..] else {
        panic!("{:?}", facts.items);
    };
    assert_eq!(item.done, done);
    let link = "https://github.com/shop/pay/commit/a1";
    assert_eq!(item.link.as_deref(), Some(link));
    assert_eq!(facts.unread, []);
}

#[tokio::test(start_paused = true)]
async fn commits_that_belong_to_nobody_are_named() {
    let all = vec![
        made("a1", &Value::Null, NOON),
        made("a2", &Value::Null, NOON),
        made("a3", &Value::Null, BEFORE),
    ];
    let own = with(pr(7, me()), "commits", commits(all.clone()));
    let of_lena = with(pr(8, lena()), "commits", commits(all));

    let facts = read_one(mine(vec![own, of_lena])).await;

    assert!(facts.items.is_empty());
    let why = "GitHub doesn't know who wrote 2 of its commits. If that was you, add the email \
               address of your commits to your account on GitHub.";
    let unread = Unread {
        what: Lacks::Commits,
        place: Some("shop/pay#7".into()),
        why: why.into(),
    };
    assert_eq!(facts.unread, [unread]);
}

#[tokio::test(start_paused = true)]
async fn a_squashed_pull_request_counts_its_commits_once() {
    let all = vec![made("a1", &me(), NOON), made("a2", &me(), NOON)];
    let own = merged(with(pr(7, me()), "commits", commits(all)), lena(), NOON);
    let squashed = on_main(made("b1", &me(), NOON), &[("Shop/Pay", 7)]);
    let repo = Repo {
        commits: vec![squashed],
        ..mine(vec![own])
    };

    let facts = read_one(repo).await;

    assert_eq!(words(&facts), ["commit a1", "commit a2"]);
}

#[tokio::test(start_paused = true)]
async fn a_commit_that_may_be_missing_in_its_pull_request_stays() {
    let mut long = commits(vec![made("a1", &me(), NOON)]);
    long["totalCount"] = json!(300);
    let repo = Repo {
        commits: vec![on_main(made("b1", &me(), NOON), &[(SHOP, 7)])],
        ..mine(vec![with(pr(7, me()), "commits", long)])
    };

    let facts = read_one(repo).await;

    assert_eq!(words(&facts), ["commit a1", "commit b1"]);
    assert_eq!(gaps(&facts), [(Lacks::Commits, "shop/pay#7")]);
}

#[tokio::test(start_paused = true)]
async fn a_review_with_more_than_we_read_is_one() {
    let mut review = review("COMMENTED", "", NOON, vec![line(1, Some(lena()))]);
    review["comments"]["totalCount"] = json!(60);
    let pr = with(pr(7, lena()), "reviews", list(vec![review]));

    let facts = read_one(mine(vec![pr])).await;

    let expected = ["Commented shop/pay#7", "answer in shop/pay#7"];
    assert_eq!(words(&facts), expected);
    assert_eq!(gaps(&facts), [(Lacks::Answers, "shop/pay#7")]);
}

#[tokio::test(start_paused = true)]
async fn a_commit_on_the_default_branch_is_found() {
    let commit = |sha: &str, came_with: &[(&str, u32)]| on_main(made(sha, &me(), NOON), came_with);
    let repo = Repo {
        commits: vec![
            commit("b1", &[]),
            // Of a pull request that isn't among those that were read, or of another repo.
            commit("b2", &[(SHOP, 9)]),
            commit("b3", &[("lena/pay", 7)]),
        ],
        ..mine(vec![pr(7, me())])
    };

    let facts = read_one(repo).await;

    assert_eq!(words(&facts), ["commit b1", "commit b2", "commit b3"]);
}

#[tokio::test(start_paused = true)]
async fn a_commit_in_two_pull_requests_is_given_once() {
    let first = with(
        pr(7, me()),
        "commits",
        commits(vec![made("a1", &me(), NOON)]),
    );
    let second = with(
        pr(8, me()),
        "commits",
        commits(vec![made("a1", &me(), NOON)]),
    );

    let done = read_all(&[(SHOP, mine(vec![second, first]))]).await;

    assert_eq!(words(&done.facts), ["commit a1"]);
    let has_it = |pr: &crate::ports::ActivePr| pr.commits == [Sha("a1".into())];
    assert_eq!(done.prs.iter().filter(|pr| has_it(pr)).count(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_merge_for_somebody_else_is_found() {
    let closed = |number, by, at| merged(pr(number, lena()), by, at);
    let own = merged(pr(6, me()), me(), NOON);
    let repo = Repo {
        merged: vec![
            with(closed(9, me(), NOON), "mergeCommit", json!({"oid": "m9"})),
            closed(8, lena(), NOON),
            closed(7, me(), BEFORE),
            own.clone(),
        ],
        commits: vec![
            merge_made("m9", &[(SHOP, 9)]),
            on_main(made("b2", &me(), NOON), &[(SHOP, 8)]),
        ],
        ..mine(vec![own])
    };

    let done = read_all(&[(SHOP, repo)]).await;

    // The first commit is only what that merge has made. The other one came with a pull
    // request that says nothing about the user.
    let expected = ["merged shop/pay#6", "merged shop/pay#9", "commit b2"];
    assert_eq!(words(&done.facts), expected);
    let prs: Vec<u32> = done.prs.iter().map(|pr| pr.id.number).collect();
    assert_eq!(prs, [6, 9]);
}

#[tokio::test(start_paused = true)]
async fn only_merges_of_that_day_are_read() {
    let on = |all: Range<u32>, at| all.map(move |x| merged(pr(x, lena()), lena(), at));
    let mut all: Vec<Value> = on(1000..1600, AFTER).chain(on(100..160, NOON)).collect();
    all.push(merged(pr(9, lena()), me(), NOON));
    all.extend(on(2000..2600, BEFORE));
    let repo = Repo {
        merged: all,
        ..Repo::default()
    };
    let (fake, cloud) = cloud(with_repos(alex(), &[(SHOP, repo)]), &[SHOP]).await;

    let facts = cloud.activity(day()).await.expect("facts").facts;

    assert_eq!(words(&facts), ["merged shop/pay#9"]);
    assert_eq!(facts.unread, []);
    assert_eq!(asked(&fake).len(), 3, "others say nothing");
}

#[tokio::test(start_paused = true)]
async fn an_approval_has_no_made_up_time() {
    let waiting = vec![waited("production", 9, "2026-12-23T08:00:00Z", Some(NOON))];
    let repo = Repo {
        deployments: waiting,
        ..Repo::default()
    };
    let approvals = json!([
        approval("approved", 101, &["production"]),
        approval("approved", 102, &["production"]),
        approval("rejected", 101, &["production"]),
        approval("approved", 101, &["staging"]),
    ]);
    let data = with_repos(alex(), &[(SHOP, repo)]).page(&approvals_path(9), approvals);
    let (_fake, cloud) = cloud(data, &[SHOP]).await;

    let facts = cloud.activity(day()).await.expect("facts").facts;

    let item = Item {
        at: None,
        who: Who::Me,
        story: None,
        done: Done::Deployed {
            repo: SHOP.into(),
            run: 9,
            environments: vec!["production".into()],
        },
        link: Some("https://github.com/shop/pay/actions/runs/9".into()),
        source: Source::Service,
    };
    assert_eq!(facts.items, [item]);
    assert_eq!(facts.unread, []);
}

#[tokio::test(start_paused = true)]
async fn only_deployments_that_waited_on_that_day_are_asked_for() {
    let early = "2026-12-20T13:00:00Z";
    let late = "2026-12-25T13:00:00Z";
    let without = |mut deployment: Value| {
        deployment["statuses"]["nodes"][0]["state"] = json!("PENDING");
        deployment
    };
    let repo = Repo {
        deployments: vec![
            waited("a", 1, AFTER, Some(late)),
            waited("b", 2, NOON, None),
            without(waited("c", 3, NOON, Some(NOON))),
            waited("d", 4, NOON, Some(late)),
            waited("d", 5, BEFORE, Some(NOON)),
            waited("e", 5, BEFORE, Some(NOON)),
            waited("f", 6, BEFORE, Some(early)),
        ],
        ..Repo::default()
    };
    let approvals = |names: &[&str]| json!([approval("approved", 101, names)]);
    let data = with_repos(alex(), &[(SHOP, repo)])
        .page(&approvals_path(4), approvals(&["d"]))
        .page(&approvals_path(5), approvals(&["D", "e"]));
    let (_fake, cloud) = cloud(data, &[SHOP]).await;

    let facts = cloud.activity(day()).await.expect("facts").facts;

    assert_eq!(words(&facts), ["deployed 4 to d", "deployed 5 to D, e"]);
    assert_eq!(facts.unread, [], "nothing else was asked for");
}

#[tokio::test(start_paused = true)]
async fn approvals_that_cannot_be_read_are_named() {
    let many = |all: Range<u32>| Repo {
        deployments: all.map(|run| waited("a", run, NOON, Some(NOON))).collect(),
        ..Repo::default()
    };
    let facts = read_one(many(1..3)).await;
    let why = "Not found, or your login may not see it.";
    let unread = |why: &str| Unread {
        what: Lacks::Deployments,
        place: Some(SHOP.into()),
        why: why.into(),
    };
    assert_eq!(facts.unread, [unread(why)]);

    let mut data = with_repos(alex(), &[(SHOP, many(1..23))]);
    for run in 1..23 {
        data = data.page(&approvals_path(run), json!([]));
    }
    let (_fake, cloud) = cloud(data, &[SHOP]).await;
    let facts = cloud.activity(day()).await.expect("facts").facts;
    let why = "Of 22 runs that waited for a yes, only 20 were read.";
    assert_eq!(facts.unread, [unread(why)]);

    let mut nameless = many(1..2);
    nameless.deployments[0]["statuses"]["nodes"][0]["logUrl"] = json!(null);
    nameless.deployments[0]["statuses"]["nodes"][1]["logUrl"] = json!("https://ci.example.net/1");
    let why = "GitHub doesn't say which run a deployment to a belongs to.";
    assert_eq!(read_one(nameless).await.unread, [unread(why)]);
}

#[tokio::test(start_paused = true)]
async fn a_repo_without_access_is_named_and_the_others_stay() {
    let opened = with(pr(7, me()), "createdAt", json!(NOON));
    let data = with_repos(alex(), &[(SHOP, mine(vec![opened]))]);
    let (fake, cloud) = cloud(data, &["shop/secret", SHOP, "odd"]).await;

    let facts = cloud.activity(day()).await.expect("facts").facts;

    assert_eq!(words(&facts), ["opened shop/pay#7"]);
    let expected = [(Lacks::Something, "shop/secret"), (Lacks::Something, "odd")];
    assert_eq!(gaps(&facts), expected);
    let why = "Not found, or your login may not see it.";
    assert_eq!(facts.unread[0].why, why);
    assert_eq!(asked(&fake).len(), 3, "one is enough to know that");
}

#[tokio::test(start_paused = true)]
async fn an_empty_budget_is_named() {
    let opened = |number| mine(vec![with(pr(number, me()), "createdAt", json!(NOON))]);
    let limit = json!({"errors": [{"type": "RATE_LIMITED", "message": "x"}]});
    let limit = Reply::json(200, &limit).left("graphql", 0, 1200);
    // GitHub still tells about the pull requests, and nothing after that.
    let data = with_repos(alex(), &[(SHOP, opened(7)), ("shop/web", opened(8))])
        .answers("DoneInRepo", move |_| limit.clone());
    let (fake, cloud) = cloud(data, &[SHOP, "shop/web"]).await;

    let facts = cloud.activity(day()).await.expect("facts").facts;

    assert_eq!(words(&facts), ["opened shop/pay#7", "opened shop/web#8"]);
    let expected = [(Lacks::Something, SHOP), (Lacks::Something, "shop/web")];
    assert_eq!(gaps(&facts), expected);
    assert!(facts.unread[0].why.starts_with("GitHub is busy."));
    assert_eq!(asked(&fake).len(), 3, "nobody asks during a pause");
}

#[tokio::test(start_paused = true)]
async fn without_any_answer_it_is_an_error() {
    let repos = [(SHOP, mine(vec![]))];
    let limit = Reply::json(
        200,
        &json!({"errors": [{"type": "RATE_LIMITED", "message": "x"}]}),
    )
    .left("graphql", 0, 1200);
    let data = with_repos(alex(), &repos).answers("DoneInPrs", move |_| limit.clone());
    let (_fake, cloud) = cloud(data, &[SHOP]).await;
    let read = cloud.activity(day()).await;
    assert!(matches!(read, Err(PortError::Busy { .. })), "{read:?}");

    let (fake, client) = start(with_repos(alex(), &repos)).await;
    // After this answer, there is no open connection left to use.
    fake.on("GET", API, PAY, pay().without_length());
    assert!(super::read(&client).await.is_ok());
    fake.disappear();
    let watched = Watched {
        repos: vec![SHOP.into()],
        ..Watched::default()
    };
    let cloud = GitHubCloud::new(client, watched);
    assert_eq!(cloud.activity(day()).await, Err(PortError::Offline));

    let (_fake, cloud) = self::cloud(alex(), &[]).await;
    let why = "Your settings have no repo with a name on GitHub. Add one under [[repos]].";
    let nothing = PortError::NotSent(why.into());
    assert_eq!(cloud.activity(day()).await, Err(nothing));
}

#[tokio::test(start_paused = true)]
async fn a_login_that_ends_in_between_is_an_error() {
    let refused = Reply::says(401, "Bad credentials");
    let data =
        with_repos(alex(), &[(SHOP, mine(vec![]))]).answers("DoneInRepo", move |_| refused.clone());
    let (_fake, cloud) = cloud(data, &[SHOP]).await;

    let read = cloud.activity(day()).await;

    let is_login = matches!(
        &read,
        Err(PortError::Login { problem, .. }) if *problem == LoginProblem::Rejected
    );
    assert!(is_login, "{read:?}");
}

#[tokio::test(start_paused = true)]
async fn a_slow_github_gives_what_it_has() {
    let opened = |number| mine(vec![with(pr(number, me()), "createdAt", json!(NOON))]);
    let repos = [
        (SHOP, opened(7)),
        ("shop/web", opened(8)),
        ("shop/app", opened(9)),
    ];
    let never = Reply::json(200, &json!({})).after(Duration::from_secs(3600));
    let data = with_repos(alex(), &repos).answers("DoneInRepo", move |_| never.clone());
    let (_fake, cloud) = cloud(data, &[SHOP, "shop/web", "shop/app"]).await;

    let facts = tokio::time::timeout(LOOK_LIMIT, cloud.activity(day())).await;

    let facts = facts.expect("in time").expect("facts").facts;
    let expected = [
        "opened shop/pay#7",
        "opened shop/web#8",
        "opened shop/app#9",
    ];
    assert_eq!(words(&facts), expected);
    let expected = [SHOP, "shop/web", "shop/app"].map(|repo| (Lacks::Something, repo));
    assert_eq!(gaps(&facts), expected);
    let why = "GitHub didn't answer in time. Try again.";
    assert!(facts.unread.iter().all(|unread| unread.why == why));
}

#[tokio::test(start_paused = true)]
async fn slow_approvals_are_named_once() {
    let runs = (1..5).map(|run| waited("a", run, NOON, Some(NOON)));
    let repo = Repo {
        deployments: runs.collect(),
        ..Repo::default()
    };
    let (fake, cloud) = cloud(with_repos(alex(), &[(SHOP, repo)]), &[SHOP]).await;
    let never = Reply::json(200, &json!([])).after(Duration::from_secs(3600));
    for run in 1..5 {
        fake.on("GET", API, &approvals_path(run), never.clone());
    }

    let facts = tokio::time::timeout(LOOK_LIMIT, cloud.activity(day())).await;

    let facts = facts.expect("in time").expect("facts").facts;
    let whys: Vec<_> = facts.unread.iter().map(|x| x.why.as_str()).collect();
    assert_eq!(whys, ["GitHub didn't answer in time. Try again."]);
}

#[tokio::test(start_paused = true)]
async fn what_was_done_first_comes_first() {
    let late = with(pr(7, me()), "createdAt", json!("2026-12-23T13:00:00Z"));
    let early = with(pr(8, me()), "createdAt", json!(NOON));
    let repo = Repo {
        deployments: vec![waited("a", 1, NOON, Some(NOON))],
        ..mine(vec![late, early])
    };
    let yes = json!([approval("approved", 101, &["a"])]);
    let data = with_repos(alex(), &[(SHOP, repo)]).page(&approvals_path(1), yes);
    let (_fake, cloud) = cloud(data, &[SHOP]).await;

    let facts = cloud.activity(day()).await.expect("facts").facts;

    let expected = ["opened shop/pay#8", "opened shop/pay#7", "deployed 1 to a"];
    assert_eq!(words(&facts), expected);
}

#[tokio::test(start_paused = true)]
async fn a_busy_repo_does_not_keep_others_out() {
    let many = |all: Range<u32>| mine(all.map(|x| pr(x, me())).collect());
    let data = with_repos(alex(), &[(SHOP, many(1..90)), ("shop/web", many(1..2))]);
    let (fake, cloud) = cloud(data, &[SHOP, "shop/web"]).await;

    cloud.activity(day()).await.expect("facts");

    let second = asked(&fake)[1].json()["variables"]["name"].clone();
    assert_eq!(second, "web");
}

#[tokio::test(start_paused = true)]
async fn all_pages_are_read_up_to_a_hundred_pull_requests() {
    let opened = |all: Range<u32>| {
        let prs = all.map(|x| with(pr(x, me()), "createdAt", json!(NOON)));
        mine(prs.collect())
    };
    let facts = read_one(opened(1..101)).await;
    assert_eq!((facts.items.len(), &facts.unread[..]), (100, &[][..]));

    let facts = read_one(opened(1..121)).await;
    assert_eq!(facts.items.len(), 100);
    let unread = Unread {
        what: Lacks::PullRequests,
        place: Some(SHOP.into()),
        why: CUT.replace("{all}", "120"),
    };
    assert_eq!(facts.unread, [unread]);

    let mut more = opened(1..121);
    let later = (200..203).map(|x| with(pr(x, me()), "createdAt", json!(AFTER)));
    more.mine.extend(later);
    let facts = read_one(more).await;
    assert_eq!(facts.unread[0].why, CUT.replace("{all}", "123"));
}

#[tokio::test(start_paused = true)]
async fn commits_are_read_on_all_pages() {
    let commit = |x: u32| on_main(made(&format!("b{x}"), &me(), NOON), &[]);
    let repo = |all: Range<u32>| Repo {
        commits: all.map(commit).collect(),
        ..Repo::default()
    };
    let facts = read_one(repo(0..130)).await;
    assert_eq!((facts.items.len(), &facts.unread[..]), (130, &[][..]));

    let facts = read_one(repo(0..700)).await;
    assert_eq!(facts.items.len(), 500);
    assert_eq!(gaps(&facts), [(Lacks::Commits, SHOP)]);
    let why = "There are more than cruisectl reads, so the oldest are missing.";
    assert_eq!(facts.unread[0].why, why);
}

#[tokio::test(start_paused = true)]
async fn a_cut_list_is_named() {
    let cut = |mut list: Value| {
        list["totalCount"] = json!(list["nodes"].as_array().map_or(0, Vec::len) + 1);
        list
    };
    let fine = |by| {
        let pr = with(
            pr(7, by),
            "commits",
            commits(vec![made("a1", &me(), BEFORE)]),
        );
        let pr = with(pr, "comments", list(vec![said(1, lena(), BEFORE)]));
        let old = review("APPROVED", "", BEFORE, vec![]);
        with(pr, "reviews", list(vec![old]))
    };
    let gaps_of = async |pr: Value| {
        let facts = read_one(mine(vec![pr])).await;
        let is_here = |unread: &Unread| unread.place.as_deref() == Some("shop/pay#7");
        assert!(facts.unread.iter().all(is_here));
        facts.unread.iter().map(|x| x.what).collect::<Vec<_>>()
    };
    assert_eq!(gaps_of(fine(lena())).await, []);

    let all = cut(fine(lena())["commits"].clone());
    assert_eq!(
        gaps_of(with(fine(lena()), "commits", all)).await,
        [Lacks::Commits]
    );

    // What is missing is older than what is there.
    let old = cut(fine(lena())["reviews"].clone());
    assert_eq!(gaps_of(with(fine(lena()), "reviews", old)).await, []);
    let new = cut(list(vec![review("APPROVED", "", NOON, vec![])]));
    let expected = [Lacks::Reviews, Lacks::Answers];
    assert_eq!(gaps_of(with(fine(lena()), "reviews", new)).await, expected);
    let mut long = review("APPROVED", "", NOON, vec![line(1, None)]);
    long["comments"] = cut(long["comments"].clone());
    let long = list(vec![long]);
    assert_eq!(
        gaps_of(with(fine(lena()), "reviews", long)).await,
        [Lacks::Answers]
    );

    let old = cut(fine(lena())["comments"].clone());
    assert_eq!(gaps_of(with(fine(lena()), "comments", old)).await, []);
    let new = cut(list(vec![said(1, lena(), NOON)]));
    assert_eq!(
        gaps_of(with(fine(lena()), "comments", new)).await,
        [Lacks::Answers]
    );
    // Nobody knows whom it answers.
    let alone = cut(list(vec![said(1, lena(), BEFORE), said(2, me(), NOON)]));
    assert_eq!(gaps_of(with(fine(me()), "comments", alone)).await, []);
    let alone = cut(list(vec![said(1, me(), BEFORE), said(2, me(), NOON)]));
    assert_eq!(
        gaps_of(with(fine(me()), "comments", alone)).await,
        [Lacks::Answers]
    );
}

#[tokio::test(start_paused = true)]
async fn a_refused_part_is_named() {
    let parts: [(&str, &str, &[Lacks]); 10] = [
        ("DoneInPrs", "prs.nodes.0.commits", &[Lacks::Commits]),
        (
            "DoneInPrs",
            "prs.nodes.0.reviews",
            &[Lacks::Reviews, Lacks::Answers],
        ),
        ("DoneInPrs", "prs.nodes.0.comments", &[Lacks::Answers]),
        ("DoneInPrs", "prs.nodes.0.mergedBy", &[Lacks::PullRequests]),
        ("DoneInPrs", "prs.nodes.0", &[Lacks::PullRequests]),
        ("DoneInPrs", "prs", &[Lacks::PullRequests]),
        (
            "DoneInRepo",
            "repository.defaultBranchRef",
            &[Lacks::Commits],
        ),
        ("DoneInRepo", "merged", &[Lacks::PullRequests]),
        (
            "DoneInRepo",
            "repository.deployments",
            &[Lacks::Deployments],
        ),
        (
            "DoneInRepo",
            "repository.deployments.nodes.0.statuses",
            &[Lacks::Deployments],
        ),
    ];
    for (question, path, lacks) in parts {
        let repo = Repo {
            refused: vec![(question, path)],
            commits: vec![on_main(made("b1", &me(), NOON), &[])],
            deployments: vec![waited("a", 1, NOON, None)],
            ..mine(vec![
                pr(7, me()),
                with(pr(6, me()), "createdAt", json!(NOON)),
            ])
        };

        let facts = read_one(repo).await;

        let expected: Vec<_> = lacks.iter().map(|what| (*what, SHOP)).collect();
        assert_eq!(gaps(&facts), expected, "{path}");
        let why = "GitHub doesn't let your login do this: Something is FORBIDDEN";
        assert_eq!(facts.unread[0].why, why);
        assert!(!words(&facts).is_empty(), "the rest stays: {path}");
    }
}

#[tokio::test(start_paused = true)]
async fn what_an_organization_hides_is_named() {
    let link = "partial-results; organizations=21955855";
    let empty = json!({"totalCount": 0, "pageInfo": null, "nodes": []});
    let answer = json!({
        "viewer": {"id": "U_alex"},
        "repository": {"nameWithOwner": SHOP},
        "prs": empty,
    });
    // What a pull request closes doesn't count here, but the header beside it does.
    let closes = ("FORBIDDEN", "prs.nodes.0.closingIssuesReferences");
    for errors in [&[][..], &[closes]] {
        let answer = Reply::graph(&answer, errors).header("X-GitHub-SSO", link);
        let data = with_repos(alex(), &[(SHOP, mine(vec![]))])
            .answers("DoneInPrs", move |_| answer.clone());
        let (_fake, cloud) = cloud(data, &[SHOP]).await;

        let facts = cloud.activity(day()).await.expect("facts").facts;

        assert_eq!(gaps(&facts), [(Lacks::Something, SHOP)]);
        let why = "The organization wants you to log in through it first. \
                   Allow your login for it on GitHub and try again.";
        assert_eq!(facts.unread[0].why, why);
    }
}

#[tokio::test(start_paused = true)]
async fn a_renamed_repo_is_read_under_its_new_name() {
    let opened = with(pr(7, me()), "createdAt", json!(NOON));
    let repo = Repo {
        renamed: Some("shop/payments".into()),
        ..mine(vec![opened])
    };

    let facts = read_one(repo).await;

    // The rest of cruisectl knows it by the name in the settings.
    assert_eq!(words(&facts), ["opened shop/pay#7"]);
    assert_eq!(facts.unread, []);
}

#[tokio::test(start_paused = true)]
async fn each_pull_request_tells_what_it_names() {
    let of_fork = json!({
        "number": 7,
        "title": "PAY-142 \u{1b}[31mRetry",
        "body": "Goes with PAY-133.",
        "headRefName": "PAY-7-retry",
        "isCrossRepository": true,
        "headRepositoryOwner": {"login": "lena"},
        "createdAt": NOON,
    });
    let mut named = with(
        pr(7, me()),
        "commits",
        commits(vec![made("a1", &me(), NOON)]),
    );
    for (field, value) in of_fork.as_object().expect("fields") {
        named[field] = value.clone();
    }

    // Nothing of the other one is in the report.
    let done = read_all(&[(SHOP, mine(vec![named, pr(8, me())]))]).await;

    let expected = crate::ports::ActivePr {
        id: number(7),
        title: "PAY-142 [31mRetry".into(),
        branch: "lena:PAY-7-retry".into(),
        names: ["PAY-7", "PAY-142", "PAY-133"]
            .map(|key| StoryKey(key.into()))
            .into(),
        issues: PrIssues::default(),
        commits: vec![Sha("a1".into())],
    };
    assert_eq!(done.prs, [expected]);
}

/// Both questions ask for it, and only if issues are stories.
#[tokio::test(start_paused = true)]
async fn each_pull_request_tells_which_issues_it_closes() {
    let issue = json!({"number": 3, "repository": {"nameWithOwner": "shop/web"}});
    let closing = |pr| with(pr, "closingIssuesReferences", list(vec![issue.clone()]));
    let hidden = with(pr(9, me()), "createdAt", json!(NOON));
    let repo = Repo {
        merged: vec![merged(closing(pr(8, lena())), me(), NOON)],
        ..mine(vec![
            closing(with(pr(7, me()), "createdAt", json!(NOON))),
            hidden,
        ])
    };
    for issues in [true, false] {
        let data = with_repos(alex(), &[(SHOP, repo.clone())]);
        let (fake, cloud) = cloud_for(data, &[SHOP], issues).await;

        let done = cloud.activity(day()).await.expect("what was done");

        let named = |number| {
            let pr = done.prs.iter().find(|pr| pr.id.number == number);
            pr.expect("a pull request").issues.clone()
        };
        let closes = PrIssues {
            named: vec![(StoryKey("shop/web#3".into()), Link::Closes)],
            knows_closed: true,
        };
        let expected = if issues { closes } else { PrIssues::default() };
        assert_eq!([named(7), named(8)], [expected.clone(), expected]);
        assert_eq!(named(9), PrIssues::default());
        for asked in asked(&fake) {
            assert_eq!(asked.json()["variables"]["closes"], issues);
        }
    }
}

/// What it closes says nothing about what the user did there.
#[tokio::test(start_paused = true)]
async fn refused_issues_are_no_gap_among_what_was_done() {
    for (question, path) in [
        ("DoneInPrs", "prs.nodes.0.closingIssuesReferences"),
        ("DoneInRepo", "merged.nodes.0.closingIssuesReferences"),
    ] {
        let repo = Repo {
            refused: vec![(question, path)],
            ..mine(vec![with(pr(7, me()), "createdAt", json!(NOON))])
        };
        let facts = read_one(repo).await;
        assert_eq!(words(&facts), ["opened shop/pay#7"], "{path}");
        assert_eq!(gaps(&facts), [], "{path}");
    }
}

#[tokio::test(start_paused = true)]
async fn texts_of_others_can_hide_nothing() {
    let odd = "Fix\u{1b}[31m\u{202e}\nit";
    let mut commit = made("a1", &me(), NOON);
    commit["messageHeadline"] = json!(odd);
    let mut own = with(pr(7, me()), "commits", commits(vec![commit.clone()]));
    own["title"] = json!(odd);
    own["createdAt"] = json!(NOON);
    let waiting = waited(odd, 9, NOON, Some(NOON));
    let seen = merged(with(pr(8, lena()), "title", json!(odd)), me(), NOON);
    let yes = review("APPROVED", "", NOON, vec![]);
    let seen = with(seen, "reviews", list(vec![yes]));
    commit["oid"] = json!("b1");
    let repo = Repo {
        commits: vec![on_main(commit, &[])],
        deployments: vec![waiting],
        ..mine(vec![own, seen])
    };
    let approvals = json!([approval("approved", 101, &[odd])]);
    let data = with_repos(alex(), &[(SHOP, repo)]).page(&approvals_path(9), approvals);
    let (_fake, cloud) = cloud(data, &[SHOP]).await;

    let done = cloud.activity(day()).await.expect("facts");

    let text = format!("{done:?}");
    assert_eq!(done.facts.items.len(), 6);
    assert_eq!(text.matches("Fix[31m it").count(), 8, "{text}");
}

#[tokio::test(start_paused = true)]
async fn a_page_that_fails_takes_nothing_else_with_it() {
    let prs = (1..31).map(|x| with(pr(x, me()), "createdAt", json!(NOON)));
    let repo = Repo {
        commits: vec![on_main(made("b1", &me(), NOON), &[])],
        ..mine(prs.collect())
    };
    let mut data = with_repos(alex(), &[(SHOP, repo)]);
    data.fail_after("DoneInPrs", 1);
    let (fake, cloud) = cloud(data, &[SHOP]).await;

    let facts = cloud.activity(day()).await.expect("facts").facts;

    assert_eq!(facts.items.len(), 11, "ten pull requests and the commit");
    assert_eq!(gaps(&facts), [(Lacks::Something, SHOP)]);
    assert_eq!(asked(&fake).len(), 3, "the page isn't asked for again");
}

#[tokio::test(start_paused = true)]
async fn a_pull_request_on_two_pages_is_given_once() {
    let opened = |x| with(pr(x, me()), "createdAt", json!(NOON));
    // Somebody opened another one after the first page.
    let mut prs: Vec<Value> = (1..11).map(opened).collect();
    prs.push(opened(10));

    let done = read_all(&[(SHOP, mine(prs))]).await;

    assert_eq!((done.facts.items.len(), done.prs.len()), (10, 10));
}

#[tokio::test(start_paused = true)]
async fn what_is_missing_without_a_reason_is_named() {
    let why = "GitHub left out a part of its answer.";
    for (field, lacks) in [
        ("commits", &[Lacks::Commits][..]),
        ("reviews", &[Lacks::Reviews, Lacks::Answers]),
        ("comments", &[Lacks::Answers]),
    ] {
        let facts = read_one(mine(vec![with(pr(7, me()), field, Value::Null)])).await;
        let expected: Vec<_> = lacks.iter().map(|what| (*what, "shop/pay#7")).collect();
        assert_eq!(gaps(&facts), expected);
        assert!(facts.unread.iter().all(|unread| unread.why == why));
    }

    let facts = read_one(mine(vec![pr(7, me()), Value::Null])).await;
    assert_eq!(gaps(&facts), [(Lacks::PullRequests, SHOP)]);
    assert_eq!(facts.unread[0].why, why);

    let later = with(pr(8, me()), "createdAt", json!(AFTER));
    let mut data = with_repos(alex(), &[(SHOP, mine(vec![later]))]);
    data.change("DoneInPrs", |answer| {
        if let Some(found) = answer.pointer_mut("/data/prs/nodes/0") {
            *found = Value::Null;
        }
    });
    let (_fake, cloud) = cloud(data, &[SHOP]).await;
    let facts = cloud.activity(day()).await.expect("facts").facts;
    assert_eq!(gaps(&facts), [(Lacks::PullRequests, SHOP)]);
}

#[tokio::test(start_paused = true)]
async fn a_text_full_of_keys_is_no_burden() {
    let keys = |all: Range<u32>| all.map(|x| format!("PAY-{x} ")).collect::<String>();
    let own = with(pr(7, me()), "createdAt", json!(NOON));
    let own = with(own, "title", json!("PAY-1"));
    let few = with(own.clone(), "body", json!(keys(1..4)));
    let many = with(own, "body", json!(keys(1..400)));

    let names = async |pr: Value| {
        let done = read_all(&[(SHOP, mine(vec![pr]))]).await;
        done.prs[0].names.len()
    };

    // The branch is called `change-7`.
    assert_eq!((names(few).await, names(many).await), (4, 100));
}

#[tokio::test(start_paused = true)]
async fn deployments_are_read_down_to_that_day() {
    let old = |run| waited("a", run, BEFORE, None);
    let mut all = vec![waited("a", 1, NOON, None)];
    all.extend((2..300).map(old));
    let repo = Repo {
        deployments: all,
        ..Repo::default()
    };
    let (fake, cloud) = cloud(with_repos(alex(), &[(SHOP, repo)]), &[SHOP]).await;

    cloud.activity(day()).await.expect("facts");

    assert_eq!(asked(&fake).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_deployment_that_still_waits_was_not_approved() {
    let mut waiting = waited("a", 1, NOON, None);
    // GitHub notes that before it waits.
    let earlier = json!({
        "state": "PENDING",
        "createdAt": "2026-12-23T11:59:00Z",
        "logUrl": "https://github.com/shop/pay/actions/runs/1/job/5",
    });
    let waits = waiting["statuses"]["nodes"][0].clone();
    waiting["statuses"] = list(vec![earlier, waits]);
    let repo = Repo {
        deployments: vec![waiting],
        ..Repo::default()
    };
    let (fake, cloud) = cloud(with_repos(alex(), &[(SHOP, repo)]), &[SHOP]).await;

    let facts = cloud.activity(day()).await.expect("facts").facts;

    assert_eq!((facts, asked(&fake).len()), (Facts::default(), 2));
}

/// Two runs that waited, and what GitHub says when it is asked about the first one.
async fn with_first_run(reply: Reply) -> (Fake, Result<GitHubActivity, PortError>) {
    let repo = Repo {
        deployments: vec![
            waited("a", 1, NOON, Some(NOON)),
            waited("a", 2, NOON, Some(NOON)),
        ],
        ..Repo::default()
    };
    let data = with_repos(alex(), &[(SHOP, repo)]).page(&approvals_path(2), json!([]));
    let (fake, cloud) = cloud(data, &[SHOP]).await;
    fake.on("GET", API, &approvals_path(1), reply);
    let done = cloud.activity(day()).await;
    (fake, done)
}

#[tokio::test(start_paused = true)]
async fn a_limit_for_approvals_stops_only_them() {
    let limit = Reply::says(403, "API rate limit exceeded").left("core", 0, 1200);
    let (fake, done) = with_first_run(limit).await;
    let facts = done.expect("facts").facts;
    assert_eq!(gaps(&facts), [(Lacks::Deployments, SHOP)]);
    assert!(facts.unread[0].why.starts_with("GitHub is busy."));
    assert_eq!(asked(&fake).len(), 3, "the second run isn't asked for");

    // A run that is gone says nothing about the other one.
    let (fake, done) = with_first_run(Reply::says(404, "Not Found")).await;
    assert_eq!(done.expect("facts").facts.unread.len(), 1);
    assert_eq!(asked(&fake).len(), 4);

    let refused = Reply::says(401, "Bad credentials");
    let (_fake, done) = with_first_run(refused).await;
    assert!(matches!(done, Err(PortError::Login { .. })), "{done:?}");
}

#[tokio::test(start_paused = true)]
async fn approvals_that_an_organization_hides_are_named() {
    let link = "partial-results; organizations=21955855";
    let some = json!([approval("approved", 101, &["a"])]);
    let some = Reply::json(200, &some).header("X-GitHub-SSO", link);

    let (_fake, done) = with_first_run(some).await;

    let facts = done.expect("facts").facts;
    assert_eq!(words(&facts), ["deployed 1 to a"]);
    assert_eq!(gaps(&facts), [(Lacks::Deployments, SHOP)]);
}

#[tokio::test(start_paused = true)]
async fn what_was_opened_that_day_comes_before_older_ones_that_changed() {
    let mut all: Vec<Value> = (100..205).map(|x| pr(x, me())).collect();
    all.push(with(pr(7, me()), "createdAt", json!(NOON)));

    let facts = read_one(mine(all)).await;

    assert_eq!(words(&facts), ["opened shop/pay#7"]);
    let whys: Vec<_> = facts.unread.iter().map(|x| x.why.as_str()).collect();
    assert_eq!(whys, [CUT.replace("{all}", "106")]);
}

#[tokio::test(start_paused = true)]
async fn an_older_day_is_read_although_much_was_opened_since() {
    let since = (100..205).map(|x| {
        let minutes = jiff::SignedDuration::from_mins(x.into());
        let created = (at(AFTER) + minutes).to_string();
        with(pr(x, me()), "createdAt", json!(created))
    });
    let mut all: Vec<Value> = since.collect();
    // Its commits were written before it was opened.
    let early = commits(vec![made("a1", &me(), NOON)]);
    all[0] = with(all[0].clone(), "commits", early);
    let opened = with(pr(7, me()), "createdAt", json!(NOON));
    let commit = commits(vec![made("a2", &me(), NOON)]);
    all.push(with(opened, "commits", commit));
    let yes = list(vec![review("APPROVED", "", NOON, vec![])]);
    all.push(with(pr(8, lena()), "reviews", yes));

    let facts = read_one(mine(all)).await;

    let mut words = words(&facts);
    words.sort();
    let expected = [
        "Approved shop/pay#8",
        "commit a1",
        "commit a2",
        "opened shop/pay#7",
    ];
    assert_eq!(words, expected);
    let whys: Vec<_> = facts.unread.iter().map(|x| x.why.as_str()).collect();
    assert_eq!(whys, [CUT.replace("{all}", "107")]);
}

#[tokio::test(start_paused = true)]
async fn my_commits_stay_if_i_merged_the_pull_request_of_a_colleague() {
    let mine = |sha: &str| on_main(made(sha, &me(), NOON), &[(SHOP, 9)]);
    let ways = [
        // A merge, a rebase whose last commit is mine, and a squash that GitHub gives to me.
        (vec![merge_made("m", &[(SHOP, 9)]), mine("b1")], vec!["b1"]),
        (vec![mine("m"), mine("b1")], vec!["m", "b1"]),
        (vec![mine("m")], vec!["m"]),
        // It came with this pull request, but it isn't what the button made.
        (vec![merge_made("b1", &[(SHOP, 9)])], vec!["b1"]),
    ];
    for (commits, expected) in ways {
        let closed = merged(pr(9, lena()), me(), NOON);
        let repo = Repo {
            merged: vec![with(closed, "mergeCommit", json!({"oid": "m"}))],
            commits,
            ..Repo::default()
        };

        let facts = read_one(repo).await;

        let commits = expected.iter().map(|sha| format!("commit {sha}"));
        let merge = ["merged shop/pay#9".to_string()];
        let expected: Vec<_> = merge.into_iter().chain(commits).collect();
        assert_eq!(words(&facts), expected);
        assert_eq!(facts.unread, []);
    }
}

#[tokio::test(start_paused = true)]
async fn a_squash_of_commits_that_belong_to_nobody_stays() {
    let all = commits(vec![made("a1", &Value::Null, NOON)]);
    let own = with(pr(7, me()), "commits", all);
    let own = merged(own, me(), NOON);
    let own = with(own, "mergeCommit", json!({"oid": "b1"}));
    let read = async |commit: Value| {
        let repo = Repo {
            commits: vec![commit],
            ..mine(vec![own.clone()])
        };
        words(&read_one(repo).await)
    };

    let squashed = on_main(made("b1", &me(), NOON), &[(SHOP, 7)]);
    assert_eq!(read(squashed).await, ["merged shop/pay#7", "commit b1"]);
    let merge = merge_made("b1", &[(SHOP, 7)]);
    assert_eq!(read(merge).await, ["merged shop/pay#7"]);
}

/// GitHub changes its answer about commits, merges and deployments like this.
async fn with_odd_answer(repo: Repo, change: impl Fn(&mut Value) + Send + 'static) -> Facts {
    let mut data = with_repos(alex(), &[(SHOP, repo)]);
    data.change("DoneInRepo", change);
    let (_fake, cloud) = cloud(data, &[SHOP]).await;
    cloud.activity(day()).await.expect("facts").facts
}

#[tokio::test(start_paused = true)]
async fn what_lacks_in_the_lists_of_a_repo_is_named() {
    let commit = |sha: &str| on_main(made(sha, &me(), NOON), &[]);
    let repo = || Repo {
        commits: vec![commit("b1"), commit("b2")],
        merged: vec![merged(pr(9, lena()), me(), NOON)],
        deployments: vec![waited("a", 1, BEFORE, None)],
        ..Repo::default()
    };
    assert_eq!(with_odd_answer(repo(), |_| {}).await.unread, []);

    let left_out = "GitHub left out a part of its answer.";
    let commits = "/repository/defaultBranchRef/target/commits";
    let deployments = "/repository/deployments";
    let cases: [(String, Value, Lacks); 8] = [
        (format!("{commits}/nodes/1"), Value::Null, Lacks::Commits),
        (commits.into(), Value::Null, Lacks::Commits),
        (
            "/repository/defaultBranchRef/target".into(),
            Value::Null,
            Lacks::Commits,
        ),
        // It goes on, and nobody says where.
        (format!("{commits}/totalCount"), json!(80), Lacks::Commits),
        ("/merged".into(), Value::Null, Lacks::PullRequests),
        ("/merged/nodes/0".into(), Value::Null, Lacks::PullRequests),
        (deployments.into(), Value::Null, Lacks::Deployments),
        (
            format!("{deployments}/nodes/0"),
            Value::Null,
            Lacks::Deployments,
        ),
    ];
    for (path, value, what) in cases {
        let place = path.clone();
        let change = move |answer: &mut Value| {
            *answer
                .pointer_mut(&format!("/data{place}"))
                .expect("a place") = value.clone();
        };
        let facts = with_odd_answer(repo(), change).await;

        assert_eq!(gaps(&facts), [(what, SHOP)], "{path}");
        assert_eq!(facts.unread[0].why, left_out);
    }
    let ends_early = async |created: &str| {
        let repo = Repo {
            deployments: vec![waited("a", 1, created, None)],
            ..Repo::default()
        };
        let change = |answer: &mut Value| {
            answer["data"]["repository"]["deployments"]["totalCount"] = json!(80);
        };
        with_odd_answer(repo, change).await
    };
    assert_eq!(gaps(&ends_early(NOON).await), [(Lacks::Deployments, SHOP)]);
    assert_eq!(gaps(&ends_early(BEFORE).await), [], "the rest is older");
    let empty = with_odd_answer(Repo::default(), |answer| {
        answer["data"]["repository"]["defaultBranchRef"] = Value::Null;
    });
    assert_eq!(empty.await, Facts::default(), "it has no branch yet");
}

#[tokio::test(start_paused = true)]
async fn a_deployment_that_lacks_before_older_ones_is_named() {
    let mut all = vec![Value::Null, waited("a", 1, NOON, None)];
    all.extend((2..80).map(|run| waited("a", run, BEFORE, None)));
    let repo = Repo {
        deployments: all,
        ..Repo::default()
    };

    let facts = read_one(repo).await;

    assert_eq!(gaps(&facts), [(Lacks::Deployments, SHOP)]);
}

#[tokio::test(start_paused = true)]
async fn a_deployment_whose_steps_lack_is_named() {
    let read = async |statuses: Value, created: &str| {
        let deployment = with(waited("a", 1, created, None), "statuses", statuses);
        let repo = Repo {
            deployments: vec![deployment],
            ..Repo::default()
        };
        read_one(repo).await.unread
    };
    let step = |_| json!({"state": "IN_PROGRESS", "createdAt": NOON, "logUrl": null});
    let unread = Unread {
        what: Lacks::Deployments,
        place: Some(SHOP.into()),
        why: "Not every step of a deployment to a was read, so an approval may be missing.".into(),
    };

    let expected = std::slice::from_ref(&unread);
    assert_eq!(read(Value::Null, NOON).await, expected);
    assert_eq!(read(list((0..60).map(step)), NOON).await, expected);
    let hidden = list([step(0), Value::Null]);
    assert_eq!(read(hidden, NOON).await, expected);
    assert_eq!(read(list((0..50).map(step)), NOON).await, []);
    assert_eq!(read(Value::Null, AFTER).await, [], "it came later");
}

#[tokio::test(start_paused = true)]
async fn each_reply_on_the_work_of_a_colleague_is_an_answer() {
    let replies = vec![line(1, Some(me())), line(2, Some(Value::Null))];
    let review = review("COMMENTED", "", NOON, replies);
    let pr = with(pr(7, lena()), "reviews", list(vec![review]));

    let facts = read_one(mine(vec![pr])).await;

    let expected = ["answer in shop/pay#7", "answer in shop/pay#7"];
    assert_eq!(words(&facts), expected);
}

#[tokio::test(start_paused = true)]
async fn one_reason_does_not_hide_another_gap() {
    let repo = |refused| Repo {
        refused: vec![refused],
        ..mine(vec![with(pr(7, me()), "reviews", Value::Null), Value::Null])
    };

    let facts = read_one(repo(("DoneInRepo", "repository.deployments"))).await;
    let expected = [
        (Lacks::Deployments, SHOP),
        (Lacks::PullRequests, SHOP),
        (Lacks::Reviews, "shop/pay#7"),
        (Lacks::Answers, "shop/pay#7"),
    ];
    assert_eq!(gaps(&facts), expected);

    let facts = read_one(repo(("DoneInPrs", "prs.nodes.0.reviews"))).await;
    let expected = [
        (Lacks::Reviews, SHOP),
        (Lacks::Answers, SHOP),
        (Lacks::PullRequests, SHOP),
    ];
    assert_eq!(gaps(&facts), expected, "that explains the reviews");

    let mut long = commits(vec![made("a1", &me(), NOON)]);
    long["totalCount"] = json!(300);
    let repo = Repo {
        refused: vec![("DoneInPrs", "prs.nodes.0.commits")],
        ..mine(vec![pr(7, me()), with(pr(8, me()), "commits", long)])
    };
    let facts = read_one(repo).await;
    let expected = [(Lacks::Commits, SHOP), (Lacks::Commits, "shop/pay#8")];
    assert_eq!(gaps(&facts), expected, "it is long for another reason");
}

#[tokio::test(start_paused = true)]
async fn many_pull_requests_leave_time_for_the_commits() {
    let prs = (1..101).map(|x| with(pr(x, me()), "createdAt", json!(NOON)));
    let repo = Repo {
        commits: vec![on_main(made("b1", &me(), NOON), &[])],
        ..mine(prs.collect())
    };
    let mut data = with_repos(alex(), &[(SHOP, repo)]);
    data.slow("DoneInPrs", Duration::from_secs(4));
    data.slow("DoneInRepo", Duration::from_secs(4));
    let (_fake, cloud) = cloud(data, &[SHOP]).await;

    let facts = cloud.activity(day()).await.expect("facts").facts;

    let words = words(&facts);
    assert!(words.contains(&"commit b1".into()), "{words:?}");
    assert!(words.len() > 40, "{words:?}");
    assert_eq!(gaps(&facts), [(Lacks::Something, SHOP)]);
}

#[tokio::test(start_paused = true)]
async fn whoever_has_my_old_name_is_not_me() {
    let other = json!({"__typename": "User", "login": "alex", "databaseId": 999});
    let seen = with(
        review("APPROVED", "", NOON, vec![]),
        "author",
        other.clone(),
    );
    let repo = Repo {
        commits: vec![on_main(made("b1", &other, NOON), &[])],
        ..mine(vec![with(pr(7, lena()), "reviews", list(vec![seen]))])
    };

    assert_eq!(read_one(repo).await, Facts::default());
}

#[tokio::test(start_paused = true)]
async fn what_others_did_leaves_room_for_mine() {
    let of_lena = |_| {
        let review = review("APPROVED", "", NOON, vec![]);
        with(review, "author", lena())
    };
    let own = review("APPROVED", "", NOON, vec![]);
    let reviews: Vec<Value> = [own].into_iter().chain((0..60).map(of_lena)).collect();
    let theirs = |x| on_main(made(&format!("c{x}"), &lena(), NOON), &[]);
    let own = on_main(made("b1", &me(), NOON), &[]);
    let repo = Repo {
        commits: (0..600).map(theirs).chain([own]).collect(),
        ..mine(vec![with(pr(7, lena()), "reviews", list(reviews))])
    };

    let facts = read_one(repo).await;

    assert_eq!(words(&facts), ["Approved shop/pay#7", "commit b1"]);
    assert_eq!(facts.unread, []);
}

#[tokio::test(start_paused = true)]
async fn the_newest_in_a_pull_request_are_read() {
    let old = |x| made(&format!("a{x}"), &me(), BEFORE);
    let all = (0..120).map(old).chain([made("b1", &me(), NOON)]);
    let pr = with(pr(7, lena()), "commits", commits(all.collect()));
    let old = |_| review("COMMENTED", "Hm", BEFORE, vec![]);
    let new = review("APPROVED", "", NOON, vec![]);
    let pr = with(pr, "reviews", list((0..60).map(old).chain([new])));
    let old = |x| said(x, me(), BEFORE);
    let pr = with(
        pr,
        "comments",
        list((0..60).map(old).chain([said(99, me(), NOON)])),
    );

    let facts = read_one(mine(vec![pr])).await;

    let expected = ["commit b1", "Approved shop/pay#7", "answer in shop/pay#7"];
    assert_eq!(words(&facts), expected);
    assert_eq!(gaps(&facts), [(Lacks::Commits, "shop/pay#7")]);
}

#[tokio::test(start_paused = true)]
async fn a_new_deployment_is_found_before_all_old_ones() {
    let mut all: Vec<Value> = (2..300).map(|run| waited("a", run, BEFORE, None)).collect();
    all.push(waited("a", 1, NOON, Some(NOON)));
    let repo = Repo {
        deployments: all,
        ..Repo::default()
    };
    let yes = json!([approval("approved", 101, &["a"])]);
    let data = with_repos(alex(), &[(SHOP, repo)]).page(&approvals_path(1), yes);
    let (_fake, cloud) = cloud(data, &[SHOP]).await;

    let facts = cloud.activity(day()).await.expect("facts").facts;

    assert_eq!(words(&facts), ["deployed 1 to a"]);
}

#[tokio::test(start_paused = true)]
async fn the_address_of_a_run_is_never_that_of_somebody_else() {
    let read = async |url: &str| {
        let mut waiting = waited("a", 9, NOON, Some(NOON));
        for place in 0..2 {
            waiting["statuses"]["nodes"][place]["logUrl"] = json!(url);
        }
        let repo = Repo {
            deployments: vec![waiting],
            renamed: Some("shop/payments".into()),
            ..Repo::default()
        };
        let yes = json!([approval("approved", 101, &["a"])]);
        let path = "/repos/shop/payments/actions/runs/9/approvals";
        let data = with_repos(alex(), &[(SHOP, repo)]).page(path, yes);
        let (_fake, cloud) = cloud(data, &[SHOP]).await;
        cloud.activity(day()).await.expect("facts").facts
    };

    for url in [
        "https://github.com/shop/pay/actions/runs/9/job/5",
        "https://github.com/Shop/Payments/actions/runs/9",
    ] {
        let facts = read(url).await;
        let link = facts.items[0].link.as_deref();
        let expected = "https://github.com/shop/payments/actions/runs/9";
        assert_eq!(link, Some(expected));
    }
    for url in [
        "https://evil.example/\u{202e}x/actions/runs/9/job/1",
        "https://evil.example/shop/pay/actions/runs/9/job/1",
        "https://github.com.evil.example/shop/pay/actions/runs/9",
        "https://github.com/lena/pay/actions/runs/9/job/1",
        "https://github.com/shop/pay/x/actions/runs/9/job/1",
        "http://github.com/shop/pay/actions/runs/9/job/1",
    ] {
        let facts = read(url).await;
        assert!(facts.items.is_empty(), "{url}");
        let why = "GitHub doesn't say which run a deployment to a belongs to.";
        assert_eq!(facts.unread[0].why, why);
    }
}

#[tokio::test(start_paused = true)]
async fn an_unknown_number_of_later_pull_requests_is_not_none() {
    let later = with(pr(7, me()), "createdAt", json!(AFTER));
    let early = commits(vec![made("a1", &me(), NOON)]);
    let mut data = with_repos(alex(), &[(SHOP, mine(vec![with(later, "commits", early)]))]);
    data.change("DoneInPrs", |answer| answer["data"]["later"] = Value::Null);
    let (_fake, cloud) = cloud(data, &[SHOP]).await;

    let facts = cloud.activity(day()).await.expect("facts").facts;

    assert_eq!(words(&facts), ["commit a1"]);
    assert_eq!(facts.unread, []);
}
