//! What was done in some days, as the log, the works, Jira and GitHub know it together.

use jiff::tz::{Offset, TimeZone};
use jiff::{SignedDuration, Timestamp, civil::Date};

use super::fake::after;
use super::hanging_disk::hang;
use super::login::{Two, other_site};
use super::noted::{BREAK, run_sql};
use super::*;
use crate::domain::report::{
    AgentTime, Done as Did, Facts, Item, Missing, Period, Place, PrNames, Report, ReportOf, Source,
    StoryLine, Unread, Who, Zone,
};
use crate::domain::samples::account;
use crate::domain::work::{Phase, Step as LoopStep, Yield};
use crate::domain::{
    Actor, Content, JiraAccount, Link, LogEntry, PrId, PrIssues, Sha, SprintFacts, SprintState,
    Stage, StatusId, Subject, Verdict,
};
use crate::engine::report::tests::*;
use crate::engine::text::Label;
use crate::engine::works::farewell;
use crate::ports::{GitHubActivity, LoginProblem};
use crate::store::{PrLink, SavedWork, StepLine, StepPart};

mod agents;
mod in_log;
mod on_github;

impl Setup {
    pub(super) fn write_log(&self, lines: &[LogEntry]) {
        let mut store = open_store(&self.dir);
        for line in lines {
            store.append_log(line).expect("append");
        }
    }

    pub(super) fn save_work(&self, saved: &SavedWork, steps: &[StepLine]) {
        let mut store = open_store(&self.dir);
        store.save_work(saved, steps).expect("save");
    }

    async fn try_report(&self, of: ReportOf) -> Result<Report, String> {
        match *self.engine.look_at(Subject::Report(of)).await? {
            Content::Report(report) => Ok(*report),
            other => panic!("{other:?}"),
        }
    }

    async fn today(&self) -> Facts {
        let today = Timestamp::now().to_zoned_datetime(TimeZone::UTC).date();
        let next = today.tomorrow().expect("a day");
        let period = Period::of_days(today, next, &TimeZone::UTC).expect("a period");
        let report = self.try_report(ReportOf::Days(period)).await;
        report.expect("a report").facts
    }

    async fn report(&self) -> Facts {
        self.try_report(days()).await.expect("a report").facts
    }
}

#[tokio::test(start_paused = true)]
async fn without_the_log_everything_from_here_is_named() {
    let t = synced_engine().await;
    run_sql(&t, BREAK);
    t.fake.did_in_jira(moves([moved(later(0), "Done")]));

    let facts = t.report().await;

    assert_eq!(facts.items, [moved(later(0), "Done")]);
    let all = [Missing::Something, Missing::WhoDidIt, Missing::RunningTime];
    assert_eq!(missing(&facts), all);
}

#[tokio::test(start_paused = true)]
async fn a_damaged_work_or_step_is_named() {
    const ANOTHER_STEP: &str = "INSERT INTO work_steps (work, step, part, json)
        SELECT work, 'other', part, 'hidden' FROM work_steps LIMIT 1";
    let broken = [
        (
            "UPDATE works SET id = 'hidden'",
            "the works of agents could",
        ),
        (
            "UPDATE works SET beside = 'hidden'",
            "the works of agents could",
        ),
        (ANOTHER_STEP, "Could not read"),
    ];
    for (sql, why) in broken {
        let t = synced_engine().await;
        t.save_work(&work(None), &steps()[..2]);
        run_sql(&t, sql);

        let facts = t.report().await;

        for what in [Missing::WhoDidIt, Missing::RunningTime] {
            let is_named = |unread: &Unread| unread.what == what && unread.why.contains(why);
            assert!(
                facts.unread.iter().any(is_named),
                "{sql}: {:?}",
                facts.unread
            );
        }
        assert!(facts.unread.iter().all(|x| !x.why.contains("hidden")));
    }
}

/// The log is saved in the background.
#[tokio::test(start_paused = true)]
async fn what_was_done_just_now_is_in_the_report() {
    for (lag, count) in [(2, 1), (3600, 0)] {
        let t = synced_engine().await;
        t.act(move_to(STORY, "In Review")).await;
        t.engine.saved().await;
        t.fake.jira_did.lock().expect("lock").1 = Err(PortError::Offline);
        let before = t.today().await.items.len();
        t.engine.lock().store.be_slow(Duration::from_secs(lag));
        t.engine.lock().store.add_entry(LogEntry {
            at: Timestamp::now(),
            ..line(later(0), "move to Done", STORY)
        });
        let start = Instant::now();

        let facts = t.today().await;

        assert_eq!((before, facts.items.len()), (1, 1 + count), "{lag}");
        assert!(start.elapsed() < Duration::from_secs(40), "{lag}");
        let is_named = |unread: &Unread| {
            let why = "What was done just now isn't saved yet.";
            unread.what == Missing::Something && unread.why == why
        };
        let is_named = facts.unread.iter().any(is_named);
        assert_eq!(is_named, count == 0, "{lag}: {:?}", facts.unread);
    }
}

/// Such as on a full disk.
#[tokio::test(start_paused = true)]
async fn what_can_not_be_saved_is_named() {
    let t = synced_engine().await;
    run_sql(
        &t,
        "CREATE TRIGGER full BEFORE INSERT ON action_log
         BEGIN SELECT RAISE(FAIL, 'the disk is full'); END",
    );
    let label = Label::new(&[key(STORY)], "to Done");
    t.engine.change(|state| state.log_action(&label, "ok"));

    let facts = t.today().await;

    assert_eq!(missing(&facts), [Missing::Something]);
}

#[tokio::test(start_paused = true)]
async fn a_disk_that_hangs_does_not_hold_up_the_report() {
    let t = synced_engine().await;
    t.fake.did_in_jira(moves([moved(later(0), "Done")]));
    let release = hang(&t).await;
    let engine = t.engine.clone();
    let asked = tokio::spawn(async move { engine.look_at(Subject::Report(days())).await });

    // The clock does not go on by itself while something waits for the disk.
    for _ in 0..40 {
        tokio::time::advance(Duration::from_secs(1)).await;
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    }

    assert!(asked.is_finished(), "the report still waits");
    drop(release);
    let Ok(Ok(content)) = asked.await else {
        panic!("no report");
    };
    let Content::Report(report) = *content else {
        panic!("another content");
    };
    assert_eq!(report.facts.items, [moved(later(0), "Done")]);
    let all = [Missing::Something, Missing::WhoDidIt, Missing::RunningTime];
    assert_eq!(missing(&report.facts), all);
}

#[tokio::test(start_paused = true)]
async fn one_silent_source_keeps_the_others() {
    let t = synced_engine().await;
    t.write_log(&[line(later(0), "move to Done", STORY)]);
    t.fake.github_did.lock().expect("lock").0 = Duration::from_secs(3600);
    let start = Instant::now();

    let facts = t.report().await;

    assert!(
        start.elapsed() < Duration::from_secs(40),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(facts.items.len(), 1);
    let of_github = [
        Missing::Commits,
        Missing::PullRequests,
        Missing::Reviews,
        Missing::Answers,
        Missing::Deployments,
    ];
    assert_eq!(missing(&facts), of_github);
    assert_eq!(facts.unread[3].place.as_deref(), Some("GitHub"));
}

/// Jira can take longer than for a single story.
#[tokio::test(start_paused = true)]
async fn a_slow_jira_is_waited_for() {
    let t = synced_engine().await;
    let done = moves([moved(later(0), "Done")]);
    *t.fake.jira_did.lock().expect("lock") = (Duration::from_secs(28), Ok(done));

    let facts = t.report().await;

    assert_eq!(facts.items.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn all_sources_down_is_an_error() {
    let t = synced_engine().await;
    t.write_log(&[line(later(0), "move to Done", STORY)]);
    let refused = |text: &str| PortError::Refused(text.into());
    let same = "The network is down.";
    for (jira, github, why) in [
        (
            "Jira is down.",
            "GitHub is down.",
            "Jira is down. GitHub is down.",
        ),
        (same, same, same),
    ] {
        t.fake.jira_did.lock().expect("lock").1 = Err(refused(jira));
        t.fake.github_did.lock().expect("lock").1 = Err(refused(github));

        let report = t.try_report(days()).await;

        assert_eq!(report.expect_err("no report"), why);
    }
}

#[tokio::test(start_paused = true)]
async fn a_damaged_log_is_named() {
    let t = synced_engine().await;
    run_sql(&t, "INSERT INTO action_log (entry) VALUES ('hidden')");

    let facts = t.report().await;

    assert_eq!(missing(&facts), [Missing::Something]);
}

#[tokio::test(start_paused = true)]
async fn a_new_login_gets_nothing_of_the_old_one() {
    let two = Two::new().await;
    two.t.fake.did_in_jira(moves([moved(later(0), "Done")]));
    two.t.fake.jira_did.lock().expect("lock").0 = Duration::from_secs(5);
    let engine = two.t.engine.clone();
    let asked = tokio::spawn(async move { engine.look_at(Subject::Report(days())).await });
    wait_ms(1).await;

    two.change();

    let answer = asked.await.expect("no panic");
    assert_eq!(answer, Err("The login changed meanwhile.".into()));
}

#[tokio::test(start_paused = true)]
async fn a_new_login_at_github_gets_nothing_either() {
    let t = synced_engine().await;
    t.fake.jira_did.lock().expect("lock").0 = Duration::from_secs(5);
    let engine = t.engine.clone();
    let asked = tokio::spawn(async move { engine.look_at(Subject::Report(days())).await });
    wait_ms(1).await;

    t.engine.login_changed(Service::Github);

    let answer = asked.await.expect("no panic");
    assert_eq!(answer, Err("The login changed meanwhile.".into()));
}

/// Only the first of the two reasons is one that the user can do something about.
#[tokio::test(start_paused = true)]
async fn a_new_login_is_named_even_if_nothing_else_answers() {
    let t = synced_engine().await;
    t.fake.jira_did.lock().expect("lock").0 = Duration::from_secs(9);
    let refused = PortError::Refused("GitHub is down.".into());
    *t.fake.github_did.lock().expect("lock") = (Duration::from_secs(9), Err(refused));
    let engine = t.engine.clone();
    let asked = tokio::spawn(async move { engine.look_at(Subject::Report(days())).await });
    wait_ms(1).await;

    t.engine.login_changed(Service::Jira);

    let answer = asked.await.expect("no panic");
    assert_eq!(answer, Err("The login changed meanwhile.".into()));
}

/// While the report looks for the new keys of stories.
#[tokio::test(start_paused = true)]
async fn a_late_new_login_gets_nothing_either() {
    let t = synced_engine().await;
    t.write_log(&[line(later(0), "move to Done", "OLD-1")]);
    *t.fake.new_key.lock().expect("lock") = Some((key("OLD-1"), key(STORY)));
    t.fake.on_story(after(5));
    let engine = t.engine.clone();
    let asked = tokio::spawn(async move { engine.look_at(Subject::Report(days())).await });
    while t.fake.details_of.lock().expect("lock").is_empty() {
        wait_ms(1).await;
    }

    t.engine.login_changed(Service::Github);

    let answer = asked.await.expect("no panic");
    assert_eq!(answer, Err("The login changed meanwhile.".into()));
}

/// Otherwise an open report would ask again and again, and lock the account.
#[tokio::test(start_paused = true)]
async fn a_refused_login_is_not_used_again() {
    let t = synced_engine().await;
    let refused = PortError::Login {
        problem: LoginProblem::Rejected,
        text: "Log in again.".into(),
    };
    t.fake.jira_did.lock().expect("lock").1 = Err(refused);
    let first = t.report().await;
    t.fake.did_in_jira(moves([moved(later(0), "Done")]));

    let second = t.report().await;

    assert_eq!(missing(&first).len(), 3);
    assert_eq!(second.unread, first.unread);
}

fn sprint() -> ReportOf {
    ReportOf::Sprint(42, Zone::of(&TimeZone::UTC))
}

/// The engine can run since before a journey.
#[tokio::test(start_paused = true)]
async fn a_sprint_has_the_days_of_the_window() {
    let t = synced_engine().await;
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        sprint.state = SprintState::Closed;
        sprint.starts = Some(at("2026-12-07T12:00:00Z"));
        sprint.closed = Some(at("2026-12-09T12:00:00Z"));
    };
    for hours in [-11, 0, 13] {
        let zone = TimeZone::fixed(Offset::constant(hours));
        let of = ReportOf::Sprint(42, Zone::of(&zone));
        let report = t.try_report(of).await.expect("a report");
        let period = Period::around(
            at("2026-12-07T12:00:00Z"),
            at("2026-12-09T12:00:00Z"),
            &zone,
        );
        assert_eq!(report.period, period.expect("a period"), "{hours}");
    }
    // The window says it if the days don't fit.
    let unknown = serde_json::from_str("\"Not/There\"").expect("a zone");
    let report = t.try_report(ReportOf::Sprint(42, unknown)).await;
    assert!(report.is_ok());
}

#[tokio::test(start_paused = true)]
async fn an_open_sprint_ends_today() {
    let t = synced_engine().await;
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        sprint.state = SprintState::Active;
        sprint.starts = Some(Timestamp::now() - SignedDuration::from_hours(72));
        sprint.ends = Some(Timestamp::now() + SignedDuration::from_hours(96));
    };

    let report = t.try_report(sprint()).await.expect("a report");

    let now = Timestamp::now();
    let (starts, ends) = (report.period.starts(), report.period.ends());
    assert!(starts <= now - SignedDuration::from_hours(72));
    assert!(starts > now - SignedDuration::from_hours(98));
    assert!(ends > now && ends <= now + SignedDuration::from_hours(25));
}

#[tokio::test(start_paused = true)]
async fn a_closed_sprint_ends_when_somebody_closed_it() {
    let closed = |day: &str| at(&format!("2026-12-{day}T12:00:00Z"));
    let ends = async |change: fn(&mut SprintFacts)| {
        let t = synced_engine().await;
        *t.fake.sprint_dates.lock().expect("lock") = change;
        let report = t.try_report(sprint()).await;
        report.expect("a report").period.ends()
    };
    let late = ends(|sprint| {
        sprint.state = SprintState::Closed;
        sprint.starts = Some(at(NOON));
        sprint.ends = Some(at("2026-12-11T12:00:00Z"));
        sprint.closed = Some(at("2026-12-14T12:00:00Z"));
    });
    let early = ends(|sprint| {
        sprint.state = SprintState::Closed;
        sprint.starts = Some(at(NOON));
        sprint.ends = Some(at("2026-12-18T12:00:00Z"));
        sprint.closed = Some(at("2026-12-10T12:00:00Z"));
    });

    for (ends, day) in [(late.await, "14"), (early.await, "10")] {
        let end = closed(day);
        assert!(ends > end && ends <= end + SignedDuration::from_hours(25));
    }
}

/// Jira doesn't have the day for every old one.
#[tokio::test(start_paused = true)]
async fn a_sprint_closed_nobody_knows_when_ends_as_planned() {
    let t = synced_engine().await;
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        sprint.state = SprintState::Closed;
        sprint.starts = Some(at(NOON));
        sprint.ends = Some(at("2026-12-09T12:00:00Z"));
    };

    let report = t.try_report(sprint()).await.expect("a report");

    let end = at("2026-12-09T12:00:00Z");
    let ends = report.period.ends();
    assert!(ends > end && ends <= end + SignedDuration::from_hours(25));
}

#[tokio::test(start_paused = true)]
async fn a_sprint_that_has_not_started_has_no_report() {
    let t = synced_engine().await;
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        sprint.state = SprintState::Future;
        // Jira has the dates that somebody has planned.
        sprint.starts = Some(at(NOON));
    };

    let report = t.try_report(sprint()).await;

    let why = "This sprint hasn't started yet, so there is nothing to tell about it.";
    assert_eq!(report.expect_err("no report"), why);
}

/// Somebody can have moved its start since then.
#[tokio::test(start_paused = true)]
async fn an_open_sprint_with_a_start_to_come_has_no_report() {
    let t = synced_engine().await;
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        sprint.starts = Some(Timestamp::now() + SignedDuration::from_hours(48));
    };

    let report = t.try_report(sprint()).await;

    let why = report.expect_err("no report");
    assert!(why.contains("hasn't started yet"), "{why}");
}

#[tokio::test(start_paused = true)]
async fn a_sprint_that_was_closed_early_ends_today() {
    let t = synced_engine().await;
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        sprint.state = SprintState::Closed;
        sprint.starts = Some(Timestamp::now() - SignedDuration::from_hours(72));
        sprint.ends = Some(Timestamp::now() + SignedDuration::from_hours(240));
    };

    let report = t.try_report(sprint()).await.expect("a report");

    assert!(report.period.ends() <= Timestamp::now() + SignedDuration::from_hours(25));
}

#[tokio::test(start_paused = true)]
async fn a_sprint_that_is_too_long_shows_its_last_days() {
    let t = synced_engine().await;
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        sprint.state = SprintState::Closed;
        sprint.starts = Some(at("2026-01-05T12:00:00Z"));
        sprint.closed = Some(at("2026-12-10T12:00:00Z"));
    };

    let report = t.try_report(sprint()).await.expect("a report");

    let days = report.pages(&TimeZone::UTC, Date::MAX).len() - 1;
    assert_eq!(days, 92);
    assert!(report.period.contains(at("2026-12-10T11:00:00Z")));
    let why = "The sprint is longer than a report can be, so only its last 92 days are here.";
    let named = report.facts.unread.iter().find(|unread| unread.why == why);
    assert_eq!(named.map(|unread| unread.what), Some(Missing::Something));
}
