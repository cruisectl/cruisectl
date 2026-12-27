//! What was done in some days, as the log, the works, Jira and GitHub know it together.

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, civil::Date};

use super::login::{Two, other_site};
use super::*;
use crate::domain::report::{
    AgentTime, Done as Did, Facts, Item, Missing, Period, Place, Report, ReportOf, Source, To,
    Unread, Who,
};
use crate::domain::samples::account;
use crate::domain::work::{
    Phase, Spent, Step as LoopStep, StepEnd, StepRecord, Work, WorkId, Yield,
};
use crate::domain::{
    Actor, Content, JiraAccount, LogEntry, PrId, Sha, SprintState, Stage, Subject, Verdict,
};
use crate::engine::works::farewell;
use crate::ports::{ActivePr, GitHubActivity, LoginProblem};
use crate::store::{Beside, PrLink, SavedWork, StepLine, StepPart, StepResult};

const REPO: &str = "shop/pay";
const BRANCH: &str = "feat/pay-142";
const STORY: &str = "PAY-142";
/// On the first of the days.
const NOON: &str = "2026-12-07T12:00:00Z";

fn at(text: &str) -> Timestamp {
    text.parse().expect("a time")
}

fn later(minutes: i64) -> Timestamp {
    at(NOON) + SignedDuration::from_mins(minutes)
}

/// From the 7th to the 9th of December.
fn days() -> ReportOf {
    let day = |text: &str| text.parse::<Date>().expect("a day");
    let period = Period::of_days(day("2026-12-07"), day("2026-12-09"), &TimeZone::UTC);
    ReportOf::Days(period.expect("a period"))
}

fn line(at: Timestamp, what: &str, target: &str) -> LogEntry {
    LogEntry {
        at,
        actor: Actor::Me,
        what: what.into(),
        target: Some(target.into()),
        result: "ok".into(),
        id: None,
        stage: Stage::Finished,
        site: None,
    }
}

fn item(at: Timestamp, story: Option<&str>, done: Did) -> Item {
    Item {
        at: Some(at),
        who: Who::Me,
        story: story.map(key),
        done,
        link: None,
        source: Source::Service,
    }
}

fn moved(at: Timestamp, to: &str) -> Item {
    item(at, Some(STORY), Did::Moved(To::Status(to.into())))
}

fn moves(items: impl Into<Vec<Item>>) -> Facts {
    Facts {
        items: items.into(),
        ..Facts::default()
    }
}

fn pr_of(repo: &str) -> PrId {
    PrId {
        repo: repo.into(),
        number: 7,
    }
}

fn commit(at: Timestamp, repo: &str, sha: &str) -> Item {
    let done = Did::Committed {
        repo: repo.into(),
        sha: Sha(sha.into()),
        title: "Add card form".into(),
    };
    item(at, None, done)
}

fn opened(at: Timestamp, repo: &str) -> Item {
    let done = Did::Opened {
        pr: pr_of(repo),
        title: "Add card form".into(),
    };
    item(at, None, done)
}

/// With a pull request from this branch, which has all commits.
fn github(repo: &str, branch: &str, items: impl Into<Vec<Item>>) -> GitHubActivity {
    let items = items.into();
    let commits = items.iter().filter_map(|item| match &item.done {
        Did::Committed { sha, .. } => Some(sha.clone()),
        _ => None,
    });
    GitHubActivity {
        prs: vec![ActivePr {
            id: pr_of(repo),
            title: "Add card form".into(),
            branch: branch.into(),
            names: Vec::new(),
            commits: commits.collect(),
        }],
        facts: moves(items),
    }
}

fn claude() -> Who {
    Who::Agent("claude".into())
}

fn with_claude() -> Who {
    Who::With("claude".into())
}

/// A work of claude that opened the pull request.
fn work(account: Option<JiraAccount>) -> SavedWork {
    let id = WorkId(Uuid::from_u128(1));
    let work = Work::new(id, key(STORY), REPO.into(), BRANCH.into(), later(60));
    SavedWork {
        work: Work {
            pr: Some(pr_of(REPO)),
            phase: Phase::Merged,
            ..work
        },
        beside: Beside {
            account,
            agent: Some("claude".into()),
            ..Beside::default()
        },
    }
}

fn step(began: Timestamp, step: LoopStep, given: Yield, seconds: u64) -> [StepLine; 2] {
    let id = Uuid::new_v4();
    let record = StepRecord {
        id,
        step,
        attempt: 1,
        before: Default::default(),
        began,
        is_left: false,
        is_stopped: false,
        is_counted: false,
        is_gone: false,
        why: None,
    };
    let ended = StepPart::Ended {
        result: StepResult::Said(StepEnd::Done(given)),
        spent: Some(Spent {
            seconds,
            ..Spent::default()
        }),
        at: began + SignedDuration::from_mins(1),
    };
    [StepPart::Began(Box::new(record)), ended].map(|part| StepLine { step: id, part })
}

/// Agents write the files, but cruisectl commits and pushes them.
fn steps() -> Vec<StepLine> {
    let built = Yield::Nothing;
    let commit = Yield::Commit(Some(Sha("a1".into())));
    [
        step(later(0), LoopStep::Build, built, 300),
        step(later(10), LoopStep::Commit, commit, 0),
        step(later(20), LoopStep::Open, Yield::Opened(pr_of(REPO)), 0),
    ]
    .concat()
}

impl Setup {
    fn write_log(&self, lines: &[LogEntry]) {
        let mut store = open_store(&self.dir);
        for line in lines {
            store.append_log(line).expect("append");
        }
    }

    fn save_work(&self, saved: &SavedWork, steps: &[StepLine]) {
        let mut store = open_store(&self.dir);
        store.save_work(saved, steps).expect("save");
    }

    async fn try_report(&self, of: ReportOf) -> Result<Report, String> {
        match *self.engine.look_at(Subject::Report(of)).await? {
            Content::Report(report) => Ok(*report),
            other => panic!("{other:?}"),
        }
    }

    async fn report(&self) -> Facts {
        self.try_report(days()).await.expect("a report").facts
    }
}

fn who(facts: &Facts) -> Vec<Who> {
    facts.items.iter().map(|item| item.who.clone()).collect()
}

fn stories(facts: &Facts) -> Vec<Option<StoryKey>> {
    facts.items.iter().map(|item| item.story.clone()).collect()
}

fn missing(facts: &Facts) -> Vec<Missing> {
    facts.unread.iter().map(|unread| unread.what).collect()
}

fn gap(what: Missing) -> Unread {
    Unread {
        what,
        place: None,
        why: "It didn't answer.".into(),
    }
}

// What the log knows of moves.

#[tokio::test(start_paused = true)]
async fn a_move_counts_once_although_jira_has_it_too() {
    let t = synced_engine().await;
    t.write_log(&[line(later(0), "move to Done", STORY)]);
    t.fake.did_in_jira(moves([moved(later(1), "Done")]));

    let facts = t.report().await;

    assert_eq!(facts.items, [moved(later(1), "Done")]);
    assert_eq!(missing(&facts), []);
}

#[tokio::test(start_paused = true)]
async fn a_failed_action_is_not_done() {
    let t = synced_engine().await;
    let failed = LogEntry {
        result: "Jira said no. Nothing was changed.".into(),
        ..line(later(0), "move to Done", STORY)
    };
    t.write_log(&[failed]);
    // Nobody could tell otherwise.
    t.fake.jira_did.lock().expect("lock").1 = Err(PortError::Offline);

    let facts = t.report().await;

    assert_eq!(facts.items, []);
    let of_jira = [Missing::Moves, Missing::Answers, Missing::Hours];
    assert_eq!(missing(&facts), of_jira);
}

fn unclear(line: LogEntry) -> LogEntry {
    LogEntry {
        result: "Jira didn't answer, so it's unclear whether this worked.".into(),
        ..line
    }
}

#[tokio::test(start_paused = true)]
async fn an_unclear_action_is_named() {
    let t = synced_engine().await;
    let merge = LogEntry {
        result: LogEntry::UNKNOWN_ON_GITHUB.into(),
        ..line(later(5), "GitHub: merge", "shop/pay#7 at abc1234")
    };
    let sent = LogEntry {
        result: String::new(),
        id: Some(Uuid::from_u128(1)),
        stage: Stage::Sent,
        ..line(later(6), "answer a comment", STORY)
    };
    t.write_log(&[unclear(line(later(0), "move to Done", STORY)), merge, sent]);
    let hours = Facts {
        unread: vec![gap(Missing::Hours)],
        ..Facts::default()
    };
    t.fake.did_in_jira(hours.clone());
    t.fake.did_on_github(GitHubActivity {
        facts: Facts {
            unread: vec![gap(Missing::Commits)],
            ..Facts::default()
        },
        prs: Vec::new(),
    });

    let facts = t.report().await;

    let named = |what, place: &str, log: &str| Unread {
        what,
        place: Some(place.into()),
        why: format!("It's unclear whether this worked. The log says: {log}."),
    };
    let own = [
        named(Missing::Moves, STORY, "move to Done"),
        named(Missing::Answers, STORY, "answer a comment"),
        named(
            Missing::PullRequests,
            "shop/pay#7 at abc1234",
            "GitHub: merge",
        ),
    ];
    assert_eq!(facts.unread[2..], own);
    assert_eq!(facts.items, []);
}

/// Then it was done, or it wasn't.
#[tokio::test(start_paused = true)]
async fn what_the_services_know_is_not_unclear() {
    let t = synced_engine().await;
    let merge = LogEntry {
        result: LogEntry::UNKNOWN_ON_GITHUB.into(),
        ..line(later(5), "GitHub: merge", "shop/pay#7 at abc1234")
    };
    t.write_log(&[unclear(line(later(0), "move to Done", STORY)), merge]);
    t.fake.did_in_jira(moves([moved(later(0), "Done")]));

    let facts = t.report().await;

    assert_eq!(facts.items, [moved(later(0), "Done")]);
    assert_eq!(missing(&facts), []);
}

/// Jira tells of both moves, but not that one takes the other back.
#[tokio::test(start_paused = true)]
async fn an_unclear_undo_is_always_named() {
    let t = synced_engine().await;
    let undo = unclear(line(later(9), "undo: move to In Progress", STORY));
    t.write_log(&[line(later(0), "move to Done", STORY), undo]);
    let both = [moved(later(0), "Done"), moved(later(9), "In Progress")];
    t.fake.did_in_jira(moves(both.clone()));

    let facts = t.report().await;

    assert_eq!(facts.items, both);
    assert_eq!(missing(&facts), [Missing::Moves]);
}

#[tokio::test(start_paused = true)]
async fn a_move_that_was_undone_is_left_out_although_jira_has_it() {
    let t = synced_engine().await;
    t.write_log(&[
        line(later(-60), "move to In Review", STORY),
        line(later(0), "move to Done", STORY),
        line(later(9), "undo: move to In Review", STORY),
    ]);
    let first = moved(later(-60), "In Review");
    let back = moved(later(9), "In Review");
    let all = [first.clone(), moved(later(0), "Done"), back];
    t.fake.did_in_jira(moves(all));

    let facts = t.report().await;

    assert_eq!(facts.items, [first]);
}

#[tokio::test(start_paused = true)]
async fn a_move_that_was_undone_after_the_period_is_left_out() {
    let t = synced_engine().await;
    let undone = at("2026-12-11T09:00:00Z");
    t.write_log(&[
        line(later(0), "move to Done", STORY),
        line(undone, "undo: move to In Progress", STORY),
    ]);
    t.fake.did_in_jira(moves([moved(later(0), "Done")]));

    let facts = t.report().await;

    assert_eq!(facts.items, []);
}

/// The way back of the newest change of a story is the one that is undone.
#[tokio::test(start_paused = true)]
async fn an_undone_move_into_a_sprint_leaves_the_status_alone() {
    let t = synced_engine().await;
    t.write_log(&[
        line(later(0), "move to Done", STORY),
        line(later(1), "move to Sprint 43", &format!("PAY-155, {STORY}")),
        line(
            later(2),
            "undo: move to Sprint 42",
            &format!("PAY-155, {STORY}"),
        ),
    ]);
    t.fake.did_in_jira(moves([moved(later(0), "Done")]));

    let facts = t.report().await;

    assert_eq!(facts.items, [moved(later(0), "Done")]);
}

#[tokio::test(start_paused = true)]
async fn an_undone_move_out_of_an_unknown_status_is_left_out() {
    let t = synced_engine().await;
    t.write_log(&[
        line(later(0), "move to Done", STORY),
        line(later(9), "undo: move to Blocked", STORY),
        // The column has another name by now.
        line(later(20), "move to Finished", "PAY-155"),
        line(later(29), "undo: move to In Progress", "PAY-155"),
    ]);
    let other = |item| Item {
        story: Some(key("PAY-155")),
        ..item
    };
    let all = [
        moved(later(0), "Done"),
        moved(later(9), "Blocked"),
        other(moved(later(20), "Done")),
        other(moved(later(29), "In Progress")),
    ];
    t.fake.did_in_jira(moves(all));

    let facts = t.report().await;

    assert_eq!(facts.items, []);
}

#[tokio::test(start_paused = true)]
async fn a_column_with_another_name_than_its_status_counts_once() {
    let t = synced_engine().await;
    t.engine.change(|state| {
        let mut columns = state.board.columns.iter_mut();
        let column = columns.find(|column| column.name == "In Review");
        column.expect("a column").name = "With the team".into();
    });
    t.write_log(&[line(later(0), "move to With the team", STORY)]);
    t.fake.did_in_jira(moves([moved(later(0), "In Review")]));

    let facts = t.report().await;

    assert_eq!(facts.items, [moved(later(0), "In Review")]);
}

/// Jira has it anyway, and a sprint has no name of a status.
#[tokio::test(start_paused = true)]
async fn a_move_into_a_sprint_or_in_the_list_is_none() {
    let t = synced_engine().await;
    t.write_log(&[
        line(later(0), "move to Sprint 42", STORY),
        line(later(1), "move before PAY-155", STORY),
        line(later(2), "move to the end", STORY),
        unclear(line(later(3), "move to Sprint 43", STORY)),
    ]);
    t.fake.jira_did.lock().expect("lock").1 = Err(PortError::Offline);

    let facts = t.report().await;

    assert_eq!(facts.items, []);
    assert_eq!(missing(&facts).len(), 3, "{:?}", facts.unread);
}

#[tokio::test(start_paused = true)]
async fn an_agents_move_around_midnight_stays_the_agents() {
    let t = synced_engine().await;
    let [before, after] = ["2026-12-06T23:59:50Z", "2026-12-07T00:00:10Z"].map(at);
    let by_agent = LogEntry {
        actor: Actor::Agent("claude".into()),
        ..line(before, "move to Done", STORY)
    };
    t.write_log(&[by_agent]);
    t.fake.did_in_jira(moves([moved(after, "Done")]));

    let facts = t.report().await;

    assert_eq!(who(&facts), [claude()]);
}

#[tokio::test(start_paused = true)]
async fn an_answer_counts_once() {
    let t = synced_engine().await;
    let unseen = LogEntry {
        result: "ok, but it's unclear who sees it".into(),
        ..line(later(30), "answer a comment", STORY)
    };
    t.write_log(&[line(later(0), "answer a comment", STORY), unseen]);
    let answer = item(later(0), Some(STORY), Did::Answered(Place::Story));
    t.fake.did_in_jira(moves([answer.clone()]));

    let facts = t.report().await;

    let own = Item {
        source: Source::Log,
        ..item(later(30), Some(STORY), Did::Answered(Place::Story))
    };
    assert_eq!(facts.items, [answer, own]);
}

// Other sites and other keys.

#[tokio::test(start_paused = true)]
async fn the_log_of_another_site_is_left_out() {
    let two = Two::new().await;
    let on = |site: JiraAccount, line| LogEntry {
        site: Some(site.site),
        ..line
    };
    two.t.write_log(&[
        on(other_site(), line(later(0), "move to Done", STORY)),
        on(account(), line(later(5), "move to In Review", STORY)),
    ]);

    let facts = two.t.report().await;

    assert_eq!(facts.items.len(), 1, "{:?}", facts.items);
    assert_eq!(facts.items[0].at, Some(later(5)));
    assert_eq!(missing(&facts), []);
}

#[tokio::test(start_paused = true)]
async fn an_old_log_entry_without_a_site_is_named() {
    let two = Two::new().await;
    two.t.write_log(&[
        line(later(0), "move to Done", STORY),
        line(later(1), "move to Sprint 42", STORY),
        line(at("2026-12-01T12:00:00Z"), "move to Done", STORY),
    ]);

    let facts = two.t.report().await;

    assert_eq!(facts.items, []);
    let why = "An older version has written this down without its site in Jira. The log says: \
        move to Done.";
    let named = Unread {
        what: Missing::Moves,
        place: Some(STORY.into()),
        why: why.into(),
    };
    assert_eq!(facts.unread, [named]);
}

/// Jira knows it under its new key.
#[tokio::test(start_paused = true)]
async fn a_story_with_a_new_key_is_the_same() {
    let t = synced_engine().await;
    t.write_log(&[line(later(0), "move to Done", "OLD-1")]);
    *t.fake.new_key.lock().expect("lock") = Some((key("OLD-1"), key(STORY)));
    t.fake.did_in_jira(moves([moved(later(0), "Done")]));

    let facts = t.report().await;

    assert_eq!(facts.items, [moved(later(0), "Done")]);
}

// What agents did.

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
    ];
    t.fake.did_on_github(github(REPO, BRANCH, commits));

    let facts = t.report().await;

    assert_eq!(who(&facts), [with_claude(), Who::Me]);
}

// GitHub.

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

    let known = all.clone().map(|item| Item {
        story: Some(key(STORY)),
        ..item
    });
    assert_eq!(with_github.items, known);
    let times = |facts: &Facts| facts.items.iter().map(|item| item.at).collect::<Vec<_>>();
    assert_eq!(times(&alone), times(&with_github));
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

fn approval(repo: &str, names: &[&str]) -> Item {
    let done = Did::Deployed {
        repo: repo.into(),
        run: 9,
        environments: names.iter().map(|&name| name.into()).collect(),
    };
    Item {
        at: None,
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

#[tokio::test(start_paused = true)]
async fn an_approval_from_before_the_period_is_left_out() {
    let t = synced_engine().await;
    let before = at("2026-12-01T12:00:00Z");
    let what = "GitHub: approve production";
    t.write_log(&[line(before, what, "run 9 of shop/pay, attempt 1")]);
    let approved = [approval(REPO, &["production"])];
    t.fake.did_on_github(github(REPO, BRANCH, approved));

    let facts = t.report().await;

    assert_eq!(facts.items, []);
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

// What can go wrong.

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
    t.fake.jira_did.lock().expect("lock").1 = Err(refused("Jira is down."));
    t.fake.github_did.lock().expect("lock").1 = Err(refused("GitHub is down."));

    let report = t.try_report(days()).await;

    assert_eq!(
        report.expect_err("no report"),
        "Jira is down. GitHub is down."
    );
}

#[tokio::test(start_paused = true)]
async fn a_damaged_log_is_named() {
    let t = synced_engine().await;
    super::noted::run_sql(&t, "INSERT INTO action_log (entry) VALUES ('hidden')");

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

// Sprints.

#[tokio::test(start_paused = true)]
async fn an_open_sprint_ends_today() {
    let t = synced_engine().await;
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        sprint.state = SprintState::Active;
        sprint.starts = Some(Timestamp::now() - SignedDuration::from_hours(72));
        sprint.ends = Some(Timestamp::now() + SignedDuration::from_hours(96));
    };

    let report = t.try_report(ReportOf::Sprint(42)).await.expect("a report");

    let now = Timestamp::now();
    let (starts, ends) = (report.period.starts(), report.period.ends());
    assert!(starts <= now - SignedDuration::from_hours(72));
    assert!(starts > now - SignedDuration::from_hours(98));
    assert!(ends > now && ends <= now + SignedDuration::from_hours(25));
}

#[tokio::test(start_paused = true)]
async fn a_closed_sprint_ends_when_it_was_to_end() {
    let t = synced_engine().await;
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        sprint.state = SprintState::Closed;
        sprint.starts = Some(at(NOON));
        sprint.ends = Some(at("2026-12-09T12:00:00Z"));
    };

    let report = t.try_report(ReportOf::Sprint(42)).await.expect("a report");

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

    let report = t.try_report(ReportOf::Sprint(42)).await;

    let why = "This sprint hasn't started yet, so there is nothing to tell about it.";
    assert_eq!(report.expect_err("no report"), why);
}
