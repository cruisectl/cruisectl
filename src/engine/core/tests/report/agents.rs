//! What agents did, by themselves or beside the user.

use super::*;
use crate::domain::OwnTaskKind;

#[tokio::test(start_paused = true)]
async fn an_agents_commit_with_my_name_stands_under_the_agent() {
    let t = synced_engine().await;
    t.save_work(&work(None), &steps());
    let commits = [
        commit(later(10), REPO, "a1"),
        opened(later(20), REPO),
        // Nobody can tell whether the agent has asked for it.
        commit(later(30), REPO, "b2"),
    ];
    t.fake.did_on_github(github(REPO, BRANCH, commits));

    let facts = t.report().await;

    assert_eq!(who(&facts), [claude(), claude(), with_claude()]);
    assert_eq!(stories(&facts), vec![Some(key(STORY)); 3]);
    let time = AgentTime {
        story: key(STORY),
        agent: "claude".into(),
        at: later(0),
        seconds: 300,
    };
    assert_eq!(facts.agent_time, [time]);
    let named: Vec<_> = facts.stories.iter().map(|story| &story.key).collect();
    assert_eq!(named, [&key(STORY)]);
    assert_eq!(missing(&facts), []);
}

#[tokio::test(start_paused = true)]
async fn a_forgotten_work_still_belongs_to_the_agent() {
    let t = synced_engine().await;
    let saved = work(None);
    t.save_work(&saved, &steps());
    let lines = farewell(&saved, Actor::Engine, at("2027-01-10T00:00:00Z"));
    let mut store = open_store(&t.dir);
    store.forget_work(saved.work.id, &lines).expect("forget");
    let commits = [commit(later(10), REPO, "a1"), commit(later(30), REPO, "b2")];
    t.fake.did_on_github(github(REPO, BRANCH, commits));

    let facts = t.report().await;

    // Opened by the agent, as its steps say.
    assert_eq!(who(&facts), [claude(), claude(), with_claude()]);
    assert_eq!(stories(&facts), vec![Some(key(STORY)); 3]);
    assert_eq!(facts.agent_time.len(), 1);
    assert_eq!(missing(&facts), []);
}

#[tokio::test(start_paused = true)]
async fn days_from_before_say_that_agents_are_unknown() {
    let t = synced_engine().await;
    let saved = work(None);
    t.save_work(&saved, &steps());
    let mut store = open_store(&t.dir);
    // As older versions did it.
    store.forget_work(saved.work.id, &[]).expect("forget");
    t.fake
        .did_on_github(github(REPO, BRANCH, [commit(later(10), REPO, "a1")]));

    let facts = t.report().await;

    assert_eq!(missing(&facts), [Missing::WhoDidIt, Missing::RunningTime]);
    assert!(
        facts
            .items
            .iter()
            .all(|x| x.who == Who::Agent("an agent".into()))
    );

    // All its steps were before.
    let day = |text: &str| text.parse::<Date>().expect("a day");
    let next = Period::of_days(day("2026-12-08"), day("2026-12-09"), &TimeZone::UTC);
    let report = t.try_report(ReportOf::Days(next.expect("a period"))).await;
    assert_eq!(missing(&report.expect("a report").facts), []);
}

/// Its commits are on GitHub, but its story is none of this site.
#[tokio::test(start_paused = true)]
async fn a_work_of_another_site_gives_no_story() {
    let two = Two::new().await;
    two.t.save_work(&work(Some(other_site())), &steps());
    let commits = [commit(later(10), REPO, "a1")];
    two.t.fake.did_on_github(github(REPO, "patch-1", commits));

    let facts = two.t.report().await;

    let commit = facts.items.iter().find(|item| item.at == Some(later(10)));
    let commit = commit.expect("a commit");
    assert_eq!((&commit.who, &commit.story), (&claude(), &None));
    assert_eq!(facts.agent_time, []);
}

/// Jira doesn't know its key, so nobody asks it.
#[tokio::test(start_paused = true)]
async fn a_work_without_a_story_is_in_the_report_and_jira_hears_nothing_of_it() {
    for is_forgotten in [false, true] {
        let two = Two::new().await;
        let mut saved = work(None);
        let story = OwnTaskKind::TidyUp.key(Uuid::nil());
        saved.work.story = story.clone();
        two.t.save_work(&saved, &steps());
        if is_forgotten {
            let lines = farewell(&saved, Actor::Engine, at("2027-01-10T00:00:00Z"));
            let mut store = open_store(&two.t.dir);
            store.forget_work(saved.work.id, &lines).expect("forget");
        }
        let commits = [commit(later(10), REPO, "a1")];
        two.t.fake.did_on_github(github(REPO, "patch-1", commits));

        let facts = two.t.report().await;

        let commit = facts.items.iter().find(|item| item.at == Some(later(10)));
        let commit = commit.expect("a commit");
        assert_eq!(commit.who, claude(), "{is_forgotten}");
        assert_eq!(facts.agent_time.len(), 1, "{is_forgotten}");
        assert_eq!(facts.agent_time[0].story, story);
        assert_eq!(missing(&facts), [], "{is_forgotten}");
        let asked = two.t.fake.details_of.lock().expect("lock").clone();
        assert_eq!(asked, [], "{is_forgotten}");
    }
}

/// The keys of two sites can be the same.
#[tokio::test(start_paused = true)]
async fn a_work_from_nobody_knows_where_gives_no_story_either() {
    let forgotten = |two: &Two, saved: &SavedWork| {
        let lines = farewell(saved, Actor::Engine, later(90));
        let mut store = open_store(&two.t.dir);
        store.forget_work(saved.work.id, &lines).expect("forget");
    };
    for (account, is_forgotten) in [(None, false), (None, true), (Some(other_site()), true)] {
        let two = Two::new().await;
        let saved = work(account);
        two.t.save_work(&saved, &steps());
        if is_forgotten {
            forgotten(&two, &saved);
        }

        let facts = two.t.report().await;

        assert_eq!((who(&facts), stories(&facts)), (vec![claude()], vec![None]));
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_still_runs_has_no_time_yet() {
    let t = synced_engine().await;
    let mut steps = steps();
    let [began, _] = step(later(40), LoopStep::Fix, Yield::Nothing, 60);
    steps.push(began);
    t.save_work(&work(None), &steps);

    let facts = t.report().await;

    assert_eq!(facts.agent_time.len(), 1);
    assert_eq!(missing(&facts), [Missing::RunningTime]);
}

#[tokio::test(start_paused = true)]
async fn my_commits_beside_a_session_name_its_agent() {
    let t = synced_engine().await;
    t.write_log(&[
        // It ran all night.
        line(at("2026-12-06T20:00:00Z"), "start claude", STORY),
        LogEntry {
            actor: Actor::Agent("claude".into()),
            result: "Finished.".into(),
            ..line(later(15), "end claude", STORY)
        },
        line(later(16), "start a sprint", "Sprint 42"),
    ]);
    let commits = [
        commit(at("2026-12-07T08:00:00Z"), REPO, "a1"),
        commit(later(15), REPO, "b2"),
        commit(later(30), REPO, "c3"),
    ];
    t.write_log(&[line(later(31), "start claude", STORY)]);
    t.fake.did_on_github(github(REPO, BRANCH, commits));

    let facts = t.report().await;

    assert_eq!(who(&facts), [with_claude(), Who::Me, Who::Me]);
}

/// The keys of two sites can be the same, so nobody knows whether it was beside my commits.
#[tokio::test(start_paused = true)]
async fn a_session_without_a_site_is_named() {
    let two = Two::new().await;
    let night = |hour| at(&format!("2026-12-06T{hour}:00:00Z"));
    two.t.write_log(&[
        line(night("08"), "start codex", "PAY-155"),
        line(night("09"), "end codex", "PAY-155"),
        line(night("20"), "start claude", STORY),
        line(later(15), "end claude", STORY),
        line(later(16), "start a sprint", "Sprint 42"),
        line(at("2026-12-20T12:00:00Z"), "start codex", STORY),
        LogEntry {
            site: Some(other_site().site),
            ..line(later(0), "start codex", STORY)
        },
    ]);
    let commits = [commit(later(5), REPO, "a1")];
    two.t.fake.did_on_github(github(REPO, BRANCH, commits));

    let facts = two.t.report().await;

    assert_eq!(who(&facts), [Who::Me]);
    let why = "An older version has written this down without its site in Jira. The log says: \
        start claude.";
    let named = Unread {
        what: Missing::WhoDidIt,
        place: Some(STORY.into()),
        why: why.into(),
    };
    assert_eq!(facts.unread, [named]);
}

/// Jira knows them under their new keys.
#[tokio::test(start_paused = true)]
async fn an_agent_on_a_story_with_a_new_key_is_found() {
    let t = synced_engine().await;
    let mut saved = work(None);
    saved.work.story = key("OLD-1");
    t.save_work(&saved, &steps());
    *t.fake.new_key.lock().expect("lock") = Some((key("OLD-1"), key(STORY)));
    t.fake
        .did_on_github(github(REPO, BRANCH, [commit(later(30), REPO, "b2")]));

    let facts = t.report().await;

    // The agent opened it, which only this computer knows here.
    assert_eq!(who(&facts), [claude(), with_claude()]);
    assert_eq!(stories(&facts), vec![Some(key(STORY)); 2]);
    assert_eq!(facts.agent_time[0].story, key(STORY));
}

#[tokio::test(start_paused = true)]
async fn an_undone_move_and_a_session_get_the_new_key_too() {
    let t = synced_engine().await;
    t.write_log(&[
        line(later(0), "move to Done", "OLD-1"),
        line(later(9), "undo: move to In Progress", "OLD-1"),
        line(later(10), "start claude", "OLD-1"),
    ]);
    *t.fake.new_key.lock().expect("lock") = Some((key("OLD-1"), key(STORY)));
    let both = [moved(later(0), "Done"), moved(later(9), "In Progress")];
    t.fake.did_in_jira(moves(both));
    t.fake
        .did_on_github(github(REPO, BRANCH, [commit(later(30), REPO, "b2")]));

    let facts = t.report().await;

    assert_eq!(who(&facts), [with_claude()]);
}

fn maybe_twice(stories: &str) -> Unread {
    let why = "Nobody could look up whether these stories have another key now. If so, what was \
        done is there twice.";
    Unread {
        what: Missing::Moves,
        place: Some(stories.into()),
        why: why.into(),
    }
}

#[tokio::test(start_paused = true)]
async fn only_a_few_unknown_stories_are_looked_up() {
    let t = synced_engine().await;
    let lines: Vec<_> = (1..=9)
        .map(|number| line(later(number), "move to Done", &format!("ZIP-{number}")))
        .collect();
    t.write_log(&lines);
    t.write_log(&[line(later(0), "move to Done", STORY)]);

    let facts = t.report().await;

    assert_eq!(facts.items.len(), 10);
    let mut asked = t.fake.details_of.lock().expect("lock").clone();
    asked.sort();
    assert_eq!(asked, [1, 2, 3, 4, 5].map(|x| key(&format!("ZIP-{x}"))));
    // Jira doesn't have the ones that were asked for.
    assert_eq!(facts.unread, [maybe_twice("ZIP-6, ZIP-7, ZIP-8, ZIP-9")]);
}

#[tokio::test(start_paused = true)]
async fn nobody_waits_long_for_a_new_key() {
    let t = synced_engine().await;
    t.write_log(&[line(later(0), "move to Done", "OLD-1")]);
    *t.fake.new_key.lock().expect("lock") = Some((key("OLD-1"), key(STORY)));
    t.fake.on_story(after(3600));
    let start = Instant::now();

    let facts = t.report().await;

    assert!(start.elapsed() < Duration::from_secs(10));
    assert_eq!(stories(&facts), [Some(key("OLD-1"))]);
    assert_eq!(facts.unread, [maybe_twice("OLD-1")]);
}

/// Such as one of another board.
#[tokio::test(start_paused = true)]
async fn a_story_that_only_jira_knows_has_commits_too() {
    let t = synced_engine().await;
    let story = StoryLine {
        key: key("OPS-5"),
        title: Some("Renew the certificate".into()),
        link: None,
    };
    t.fake.did_in_jira(Facts {
        stories: vec![story],
        ..Facts::default()
    });
    t.fake
        .did_on_github(github(REPO, "fix/ops-5", [commit(later(0), REPO, "c3")]));

    let facts = t.report().await;

    assert_eq!(stories(&facts), [Some(key("OPS-5"))]);
}

/// Also if it is no longer on the board.
#[tokio::test(start_paused = true)]
async fn the_story_of_a_work_is_known_everywhere() {
    let t = synced_engine().await;
    let mut saved = work(None);
    saved.work.story = key("PAY-900");
    t.save_work(&saved, &[]);
    let mut did = github(REPO, "fix/pay-900", [commit(later(0), REPO, "c3")]);
    did.prs[0].id.number = 8;
    t.fake.did_on_github(did);

    let facts = t.report().await;

    assert_eq!(stories(&facts), [Some(key("PAY-900"))]);
    assert_eq!(who(&facts), [Who::Me]);
}

#[tokio::test(start_paused = true)]
async fn a_story_on_which_only_an_agent_ran_is_named() {
    let t = synced_engine().await;
    t.save_work(
        &work(None),
        &step(later(0), LoopStep::Build, Yield::Nothing, 60),
    );

    let facts = t.report().await;

    assert_eq!((facts.items.len(), facts.agent_time.len()), (0, 1));
    assert_eq!(facts.stories.len(), 1);
    assert_eq!(facts.stories[0].title, Some(t.story(STORY).title));
}

/// A branch that nobody has opened a pull request for.
#[tokio::test(start_paused = true)]
async fn an_agents_commit_needs_no_pull_request() {
    let t = synced_engine().await;
    t.save_work(&work(None), &steps()[..4]);
    t.fake.did_on_github(GitHubActivity {
        prs: Vec::new(),
        facts: moves([commit(later(10), REPO, "a1")]),
    });

    let facts = t.report().await;

    assert_eq!(who(&facts), [claude()]);
    assert_eq!(stories(&facts), [Some(key(STORY))]);
}

/// The agent worked somewhere else then.
#[tokio::test(start_paused = true)]
async fn a_session_on_another_story_says_nothing() {
    let t = synced_engine().await;
    t.write_log(&[line(later(0), "start claude", "PAY-155")]);
    t.fake
        .did_on_github(github(REPO, BRANCH, [commit(later(5), REPO, "b2")]));

    let facts = t.report().await;

    assert_eq!(who(&facts), [Who::Me]);
}

/// Whatever comes onto the branch afterwards isn't from this work.
#[tokio::test(start_paused = true)]
async fn a_work_that_ended_before_says_nothing() {
    let before = at("2026-12-01T12:00:00Z");
    let mut is_with = Vec::new();
    let mut try_one = async |change: &dyn Fn(&mut SavedWork), forgotten: Option<Timestamp>| {
        let t = synced_engine().await;
        let mut saved = work(None);
        saved.work.since = before;
        change(&mut saved);
        t.save_work(&saved, &[]);
        if let Some(at) = forgotten {
            let lines = farewell(&saved, Actor::Me, at);
            let mut store = open_store(&t.dir);
            store.forget_work(saved.work.id, &lines).expect("forget");
        }
        t.fake
            .did_on_github(github(REPO, BRANCH, [commit(later(5), REPO, "b2")]));
        is_with.push(who(&t.report().await) == [with_claude()]);
    };

    try_one(&|_| (), None).await;
    try_one(&|_| (), Some(before)).await;
    // That comes some weeks after the end.
    try_one(&|_| (), Some(later(0))).await;
    try_one(&|saved| saved.work.since = later(-1), Some(later(0))).await;
    try_one(&|saved| saved.work.phase = Phase::WithTeam, None).await;
    // Nobody could read when it was.
    try_one(&|saved| saved.work.since = Timestamp::UNIX_EPOCH, None).await;
    try_one(
        &|saved| saved.work.since = Timestamp::UNIX_EPOCH,
        Some(later(0)),
    )
    .await;
    let running = |saved: &mut SavedWork| {
        let [began, _] = step(before, LoopStep::Fix, Yield::Nothing, 0);
        if let StepPart::Began(record) = began.part {
            saved.work.step = Some(*record);
        }
    };
    try_one(&running, None).await;

    let known = [false, false, false, true, true, true, true, true];
    assert_eq!(is_with, known);
}

#[tokio::test(start_paused = true)]
async fn an_agents_branch_is_found_under_the_new_name_of_its_repo() {
    let t = synced_engine().await;
    t.save_work(&work(None), &[]);
    let new = "store/payments";
    t.fake
        .did_on_github(github(new, BRANCH, [commit(later(5), new, "b2")]));

    let facts = t.report().await;

    assert_eq!(who(&facts), [with_claude()]);
}
