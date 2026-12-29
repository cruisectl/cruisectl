//! What the user did on GitHub, from here or elsewhere.

use super::*;
use crate::domain::Deed;
use crate::domain::samples::{account_on_github, deeds};
use crate::engine::core::tests::login::Two;
use crate::engine::deeds::label;

#[tokio::test(start_paused = true)]
async fn deeds_from_here_count_once() {
    let t = synced_engine().await;
    let deed = |minute, what: &str, target: &str| line(later(minute), what, target);
    t.write_log(&[
        LogEntry {
            result: "Opened shop/pay#7.".into(),
            ..deed(
                0,
                "GitHub: open a draft",
                "shop/pay: feat/pay-142 into main",
            )
        },
        deed(10, "GitHub: approve", "shop/pay#7 at abc1234"),
        deed(20, "GitHub: answer", "shop/pay#7"),
        deed(30, "GitHub: merge", "shop/pay#7 at abc1234"),
        deed(40, "GitHub: comment", "shop/pay#7"),
    ]);
    let title = || "Add card form".to_string();
    let reviewed = Did::Reviewed {
        pr: pr_of(REPO),
        title: title(),
        verdict: Verdict::Approved,
    };
    let merged = Did::Merged {
        pr: pr_of(REPO),
        title: title(),
    };
    let all = [
        opened(later(0), REPO),
        item(later(10), None, reviewed),
        item(later(20), None, Did::Answered(Place::Pr(pr_of(REPO)))),
        item(later(30), None, merged),
    ];
    t.fake.did_on_github(github(REPO, BRANCH, all.clone()));
    let with_github = t.report().await;

    t.fake.did_on_github(GitHubActivity::default());
    let alone = t.report().await;

    let page = Some("https://github.com/shop/pay/pull/7".to_string());
    let known = all.clone().map(|item| Item {
        story: Some(key(STORY)),
        link: page.clone(),
        ..item
    });
    assert_eq!(with_github.items, known);
    // The log has no links, and the page of the story would be another one.
    assert!(
        alone.items.iter().all(|item| item.link == page),
        "{alone:?}"
    );
    let times = |facts: &Facts| facts.items.iter().map(|item| item.at).collect::<Vec<_>>();
    assert_eq!(times(&alone), times(&with_github));
}

/// GitHub knows the very comment.
#[tokio::test(start_paused = true)]
async fn a_link_of_github_is_better_than_our_own() {
    let t = synced_engine().await;
    let answer = "https://github.com/shop/pay/pull/7#discussion_r1";
    let answered = Item {
        link: Some(answer.into()),
        ..item(later(20), None, Did::Answered(Place::Pr(pr_of(REPO))))
    };
    t.write_log(&[
        line(later(20), "GitHub: answer", "shop/pay#7"),
        line(later(30), "move to Done", STORY),
    ]);
    t.fake.did_on_github(github(REPO, BRANCH, [answered]));

    let links: Vec<_> = t.report().await.items.into_iter().map(|x| x.link).collect();

    // A move has no page of its own.
    assert_eq!(links, [Some(answer.into()), None]);
}

/// Its own page is the run that waited.
#[tokio::test(start_paused = true)]
async fn an_approved_deployment_links_to_its_run() {
    let t = synced_engine().await;
    let deed = deeds().into_iter().find_map(|deed| match &deed {
        Deed::Deploy {
            repo,
            run,
            approve: true,
            ..
        } => Some((format!("{repo}/actions/runs/{run}"), label(&deed))),
        _ => None,
    });
    let (run, label) = deed.expect("an approval");
    let target = label.target.expect("a target");
    t.write_log(&[line(later(0), &label.what, &target)]);

    let links: Vec<_> = t.report().await.items.into_iter().map(|x| x.link).collect();

    assert_eq!(links, [Some(format!("https://github.com/{run}"))]);
}

#[tokio::test(start_paused = true)]
async fn the_user_knows_best_which_story_it_is() {
    let t = synced_engine().await;
    t.save_work(&work(None), &steps());
    let mut did = github(REPO, "patch-1", [commit(later(30), REPO, "b2")]);
    did.prs[0].names = vec![key("PAY-155")];
    let mut found = Vec::new();

    for said in [None, Some(Some(key("PAY-160"))), Some(None)] {
        if let Some(story) = said {
            let link = PrLink {
                pr: pr_of(REPO),
                story,
            };
            t.engine.change(|state| state.links.load([link]));
        }
        t.fake.did_on_github(did.clone());
        let facts = t.report().await;
        let commit = facts.items.iter().find(|item| item.at == Some(later(30)));
        found.push(commit.expect("a commit").story.clone());
    }

    assert_eq!(found, [Some(key(STORY)), Some(key("PAY-160")), None]);
}

/// The link is from the time in which the stories came from Jira.
#[tokio::test(start_paused = true)]
async fn with_issues_a_link_to_a_story_of_jira_does_not_count() {
    let t = Two::of(account_on_github()).await.t;
    let mut did = github(REPO, "patch-1", [commit(later(30), REPO, "b2")]);
    did.prs[0].names = vec![key("PAY-155")];
    t.fake.did_on_github(did);
    t.engine.change(|state| {
        state.links.load([PrLink {
            pr: pr_of(REPO),
            story: Some(key("PAY-160")),
        }]);
    });

    let facts = t.report().await;

    assert_eq!(stories(&facts), [Some(key("PAY-155"))]);
}

/// Such as one in its description.
#[tokio::test(start_paused = true)]
async fn a_pull_request_can_name_its_story_anywhere() {
    let t = synced_engine().await;
    let mut did = github(REPO, "patch-1", [commit(later(30), REPO, "b2")]);
    did.prs[0].names = vec![key("PAY-155")];
    t.fake.did_on_github(did);

    let facts = t.report().await;

    assert_eq!(
        (who(&facts), stories(&facts)),
        (vec![Who::Me], vec![Some(key("PAY-155"))])
    );
}

/// The limits for an AI hold for it, also if the board hasn't been read yet.
#[tokio::test(start_paused = true)]
async fn the_report_keeps_what_a_pull_request_names() {
    let t = synced_engine().await;
    let mut did = github(REPO, "ops-7-retry", [commit(later(30), REPO, "b2")]);
    did.prs[0].names = vec![key("OLD-3")];
    did.prs[0].commits = vec![Sha("b2".into())];
    t.fake.did_on_github(did);

    let names = t.report().await.names;

    let expected = PrNames {
        pr: pr_of(REPO),
        commits: vec![Sha("b2".into())],
        keys: vec![key("OPS-7"), key("OLD-3")],
        sure: Vec::new(),
        is_whole: true,
    };
    assert_eq!(names, [expected]);
}

/// Before the board is there, nothing else says so.
#[tokio::test(start_paused = true)]
async fn the_report_says_what_a_pull_request_closes_without_a_board() {
    let t = Two::of(account_on_github()).await.t;
    t.engine.change(|state| state.board.stories.clear());
    let mut found = Vec::new();
    for knows_closed in [true, false] {
        let mut did = github(REPO, "tidy-up", [commit(later(30), REPO, "b2")]);
        did.prs[0].issues = PrIssues {
            named: vec![
                (key("shop/ops#4"), Link::Closes),
                (key("shop/lib#5"), Link::Guess),
            ],
            knows_closed,
        };
        did.prs[0].commits = vec![Sha("b2".into())];
        t.fake.did_on_github(did);
        let facts = t.report().await;
        assert_eq!(facts.items[0].story, None);
        found.push(facts.names[0].clone());
    }
    for (names, is_whole) in found.into_iter().zip([true, false]) {
        assert_eq!(names.keys, [key("shop/ops#4"), key("shop/lib#5")]);
        assert_eq!(names.sure, [key("shop/ops#4")]);
        assert_eq!(names.is_whole, is_whole);
    }
}

/// It is named all the same, so the limits of its repo hold.
#[tokio::test(start_paused = true)]
async fn an_issue_of_github_is_no_story_while_jira_has_them() {
    let t = synced_engine().await;
    let mut did = github(REPO, "tidy-up", [commit(later(30), REPO, "b2")]);
    did.prs[0].issues.named = vec![(key("shop/ops#4"), Link::Closes)];
    t.fake.did_on_github(did);

    let names = t.report().await.names;

    assert_eq!(names[0].keys, [key("shop/ops#4")]);
    assert_eq!(names[0].sure, []);
}

/// Also one that the board doesn't have any more.
#[tokio::test(start_paused = true)]
async fn the_report_keeps_what_the_user_said_about_a_pull_request() {
    let t = synced_engine().await;
    t.fake
        .did_on_github(github(REPO, "tidy-up", [commit(later(30), REPO, "b2")]));
    // The issue is from the time in which the stories came from there.
    for (story, is_sure) in [(key("OPS-9"), true), (key("shop/ops#9"), false)] {
        t.engine.change(|state| {
            state.links.load([PrLink {
                pr: pr_of(REPO),
                story: Some(story.clone()),
            }]);
        });

        let names = t.report().await.names;

        assert_eq!(names[0].keys, std::slice::from_ref(&story));
        assert_eq!(names[0].sure.contains(&story), is_sure);
    }
}

fn approval(repo: &str, names: &[&str]) -> Item {
    let done = Did::Deployed {
        repo: repo.into(),
        run: 9,
        environments: names.iter().map(|&name| name.into()).collect(),
    };
    Item {
        at: None,
        link: Some(format!("https://github.com/{repo}/actions/runs/9")),
        ..item(later(0), None, done)
    }
}

#[tokio::test(start_paused = true)]
async fn an_approval_gets_its_time_from_the_log() {
    let t = synced_engine().await;
    let names = ["eu, west", "test"];
    let what = "GitHub: approve test, eu, west";
    t.write_log(&[line(later(5), what, "run 9 of shop/pay, attempt 1")]);
    t.fake
        .did_on_github(github(REPO, BRANCH, [approval(REPO, &names)]));

    let facts = t.report().await;

    let known = Item {
        at: Some(later(5)),
        ..approval(REPO, &names)
    };
    assert_eq!(facts.items, [known]);
}

/// GitHub only gives runs that waited during these days, so this is about another attempt.
#[tokio::test(start_paused = true)]
async fn an_approval_from_before_the_period_tells_no_day() {
    let t = synced_engine().await;
    let before = at("2026-12-01T12:00:00Z");
    let what = "GitHub: approve production";
    t.write_log(&[line(before, what, "run 9 of shop/pay, attempt 1")]);
    let approved = [approval(REPO, &["production"])];
    t.fake.did_on_github(github(REPO, BRANCH, approved.clone()));

    let facts = t.report().await;

    assert_eq!(facts.items, approved);
}

/// The run waited during these days, and got its yes afterwards.
#[tokio::test(start_paused = true)]
async fn an_approval_from_after_the_period_is_left_out() {
    let t = synced_engine().await;
    let what = "GitHub: approve production";
    let after = at("2026-12-10T12:00:00Z");
    t.write_log(&[line(after, what, "run 9 of shop/pay, attempt 1")]);
    let approved = [approval(REPO, &["production"])];
    t.fake.did_on_github(github(REPO, BRANCH, approved));

    let facts = t.report().await;

    assert_eq!(facts.items, []);
}

/// New repos can easily have the same numbers at about the same time.
#[tokio::test(start_paused = true)]
async fn a_repo_that_could_not_be_read_keeps_its_name() {
    let t = synced_engine().await;
    t.write_log(&[
        line(later(0), "GitHub: merge", "shop/web#7 at abc1234"),
        line(later(1), "GitHub: merge", "shop/pay#7 at abc1234"),
        line(later(60), "GitHub: approve", "shop/web#9 at abc1234"),
    ]);
    let merged = Did::Merged {
        pr: pr_of(REPO),
        title: "Add card form".into(),
    };
    let mut did = github(REPO, BRANCH, [item(later(1), None, merged)]);
    did.facts.unread = vec![Unread {
        place: Some("shop/web".into()),
        ..gap(Missing::Something)
    }];
    t.fake.did_on_github(did);

    let facts = t.report().await;

    let prs = facts.items.iter().map(|item| match &item.done {
        Did::Merged { pr, .. } | Did::Reviewed { pr, .. } => pr.to_string(),
        other => panic!("{other:?}"),
    });
    let prs: Vec<_> = prs.collect();
    assert_eq!(prs, ["shop/web#7", "shop/pay#7", "shop/web#9"]);
}

#[tokio::test(start_paused = true)]
async fn a_renamed_repo_is_the_same() {
    let t = synced_engine().await;
    t.save_work(&work(None), &steps());
    t.write_log(&[
        line(later(30), "GitHub: merge", "shop/pay#7 at abc1234"),
        line(
            later(35),
            "GitHub: approve test",
            "run 9 of shop/pay, attempt 1",
        ),
    ]);
    let new = "store/payments";
    let merged = Did::Merged {
        pr: pr_of(new),
        title: "Add card form".into(),
    };
    let all = [
        opened(later(20), new),
        item(later(30), None, merged),
        approval(new, &["test"]),
    ];
    t.fake.did_on_github(github(new, BRANCH, all));

    let facts = t.report().await;

    assert_eq!(facts.items.len(), 3, "{:?}", facts.items);
    assert_eq!(who(&facts), [claude(), Who::Me, Who::Me]);
    assert_eq!(facts.items[2].at, Some(later(35)));
}

#[tokio::test(start_paused = true)]
async fn a_commit_in_two_pull_requests_has_the_story_of_either() {
    let t = synced_engine().await;
    let mut did = github(REPO, "patch-1", [commit(later(0), REPO, "c3")]);
    let mut second = did.prs[0].clone();
    second.id.number = 8;
    second.branch = BRANCH.into();
    did.prs.push(second);
    t.fake.did_on_github(did);

    let facts = t.report().await;

    assert_eq!(stories(&facts), [Some(key(STORY))]);
}

/// GitHub's list can lack what was done a moment ago.
#[tokio::test(start_paused = true)]
async fn what_only_the_log_has_gets_its_title_and_its_story() {
    let t = synced_engine().await;
    let board = t.now().prs.iter().find(|pr| pr.story.is_some()).cloned();
    let board = board.expect("one with a story");
    t.write_log(&[
        line(later(0), "GitHub: approve", "Shop/Pay#7 at abc1234"),
        line(
            later(1),
            "GitHub: approve",
            &format!("{} at abc1234", board.id),
        ),
    ]);
    let mut did = github(REPO, "patch-1", []);
    did.prs[0].title = "PAY-155: Add card form".into();
    // Another one with the same number.
    let mut other = did.prs[0].clone();
    other.id.repo = "shop/web".into();
    other.title = "Another one".into();
    let mut next = other.clone();
    next.branch = "feat/pay-160".into();
    next.id = PrId {
        number: 8,
        ..pr_of(REPO)
    };
    did.prs.splice(0..0, [other, next]);
    t.fake.did_on_github(did);

    let facts = t.report().await;

    let titles = facts.items.iter().map(|item| match &item.done {
        Did::Reviewed { title, .. } => title.as_str(),
        other => panic!("{other:?}"),
    });
    let titles: Vec<_> = titles.collect();
    assert_eq!(titles, ["PAY-155: Add card form", &board.title]);
    assert_eq!(stories(&facts), [Some(key("PAY-155")), board.story]);
}

/// The board can be older than what GitHub has just told.
#[tokio::test(start_paused = true)]
async fn the_newest_title_counts() {
    let t = synced_engine().await;
    let board = t.now().prs[0].id.clone();
    t.write_log(&[line(
        later(0),
        "GitHub: merge",
        &format!("{board} at abc1234"),
    )]);
    let mut did = github(&board.repo, "patch-1", []);
    did.prs[0].id = board.clone();
    did.prs[0].title = "Newest".into();
    t.fake.did_on_github(did);

    let facts = t.report().await;

    let merged = Did::Merged {
        pr: board,
        title: "Newest".into(),
    };
    assert_eq!(facts.items[0].done, merged);
}

/// Their names have been put into one text, and any of them can have a comma.
#[tokio::test(start_paused = true)]
async fn an_approval_belongs_to_the_run_with_the_same_environments() {
    let t = synced_engine().await;
    let names = ["eu,\twest", "qa"];
    let what = "GitHub: approve eu, west, qa";
    t.write_log(&[line(later(5), what, "run 9 of shop/pay, attempt 1")]);
    let mut of_another_run = approval(REPO, &["eu", "west", "qa"]);
    if let Did::Deployed { run, .. } = &mut of_another_run.done {
        *run = 8;
    }
    let all = [
        of_another_run,
        approval(REPO, &["qa"]),
        approval(REPO, &["eu, west, xx"]),
        approval(REPO, &names),
    ];
    t.fake.did_on_github(github(REPO, BRANCH, all));

    let facts = t.report().await;

    assert_eq!(facts.items.len(), 4);
    let known = Item {
        at: Some(later(5)),
        ..approval(REPO, &names)
    };
    assert_eq!(facts.items[0], known);
}

/// With a board of issues on GitHub.
#[tokio::test(start_paused = true)]
async fn a_pull_request_belongs_to_the_issue_that_it_closes() {
    let t = Two::of(account_on_github()).await.t;
    let mut saved = work(None);
    saved.work.story = key("shop/pay#3");
    saved.work.branch = "patch-2".into();
    saved.beside.account = Some(account_on_github());
    t.save_work(&saved, &[]);
    let mut found = Vec::new();
    for (branch, closes, knows_closed) in [
        ("patch-1", true, true),
        ("patch-1", false, true),
        ("patch-1", false, false),
        // It was handed over, so its story is known, but not what else it closes.
        ("patch-2", false, false),
    ] {
        let mut did = github(REPO, branch, [commit(later(30), REPO, "b2")]);
        did.prs[0].id.number = 9;
        did.prs[0].issues = PrIssues {
            named: closes
                .then(|| (key("Shop/Pay#3"), Link::Closes))
                .into_iter()
                .collect(),
            knows_closed,
        };
        t.fake.did_on_github(did);
        let facts = t.report().await;
        let is_it =
            |item: &&Item| matches!(&item.done, Did::Committed { sha, .. } if sha.0 == "b2");
        let item = facts.items.iter().find(is_it).expect("the commit");
        if branch == "patch-2" {
            assert_eq!(facts.names[0].sure, [key("shop/pay#3")]);
        }
        let is_unread = |unread: &&Unread| unread.what == Missing::Stories;
        let unread = facts.unread.iter().find(is_unread);
        let unread = unread.map(|unread| unread.place.clone().expect("a repo"));
        found.push((item.story.clone(), unread, facts.names[0].is_whole));
    }
    let expected = [
        (Some(key("shop/pay#3")), None, true),
        (None, None, true),
        (None, Some(REPO.to_string()), false),
        (Some(key("shop/pay#3")), None, false),
    ];
    assert_eq!(found, expected);
}
