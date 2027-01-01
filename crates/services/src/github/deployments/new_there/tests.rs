use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::domain::{NewCommit, Shipped};
use crate::github::client::Client;
use crate::github::fake::deployments::{commit, compared, deployed, run, user, waiting};
use crate::github::fake::{API, Data, Fake, GitHubReply, Reply, Seen};
use crate::github::tests::start;

const HEAD: &str = "a1b2c3d4e5";
const COMPARE: &str = "/repos/shop/pay/compare";

/// GitHub with a run that waits for as many environments.
fn github(environments: u64) -> Data {
    let names = (0..environments).map(|number| {
        let name = format!("place {number}");
        waiting(number, &name, true, &[user("alex")])
    });
    let data = Data::default().person("ghp_made-up-by-alex", 101, "alex");
    data.waits(run(), &names.collect::<Vec<_>>())
}

async fn read(client: &Client) -> Vec<NewThere> {
    let on = Reader::new(client.for_user());
    let read = super::super::read(&on, "shop/pay", 9).await;
    let waiting = read.expect("an answer").waiting.into_iter();
    waiting
        .map(|its| its.new_there.expect("asked for"))
        .collect()
}

async fn of(data: Data) -> (Fake, NewThere) {
    let (fake, client) = start(data).await;
    let mut read = read(&client).await;
    (fake, read.remove(0))
}

fn since(new: NewThere) -> Shipped {
    match new {
        NewThere::Since(shipped) => shipped,
        other => panic!("{other:?}"),
    }
}

/// Why nobody knows it.
fn unknown(new: NewThere) -> String {
    match new {
        NewThere::Unknown(why) => why,
        other => panic!("{other:?}"),
    }
}

fn compare(from: &str) -> String {
    format!("{COMPARE}/{from}...{HEAD}")
}

#[tokio::test(start_paused = true)]
async fn the_commits_since_the_last_deployment_that_worked_are_named() {
    let data = github(1).deployed(&[
        // This one, and one that broke.
        deployed(HEAD, 20, &["WAITING"]),
        deployed("bbb", 19, &["FAILURE", "IN_PROGRESS"]),
        // GitHub calls all but the newest one inactive.
        deployed("ccc", 18, &["INACTIVE", "SUCCESS", "QUEUED"]),
        deployed("ddd", 17, &["INACTIVE", "SUCCESS"]),
    ]);
    let commits = [
        commit("e01", "Fix rounding\n\nIt was wrong.", Some("le\u{202e}na")),
        commit("e02", "Add \u{1b}[31mcard\u{202e} form", None),
    ];
    let (_fake, new) = of(data.page(&compare("ccc"), compared(1, &commits))).await;

    let new_commit = |sha: &str, title: &str, author: &str| NewCommit {
        sha: Sha(sha.into()),
        title: title.into(),
        author: Some(author.into()),
    };
    let expected = Shipped {
        from: Sha("ccc".into()),
        at: "2026-12-18T11:00:00Z".parse().expect("a time"),
        doubt: Some(Unsure::Failed),
        ahead: 2,
        behind: 1,
        commits: vec![
            new_commit("e02", "Add card form", "Alex Weber"),
            new_commit("e01", "Fix rounding", "lena"),
        ],
    };
    assert_eq!(since(new), expected);
}

#[tokio::test(start_paused = true)]
async fn an_environment_without_a_deployment_that_worked_is_new() {
    let failed = [deployed("bbb", 19, &["FAILURE"]), deployed("ccc", 18, &[])];
    for deployments in [&failed[..], &[]] {
        let (_fake, new) = of(github(1).deployed(deployments)).await;
        assert_eq!(new, NewThere::First);
    }
}

/// An older one could have worked.
#[tokio::test(start_paused = true)]
async fn a_list_that_is_cut_proves_nothing() {
    let cut_list = json!({"repository": {"deployments": {
        "pageInfo": {"hasNextPage": true},
        "nodes": [deployed("bbb", 19, &["FAILURE"])],
    }}});
    let mut cut_states = deployed("bbb", 19, &["IN_PROGRESS"]);
    cut_states["statuses"]["pageInfo"]["hasNextPage"] = true.into();
    let mut lost_state = deployed("bbb", 19, &["FAILURE"]);
    lost_state["statuses"]["nodes"] = json!([null]);
    let missing = json!({"repository": {"deployments": {
        "pageInfo": {"hasNextPage": false},
        "nodes": [Value::Null],
    }}});

    for data in [
        github(1).query("Deployed", Reply::graph(&cut_list, &[])),
        github(1).deployed(&[cut_states, deployed("ccc", 18, &["SUCCESS"])]),
        github(1).deployed(&[lost_state, deployed("ccc", 18, &["SUCCESS"])]),
        github(1).query("Deployed", Reply::graph(&missing, &[])),
    ] {
        let (_fake, new) = of(data).await;
        let why = unknown(new);
        assert!(
            why.starts_with("GitHub doesn't say which deployment"),
            "{why}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn of_many_commits_the_newest_are_named() {
    let commits = |from: usize, to: usize| -> Vec<Value> {
        let commit = |number| commit(&format!("e{number}"), &format!("Change {number}"), None);
        (from..=to).map(commit).collect()
    };
    let page = |commits: &[Value]| {
        let mut page = compared(0, commits);
        (page["ahead_by"], page["total_commits"]) = (250.into(), 250.into());
        Reply::json(200, &page)
    };
    let data = github(1).deployed(&[deployed("ccc", 18, &["SUCCESS"])]);
    let (fake, client) = start(data).await;
    for (from, to) in [(1, 100), (201, 250), (101, 200)] {
        fake.on("GET", API, &compare("ccc"), page(&commits(from, to)));
    }

    let shipped = since(read(&client).await.remove(0));

    assert_eq!((shipped.ahead, shipped.commits.len()), (250, 100));
    let titles = [0, 99].map(|at| shipped.commits[at].title.as_str());
    assert_eq!(titles, ["Change 250", "Change 151"]);
    let asked = fake.seen().into_iter();
    let asked = asked.filter(|seen| seen.url.path().starts_with(COMPARE));
    let page = |seen: Seen| {
        let mut query = seen.url.query_pairs();
        query.find_map(|(name, page)| (name == "page").then(|| page.to_string()))
    };
    let pages: Vec<_> = asked.filter_map(page).collect();
    assert_eq!(pages, ["1", "3", "2"]);
}

/// Two commits never differ in another way than before.
#[tokio::test(start_paused = true)]
async fn the_same_commits_are_compared_once() {
    let data = github(2).deployed(&[deployed("ccc", 18, &["SUCCESS"])]);
    let data = data.page(&compare("ccc"), compared(0, &[commit("e01", "Fix", None)]));
    let (fake, client) = start(data).await;

    for _ in 0..2 {
        let read = read(&client).await;
        assert_eq!(read.len(), 2);
        for new in read {
            assert_eq!(since(new).ahead, 1);
        }
    }

    let seen = fake.seen();
    let compared = seen
        .iter()
        .filter(|seen| seen.url.path().starts_with(COMPARE));
    assert_eq!(compared.count(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_same_commit_is_no_change() {
    let data = github(1).deployed(&[deployed(HEAD, 18, &["SUCCESS"])]);
    let (fake, new) = of(data).await;

    let shipped = since(new);
    assert_eq!(
        (shipped.ahead, shipped.behind, shipped.commits.len()),
        (0, 0, 0)
    );
    assert!(
        !fake
            .seen()
            .iter()
            .any(|seen| seen.url.path().starts_with(COMPARE))
    );
}

/// The user can decide without it.
#[tokio::test(start_paused = true)]
async fn what_can_not_be_read_is_told_beside_what_waits() {
    let worked = || github(1).deployed(&[deployed("ccc", 18, &["SUCCESS"])]);
    for (data, expected) in [
        (
            github(1).query(
                "Deployed",
                Reply::says(403, "Resource not accessible by integration"),
            ),
            "",
        ),
        (github(1).query("Deployed", Reply::text(502, "")), ""),
        // The commit that is there is gone, such as after a forced push.
        (worked(), "GitHub can't compare"),
        (worked().page(&compare("ccc"), json!({"commits": []})), ""),
    ] {
        let (_fake, new) = of(data).await;
        let why = unknown(new);
        assert!(!why.is_empty() && why.starts_with(expected), "{why}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_slow_answer_holds_nobody_up() {
    let data = github(1).deployed(&[deployed("ccc", 18, &["SUCCESS"])]);
    let (fake, client) = start(data).await;
    fake.on(
        "GET",
        API,
        &compare("ccc"),
        Reply::text(200, "").after(Duration::from_secs(60)),
    );
    let start = Instant::now();

    let new = read(&client).await.remove(0);

    assert_eq!(unknown(new), "GitHub didn't answer in time. Try again.");
    assert!(
        start.elapsed() <= Duration::from_secs(11),
        "{:?}",
        start.elapsed()
    );
}

#[tokio::test(start_paused = true)]
async fn of_many_environments_only_the_first_are_compared() {
    let data = github(8).deployed(&[]);
    let (fake, client) = start(data).await;

    let read = read(&client).await;

    let first = read.iter().filter(|new| **new == NewThere::First);
    assert_eq!((read.len(), first.count()), (8, MOST));
    assert!(unknown(read[MOST].clone()).contains("too many"));
    let asked = fake
        .seen()
        .into_iter()
        .filter(|seen| seen.url.path() == "/graphql");
    assert_eq!(asked.count(), MOST);
}

/// With the day and the hour of each state.
fn states(commit: &str, day: u32, states: &[(&str, u32, u32)]) -> Value {
    let mut deployment = deployed(commit, day, &[]);
    let state = |(state, day, hour): &(&str, u32, u32)| json!({"state": state, "createdAt": format!("2026-12-{day:02}T{hour:02}:00:00Z")});
    deployment["statuses"]["nodes"] = states.iter().map(state).collect();
    deployment
}

/// GitHub makes a deployment when a run begins to wait. The one of the 17th was let
/// through on the 20th, after the one of the 19th.
#[tokio::test(start_paused = true)]
async fn what_went_out_last_is_there() {
    let data = github(1).deployed(&[
        states("bbb", 19, &[("SUCCESS", 19, 10)]),
        states("aaa", 17, &[("SUCCESS", 20, 10), ("WAITING", 17, 10)]),
    ]);
    let (_fake, new) = of(data.page(&compare("aaa"), compared(0, &[]))).await;
    let new = since(new);
    let at = "2026-12-20T10:00:00Z".parse().expect("a time");
    assert_eq!((&new.from.0[..], new.at, new.doubt), ("aaa", at, None));
}

/// Then something else can be there by now.
#[tokio::test(start_paused = true)]
async fn what_happened_after_the_last_success_is_told() {
    let worked = || states("ccc", 18, &[("SUCCESS", 18, 10)]);
    let failed = ("FAILURE", 19, 10);
    for (other, doubt) in [
        (&[("IN_PROGRESS", 19, 9)][..], Some(Unsure::Running)),
        (&[failed, ("IN_PROGRESS", 19, 9)], Some(Unsure::Failed)),
        (&[("ERROR", 19, 10)], Some(Unsure::Failed)),
        // It waited, and somebody said no.
        (&[failed, ("WAITING", 19, 9)], None),
        (
            &[failed, ("IN_PROGRESS", 19, 9), ("WAITING", 19, 8)],
            Some(Unsure::Failed),
        ),
        // The one that worked came later.
        (&[("FAILURE", 18, 9), ("IN_PROGRESS", 18, 8)], None),
        (&[("QUEUED", 19, 9)], None),
        // The two can have the same second.
        (&[("INACTIVE", 17, 9), ("IN_PROGRESS", 17, 9)], None),
    ] {
        let data = github(1).deployed(&[states("bbb", 19, other), worked()]);
        let (_fake, new) = of(data.page(&compare("ccc"), compared(0, &[]))).await;
        let new = since(new);
        assert_eq!((&new.from.0[..], new.doubt), ("ccc", doubt), "{other:?}");
    }
}

/// A run ends after 35 days, also one that waits.
#[tokio::test(start_paused = true)]
async fn an_older_deployment_that_nobody_read_can_have_gone_out_later() {
    for (oldest, doubt) in [
        ("2026-11-20T10:00:00Z", Some(Unsure::Unread(2))),
        ("2026-11-10T10:00:00Z", None),
    ] {
        let mut old = deployed("bbb", 1, &["FAILURE"]);
        old["createdAt"] = oldest.into();
        let list = json!({"repository": {"deployments": {
            "pageInfo": {"hasNextPage": true},
            "nodes": [states("ccc", 18, &[("SUCCESS", 18, 10)]), old],
        }}});
        let data = github(1).query("Deployed", Reply::graph(&list, &[]));
        let (_fake, new) = of(data.page(&compare("ccc"), compared(0, &[]))).await;
        assert_eq!(since(new).doubt, doubt, "{oldest}");
    }
}

/// Nothing runs that long, so GitHub was never told how that one ended.
#[tokio::test(start_paused = true)]
async fn a_deployment_without_an_end_does_not_run_for_ever() {
    for (began, doubt) in [
        ("2026-03-01T10:00:00Z", None),
        ("2026-11-13T10:00:00Z", None),
        ("2026-11-14T10:00:00Z", Some(Unsure::Running)),
    ] {
        let mut old = states("bbb", 1, &[("IN_PROGRESS", 1, 10)]);
        old["createdAt"] = began.into();
        old["statuses"]["nodes"][0]["createdAt"] = began.into();
        let data = github(1).deployed(&[states("ccc", 18, &[("SUCCESS", 18, 10)]), old]);
        let (_fake, new) = of(data.page(&compare("ccc"), compared(0, &[]))).await;
        assert_eq!(since(new).doubt, doubt, "{began}");
    }
}

/// Somebody has ended it there, or one that wasn't read took its place.
#[tokio::test(start_paused = true)]
async fn what_was_taken_down_is_not_there_now() {
    for (own, doubt) in [
        (
            &[("INACTIVE", 19, 10), ("SUCCESS", 18, 10)][..],
            Some(Unsure::Ended),
        ),
        (
            &[("INACTIVE", 18, 10), ("SUCCESS", 18, 10)],
            Some(Unsure::Ended),
        ),
        // It went out again.
        (
            &[
                ("SUCCESS", 20, 10),
                ("INACTIVE", 19, 10),
                ("SUCCESS", 18, 10),
            ],
            None,
        ),
    ] {
        let data = github(1).deployed(&[states("ccc", 18, own)]);
        let (_fake, new) = of(data.page(&compare("ccc"), compared(0, &[]))).await;
        assert_eq!(since(new).doubt, doubt, "{own:?}");
    }
}

/// GitHub calls the one inactive whose place the other took.
#[tokio::test(start_paused = true)]
async fn of_two_that_went_out_in_the_same_second_the_active_one_is_there() {
    let active = &[("SUCCESS", 18, 10)][..];
    let ended = &[("INACTIVE", 18, 10), ("SUCCESS", 18, 10)][..];
    for (newer, older, expected) in [
        (active, ended, "bbb"),
        (ended, active, "aaa"),
        // Nothing tells them apart, so the newer one counts.
        (active, active, "bbb"),
    ] {
        let data = github(1).deployed(&[states("bbb", 18, newer), states("aaa", 17, older)]);
        let data = data.page(&compare("aaa"), compared(0, &[]));
        let (_fake, new) = of(data.page(&compare("bbb"), compared(0, &[]))).await;
        let new = since(new);
        assert_eq!((&new.from.0[..], new.doubt), (expected, None));
    }
}
