//! What anybody merged in some time.

use super::*;
use crate::ports::MergedPrs;

const WEB: &str = "shop/web";

fn repo(prs: impl IntoIterator<Item = Value>) -> Repo {
    Repo {
        merged: prs.into_iter().collect(),
        ..Repo::default()
    }
}

fn by_lena(number: u32, at: &str) -> Value {
    merged(pr(number, lena()), lena(), at)
}

fn names(all: &MergedPrs) -> Vec<String> {
    all.prs
        .iter()
        .map(|merged| merged.pr.id.to_string())
        .collect()
}

fn lacks(all: &MergedPrs) -> Vec<(Lacks, &str, &str)> {
    let place = |unread: &'_ Unread| unread.place.is_some();
    assert!(all.unread.iter().all(place));
    let unread = all.unread.iter();
    unread
        .map(|x| (x.what, x.place.as_deref().unwrap_or_default(), &*x.why))
        .collect()
}

async fn read_merged(data: Data, repos: &[&str]) -> (Fake, Result<MergedPrs, PortError>) {
    let (fake, cloud) = cloud(data, repos).await;
    let all = cloud.merged_prs(day()).await;
    (fake, all)
}

/// The report has only those of the user.
#[tokio::test(start_paused = true)]
async fn those_of_colleagues_are_there_too() {
    let named = with(by_lena(7, NOON), "body", json!("Goes with PAY-133."));
    let named = with(named, "title", json!("PAY-142 \u{1b}[31mRetry"));
    let prs = [named, by_lena(8, BEFORE), by_lena(9, AFTER)];
    let repos = [(SHOP, repo(prs)), (WEB, repo([by_lena(7, NOON)]))];

    let (fake, all) = read_merged(with_repos(alex(), &repos), &[SHOP, WEB]).await;

    let all = all.expect("pull requests");
    assert_eq!(names(&all), ["shop/pay#7", "shop/web#7"]);
    assert_eq!(all.unread, []);
    let first = &all.prs[0];
    assert_eq!(first.url, "https://github.com/shop/pay/pull/7");
    assert_eq!(first.pr.title, "PAY-142 [31mRetry");
    assert_eq!(first.pr.branch, "change-7");
    // The name of the branch counts too.
    let keys = ["CHANGE-7", "PAY-142", "PAY-133"].map(|key| StoryKey(key.into()));
    assert_eq!(first.pr.names, keys);
    // Commits, reviews and deployments are nothing for a slide.
    assert_eq!(asked(&fake).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn all_pages_are_read_up_to_a_limit() {
    let many = |count: u32| repo((1..=count).map(|number| by_lena(number, NOON)));
    let read = async |count: u32| {
        let data = with_repos(alex(), &[(SHOP, many(count))]);
        let (fake, all) = read_merged(data, &[SHOP]).await;
        (asked(&fake).len(), all.expect("pull requests"))
    };

    let (count, all) = read(120).await;
    assert_eq!((count, all.prs.len(), lacks(&all).len()), (3, 120, 0));

    let (count, all) = read(501).await;
    assert_eq!((count, all.prs.len()), (10, 500));
    let why = "There are more than cruisectl reads, so the oldest are missing.";
    assert_eq!(lacks(&all), [(Lacks::PullRequests, SHOP, why)]);
}

#[tokio::test(start_paused = true)]
async fn a_repo_that_was_renamed_keeps_its_name_of_the_settings() {
    let renamed = Repo {
        renamed: Some("shop/payments".into()),
        ..repo([by_lena(7, NOON)])
    };

    let (_fake, all) = read_merged(with_repos(alex(), &[(SHOP, renamed)]), &[SHOP]).await;

    let all = all.expect("pull requests");
    assert_eq!(names(&all), ["shop/pay#7"]);
    assert_eq!(all.unread, []);
}

#[tokio::test(start_paused = true)]
async fn what_is_missing_is_named_and_the_rest_stays() {
    let hidden = repo([by_lena(7, NOON), Value::Null]);
    let refused = Repo {
        refused: vec![("MergedPrs", "prs")],
        ..repo([by_lena(8, NOON)])
    };
    let repos = [(SHOP, hidden), (WEB, refused)];

    let (_fake, all) = read_merged(with_repos(alex(), &repos), &["shop/secret", SHOP, WEB]).await;

    let all = all.expect("pull requests");
    assert_eq!(names(&all), ["shop/pay#7"]);
    let lacks = lacks(&all);
    let places: Vec<&str> = lacks.iter().map(|(_, place, _)| *place).collect();
    assert_eq!(places, ["shop/secret", SHOP, WEB]);
    let why = "Not found, or your login may not see it.";
    assert_eq!(lacks[0].2, why);
    assert_eq!(
        [lacks[1].2, lacks[2].2],
        [
            "GitHub left out a part of its answer.",
            "GitHub doesn't let your login do this: Something is FORBIDDEN",
        ]
    );
    assert!(lacks.iter().all(|(what, ..)| *what == Lacks::PullRequests));
}

/// A list can shift while its pages are read.
#[tokio::test(start_paused = true)]
async fn one_that_is_on_two_pages_counts_once() {
    let numbers = (1..=50).chain([50, 51]);
    let shifted = repo(numbers.map(|number| by_lena(number, NOON)));

    let (fake, all) = read_merged(with_repos(alex(), &[(SHOP, shifted)]), &[SHOP]).await;

    assert_eq!(asked(&fake).len(), 2);
    assert_eq!(all.expect("pull requests").prs.len(), 51);
}

/// What came before that is still worth something.
#[tokio::test(start_paused = true)]
async fn an_empty_budget_after_an_answer_is_a_gap() {
    let limit = json!({"errors": [{"type": "RATE_LIMITED", "message": "x"}]});
    let limit = Reply::json(200, &limit).left("graphql", 0, 1200);
    let page = json!({"hasNextPage": false, "endCursor": null});
    let first = json!({"data": {
        "repository": {"nameWithOwner": SHOP},
        "prs": {"totalCount": 0, "pageInfo": page, "nodes": []},
    }});
    let data = alex().answers("MergedPrs", move |asked| {
        let is_first = asked["name"] == "pay";
        if is_first {
            Reply::json(200, &first)
        } else {
            limit.clone()
        }
    });

    let (_fake, all) = read_merged(data, &[SHOP, WEB]).await;

    let all = all.expect("an answer");
    let lacks = lacks(&all);
    assert_eq!(lacks.len(), 1);
    assert_eq!(lacks[0].1, WEB);
    assert!(lacks[0].2.starts_with("GitHub is busy."), "{lacks:?}");
}

#[tokio::test(start_paused = true)]
async fn a_page_that_fails_costs_only_itself() {
    let prs = (1..=60).map(|number| by_lena(number, NOON));
    let mut data = with_repos(
        alex(),
        &[(SHOP, repo(prs)), (WEB, repo([by_lena(7, NOON)]))],
    );
    data.fail_after("MergedPrs", 2);

    let (_fake, all) = read_merged(data, &[SHOP, WEB]).await;

    let all = all.expect("pull requests");
    assert_eq!(all.prs.len(), 51);
    assert_eq!(lacks(&all).len(), 1);
    assert_eq!(lacks(&all)[0].1, SHOP);
}

#[tokio::test(start_paused = true)]
async fn without_any_answer_there_is_an_error() {
    let repos = [(SHOP, repo([])), (WEB, repo([]))];
    let limit = json!({"errors": [{"type": "RATE_LIMITED", "message": "x"}]});
    let limit = Reply::json(200, &limit).left("graphql", 0, 1200);
    let data = with_repos(alex(), &repos).answers("MergedPrs", move |_| limit.clone());
    let (fake, all) = read_merged(data, &[SHOP, WEB]).await;
    assert!(matches!(all, Err(PortError::Busy { .. })), "{all:?}");
    assert_eq!(asked(&fake).len(), 1, "nobody asks during a pause");

    let refused = Reply::says(401, "Bad credentials");
    let data = with_repos(alex(), &repos).answers("MergedPrs", move |_| refused.clone());
    let (_fake, all) = read_merged(data, &[SHOP, WEB]).await;
    assert!(matches!(all, Err(PortError::Login { .. })), "{all:?}");

    let (_fake, all) = read_merged(alex(), &[]).await;
    assert!(matches!(all, Err(PortError::NotSent(_))), "{all:?}");
}

#[tokio::test(start_paused = true)]
async fn what_an_organization_hides_is_missing_here_too() {
    let page = json!({"hasNextPage": false, "endCursor": null});
    let answer = json!({
        "repository": {"nameWithOwner": SHOP},
        "prs": {"totalCount": 0, "pageInfo": page, "nodes": []},
    });
    let link = "partial-results; organizations=21955855";
    // What a pull request closes doesn't count here, but the header beside it does.
    let closes = ("FORBIDDEN", "prs.nodes.0.closingIssuesReferences");
    for errors in [&[][..], &[closes]] {
        let answer = Reply::graph(&answer, errors).header("X-GitHub-SSO", link);
        let data = alex().answers("MergedPrs", move |_| answer.clone());

        let (_fake, all) = read_merged(data, &[SHOP]).await;

        let all = all.expect("an answer");
        assert_eq!(lacks(&all).len(), 1);
        assert_eq!(lacks(&all)[0].1, SHOP);
    }
}

/// Only where issues are stories. Without an answer about them, the pull request says so itself.
#[tokio::test(start_paused = true)]
async fn each_one_tells_which_issues_it_closes() {
    let issue = json!({"number": 3, "repository": {"nameWithOwner": WEB}});
    let closing = with(
        by_lena(7, NOON),
        "closingIssuesReferences",
        list(vec![issue]),
    );
    let refused = vec![("MergedPrs", "prs.nodes.0.closingIssuesReferences")];
    let closes = PrIssues {
        named: vec![(StoryKey("shop/web#3".into()), Link::Closes)],
        knows_closed: true,
    };
    for (issues, refused, expected) in [
        (true, Vec::new(), closes),
        (true, refused, PrIssues::default()),
        (false, Vec::new(), PrIssues::default()),
    ] {
        let repo = Repo {
            refused,
            ..repo([closing.clone()])
        };
        let data = with_repos(alex(), &[(SHOP, repo)]);
        let (fake, cloud) = cloud_for(data, &[SHOP], issues).await;

        let all = cloud.merged_prs(day()).await.expect("pull requests");

        let found: Vec<_> = all.prs.iter().map(|merged| &merged.pr.issues).collect();
        assert_eq!(found, [&expected]);
        assert_eq!(all.unread, []);
        assert_eq!(asked(&fake)[0].json()["variables"]["closes"], issues);
    }
}
