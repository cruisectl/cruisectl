//! What is kept for the figures about the loop.

use super::super::record::Change;
use super::*;
use crate::domain::BoardId;
use crate::domain::work::{LeftWithout, LimitKind, LostFile, LostId, LostSeal};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn record(stage: &Stage, id: WorkId) -> WorkRecord {
    stage.record(id).expect("a record")
}

fn kinds(record: &WorkRecord) -> Vec<StopKind> {
    record.stops.iter().map(|stop| stop.kind).collect()
}

/// A single work, up to this step.
async fn at_step(step: Step) -> (Stage, WorkId) {
    let (stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    stage.until_step(ids[0], step).await;
    (stage, ids[0])
}

/// Lets the engine forget how all works went.
async fn without_records(stage: &mut Stage) {
    stage.works.close().await;
    stage.damage("DELETE FROM work_records");
    stage.restart().await;
}

#[tokio::test(start_paused = true)]
async fn a_finished_work_leaves_a_record() {
    let settings = settings();
    let stage = Stage::new(Plan::default(), settings);
    stage.start().await;
    let mut new = new_work(1);
    new.beside.agent = Some("claude".into());
    new.beside.account = Some(JiraAccount {
        site: "Example.Atlassian.net".into(),
        email: "alex@example.com".into(),
        board: BoardId::Jira(7),
    });
    let began = stage.world.time();
    let id = stage.works.add(new).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;
    stage.world.truth().prs[0].state = State::Merged(fixtures::at(1));
    stage.until_phase(id, Phase::Merged).await;

    let record = record(&stage, id);

    let work = stage.work(id);
    assert_eq!(record.site.as_deref(), Some("example.atlassian.net"));
    assert_eq!((&record.story, &record.repo), (&work.story, &work.repo));
    assert_eq!(record.ran.agent.as_deref(), Some("claude"));
    assert_eq!(record.ran.model, Model::ByProgram);
    let start = record.began.expect("a beginning");
    assert!(start >= began && start < work.since, "{start}");
    let how = Ending::Merged;
    let at = Some(work.since);
    assert_eq!(record.end, Some(End { how, at }));
    assert_eq!((record.stops, record.has_all_stops), (Vec::new(), true));
    assert_eq!(record.rounds, Some(0));
    assert_eq!(record.spent, Some(work.spent));
    assert!(work.spent.micro_dollars.is_some());
    // The made-up facts don't say what the team has changed.
    assert_eq!(record.corrected, Corrected::Unknown);
    let saved = serde_json::to_string(&stage.record(id)).expect("JSON");
    assert!(!saved.contains("alex"), "{saved}");
}

#[tokio::test(start_paused = true)]
async fn a_record_outlives_its_work() {
    let (stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    stage.until_phase(ids[0], Phase::Clean).await;
    stage.world.truth().prs[0].state = State::Merged(fixtures::at(1));
    stage.until_phase(ids[0], Phase::Merged).await;
    let before = record(&stage, ids[0]);

    sleep(DAY * 31).await;

    assert_eq!(stage.works.states(), []);
    assert_eq!(record(&stage, ids[0]), before);
}

/// It tells nothing about an agent.
#[tokio::test(start_paused = true)]
async fn a_work_that_never_began_has_no_record() {
    let settings = Settings {
        limits: LoopLimits {
            agents: 0,
            ..LoopLimits::default()
        },
        ..settings()
    };
    let (stage, ids) = Stage::with(Plan::default(), settings, 1).await;
    stage.wish(ids[0], Wish::Pause).await;
    assert_eq!(stage.record(ids[0]), None);
    stage.wish(ids[0], Wish::Drop).await;

    assert_eq!(stage.work(ids[0]).phase, Phase::Dropped);
    assert_eq!(stage.record(ids[0]), None);
}

/// A pause before the beginning says nothing about the loop.
#[tokio::test(start_paused = true)]
async fn a_pause_in_the_queue_is_no_stop() {
    let settings = Settings {
        limits: LoopLimits {
            agents: 1,
            ..LoopLimits::default()
        },
        ..settings()
    };
    let (stage, ids) = Stage::with(Plan::default(), settings, 2).await;
    stage.until_step(ids[0], Step::Plan).await;
    stage.wish(ids[1], Wish::Pause).await;
    assert!(!stage.work(ids[1]).has_begun());
    stage.wish(ids[0], Wish::Drop).await;
    stage.until(ids[0], "quiet", |state| !state.is_busy).await;
    stage.wish(ids[1], Wish::Go).await;
    stage.until_phase(ids[1], Phase::Clean).await;

    let record = record(&stage, ids[1]);
    assert_eq!((kinds(&record), record.has_all_stops), (Vec::new(), true));
}

#[tokio::test(start_paused = true)]
async fn the_same_stop_twice_is_two_stops_of_one_work() {
    let (mut stage, id) = at_step(Step::Plan).await;
    for _ in 0..2 {
        stage.wish(id, Wish::Pause).await;
        stage.until(id, "quiet", |state| !state.is_busy).await;
        // Neither the time nor a start makes another stop of it.
        sleep(Duration::from_secs(60 * 60)).await;
        stage.restart().await;
        sleep(Duration::from_secs(60 * 60)).await;
        stage.wish(id, Wish::Go).await;
    }
    stage.wish(id, Wish::TakeOver).await;

    let record = record(&stage, id);

    let expected = [StopKind::Paused, StopKind::Paused, StopKind::TakenOver];
    assert_eq!(kinds(&record), expected);
    assert!(record.stops.is_sorted_by(|a, b| a.at < b.at));
    assert!(record.has_all_stops);
}

/// It also holds with the reason of a question, which nothing else keeps.
#[tokio::test(start_paused = true)]
async fn a_question_is_a_stop_with_its_reason() {
    let plan = Plan {
        weakened: Some("w1".into()),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    stage.until_held(ids[0]).await;
    stage.wish(ids[0], Wish::Drop).await;

    let record = record(&stage, ids[0]);

    assert_eq!(kinds(&record), [StopKind::WeakenedChecks]);
    assert_eq!(record.end.map(|end| end.how), Some(Ending::Dropped));
    // It never came so far.
    assert_eq!(record.corrected, Corrected::NeverClean);
}

/// Nothing happens to it while the engine reads it, so it is held without an event.
#[tokio::test(start_paused = true)]
async fn a_work_that_could_not_be_read_has_stopped() {
    let (mut stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    stage.until_phase(ids[0], Phase::Clean).await;
    stage.works.close().await;
    stage.damage("UPDATE works SET work = json_set(work, '$.phase', 'x')");
    stage.restart().await;
    let hold = stage.until_held(ids[0]).await;
    assert!(
        matches!(hold, Hold::Needs(Need::NotReadable(_))),
        "{hold:?}"
    );

    stage.wish(ids[0], Wish::Drop).await;

    assert_eq!(kinds(&record(&stage, ids[0])), [StopKind::NotReadable]);
}

/// Somebody on GitHub, which isn't the user giving up on the agent.
#[tokio::test(start_paused = true)]
async fn a_pr_that_the_team_has_closed_is_told_from_a_dropped_one() {
    let (stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    stage.until_phase(ids[0], Phase::Clean).await;
    stage.wish(ids[0], Wish::Sent(Told::default())).await;
    stage.until_phase(ids[0], Phase::WithTeam).await;
    stage.world.truth().prs[0].state = State::Closed(fixtures::at(1));
    stage.until_phase(ids[0], Phase::Dropped).await;

    let end = record(&stage, ids[0]).end.expect("an end");

    assert_eq!(end.how, Ending::ClosedWithTeam);
}

#[tokio::test(start_paused = true)]
async fn a_pr_with_the_team_can_still_be_dropped_by_the_user() {
    let (stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    stage.until_phase(ids[0], Phase::Clean).await;
    stage.wish(ids[0], Wish::Sent(Told::default())).await;
    stage.until_phase(ids[0], Phase::WithTeam).await;
    stage.wish(ids[0], Wish::Drop).await;

    let end = record(&stage, ids[0]).end.expect("an end");

    assert_eq!(end.how, Ending::Dropped);
}

/// The step can end long after the work, and it still has a price.
#[tokio::test(start_paused = true)]
async fn what_the_last_step_has_cost_is_added_after_the_end() {
    let (stage, id) = at_step(Step::Build).await;
    stage.wish(id, Wish::Drop).await;
    let early = record(&stage, id);
    stage
        .until(id, "quiet", |state| state.saved.work.step.is_none())
        .await;

    let late = record(&stage, id);

    assert_eq!(late.end, early.end);
    assert_ne!(late.spent, early.spent);
    assert_eq!(late.spent, Some(stage.work(id).spent));
}

#[tokio::test(start_paused = true)]
async fn all_rounds_count_also_after_the_user_has_allowed_more() {
    let plan = Plan {
        needs_fix: true,
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    let id = ids[0];
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(record(&stage, id).rounds, Some(1));

    // The agent finds nothing to do, but it has tried.
    stage.wish(id, Wish::SendBack("Shorter".into())).await;
    stage.until_held(id).await;

    assert_eq!(stage.work(id).round, 1);
    assert_eq!(record(&stage, id).rounds, Some(2));
}

#[tokio::test(start_paused = true)]
async fn a_model_that_changes_on_the_way_is_several() {
    let plan = Plan {
        model: Some("opus".into()),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    // A check whether the story is ready writes nothing.
    stage.until_step(ids[0], Step::Plan).await;
    assert_eq!(record(&stage, ids[0]).ran.model, Model::Unknown);
    stage.until_step(ids[0], Step::Build).await;
    assert_eq!(
        record(&stage, ids[0]).ran.model,
        Model::Named("opus".into())
    );

    stage.wish(ids[0], Wish::Pause).await;
    stage.until(ids[0], "quiet", |state| !state.is_busy).await;
    stage.world.truth().plan.model = Some("haiku".into());
    stage.wish(ids[0], Wish::Go).await;
    stage.until_phase(ids[0], Phase::Clean).await;

    assert_eq!(record(&stage, ids[0]).ran.model, Model::Several);
}

/// The reviewer can be another one.
#[tokio::test(start_paused = true)]
async fn the_model_of_a_reviewer_says_nothing_about_who_has_built_it() {
    let plan = Plan {
        model: Some("opus".into()),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    stage.until_step(ids[0], Step::Test).await;
    stage.world.truth().plan.model = Some("haiku".into());
    stage.until_phase(ids[0], Phase::Clean).await;

    let model = record(&stage, ids[0]).ran.model;

    assert_eq!(model, Model::Named("opus".into()));
}

/// All that is unknown stays so, also once more of it happens.
#[tokio::test(start_paused = true)]
async fn a_work_that_is_older_than_its_record_says_so() {
    let plan = Plan {
        needs_fix: true,
        ..Plan::default()
    };
    let (mut stage, ids) = Stage::with(plan, settings(), 1).await;
    let id = ids[0];
    stage.until_step(id, Step::Build).await;
    without_records(&mut stage).await;
    stage.until_phase(id, Phase::Clean).await;
    stage.wish(id, Wish::Pause).await;

    let record = record(&stage, id);

    assert_eq!(record.began, None);
    assert_eq!(
        (kinds(&record), record.has_all_stops),
        (vec![StopKind::Paused], false)
    );
    assert_eq!(record.rounds, None);
    assert_eq!(record.ran.model, Model::Unknown);
    assert_eq!(record.corrected, Corrected::Unknown);
    // The work itself has always counted that.
    assert_eq!(record.spent, Some(stage.work(id).spent));
}

/// The figures would only know its end.
#[tokio::test(start_paused = true)]
async fn a_work_that_was_over_before_its_record_gets_none() {
    let (mut stage, id) = at_step(Step::Build).await;
    stage.wish(id, Wish::Drop).await;
    stage.kill();
    stage.damage("DELETE FROM work_records");
    stage.start().await;
    stage
        .until(id, "quiet", |state| state.saved.work.step.is_none())
        .await;

    assert_eq!(stage.record(id), None);
}

/// A sum from which something is missing would look like a cheap story.
#[tokio::test(start_paused = true)]
async fn costs_that_got_lost_stay_unknown() {
    let (mut stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    let id = ids[0];
    stage.until_phase(id, Phase::Clean).await;
    assert!(record(&stage, id).spent.is_some());
    let lost = "UPDATE works SET work = json_set(work, '$.spent', 'x')";
    stage.works.close().await;
    stage.damage(lost);
    stage.restart().await;
    stage.wish(id, Wish::SendBack("Shorter".into())).await;
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;

    assert!(stage.work(id).spent.seconds > 0);
    assert_eq!(record(&stage, id).spent, None);

    // Also if there was no record yet.
    stage.works.close().await;
    stage.damage(lost);
    without_records(&mut stage).await;
    stage.wish(id, Wish::Drop).await;
    let record = record(&stage, id);
    assert_eq!((record.began, record.spent), (None, None));
}

#[tokio::test(start_paused = true)]
async fn a_record_that_can_not_be_read_begins_anew() {
    let (mut stage, id) = at_step(Step::Build).await;
    stage.works.close().await;
    stage.damage("UPDATE work_records SET json = 'x'");
    stage.restart().await;
    stage.wish(id, Wish::Pause).await;

    let record = record(&stage, id);

    assert_eq!((record.began, record.has_all_stops), (None, false));
    // Nobody knows whether it was clean before.
    assert_eq!(record.corrected, Corrected::Unknown);
}

/// Or the figures would count something that never happened.
#[tokio::test(start_paused = true)]
async fn a_record_is_saved_with_its_work_or_not_at_all() {
    let (stage, id) = at_step(Step::Plan).await;
    let before = record(&stage, id);
    stage.book.is_full.store(true, Ordering::Relaxed);
    let error = stage.works.wish(id, Wish::Pause).await;
    assert!(error.is_err());
    assert_eq!(record(&stage, id), before);

    stage.book.is_full.store(false, Ordering::Relaxed);
    stage.wish(id, Wish::TakeOver).await;

    assert_eq!(kinds(&record(&stage, id)), [StopKind::TakenOver]);
}

/// The user can give several orders before an agent is free, and they become one fix.
#[tokio::test(start_paused = true)]
async fn a_round_counts_once_its_fix_begins() {
    let settings = Settings {
        limits: LoopLimits {
            agents: 1,
            ..LoopLimits::default()
        },
        ..settings()
    };
    let (stage, ids) = Stage::with(Plan::default(), settings, 1).await;
    let id = ids[0];
    stage.until_phase(id, Phase::Clean).await;
    // The only agent is busy with another story.
    let other = stage.works.add(new_work(2)).await.expect("add");
    stage.until_step(other, Step::Plan).await;
    for text in ["Shorter", "Blue", "Round"] {
        stage.wish(id, Wish::SendBack(text.into())).await;
        stage.wish(id, Wish::Pause).await;
        assert_eq!(record(&stage, id).rounds, Some(0));
    }
    stage.wish(id, Wish::Go).await;
    stage.until_step(id, Step::Fix).await;
    assert_eq!(record(&stage, id).rounds, Some(1));

    // Another try of the same fix is no other round.
    stage.wish(id, Wish::Pause).await;
    stage.until(id, "quiet", |state| !state.is_busy).await;
    stage.wish(id, Wish::Go).await;
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;

    assert_eq!(record(&stage, id).rounds, Some(1));
}

/// Such as one with a wrong name, or one that the settings forbid.
#[tokio::test(start_paused = true)]
async fn a_model_that_never_ran_has_built_nothing() {
    let plan = Plan {
        model: Some("opsu".into()),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    stage.until_step(ids[0], Step::Readiness).await;
    sleep(SHORT).await;
    stage.world.truth().plan.has_no_start = true;
    let hold = stage.until_held(ids[0]).await;
    let step = Step::Plan;
    assert!(
        matches!(&hold, Hold::Needs(Need::StepFailed { step: failed, .. }) if *failed == step),
        "{hold:?}"
    );
    assert_eq!(record(&stage, ids[0]).ran.model, Model::Unknown);

    stage.world.truth().plan.model = Some("opus".into());
    stage.wish(ids[0], Wish::Go).await;
    stage.until_phase(ids[0], Phase::Clean).await;

    let model = record(&stage, ids[0]).ran.model;
    assert_eq!(model, Model::Named("opus".into()));
}

/// Nobody knows which one ran when the engine was killed.
#[tokio::test(start_paused = true)]
async fn the_model_of_an_agent_that_was_lost_is_not_guessed() {
    let plan = Plan {
        model: Some("opus".into()),
        ..Plan::default()
    };
    for is_dropped in [false, true] {
        let (mut stage, ids) = Stage::with(plan.clone(), settings(), 1).await;
        stage.until_step(ids[0], Step::Build).await;
        stage.world.truth().plan.model = Some("haiku".into());
        if is_dropped {
            stage.wish(ids[0], Wish::Drop).await;
        }
        stage.restart().await;
        if is_dropped {
            stage
                .until(ids[0], "quiet", |state| state.saved.work.step.is_none())
                .await;
        } else {
            stage.until_phase(ids[0], Phase::Clean).await;
        }

        let model = record(&stage, ids[0]).ran.model;

        assert_eq!(model, Model::Several, "dropped: {is_dropped}");
    }
}

/// A step that we stop is looked at afterwards too, but its agent has told how it ended.
#[tokio::test(start_paused = true)]
async fn a_pause_or_an_orderly_end_leaves_the_model_known() {
    let plan = Plan {
        model: Some("opus".into()),
        ..Plan::default()
    };
    for step in [Step::Plan, Step::Build] {
        for is_closed in [false, true] {
            let (mut stage, ids) = Stage::with(plan.clone(), settings(), 1).await;
            stage.until_step(ids[0], step).await;
            sleep(SHORT).await;
            if is_closed {
                stage.works.close().await;
                stage.restart().await;
            } else {
                stage.wish(ids[0], Wish::Pause).await;
                stage.until(ids[0], "quiet", |state| !state.is_busy).await;
                stage.wish(ids[0], Wish::Go).await;
            }
            stage.until_phase(ids[0], Phase::Clean).await;

            let model = record(&stage, ids[0]).ran.model;

            let expected = Model::Named("opus".into());
            assert_eq!(model, expected, "{step:?}, closed: {is_closed}");
        }
    }
}

/// A test or a push has no model, and neither has the agent that only reviews.
#[tokio::test(start_paused = true)]
async fn a_kill_between_the_agents_leaves_the_model_known() {
    let plan = Plan {
        model: Some("opus".into()),
        ..Plan::default()
    };
    for step in [Step::Test, Step::Push, Step::Review] {
        let (mut stage, ids) = Stage::with(plan.clone(), settings(), 1).await;
        stage.until_step(ids[0], step).await;
        stage.restart().await;
        stage.until_phase(ids[0], Phase::Clean).await;

        let model = record(&stage, ids[0]).ran.model;

        assert_eq!(model, Model::Named("opus".into()), "{step:?}");
    }
}

/// The next look only finds that it is counted.
#[tokio::test(start_paused = true)]
async fn a_lost_agent_is_noticed_by_a_look_that_finds_nothing_out() {
    let (stage, id) = at_step(Step::Build).await;
    let before = stage.saved(id);
    let mut after = before.clone();
    let open = after.work.step.as_mut().expect("a step");
    open.is_counted = true;
    let event = Event::Found {
        step: open.id,
        found: Found::Unclear,
        spent: None,
    };
    let change = Change {
        before: &before,
        after: &after,
        event: Some(&event),
        model: None,
        now: stage.world.time(),
    };

    let record = change.record(Some(&record(&stage, id))).expect("a record");

    assert_eq!(record.ran.model, Model::Several);
}

/// Only its pull request was looked at, and that was closed.
#[tokio::test(start_paused = true)]
async fn a_step_whose_agent_never_began_leaves_the_model_known() {
    let plan = Plan {
        model: Some("opus".into()),
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    stage.until_step(ids[0], Step::Build).await;
    let before = stage.saved(ids[0]);
    let mut after = before.clone();
    after.work.step = None;
    let known = record(&stage, ids[0]);
    let model = |spent| {
        let event = Event::Found {
            step: before.work.step.as_ref().expect("a step").id,
            found: Found::ClosedPr(PrId {
                repo: "shop/pay".into(),
                number: 1,
            }),
            spent,
        };
        let change = Change {
            before: &before,
            after: &after,
            event: Some(&event),
            model: None,
            now: stage.world.time(),
        };
        change.record(Some(&known)).expect("a record").ran.model
    };

    assert_eq!(model(Some(Spent::NO_AGENT)), Model::Named("opus".into()));
    assert_eq!(model(None), Model::Several);
}

/// The version with records comes long after the question, and the user even later.
#[tokio::test(start_paused = true)]
async fn a_stop_from_before_the_record_keeps_its_time() {
    let plan = Plan {
        weakened: Some("w1".into()),
        ..Plan::default()
    };
    let (mut stage, ids) = Stage::with(plan, settings(), 1).await;
    let id = ids[0];
    stage.until_held(id).await;
    let at = stage.work(id).since;
    without_records(&mut stage).await;
    sleep(DAY * 20).await;
    stage.wish(id, Wish::Drop).await;

    let kind = StopKind::WeakenedChecks;
    assert_eq!(record(&stage, id).stops, [Stop { kind, at }]);
}

/// Or it would count in 1970.
#[tokio::test(start_paused = true)]
async fn a_stop_whose_time_is_lost_counts_from_now_on() {
    let (mut stage, id) = at_step(Step::Plan).await;
    stage.wish(id, Wish::TakeOver).await;
    stage.works.close().await;
    stage.damage("UPDATE works SET work = json_remove(work, '$.since')");
    stage.damage("DELETE FROM work_records");
    let start = stage.world.time();
    stage.restart().await;
    stage.wish(id, Wish::Drop).await;

    let record = record(&stage, id);

    assert_eq!(kinds(&record), [StopKind::TakenOver]);
    assert!(
        record.stops.iter().all(|stop| stop.at >= start),
        "{record:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_work_that_can_not_be_read_twice_has_stopped_twice() {
    let (mut stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    let id = ids[0];
    stage.until_phase(id, Phase::Clean).await;
    let clean = stage.work(id).since;
    for _ in 0..2 {
        stage.works.close().await;
        stage.damage("UPDATE works SET work = json_set(work, '$.copilot', 'x')");
        sleep(DAY).await;
        for _ in 0..2 {
            stage.restart().await;
            let hold = stage.until_held(id).await;
            assert!(
                matches!(hold, Hold::Needs(Need::NotReadable(_))),
                "{hold:?}"
            );
            sleep(SHORT).await;
        }
        stage.wish(id, Wish::Go).await;
        stage.until_phase(id, Phase::Clean).await;
    }

    let record = record(&stage, id);

    assert_eq!(kinds(&record), [StopKind::NotReadable; 2]);
    // It was fine until the engine read it.
    assert!(record.stops[0].at >= clean + DAY, "{record:?}");
    let gap = record.stops[1].at.duration_since(record.stops[0].at);
    assert!(gap >= SignedDuration::from_hours(24), "{gap}");
}

/// The clock of the computer can have been wrong before, and nobody knows how much.
#[tokio::test(start_paused = true)]
async fn a_work_from_the_future_that_can_not_be_read_stops_once() {
    let (stage, id) = at_step(Step::Plan).await;
    let mut held = stage.saved(id);
    held.work.hold = Some(Hold::Needs(Need::NotReadable(vec!["phase".into()])));
    held.work.since = stage.world.time() + SignedDuration::from_hours(1);
    let mut known = record(&stage, id);
    for _ in 0..3 {
        sleep(SHORT).await;
        let change = Change {
            before: &held,
            after: &held,
            event: Some(&Event::Time),
            model: None,
            now: stage.world.time(),
        };
        known = change.record(Some(&known)).expect("a record");
    }

    assert_eq!(kinds(&known), [StopKind::NotReadable]);
}

/// What can't be read stays on the disk as it is until the user has a say.
#[tokio::test(start_paused = true)]
async fn a_start_changes_nothing_of_a_work_that_can_not_be_read() {
    let (mut stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    stage.until_phase(ids[0], Phase::Clean).await;
    stage.works.close().await;
    stage.damage("UPDATE works SET work = json_set(work, '$.phase', 'x')");
    stage.restart().await;
    stage.until_held(ids[0]).await;
    let start = stage.world.time();
    sleep(DAY).await;

    // It fails if the saved phase is another one by now.
    stage.damage(
        "CREATE TEMP TABLE kept (phase TEXT CHECK (phase = 'x'));
         INSERT INTO kept SELECT json_extract(work, '$.phase') FROM works",
    );
    // It has stopped then all the same.
    stage.wish(ids[0], Wish::Go).await;
    let stop = record(&stage, ids[0]).stops[0];
    assert!(stop.at <= start, "{stop:?}");
}

/// The user was needed for each of them, but not for each part of one answer.
#[tokio::test(start_paused = true)]
async fn another_question_of_the_same_kind_is_another_stop() {
    let (stage, id) = at_step(Step::Plan).await;
    let saved = stage.saved(id);
    let known = record(&stage, id);
    let held = |hold: &Hold| SavedWork {
        work: Work {
            hold: Some(hold.clone()),
            ..saved.work.clone()
        },
        beside: saved.beside.clone(),
    };
    let stops = |first: &Hold, second: &Hold, event: Event| {
        let [none, first, second] = [saved.clone(), held(first), held(second)];
        let change = |before, after, event| Change {
            before,
            after,
            event,
            model: None,
            now: stage.world.time(),
        };
        let known = change(&none, &first, Some(&Event::Time)).record(Some(&known));
        let next = change(&first, &second, Some(&event)).record(known.as_ref());
        next.expect("a record").stops.len()
    };
    let limit = |kind| Hold::Needs(Need::WorkLimit(kind));
    let step = Step::Plan;
    let kind = LimitKind::Turns;
    let of_step = Hold::Needs(Need::StepLimit { step, kind });
    let time = limit(LimitKind::Time);
    let price = limit(LimitKind::Price);
    let go = || Event::User(Wish::Go);
    assert_eq!(stops(&of_step, &time, go()), 2);
    assert_eq!(stops(&time, &price, go()), 2);
    // A yes that leads straight to the same question.
    assert_eq!(stops(&time, &time, go()), 1);
    // It only says more by now.
    assert_eq!(stops(&time, &price, Event::Time), 1);
    // The user answers one part after the other.
    let [one, two] = ["w1", "w2"].map(|id| WeakId(id.into()));
    let both = Hold::Weakened(vec![one.clone(), two.clone()]);
    let accept = Event::User(Wish::Accept(vec![one]));
    assert_eq!(stops(&both, &Hold::Weakened(vec![two]), accept), 1);
    let [one, two] = ["a.rs", "b.rs"].map(|name| LostFile {
        id: LostId(name.into()),
        name: name.into(),
    });
    let lost = |files: &[&LostFile]| {
        let files = files.iter().map(|file| LeftWithout {
            file: (*file).clone(),
            reason: None,
        });
        let (files, main) = (files.collect(), Sha("0000001".into()));
        Hold::Needs(Need::LinesLost { files, main })
    };
    for agreed in [Some(LostSeal("seen".into())), None] {
        let file = one.clone();
        let decide = Event::User(Wish::DecideLoss { file, agreed });
        assert_eq!(stops(&lost(&[&one, &two]), &lost(&[&two]), decide), 1);
    }
    // The team has it, and the user knew only some of the points when they sent it.
    let order = |id| Open::Wish {
        id: OrderId(id),
        text: "Shorter".into(),
    };
    let points = |points: &[Open]| Hold::Needs(Need::NotCleanWithTeam(points.to_vec()));
    let sent = || Event::User(Wish::Sent(Told::default()));
    let both = points(&[order(1), order(2)]);
    assert_eq!(stops(&both, &points(&[order(2)]), sent()), 1);
    // Something new came up before they sent it.
    let unfinished = |points: &[Open]| {
        Hold::Needs(Need::NotFinished {
            left: LeftOver::default(),
            points: points.to_vec(),
        })
    };
    let first = unfinished(&[order(1)]);
    assert_eq!(stops(&first, &unfinished(&[order(1), order(2)]), sent()), 2);
}
