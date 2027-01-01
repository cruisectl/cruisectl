use std::time::Duration;

use serde_json::Value;
use tokio::time::advance;

use super::*;
use crate::domain::{BoardKind, Column, Status, StatusId};
use crate::github::fake::{GitHubReply, Reply, Seen};
use crate::github::issues::Issues;
use crate::github::issues::tests::{
    Repo, World, all_statuses, closed, issue, planning, questions, time, user, with,
};
use crate::ports::{Jira, PortError};

fn keys(fetched: &Fetched) -> Vec<&str> {
    let stories = &fetched.data.as_ref().expect("data").stories;
    stories.iter().map(|story| &*story.key.0).collect()
}

fn story(fetched: &Fetched) -> &Story {
    let stories = &fetched.data.as_ref().expect("data").stories;
    assert_eq!(stories.len(), 1);
    &stories[0]
}

fn status(id: &str, name: &str) -> Status {
    Status {
        id: StatusId(id.into()),
        name: name.into(),
    }
}

/// The answer of a repo with one open issue.
fn one_list(repo: &str) -> Reply {
    let asked =
        json!({"states": ["OPEN"], "since": "1970-01-01T00:00:00Z", "after": null, "first": 50});
    Repo::of(vec![issue(1)]).list(repo, &asked)
}

fn unknown_field() -> Reply {
    let message = "Field 'planningStatuses' doesn't exist on type 'Repository'";
    let error = json!({"message": message, "extensions": {"code": "undefinedField"}});
    Reply::json(200, &json!({"errors": [error]}))
}

#[tokio::test(start_paused = true)]
async fn an_issue_becomes_a_story() {
    let one = with(
        issue(12),
        &json!({
            "title": "Round\u{1b}[2J the\ntotals",
            "issueType": {"name": "Bug\u{202e}"},
            "parent": {"number": 3, "repository": {"nameWithOwner": "shop/my-web"}},
            "assignedActors": {"nodes": [user(102, "lena"), user(103, "noa")]},
            "labels": {"nodes": [{"name": "tax\u{202e}"}, {"name": "good first issue"}]},
            "milestone": {"title": "Spring\n2027"},
            "status": planning("S3", "In progress", "started", "OPEN"),
        }),
    );
    let fetched = World::pay(vec![one.clone()]).await.all().await;
    let expected = Story {
        id: IssueId("I_12".into()),
        key: StoryKey("shop/pay#12".into()),
        title: clean("Round\u{1b}[2J the\ntotals"),
        kind: "Bug".into(),
        status: status("S3", "In progress"),
        epic: Some(StoryKey("shop/my-web#3".into())),
        sub_task_of: None,
        assignee: Some(Person {
            id: "102".into(),
            name: "lena".into(),
        }),
        points: None,
        sprint: None,
        rank: 0,
        description: String::new(),
        criteria: Vec::new(),
        comments: Vec::new(),
        readiness: Readiness::Unknown,
        updated: one["updatedAt"].as_str().and_then(|at| at.parse().ok()),
        mark: None,
        on_github: Some(Box::new(crate::domain::IssueParts {
            is_closed: false,
            labels: vec!["tax".into(), "good first issue".into()],
            milestone: Some("Spring 2027".into()),
            also_assigned: vec![Person {
                id: "103".into(),
                name: "noa".into(),
            }],
        })),
    };
    assert_eq!(story(&fetched), &expected);
    assert!(!expected.title.contains(['\u{1b}', '\n']));
    let data = fetched.data.expect("data");
    assert_eq!(data.me.id, "101");
    assert_eq!(data.board, BoardKind::BacklogColumn);
    assert_eq!(data.columns.len(), 5);
    let (missing, cut, problems) = (fetched.missing, fetched.cut, fetched.problems);
    assert!(
        missing.is_empty() && cut.is_empty() && problems.is_empty(),
        "{problems:?}"
    );
}

/// Without a question, no answer says that they were never asked for.
#[tokio::test(start_paused = true)]
async fn labels_and_the_milestone_are_asked_for() {
    let world = World::pay(vec![issue(1)]).await;
    world.all().await;
    let lists = questions(&world.fake).into_iter();
    let texts = lists.map(|seen| seen.json()["query"].to_string());
    let lists: Vec<_> = texts
        .filter(|text| text.contains("query Issues("))
        .collect();
    assert!(!lists.is_empty());
    for part in [
        "labels(first: 100) { nodes { name } }",
        "milestone { title }",
    ] {
        assert!(lists.iter().all(|text| text.contains(part)), "{part}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_user_comes_before_other_assignees() {
    for (people, expected) in [
        (vec![user(102, "lena"), user(101, "alex")], Some("alex")),
        (vec![user(102, "lena"), user(103, "noa")], Some("lena")),
        // An agent of GitHub works on it.
        (
            vec![json!({"__typename": "Bot", "databaseId": 9, "login": "copilot"})],
            Some("copilot"),
        ),
        (Vec::new(), None),
    ] {
        let people = json!({"assignedActors": {"nodes": people}});
        let fetched = World::pay(vec![with(issue(1), &people)]).await.all().await;
        let name = story(&fetched)
            .assignee
            .as_ref()
            .map(|person| &*person.name);
        assert_eq!(name, expected);
    }
}

#[tokio::test(start_paused = true)]
async fn the_newest_issue_of_all_repos_comes_first() {
    let world = World::new(vec![
        ("shop/pay", Repo::of(vec![issue(1), issue(4)])),
        ("shop/web", Repo::of(vec![issue(2), issue(3)])),
    ]);
    let fetched = world.await.all().await;
    let expected = ["shop/pay#4", "shop/web#3", "shop/web#2", "shop/pay#1"];
    assert_eq!(keys(&fetched), expected);
    let ranks = fetched.data.expect("data").stories.into_iter();
    assert_eq!(
        ranks.map(|story| story.rank).collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
}

#[tokio::test(start_paused = true)]
async fn a_repo_without_the_preview_has_open_and_closed_issues() {
    let world = World::new(vec![(
        "shop/pay",
        Repo {
            statuses: None,
            ..Repo::of(vec![issue(1), closed(2, 5)])
        },
    )]);
    let fetched = world.await.all().await;
    let data = fetched.data.expect("data");
    assert_eq!(data.board, BoardKind::Columns);
    let names: Vec<_> = data.stories.iter().map(|it| &*it.status.name).collect();
    assert_eq!(names, ["Closed", "Open"]);
    assert!(fetched.problems.is_empty() && fetched.missing.is_empty());
}

/// Nobody can say what is in it, and its open issues have to be somewhere.
#[tokio::test(start_paused = true)]
async fn a_repo_with_the_preview_and_one_without_share_a_board() {
    let without = Repo {
        statuses: None,
        ..Repo::of(vec![issue(1)])
    };
    let world = World::new(vec![
        ("shop/pay", without),
        ("shop/web", Repo::of(vec![issue(2)])),
    ]);
    let data = world.await.all().await.data.expect("data");
    let backlog = &data.columns[0].statuses;
    let names: Vec<_> = data.stories.iter().map(|it| &*it.status.name).collect();
    assert_eq!(names, ["No status", "Open"]);
    assert!(
        data.stories
            .iter()
            .all(|it| backlog.contains(&it.status.id))
    );
}

#[tokio::test(start_paused = true)]
async fn a_github_that_does_not_know_the_preview_is_asked_without_it() {
    let world = World::pay(vec![issue(1)]).await;
    world.edit(|repo| repo.statuses = None);
    let repos = world.repos.clone();
    let mut is_first = true;
    world.fake.edit(|github| {
        *github = std::mem::take(github)
            .person("ghp_made-up-by-alex", 101, "alex")
            .answers("Issues", move |asked| {
                if std::mem::take(&mut is_first) {
                    return unknown_field();
                }
                repos.lock().expect("lock")["shop/pay"].list("shop/pay", asked)
            });
    });
    let fetched = world.all().await;
    assert_eq!(fetched.data.expect("data").board, BoardKind::Columns);
    assert!(fetched.problems.is_empty(), "{:?}", fetched.problems);
    let texts = |from: usize| -> Vec<bool> {
        let asked = questions(&world.fake).split_off(from);
        let has_it = |seen: &Seen| {
            seen.json()["query"]
                .to_string()
                .contains("planningStatuses")
        };
        asked.iter().map(has_it).collect()
    };
    assert_eq!(texts(0), [true, false, false]);

    // GitHub may know it by now, and the user asks for a look.
    world.issues.try_login_again();
    world.next().await;
    assert_eq!(texts(3), [true, true]);
}

#[tokio::test(start_paused = true)]
async fn closed_issues_stay_for_two_weeks() {
    let days = |days: i64| days * 24;
    let long_ago = with(closed(3, days(15)), &json!({"updatedAt": time(1)}));
    let recent = with(closed(2, days(13)), &json!({"updatedAt": time(days(13))}));
    let world = World::pay(vec![issue(1), recent, long_ago]).await;
    assert_eq!(keys(&world.all().await), ["shop/pay#2", "shop/pay#1"]);
}

/// It would be there twice, and the open one is wrong. GitHub's times have whole seconds,
/// so both can have the same.
#[tokio::test(start_paused = true)]
async fn an_issue_that_is_closed_between_two_lists_is_shown_once() {
    for changed in [50, 0] {
        let at = time(0);
        let before = if changed == 0 {
            at.clone()
        } else {
            time(changed)
        };
        let world = World::pay(vec![
            with(issue(1), &json!({"updatedAt": before})),
            with(closed(1, 0), &json!({"updatedAt": at})),
        ]);
        let fetched = world.await.all().await;
        assert_eq!(story(&fetched).status, status("closed", "Closed"));
    }
}

#[tokio::test(start_paused = true)]
async fn all_pages_are_read() {
    let world = World::pay((1..=120).map(issue).collect()).await;
    let fetched = world.all().await;
    let all: Vec<_> = (1..=120).rev().map(|n| format!("shop/pay#{n}")).collect();
    assert_eq!(keys(&fetched), all);
    // Three pages of open ones and one of closed ones.
    assert_eq!(world.count(), 4);
    assert!(fetched.cut.is_empty() && fetched.problems.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_repo_with_too_many_issues_shows_the_newest_and_says_so() {
    let world = World::pay((1..=501).map(issue).collect()).await;
    let fetched = world.all().await;
    assert_eq!(keys(&fetched).len(), 500);
    assert_eq!(keys(&fetched)[0], "shop/pay#501");
    assert_eq!(fetched.cut, [ALL]);
    let expected = "shop/pay has more than 500 open issues. Only the newest 500 are shown.";
    assert_eq!(fetched.problems, [expected]);
}

#[tokio::test(start_paused = true)]
async fn too_many_closed_issues_are_said_as_well() {
    let recent = json!({"updatedAt": time(5)});
    let issues = (1..=201).map(|number| with(closed(number, 5), &recent));
    let fetched = World::pay(issues.collect()).await.all().await;
    assert_eq!((keys(&fetched).len(), &*fetched.cut), (200, &[ALL][..]));
    assert!(fetched.problems[0].starts_with("shop/pay has more than 200 closed issues"));
}

/// It would go on for ever.
#[tokio::test(start_paused = true)]
async fn a_list_that_never_moves_on_ends() {
    let world = World::pay(vec![issue(1)]).await;
    world.edit(|repo| repo.cursor = Some("0"));
    let fetched = world.all().await;
    assert_eq!(keys(&fetched), ["shop/pay#1"]);
    assert_eq!(fetched.cut, [ALL]);
    assert!(world.count() <= 4, "{}", world.count());
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_github_leaves_out_is_missed() {
    let world = World::pay(vec![issue(1), issue(2)]).await;
    world.edit(|repo| {
        repo.left_out = vec![2];
        repo.errors = vec![("FORBIDDEN", "repository.issues.nodes.0")];
    });
    let fetched = world.all().await;
    assert_eq!(keys(&fetched), ["shop/pay#1"]);
    assert_eq!(fetched.cut, [ALL]);
    let problem = &fetched.problems[0];
    assert!(problem.starts_with("shop/pay: GitHub left out something of the open issues."));
    assert!(problem.contains("Something is FORBIDDEN"), "{problem}");
    // Also if GitHub gives no reason.
    world.edit(|repo| repo.errors.clear());
    world.wait().await;
    let fetched = world.all().await;
    assert_eq!(fetched.cut, [ALL]);
    assert!(fetched.problems[0].ends_with("Open the repo on GitHub to see all of them."));
}

/// Otherwise the rest would look like all of them.
#[tokio::test(start_paused = true)]
async fn labels_and_assignees_that_github_leaves_out_are_missed() {
    for part in [
        json!({"labels": null}),
        json!({"labels": {"nodes": [null, {"name": "tax"}]}}),
        json!({"assignedActors": {"nodes": [null, user(103, "noa")]}}),
    ] {
        let fetched = World::pay(vec![with(issue(1), &part)]).await.all().await;
        assert_eq!(keys(&fetched), ["shop/pay#1"], "{part}");
        assert_eq!(fetched.cut, [ALL], "{part}");
        assert!(fetched.problems[0].contains("left out something"));
    }
}

#[tokio::test(start_paused = true)]
async fn an_issue_stays_without_its_refused_labels_or_milestone() {
    for (part, path) in [
        ("labels", "repository.issues.nodes.0.labels"),
        ("milestone", "repository.issues.nodes.0.milestone"),
    ] {
        let world = World::pay(vec![with(issue(1), &json!({part: null}))]).await;
        world.edit(|repo| repo.errors = vec![("FORBIDDEN", path)]);
        let fetched = world.all().await;
        assert_eq!(keys(&fetched), ["shop/pay#1"], "{part}");
        assert_eq!(fetched.cut, [ALL], "{part}");
        assert!(fetched.problems[0].contains("Something is FORBIDDEN"));
    }
}

/// GitHub says only in a header that an organization wants another login.
#[tokio::test(start_paused = true)]
async fn issues_that_need_another_login_are_missed() {
    let world = World::pay(vec![issue(1)]).await;
    let partial =
        one_list("shop/pay").header("X-GitHub-SSO", "partial-results; organizations=21955855");
    world.edit(|repo| repo.broken = Some(partial));
    let fetched = world.all().await;
    assert_eq!(keys(&fetched), ["shop/pay#1"]);
    assert_eq!(fetched.cut, [ALL]);
    assert!(fetched.problems[0].contains("left out something"));
    // Whole issues are missed, so the others have all they need.
    let status = &fetched.data.expect("data").stories[0].status;
    assert_eq!(status.name, "No status");
}

/// "No status" would be a claim that nobody checked.
#[tokio::test(start_paused = true)]
async fn a_status_that_can_not_be_read_is_unknown() {
    let world = World::pay(vec![issue(1), issue(2)]).await;
    world.edit(|repo| repo.errors = vec![("FORBIDDEN", "repository.issues.nodes.0.status")]);
    let fetched = world.all().await;
    let data = fetched.data.expect("data");
    let names: Vec<_> = data.stories.iter().map(|it| &*it.status.name).collect();
    assert_eq!(names, ["Unknown", "No status"]);
    assert_eq!(fetched.problems.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn without_the_list_of_statuses_the_columns_come_from_the_issues() {
    let own = planning("S3", "In progress", "started", "OPEN");
    let world = World::pay(vec![with(issue(1), &json!({"status": own}))]).await;
    world.edit(|repo| {
        repo.statuses = None;
        repo.errors = vec![("FORBIDDEN", "repository.planningStatuses")];
    });
    let fetched = world.all().await;
    assert_eq!(fetched.missing, [Part::Columns]);
    let data = fetched.data.as_ref().expect("data");
    let names: Vec<_> = data.columns.iter().map(|column| &*column.name).collect();
    assert_eq!(names, ["Backlog", "In progress", "Done"]);
    assert!(fetched.problems[0].contains("columns can be missing"));
}

#[tokio::test(start_paused = true)]
async fn a_repo_that_fails_does_not_stop_the_others() {
    for (reply, missing, cut) in [
        // Another try may work, so the engine keeps what it has.
        (Reply::says(500, "Oops"), vec![ALL], Vec::new()),
        (
            Reply::graph(&json!({"repository": null}), &[("NOT_FOUND", "repository")]),
            Vec::new(),
            vec![ALL],
        ),
    ] {
        let broken = Repo {
            broken: Some(reply),
            ..Repo::default()
        };
        let repos = vec![("shop/pay", broken), ("shop/web", Repo::of(vec![issue(2)]))];
        let fetched = World::new(repos).await.all().await;
        assert_eq!(keys(&fetched), ["shop/web#2"]);
        assert_eq!((fetched.missing, fetched.cut), (missing, cut));
        assert_eq!(fetched.problems.len(), 1);
        assert!(fetched.problems[0].starts_with("shop/pay: "));
    }
}

/// An empty board would look like a repo without issues.
#[tokio::test(start_paused = true)]
async fn without_any_repo_that_can_be_read_there_is_an_error() {
    let world = World::pay(vec![issue(1)]).await;
    world.edit(|repo| repo.has_issues = false);
    let error = world.issues.fetch(&Ask::everything()).await;
    let text = format!("shop/pay: {SWITCHED_OFF}");
    assert_eq!(error, Err(PortError::Refused(text)));
    world.edit(|repo| repo.broken = Some(Reply::says(500, "Oops")));
    world.wait().await;
    let error = world.issues.fetch(&Ask::everything()).await;
    assert!(matches!(error, Err(PortError::NoAnswer(_))), "{error:?}");
    let nothing = World::new(Vec::new()).await;
    let error = nothing.issues.fetch(&Ask::everything()).await;
    assert_eq!(error, Err(PortError::NotSent(NO_REPO.into())));
}

#[tokio::test(start_paused = true)]
async fn a_limit_ends_the_round() {
    let limited = Reply::says(403, "API rate limit exceeded").left("graphql", 0, 600);
    let broken = Repo {
        broken: Some(limited),
        ..Repo::default()
    };
    let world = World::new(vec![("shop/web", Repo::default()), ("shop/pay", broken)]).await;
    let error = world.issues.fetch(&Ask::everything()).await;
    assert!(matches!(error, Err(PortError::Busy { .. })), "{error:?}");
    assert_eq!(world.count(), 3);
}

/// The engine asks every few seconds.
#[tokio::test(start_paused = true)]
async fn the_lists_are_read_once_a_minute() {
    let world = World::pay(vec![issue(1)]).await;
    world.all().await;
    assert_eq!(world.count(), 2);
    advance(Duration::from_secs(50)).await;
    assert_eq!(world.next().await.data, None);
    assert_eq!(world.count(), 2);
    advance(Duration::from_secs(11)).await;
    // Nothing changed meanwhile.
    assert_eq!(world.next().await.data, None);
    assert_eq!(world.count(), 4);
    advance(Duration::from_secs(61)).await;
    world.edit(|repo| repo.issues.push(issue(2)));
    assert_eq!(keys(&world.next().await).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn whoever_needs_the_lists_now_gets_them() {
    let world = World::pay(vec![issue(1)]).await;
    world.all().await;
    let changed = Ask {
        changed: vec![IssueId("I_1".into())],
        whole: false,
    };
    world.issues.fetch(&changed).await.expect("an answer");
    assert_eq!(world.count(), 4);
    world.issues.try_login_again();
    world.next().await;
    assert_eq!(world.count(), 6);
    // Whoever doesn't have the last answer gets it, although nothing changed.
    assert_eq!(keys(&world.all().await), ["shop/pay#1"]);
}

#[tokio::test(start_paused = true)]
async fn a_problem_stays_until_the_next_look() {
    let world = World::pay(vec![issue(1), issue(2)]).await;
    world.edit(|repo| repo.left_out = vec![2]);
    let first = world.all().await;
    assert_eq!(first.problems.len(), 1);
    let second = world.next().await;
    assert_eq!((second.cut, second.problems), (first.cut, first.problems));
    assert_eq!(world.count(), 2);
}

/// A repo that comes back brings no news if its issues are the same, but the engine has
/// to know that nothing is missing any more.
#[tokio::test(start_paused = true)]
async fn the_end_of_a_failure_is_news() {
    let web = Repo::default();
    let world = World::new(vec![
        ("shop/pay", Repo::of(vec![issue(1)])),
        ("shop/web", web),
    ])
    .await;
    world.edit_repo("shop/web", |repo| {
        repo.broken = Some(Reply::says(500, "Oops"));
    });
    assert_eq!(world.all().await.missing, [ALL]);
    advance(Duration::from_secs(61)).await;
    world.edit_repo("shop/web", |repo| repo.broken = None);
    let fetched = world.next().await;
    assert_eq!(keys(&fetched), ["shop/pay#1"]);
    assert!(fetched.missing.is_empty() && fetched.problems.is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_last_of_the_limit_is_for_the_user() {
    let world = World::pay(vec![issue(1)]).await;
    world.all().await;
    let list = |left: u32| {
        let data: Value = json!({"repository": {
            "nameWithOwner": "shop/pay",
            "hasIssuesEnabled": true,
            "planningStatuses": null,
            "issues": {"pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": []},
        }});
        Reply::graph(&data, &[]).left("graphql", left, 2_800)
    };
    world.edit(|repo| repo.broken = Some(list(100)));
    world.wait().await;
    world.next().await;
    let count = world.count();
    advance(Duration::from_secs(1_000)).await;
    let fetched = world.next().await;
    assert_eq!(
        (fetched.data, fetched.problems),
        (None, vec![NEARLY_USED_UP.into()])
    );
    assert_eq!(world.count(), count);
    // The user presses the key for it.
    world.issues.try_login_again();
    world.next().await;
    assert_eq!(world.count(), count + 2);
}

/// Whatever it's about, the board would look complete.
#[tokio::test(start_paused = true)]
async fn an_error_without_a_known_place_is_said() {
    for path in [
        "",
        "repository",
        "repository.issues",
        "repository.issues.nodes",
        "repository.nameWithOwner",
    ] {
        let world = World::pay(vec![issue(1)]).await;
        world.edit(|repo| repo.errors = vec![("FORBIDDEN", path)]);
        let fetched = world.all().await;
        assert_eq!(keys(&fetched), ["shop/pay#1"]);
        assert_eq!(fetched.cut, [ALL], "{path}");
        let problem = &fetched.problems[0];
        assert!(problem.contains("Something is FORBIDDEN"), "{problem}");
    }
}

/// The board would change as if the repo had no preview, or lose a column.
#[tokio::test(start_paused = true)]
async fn missing_statuses_are_said_wherever_the_error_is() {
    let mut one_less = all_statuses();
    one_less[2] = Value::Null;
    for (statuses, errors) in [
        (None, vec![("FORBIDDEN", "")]),
        (None, vec![("FORBIDDEN", "repository")]),
        (
            Some(one_less.clone()),
            vec![("FORBIDDEN", "repository.planningStatuses.nodes.2")],
        ),
        (Some(one_less), Vec::new()),
    ] {
        let has_reason = !errors.is_empty();
        let world = World::pay(vec![issue(1)]).await;
        world.edit(|repo| {
            repo.statuses = statuses;
            repo.errors = errors;
        });
        let fetched = world.all().await;
        assert_eq!(fetched.missing, [Part::Columns]);
        let data = fetched.data.as_ref().expect("data");
        assert_eq!(data.board, BoardKind::BacklogColumn);
        let said = |text: &String| text.contains("columns can be missing");
        let problem = fetched.problems.iter().find(|text| said(text));
        let problem = problem.expect("a problem with the columns");
        assert_eq!(problem.contains("Something is FORBIDDEN"), has_reason);
    }
}

#[tokio::test(start_paused = true)]
async fn a_repo_that_fails_keeps_its_last_list_and_the_others_go_on() {
    let world = World::new(vec![
        ("shop/pay", Repo::of(vec![issue(1)])),
        ("shop/web", Repo::of(vec![issue(2)])),
    ])
    .await;
    world.all().await;
    world.edit_repo("shop/pay", |repo| {
        repo.broken = Some(Reply::says(500, "Oops"));
    });
    world.edit_repo("shop/web", |repo| repo.issues.push(issue(3)));
    world.wait().await;
    let fetched = world.next().await;
    assert_eq!(keys(&fetched), ["shop/web#3", "shop/web#2", "shop/pay#1"]);
    assert!(fetched.missing.is_empty() && fetched.cut.is_empty());
    let [problem] = &*fetched.problems else {
        panic!("{:?}", fetched.problems)
    };
    assert!(problem.starts_with("shop/pay: "), "{problem}");
    assert!(problem.contains("shown as they were at 20"), "{problem}");

    // Nobody may see it any more.
    world.edit_repo("shop/pay", |repo| {
        repo.broken = Some(Reply::graph(
            &json!({"repository": null}),
            &[("NOT_FOUND", "repository")],
        ));
    });
    world.wait().await;
    let fetched = world.next().await;
    assert_eq!(keys(&fetched), ["shop/web#3", "shop/web#2"]);
    assert_eq!(fetched.cut, [ALL]);
}

/// The old list of a repo that fails doesn't have our change.
#[tokio::test(start_paused = true)]
async fn a_change_of_ours_is_missed_until_its_repo_is_read() {
    let world = World::new(vec![
        ("shop/pay", Repo::of(vec![issue(1)])),
        ("shop/web", Repo::of(vec![issue(2)])),
    ])
    .await;
    world.all().await;
    world.edit(|repo| repo.broken = Some(Reply::says(500, "Oops")));
    let ask = Ask {
        changed: vec![IssueId("I_1".into())],
        whole: false,
    };
    let fetched = world.issues.fetch(&ask).await.expect("an answer");
    assert_eq!(fetched.missing, [ALL]);
    world.wait().await;
    let fetched = world.all().await;
    assert_eq!(fetched.missing, [ALL]);
    world.edit(|repo| repo.broken = None);
    world.wait().await;
    let fetched = world.next().await;
    assert!(fetched.data.is_some() && fetched.missing.is_empty());
}

/// Only the repo with the change is read again.
#[tokio::test(start_paused = true)]
async fn a_change_brings_a_look_at_its_repo_only() {
    let world = World::new(vec![
        ("shop/pay", Repo::of(vec![issue(1)])),
        ("shop/web", Repo::of(vec![issue(2)])),
    ])
    .await;
    world.all().await;
    for (id, count) in [("I_1", 2), ("I_77", 4)] {
        let before = world.count();
        let ask = Ask {
            changed: vec![IssueId(id.into())],
            whole: false,
        };
        world.issues.fetch(&ask).await.expect("an answer");
        assert_eq!(world.count() - before, count, "{id}");
    }
}

/// The engine gives up after five minutes, and all would be lost.
#[tokio::test(start_paused = true)]
async fn many_slow_repos_are_read_in_several_rounds() {
    let names: Vec<_> = (0..12).map(|n| format!("shop/r{n:02}")).collect();
    let slow = |number: u32| Repo {
        takes: Duration::from_secs(5),
        ..Repo::of(vec![issue(number)])
    };
    let repos = names.iter().zip(1..).map(|(name, n)| (&**name, slow(n)));
    let world = World::new(repos.collect()).await;
    let started = Instant::now();
    let first = world.all().await;
    assert!(started.elapsed() < Duration::from_secs(25));
    assert_eq!(keys(&first).len(), 2);
    assert_eq!(first.missing, [ALL]);
    let expected = "The issues of 10 repos aren't read yet. They come next.";
    assert_eq!(first.problems, [expected]);
    // By the end, another look at the first ones is due too, but they waited less.
    let mut last = first;
    for _ in 0..5 {
        last = world.next().await;
    }
    assert_eq!(keys(&last).len(), 12);
    assert!(last.missing.is_empty() && last.problems.is_empty());
}

/// It would be the first one again each time, and no other would get its turn.
#[tokio::test(start_paused = true)]
async fn a_repo_that_takes_too_long_makes_room_for_the_others() {
    let slow = Repo {
        takes: Duration::from_secs(15),
        ..Repo::of((1..=500).map(issue).collect())
    };
    let world = World::new(vec![
        ("shop/pay", slow),
        ("shop/web", Repo::of(vec![issue(2)])),
    ])
    .await;
    let started = Instant::now();
    let first = world.issues.fetch(&Ask::everything()).await;
    assert!(started.elapsed() < Duration::from_secs(130));
    assert!(matches!(first, Err(PortError::NoAnswer(_))), "{first:?}");
    let second = world.all().await;
    assert_eq!(keys(&second), ["shop/web#2"]);
    assert_eq!(second.missing, [ALL]);
}

/// The pull requests are read with the same login, and only one request goes out at once.
#[tokio::test(start_paused = true)]
async fn a_slow_repo_makes_room_for_the_others_while_something_else_is_read() {
    let slow = |seconds: u64| Repo {
        takes: Duration::from_secs(seconds),
        ..Repo::of((1..=500).map(issue).collect())
    };
    for seconds in [7, 9, 11] {
        let web = Repo::of(vec![issue(501)]);
        let world = World::new(vec![("shop/pay", slow(9)), ("shop/web", web)]).await;
        world.add("shop/other", slow(seconds));
        let other = Issues::new(world.issues.client.clone(), vec!["shop/other".into()]);
        let busy = tokio::spawn(async move {
            loop {
                other.try_login_again();
                other.fetch(&Ask::everything()).await.ok();
                tokio::task::yield_now().await;
            }
        });
        let first = world.issues.fetch(&Ask::everything()).await;
        assert!(matches!(first, Err(PortError::NoAnswer(_))), "{first:?}");
        let second = world.all().await;
        assert_eq!(keys(&second), ["shop/web#501"], "{seconds}");
        busy.abort();
    }
}

/// Only GitHub can say that there is nothing to see any more.
#[tokio::test(start_paused = true)]
async fn an_error_that_says_nothing_about_the_issues_leaves_them_on_the_board() {
    let nothing = json!({"repository": null});
    let sso = "required; url=https://github.com/orgs/shop/sso?authorization_request=A1";
    let off = Repo {
        has_issues: false,
        ..Repo::default()
    };
    let asked =
        json!({"states": ["OPEN"], "since": "1970-01-01T00:00:00Z", "after": null, "first": 50});
    for (reply, stays) in [
        (Reply::says(500, "Oops"), true),
        (Reply::says(400, "Bad Request"), true),
        (Reply::graph(&nothing, &[("SOMETHING_NEW", "")]), true),
        (Reply::says(403, "Log in").header("X-GitHub-SSO", sso), true),
        (
            Reply::graph(&nothing, &[("NOT_FOUND", "repository")]),
            false,
        ),
        (
            Reply::graph(&nothing, &[("FORBIDDEN", "repository")]),
            false,
        ),
        (off.list("shop/pay", &asked), false),
    ] {
        let world = World::new(vec![
            ("shop/pay", Repo::of(vec![issue(1)])),
            ("shop/web", Repo::of(vec![issue(2)])),
        ])
        .await;
        world.all().await;
        world.edit(|repo| repo.broken = Some(reply));
        world.wait().await;
        let fetched = world.next().await;
        let [problem] = &*fetched.problems else {
            panic!("{:?}", fetched.problems)
        };
        let (count, cut, next) = if stays {
            (2, &[][..], ". Its issues are shown as they were at 20")
        } else {
            (1, &[ALL][..], ". Its issues aren't shown.")
        };
        assert!(problem.contains(next), "{problem}");
        assert_eq!(fetched.cut, cut, "{problem}");
        let board = fetched.data.map_or(2, |data| data.stories.len());
        assert_eq!(board, count, "{problem}");
    }
}

/// The user pressed the key for it, so the rest of the limit is for that.
#[tokio::test(start_paused = true)]
async fn the_user_gets_repos_that_were_never_read_with_little_left() {
    let slow = one_list("shop/pay").left("graphql", 100, 2_800);
    let slow = Repo {
        broken: Some(slow.after(Duration::from_secs(8))),
        ..Repo::default()
    };
    let web = Repo::of(vec![issue(2)]);
    let world = World::new(vec![("shop/pay", slow), ("shop/web", web)]).await;
    assert_eq!(keys(&world.all().await), ["shop/pay#1"]);
    assert_eq!(world.next().await.data, None);
    world.issues.try_login_again();
    assert_eq!(keys(&world.next().await), ["shop/web#2", "shop/pay#1"]);
}

/// The engine asks for everything every 20 seconds as long as it has nothing.
#[tokio::test(start_paused = true)]
async fn after_a_failure_there_is_a_pause_too() {
    let gone = Reply::graph(&json!({"repository": null}), &[("NOT_FOUND", "repository")]);
    // With little left of the limit, the rest is for the user.
    for (reply, count) in [(gone.clone(), 8), (gone.left("graphql", 100, 2_800), 2)] {
        let repo = || Repo {
            broken: Some(reply.clone()),
            ..Repo::default()
        };
        let world = World::new(vec![("shop/pay", repo()), ("shop/web", repo())]).await;
        for _ in 0..12 {
            let error = world.issues.fetch(&Ask::everything()).await;
            let Err(PortError::Refused(text)) = error else {
                panic!("{error:?}")
            };
            assert!(text.contains("shop/pay: ") && text.contains("shop/web: "));
            advance(Duration::from_secs(20)).await;
        }
        assert_eq!(world.count(), count);
    }
}

/// 18 pages every minute would be a fifth of what GitHub allows.
#[tokio::test(start_paused = true)]
async fn many_pages_make_the_pause_longer() {
    let many = || Repo::of((1..=400).map(issue).collect());
    let world = World::new(vec![("shop/pay", many()), ("shop/web", many())]).await;
    world.all().await;
    assert_eq!(world.count(), 18);
    advance(Duration::from_secs(70)).await;
    world.next().await;
    assert_eq!(world.count(), 18);
    advance(Duration::from_secs(3)).await;
    world.next().await;
    assert_eq!(world.count(), 36);
}

#[tokio::test(start_paused = true)]
async fn with_less_of_the_limit_left_the_pause_is_twice_as_long() {
    let world = World::pay(vec![issue(1)]).await;
    let list = one_list("shop/pay").left("graphql", 1_400, 2_800);
    world.edit(|repo| repo.broken = Some(list));
    world.all().await;
    advance(Duration::from_secs(110)).await;
    world.next().await;
    assert_eq!(world.count(), 2);
    advance(Duration::from_secs(11)).await;
    world.next().await;
    assert_eq!(world.count(), 4);
}

#[tokio::test(start_paused = true)]
async fn a_repo_without_an_owner_is_named_and_the_others_are_shown() {
    let world = World::new(vec![
        ("shop/web", Repo::of(vec![issue(1)])),
        ("pay", Repo::default()),
    ]);
    let fetched = world.await.all().await;
    assert_eq!(keys(&fetched), ["shop/web#1"]);
    assert_eq!(fetched.cut, [ALL]);
    assert!(fetched.problems[0].starts_with("pay: "));
    assert!(fetched.problems[0].contains(NO_OWNER));
}

#[tokio::test(start_paused = true)]
async fn a_status_that_was_renamed_meanwhile_has_one_column() {
    let renamed = json!({"status": planning("S3", "Doing", "started", "OPEN")});
    let world = World::pay(vec![with(issue(1), &renamed)]).await;
    let columns = world.all().await.data.expect("data").columns;
    let has_it = |column: &&Column| column.statuses.contains(&StatusId("S3".into()));
    assert_eq!(columns.iter().filter(has_it).count(), 1);
    assert!(columns.iter().all(|column| column.name != "Doing"));
}

#[tokio::test(start_paused = true)]
async fn a_repo_can_not_hide_something_in_a_key() {
    let world = World::pay(Vec::new()).await;
    world.edit(|repo| repo.broken = Some(one_list("shop/p\u{202e}ay")));
    assert_eq!(keys(&world.all().await), ["shop/pay#1"]);
}

#[tokio::test(start_paused = true)]
async fn a_check_of_a_repo_asks_for_one_issue() {
    for issues in [Vec::new(), (1..=60).map(issue).collect()] {
        let world = World::pay(issues).await;
        assert_eq!(world.issues.check_repo("shop/pay").await, Ok(()));
        let asked = questions(&world.fake);
        let [question] = &asked[..] else {
            panic!("one question, not {}", asked.len());
        };
        assert_eq!(question.json()["variables"]["first"], 1);
    }
}

#[tokio::test(start_paused = true)]
async fn a_check_says_why_the_issues_of_a_repo_can_not_be_read() {
    let nothing = json!({"repository": null});
    let not_there = Reply::graph(&nothing, &[("NOT_FOUND", "repository")]);
    let world = World::pay(vec![issue(1)]).await;
    world.edit(|repo| repo.broken = Some(not_there));
    assert_eq!(
        world.issues.check_repo("shop/pay").await,
        Err(Failed::NotFound)
    );

    world.edit(|repo| {
        repo.broken = None;
        repo.has_issues = false;
    });
    assert_eq!(
        world.issues.check_repo("shop/pay").await,
        Err(Failed::Refused(SWITCHED_OFF.into()))
    );

    assert_eq!(
        world.issues.check_repo("pay").await,
        Err(Failed::Refused(NO_OWNER.into()))
    );
}

/// A token can have the right to see the repo, but not its issues.
#[tokio::test(start_paused = true)]
async fn an_issue_that_github_refuses_fails_the_check() {
    let repo = Repo {
        errors: vec![("FORBIDDEN", "repository.issues.nodes.0")],
        left_out: vec![1],
        ..Repo::of(vec![issue(1)])
    };
    let world = World::new(vec![("shop/pay", repo)]).await;
    let error = world.issues.check_repo("shop/pay").await;
    assert!(
        matches!(error, Err(Failed::MissingRight { .. })),
        "{error:?}"
    );
}

/// Alone or both at once: that whole issues are left out says nothing about those that are
/// there, and neither does an error about another one.
#[tokio::test(start_paused = true)]
async fn issues_left_out_beside_an_error_leave_the_others_as_they_are() {
    let answer = |has_header: bool, error: Option<&'static str>, first: u8| {
        let asked = json!({
            "states": ["OPEN"], "since": "1970-01-01T00:00:00Z", "after": null, "first": first,
        });
        let mut repo = Repo::of(vec![issue(1), issue(2)]);
        repo.errors = error.map(|path| ("FORBIDDEN", path)).into_iter().collect();
        let reply = repo.list("shop/pay", &asked);
        if has_header {
            reply.header("X-GitHub-SSO", "partial-results; organizations=21955855")
        } else {
            reply
        }
    };
    let [status, planning] = [
        "repository.issues.nodes.1.status",
        "repository.planningStatuses",
    ];
    for (has_header, has_error) in [(true, false), (false, true), (true, true)] {
        let case = format!("header: {has_header}, error: {has_error}");
        let world = World::pay(vec![issue(1), issue(2)]).await;
        let list = answer(has_header, has_error.then_some(status), 50);
        world.edit(|repo| repo.broken = Some(list));
        let fetched = world.all().await;
        assert_eq!(fetched.cut, [ALL], "{case}");
        let name = &fetched.data.expect("data").stories[0].status.name;
        assert_eq!(name, "No status", "{case}");

        // An error about the columns says nothing about how many issues there are.
        let world = World::pay(vec![issue(1), issue(2)]).await;
        let list = answer(has_header, has_error.then_some(planning), 50);
        world.edit(|repo| repo.broken = Some(list));
        let cut = world.all().await.cut;
        assert_eq!(cut.contains(&ALL), has_header, "{case}");

        let world = World::pay(vec![issue(1), issue(2)]).await;
        let list = answer(has_header, has_error.then_some(planning), 1);
        world.edit(|repo| repo.broken = Some(list));
        let checked = world.issues.check_repo("shop/pay").await;
        assert!(checked.is_ok(), "{case}: {checked:?}");
    }
}
