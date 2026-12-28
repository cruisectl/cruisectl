//! What a run keeps from older answers, and which pull request it belongs to.

use super::*;
use crate::domain::{Check, CheckState, Job, Need, Sha};
use crate::ports::RunId;

/// What the hub has after an answer with these runs.
fn after(hub: &mut Hub, prs: Vec<Pr>, runs: Vec<Run>) -> Vec<Run> {
    let answer = GitHubData {
        prs,
        runs,
        ..data(&[&repo_id()], 1)
    };
    sync(hub, fetched(answer, Vec::new()), 9);
    hub.data.runs.clone()
}

fn with_jobs(run: Run) -> Run {
    let job = Job {
        id: 100,
        name: "build".into(),
        state: RunState::Failed,
        seconds: None,
        steps: Vec::new(),
    };
    Run {
        jobs: Some(vec![job]),
        ..run
    }
}

#[test]
fn jobs_stay_as_long_as_the_run_is_the_same() {
    let old = with_jobs(run(1, RunState::Failed));
    let same = run(1, RunState::Failed);
    let ended = run(1, RunState::Passed);
    let again = Run {
        attempt: 2,
        ..same.clone()
    };
    for (new, stay) in [(same, true), (ended, false), (again, false)] {
        let mut hub = Hub::of_saved(GitHubData {
            me: Some(alex()),
            runs: vec![old.clone()],
            ..GitHubData::default()
        });
        let runs = after(&mut hub, Vec::new(), vec![new.clone()]);
        let expected = if stay { old.clone() } else { new };
        assert_eq!(runs, [expected]);
    }

    let mut hub = Hub::of_saved(GitHubData {
        me: Some(alex()),
        runs: vec![old],
        ..GitHubData::default()
    });
    let read = Run {
        jobs: Some(Vec::new()),
        ..run(1, RunState::Failed)
    };
    assert_eq!(after(&mut hub, Vec::new(), vec![read.clone()]), [read]);
}

fn of_pr(id: u64, pr: &Pr) -> Run {
    Run {
        branch: pr.branch.clone(),
        head: pr.head.clone(),
        ..run(id, RunState::Passed)
    }
}

#[test]
fn a_run_belongs_to_the_pr_with_its_branch_and_commit() {
    let ours = pr(1);
    let same = of_pr(1, &ours);
    let fork = Run {
        branch: format!("octocat:{}", ours.branch),
        ..same.clone()
    };
    let other_commit = Run {
        head: Sha("other".into()),
        ..same.clone()
    };
    let other_branch = Run {
        branch: "main".into(),
        ..same.clone()
    };
    for (run, belongs) in [
        (same, true),
        (fork, false),
        (other_commit, false),
        (other_branch, false),
    ] {
        let runs = after(&mut Hub::default(), vec![ours.clone()], vec![run]);
        assert_eq!(runs[0].pr, belongs.then(|| pr_id(1)), "{:?}", runs[0]);
    }
}

/// The pull request was only found after the run had left the list.
#[test]
fn a_run_from_before_still_finds_its_pr() {
    let ours = pr(1);
    let mut hub = Hub::of_saved(GitHubData {
        runs: vec![of_pr(1, &ours)],
        ..data(&[&repo_id()], 1)
    });
    let new = GitHubData {
        prs: vec![ours],
        ..data(&[&repo_id()], 2)
    };
    let cut = GitHubFetched {
        cut: vec![GitHubPart::Runs(repo_id())],
        ..fetched(new, Vec::new())
    };
    sync(&mut hub, cut, 9);

    let kept = hub.data.runs.iter().find(|run| run.id == 1);
    assert_eq!(kept.expect("the run").pr, Some(pr_id(1)));
}

#[test]
fn a_run_of_another_repo_is_not_of_our_pr() {
    let elsewhere = Run {
        repo: "shop/web".into(),
        ..of_pr(1, &pr(1))
    };
    let answer = GitHubData {
        prs: vec![pr(1)],
        runs: vec![elsewhere],
        ..data(&[&repo_id(), "shop/web"], 1)
    };
    let mut hub = Hub::default();
    sync(&mut hub, fetched(answer, Vec::new()), 9);

    assert_eq!(hub.data.runs[0].pr, None);
}

#[test]
fn a_run_stays_with_its_pr_after_the_next_push() {
    let mut hub = Hub::default();
    let run = of_pr(1, &pr(1));
    after(&mut hub, vec![pr(1)], vec![run.clone()]);

    let pushed = Pr {
        head: Sha("newer".into()),
        ..pr(1)
    };
    let runs = after(&mut hub, vec![pushed], vec![run]);

    assert_eq!(runs[0].pr, Some(pr_id(1)));
}

#[test]
fn of_several_prs_only_a_clear_one_counts() {
    let twin = |number, state| Pr {
        id: pr_id(number),
        state,
        ..pr(1)
    };
    let run = of_pr(1, &pr(1));
    let closed = twin(2, PrState::Closed(at(5)));
    let runs = after(
        &mut Hub::default(),
        vec![closed.clone(), pr(1)],
        vec![run.clone()],
    );
    assert_eq!(runs[0].pr, Some(pr_id(1)), "the open one");

    let runs = after(&mut Hub::default(), vec![closed], vec![run.clone()]);
    assert_eq!(runs[0].pr, Some(pr_id(2)));

    // Such as the same branch for two others. The run is about both.
    let open = twin(3, PrState::Open);
    let runs = after(&mut Hub::default(), vec![pr(1), open], vec![run]);
    assert_eq!(runs[0].pr, None);
}

/// The list doesn't reach down to it, and only its repo tells where to ask.
#[test]
fn the_run_on_the_screen_is_asked_for_by_name() {
    let mut hub = Hub::of_saved(GitHubData {
        runs: vec![run(1, RunState::Passed)],
        ..GitHubData::default()
    });
    let client = Uuid::from_u128(1);
    assert_eq!(hub.next_ask(at(0)).runs, []);

    hub.show(client, Some(ItemRef::Run(1)));
    let name = RunId {
        repo: repo_id(),
        id: 1,
    };
    assert_eq!(hub.next_ask(at(0)).runs, std::slice::from_ref(&name));
    hub.read_again(GitHubItem::Run(name.clone()));
    assert_eq!(hub.next_ask(at(0)).runs, [name], "once is enough");

    hub.show(client, Some(ItemRef::Run(2)));
    let asked = hub.next_ask(at(0)).runs;
    assert!(asked.iter().all(|run| run.id != 2), "nobody knows its repo");
}

/// They belong to one attempt. A run that went on can wait for another one next.
#[test]
fn what_a_run_waits_for_stays_as_long_as_it_waits() {
    let waits = |state, waits_for: Option<&str>| Run {
        waits_for: waits_for.map(|name| vec![name.into()]),
        ..run(1, state)
    };
    let waiting = RunState::WaitingForApproval;
    let old = waits(waiting, Some("staging"));
    let after = |new| {
        crate::engine::hub::runs::with_known_jobs(vec![new], std::slice::from_ref(&old)).remove(0)
    };

    let staging = Some(vec!["staging".to_string()]);
    assert_eq!(after(waits(waiting, None)).waits_for, staging);
    let next = after(waits(waiting, Some("production")));
    assert_eq!(next.waits_for, Some(vec!["production".to_string()]));
    assert_eq!(after(waits(RunState::Running, None)).waits_for, None);
    let again = Run {
        attempt: 2,
        ..waits(waiting, None)
    };
    assert_eq!(after(again).waits_for, None);
}

fn named(id: u64) -> RunId {
    RunId {
        repo: repo_id(),
        id,
    }
}

fn check_of(run: Option<u64>) -> Check {
    Check {
        name: "test".into(),
        workflow: None,
        workflow_id: None,
        event: None,
        pr: None,
        app: None,
        run,
        attempt: None,
        state: CheckState::Passed,
        need: Need::Optional,
        job: None,
        url: None,
        at: None,
    }
}

/// With a check of each of these runs.
fn pr_with_runs(ids: impl IntoIterator<Item = u64>) -> Pr {
    let checks = ids.into_iter().map(|id| check_of(Some(id)));
    Pr {
        checks: checks.collect(),
        ..pr(1)
    }
}

/// Showing it, with these runs in the data.
fn hub_showing(pr: Pr, runs: Vec<Run>) -> Hub {
    let on_screen = ItemRef::Pr(pr.id.clone());
    let mut hub = Hub::of_saved(GitHubData {
        prs: vec![pr],
        runs,
        ..data(&[&repo_id()], 1)
    });
    hub.show(Uuid::from_u128(1), Some(on_screen));
    hub
}

/// Without them, its checks have neither jobs nor logs.
#[test]
fn the_runs_of_the_pr_on_the_screen_are_asked_for_by_name() {
    let mut pr = pr_with_runs([1, 2, 3, 3]);
    // Of another service.
    pr.checks.push(check_of(None));
    let mut hub = hub_showing(pr, vec![run(1, RunState::Passed)]);

    assert_eq!(
        hub.next_ask(at(0)).runs,
        [named(3), named(2)],
        "the newest first"
    );

    hub.read_again(GitHubItem::Run(named(2)));
    assert_eq!(
        hub.next_ask(at(0)).runs,
        [named(2), named(3)],
        "once is enough"
    );

    hub.show(Uuid::from_u128(1), None);
    assert_eq!(hub.next_ask(at(0)).runs, [named(2)]);
}

#[test]
fn a_run_of_the_pr_on_the_screen_that_is_gone_is_asked_for_once() {
    let mut hub = hub_showing(pr_with_runs([1, 2]), Vec::new());
    for data in [
        Some(GitHubData {
            runs: vec![run(1, RunState::Passed)],
            ..data(&[&repo_id()], 1)
        }),
        None,
    ] {
        let mut hub = hub_showing(pr_with_runs([1, 2]), Vec::new());
        hub.has_answer = true;
        let answer = GitHubFetched {
            data: data.map(|data| GitHubData {
                prs: vec![pr_with_runs([1, 2])],
                ..data
            }),
            gone: vec![GitHubItem::Run(named(2))],
            ..fetched(GitHubData::default(), Vec::new())
        };
        sync(&mut hub, answer, 5);
        assert!(!hub.next_ask(at(6)).runs.contains(&named(2)));
    }
    assert_eq!(hub.next_ask(at(7)).runs, [named(2), named(1)]);
}

#[test]
fn another_login_asks_again_for_a_run_that_was_gone() {
    let mut hub = hub_showing(pr_with_runs([2]), Vec::new());
    hub.of_checks.note_gone(&[GitHubItem::Run(named(2))]);
    assert_eq!(hub.next_ask(at(5)).runs, []);

    hub.login_changed();

    assert_eq!(hub.next_ask(at(6)).runs, [named(2)]);
}

/// The next answer would drop it again, and it would come and go on the screen.
#[test]
fn an_old_run_of_the_pr_on_the_screen_is_asked_for_each_time() {
    let old = run(1, RunState::Passed);
    let mut hub = hub_showing(pr_with_runs([1]), vec![old]);
    assert_eq!(hub.next_ask(at(5)).runs, []);
    assert_eq!(hub.next_ask(at(20 * DAY)).runs, [named(1)]);
}

#[test]
fn a_pr_with_many_runs_asks_for_the_newest_ten() {
    let mut hub = hub_showing(pr_with_runs(1..=30), Vec::new());
    let newest: Vec<RunId> = (21..=30).rev().map(named).collect();
    assert_eq!(hub.next_ask(at(0)).runs, newest);
}

#[test]
fn a_repo_with_more_runs_than_were_read_says_so() {
    let part = || GitHubPart::Runs(repo_id());
    let answer = |cut: bool, missing: bool| GitHubFetched {
        cut: cut.then(part).into_iter().collect(),
        ..fetched(
            data(&[&repo_id()], 1),
            missing.then(part).into_iter().collect(),
        )
    };
    let mut hub = Hub::default();
    for (cut, missing, expected) in [
        (false, false, false),
        (true, false, true),
        // Not read this time, so what was known still holds.
        (false, true, true),
        (false, false, false),
        (false, true, false),
    ] {
        sync(&mut hub, answer(cut, missing), 5);
        let found = hub.data.repos[0].has_older_runs;
        assert_eq!(found, expected, "{cut} {missing}");
    }
}
