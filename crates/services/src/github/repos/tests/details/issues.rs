//! Which issues a pull request closes, as far as anybody needs to know.

use super::*;
use crate::domain::{Link, PrIssues, StoryKey};

const CLOSES: &str = "closingIssuesReferences";

/// One that closes an issue of another repo.
fn closing() -> Value {
    let mut pr = fine();
    pr["body"] = json!("Like #4");
    pr["headRefName"] = json!("tax");
    pr[CLOSES] = json!({"totalCount": 1, "nodes": [
        {"number": 3, "repository": {"nameWithOwner": "shop/web"}},
    ]});
    pr
}

/// With a board of issues.
async fn board(pr: Value) -> World {
    let world = World::with_issues(&[PAY]).await;
    world.put(PAY, pr);
    world
}

fn issues(named: &[(&str, Link)], knows_closed: bool) -> PrIssues {
    let named = named
        .iter()
        .map(|(key, link)| (StoryKey((*key).into()), *link));
    PrIssues {
        named: named.collect(),
        knows_closed,
    }
}

fn both() -> PrIssues {
    let named = [("shop/web#3", Link::Closes), ("shop/pay#4", Link::Guess)];
    issues(&named, true)
}

#[tokio::test(start_paused = true)]
async fn it_is_read_what_a_pull_request_closes() {
    let world = board(closing()).await;
    assert_eq!(only(world.fetch(&whole()).await).issues, both());
    // Also from the list, and by itself.
    world.gives_only_lists();
    assert_eq!(only(world.fetch(&whole()).await).issues, both());
    let named = GitHubAsk {
        changed: vec![id(PAY, 7)],
        ..next()
    };
    assert_eq!(only(world.fetch(&named).await).issues, both());

    let world = board(closing()).await;
    let now = world.cloud.pr(&id(PAY, 7)).await.expect("an answer");
    assert_eq!(now.expect("a pull request").issues, both());
    for name in ["OpenPrs", "OnePr", "WholePr"] {
        assert!(world.closes(name).iter().all(|closes| *closes), "{name}");
    }
}

/// It costs more, and an organization with a login of its own can hide a part.
#[tokio::test(start_paused = true)]
async fn with_a_board_of_jira_nobody_asks_for_issues() {
    let world = world(closing()).await;
    let pr = only(world.fetch(&whole()).await);
    assert_eq!(pr.issues, PrIssues::default());
    world.cloud.pr(&id(PAY, 7)).await.expect("an answer");
    let named = GitHubAsk {
        changed: vec![id(PAY, 7)],
        ..next()
    };
    world.fetch(&named).await;
    for name in ["OpenPrs", "OnePr", "WholePr"] {
        let asked = world.closes(name);
        assert!(!asked.is_empty() && asked.iter().all(|x| !x), "{name}");
    }
}

/// A token can lack the right for issues.
#[tokio::test(start_paused = true)]
async fn without_the_right_for_issues_only_these_stay_unknown() {
    let world = board(closing()).await;
    let mut answer = world.answer_in_full(7);
    answer["repository"]["pullRequest"][CLOSES] = Value::Null;
    let path = format!("repository.pullRequest.{CLOSES}");
    world.answers_in_full(Reply::graph(&answer, &[("FORBIDDEN", &path)]));
    let mut listed = closing();
    listed[CLOSES] = Value::Null;
    listed.as_object_mut().expect("an object").remove("whole");
    let list = json!({"repository": {
        "viewerPermission": "WRITE",
        "defaultBranchRef": {"name": "main"},
        "pullRequests": {
            "pageInfo": {"hasNextPage": false, "endCursor": null},
            "nodes": [listed],
        },
    }});
    let path = format!("repository.pullRequests.nodes.0.{CLOSES}");
    world.breaks(PAY, Reply::graph(&list, &[("FORBIDDEN", &path)]));

    let unknown = issues(&[("shop/pay#4", Link::Guess)], false);
    let first = only(world.fetch(&whole()).await);
    assert_eq!(first.issues, unknown);
    assert!(is_clean(&first), "{:?}", first.clean);
    // The next one comes from the list, with what was read in full.
    after(65).await;
    let second = only(world.fetch(&whole()).await);
    assert_eq!(second.issues, unknown);
    assert!(is_clean(&second), "{:?}", second.clean);
}

/// An error about these says nothing about what an organization hides besides.
#[tokio::test(start_paused = true)]
async fn beside_an_unknown_issue_something_else_can_be_left_out() {
    let path = format!("repository.pullRequest.{CLOSES}");
    for is_short in [false, true] {
        let world = board(closing()).await;
        let mut answer = world.answer_in_full(7);
        answer["repository"]["pullRequest"][CLOSES] = Value::Null;
        let mut answer = Reply::graph(&answer, &[("FORBIDDEN", &path)]);
        if is_short {
            answer = answer.header("X-GitHub-SSO", "partial-results; organizations=21955855");
        }
        world.answers_in_full(answer);
        let pr = only(world.fetch(&whole()).await);
        assert_eq!(is_clean(&pr), !is_short, "{:?}", pr.clean);
    }
}
