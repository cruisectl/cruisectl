//! What each part of a report knows by itself. The whole report is tested with the engine, which
//! uses the same made-up past.

use std::ops::Range;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, civil::Date};
use uuid::Uuid;

use super::board::Board;
use super::from_log::{self, Live};
use super::from_works::{self, Trace};
use super::past::Past;
use super::same_repo::Names;
use crate::domain::fixtures::key;
use crate::domain::report::{
    Done as Did, Facts, Item, Missing, Period, Place, ReportOf, Source, To, Unread, Who,
};
use crate::domain::samples::deeds;
use crate::domain::work::{
    Before, Merged, Phase, Spent, Step as LoopStep, StepEnd, StepRecord, Tree, Work, WorkId, Yield,
};
use crate::domain::{
    Actor, Deed, JiraAccount, LogEntry, PrId, PrIssues, ReviewKind, Sha, Stage, StoryKey, Verdict,
};
use crate::engine::deeds::label;
use crate::engine::text::Label;
use crate::ports::{ActivePr, GitHubActivity};
use crate::store::{Beside, SavedWork, StepLine, StepPart, StepResult};

pub const REPO: &str = "shop/pay";
pub const BRANCH: &str = "feat/pay-142";
pub const STORY: &str = "PAY-142";
/// On the first of the days.
pub const NOON: &str = "2026-12-07T12:00:00Z";

pub fn at(text: &str) -> Timestamp {
    text.parse().expect("a time")
}

pub fn later(minutes: i64) -> Timestamp {
    at(NOON) + SignedDuration::from_mins(minutes)
}

/// From the 7th to the 9th of December.
pub fn days() -> ReportOf {
    let day = |text: &str| text.parse::<Date>().expect("a day");
    let period = Period::of_days(day("2026-12-07"), day("2026-12-09"), &TimeZone::UTC);
    ReportOf::Days(period.expect("a period"))
}

pub fn line(at: Timestamp, what: &str, target: &str) -> LogEntry {
    LogEntry {
        at,
        actor: Actor::Me,
        what: what.into(),
        target: Some(target.into()),
        result: "ok".into(),
        id: None,
        stage: Stage::Finished,
        site: None,
        undoes: None,
    }
}

pub fn item(at: Timestamp, story: Option<&str>, done: Did) -> Item {
    Item {
        at: Some(at),
        who: Who::Me,
        story: story.map(key),
        done,
        link: None,
        source: Source::Service,
    }
}

pub fn moved(at: Timestamp, to: &str) -> Item {
    item(at, Some(STORY), Did::Moved(To::Status(to.into())))
}

pub fn moves(items: impl Into<Vec<Item>>) -> Facts {
    Facts {
        items: items.into(),
        ..Facts::default()
    }
}

pub fn pr_of(repo: &str) -> PrId {
    PrId {
        repo: repo.into(),
        number: 7,
    }
}

pub fn commit(at: Timestamp, repo: &str, sha: &str) -> Item {
    let done = Did::Committed {
        repo: repo.into(),
        sha: Sha(sha.into()),
        title: "Add card form".into(),
    };
    item(at, None, done)
}

pub fn opened(at: Timestamp, repo: &str) -> Item {
    let done = Did::Opened {
        pr: pr_of(repo),
        title: "Add card form".into(),
    };
    item(at, None, done)
}

/// With a pull request from this branch, which has all commits.
pub fn github(repo: &str, branch: &str, items: impl Into<Vec<Item>>) -> GitHubActivity {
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
            issues: PrIssues::default(),
            commits: commits.collect(),
        }],
        facts: moves(items),
    }
}

pub fn claude() -> Who {
    Who::Agent("claude".into())
}

pub fn with_claude() -> Who {
    Who::With("claude".into())
}

/// A work of claude that opened the pull request.
pub fn work(account: Option<JiraAccount>) -> SavedWork {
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

pub fn step(began: Timestamp, step: LoopStep, given: Yield, seconds: u64) -> [StepLine; 2] {
    let id = Uuid::new_v4();
    let record = StepRecord {
        id,
        step,
        attempt: 1,
        before: Before::default(),
        began,
        is_left: false,
        is_stopped: false,
        is_counted: false,
        is_gone: false,
        is_lost: false,
        why: None,
    };
    let ended = StepPart::Ended {
        result: StepResult::Said(StepEnd::Done(given)),
        spent: Some(Box::new(Spent {
            seconds,
            ..Spent::default()
        })),
        at: began + SignedDuration::from_mins(1),
    };
    [StepPart::Began(Box::new(record)), ended].map(|part| StepLine { step: id, part })
}

/// Agents write the files, but cruisectl commits and pushes them.
pub fn steps() -> Vec<StepLine> {
    let built = Yield::Nothing;
    let commit = Yield::Commit(Some(Sha("a1".into())));
    [
        step(later(0), LoopStep::Build, built, 300),
        step(later(10), LoopStep::Commit, commit, 0),
        step(later(20), LoopStep::Open, Yield::Opened(pr_of(REPO)), 0),
    ]
    .concat()
}

pub fn who(facts: &Facts) -> Vec<Who> {
    facts.items.iter().map(|item| item.who.clone()).collect()
}

pub fn stories(facts: &Facts) -> Vec<Option<StoryKey>> {
    facts.items.iter().map(|item| item.story.clone()).collect()
}

pub fn missing(facts: &Facts) -> Vec<Missing> {
    facts.unread.iter().map(|unread| unread.what).collect()
}

pub fn gap(what: Missing) -> Unread {
    Unread {
        what,
        place: None,
        why: "It didn't answer.".into(),
    }
}

fn first_day() -> Range<Timestamp> {
    at("2026-12-07T00:00:00Z")..at("2026-12-08T00:00:00Z")
}

fn read_log(log: &[LogEntry]) -> from_log::Logged {
    let done = ("Done".into(), vec!["Closed".into()]);
    let board = Board {
        places: vec![done],
        ..Board::default()
    };
    from_log::read(log, &board, &first_day())
}

#[test]
fn the_log_is_read_as_it_is_written() {
    let read = |deed: &Deed| {
        let label = label(deed);
        let target = label.target.expect("a target");
        let result = match deed {
            Deed::Open { .. } => "Opened shop/pay#12.",
            _ => "ok",
        };
        let entry = LogEntry {
            result: result.into(),
            ..line(later(0), &label.what, &target)
        };
        read_log(&[entry]).items.pop().map(|item| item.done)
    };
    let title = String::new;
    let reviewed = |pr, verdict| Did::Reviewed {
        pr,
        title: title(),
        verdict,
    };
    for deed in deeds() {
        let pr = PrId {
            number: 12,
            ..pr_of(REPO)
        };
        let known = match &deed {
            Deed::Reply { .. } => Some(Did::Answered(Place::Pr(pr))),
            Deed::Open { .. } => Some(Did::Opened { pr, title: title() }),
            Deed::Merge { .. } => Some(Did::Merged { pr, title: title() }),
            Deed::Review { verdict, .. } => Some(reviewed(
                pr,
                match verdict {
                    ReviewKind::Approve => Verdict::Approved,
                    ReviewKind::RequestChanges => Verdict::ChangesRequested,
                    ReviewKind::Comment => Verdict::Commented,
                },
            )),
            Deed::Deploy {
                run,
                environments,
                approve: true,
                ..
            } => Some(Did::Deployed {
                repo: REPO.into(),
                run: *run,
                environments: environments.iter().map(|(_, name)| name.clone()).collect(),
            }),
            _ => None,
        };
        assert_eq!(read(&deed), known, "{deed:?}");
    }
    let label = Label::new(&[key("PAY-1"), key("PAY-2")], "to Done");
    let both = line(later(0), &label.what, &label.target.expect("a target"));
    let told: Vec<_> = read_log(&[both])
        .items
        .into_iter()
        .map(|x| x.story)
        .collect();
    assert_eq!(told, [Some(key("PAY-1")), Some(key("PAY-2"))]);
}

#[test]
fn only_an_approval_counts_from_a_later_time() {
    let day_before = at("2026-12-06T12:00:00Z");
    let day_after = at("2026-12-08T12:00:00Z");
    let unclear = |line| LogEntry {
        result: LogEntry::UNKNOWN.into(),
        ..line
    };
    let on_github = |line| LogEntry {
        result: LogEntry::UNKNOWN_ON_GITHUB.into(),
        ..line
    };
    let log = |at| {
        let line = |what: &str, target: &str| line(at, what, target);
        [
            line("move to Done", STORY),
            line("move to Done", "PAY-155"),
            line("undo: move to Done", "PAY-155"),
            line("answer a comment", STORY),
            line("GitHub: merge", "shop/pay#7 at abc1234"),
            line("GitHub: approve test", "run 9 of shop/pay, attempt 1"),
            unclear(line("move to Done", STORY)),
            unclear(line("undo: move to Done", STORY)),
            unclear(line("answer a comment", STORY)),
            on_github(line("GitHub: merge", "shop/pay#8 at abc1234")),
        ]
    };
    let count = |at| {
        let read = read_log(&log(at));
        let unsure = [read.unread, read.unsure_in_jira, read.unsure_on_github];
        let unsure = unsure.map(|x| x.len());
        (read.items.len(), read.undone.len(), unsure)
    };

    assert_eq!(count(later(0)), (4, 2, [1, 2, 1]));
    assert_eq!(count(day_before), (0, 0, [0, 0, 0]));
    assert_eq!(count(day_after), (1, 0, [0, 0, 0]));
}

/// Any other result means that nothing was changed.
#[test]
fn what_worked_in_part_or_waits_is_unsure() {
    let results = [
        ("Only partly: PAY-155 stays where it was.", 1),
        ("GitHub merges shop/pay#7 when its turn comes.", 1),
        ("One of the tries worked.", 1),
        ("Nothing was changed. You are offline.", 0),
    ];
    for (result, count) in results {
        let lines = [
            line(later(0), "move to Done", STORY),
            line(later(0), "GitHub: merge", "shop/pay#7 at abc1234"),
        ];
        let lines = lines.map(|line| LogEntry {
            result: result.into(),
            ..line
        });
        let read = read_log(&lines);
        assert_eq!(read.items, [], "{result}");
        let unsure = (read.unsure_in_jira.len(), read.unsure_on_github.len());
        assert_eq!(unsure, (count, count), "{result}");
    }
}

#[test]
fn each_session_ends_by_itself() {
    let log = [
        (0, "start claude", STORY),
        (1, "start codex", STORY),
        (2, "start claude", "PAY-155"),
        (3, "end claude", STORY),
        (4, "resume claude", STORY),
        (5, "stop claude", STORY),
        (6, "resume claude", STORY),
    ];
    let log = log.map(|(minute, what, story)| line(later(minute), what, story));

    let live = |story: &str, agent: &str, from, until: Option<i64>| Live {
        story: key(story),
        agent: agent.into(),
        from: later(from),
        until: until.map(later),
    };
    let known = [
        live(STORY, "claude", 0, Some(3)),
        live(STORY, "codex", 1, None),
        live("PAY-155", "claude", 2, None),
        live(STORY, "claude", 4, Some(5)),
        live(STORY, "claude", 6, None),
    ];
    assert_eq!(read_log(&log).live, known);
}

fn past(steps: Vec<StepLine>) -> Past {
    let saved = work(None);
    Past {
        steps: [(saved.work.id, steps)].into(),
        works: vec![saved],
        ..Past::default()
    }
}

fn read_works(past: &Past) -> from_works::Works {
    from_works::read(past, &Board::default(), &first_day())
}

#[test]
fn every_commit_of_an_agent_is_known() {
    let sha = |name: &str| Sha(name.into());
    let merged = Yield::MergedMain(Merged::Done {
        commit: sha("a2"),
        tree: Tree("t1".into()),
    });
    let commit = |name: &str| Yield::Commit(Some(sha(name)));
    let mut later_seen = step(later(2), LoopStep::Commit, Yield::Nothing, 0);
    if let StepPart::Ended { result, .. } = &mut later_seen[1].part {
        *result = StepResult::Seen(commit("a3"));
    }
    let steps = [
        step(later(0), LoopStep::Commit, commit("a1"), 0),
        step(later(1), LoopStep::MergeMain, merged, 0),
        later_seen,
    ];

    let read = read_works(&past(steps.concat()));

    let known = ["a1", "a2", "a3"].map(sha).into();
    assert_eq!(read.traces[0].commits, known);
}

#[test]
fn only_the_time_of_agents_counts() {
    let day_before = at("2026-12-06T12:00:00Z");
    let run = |began, name| step(began, name, Yield::Nothing, 60);
    let mut check = run(later(1), LoopStep::Build);
    if let StepPart::Began(record) = &mut check[0].part {
        // It came to no try at all.
        record.attempt = 0;
    }
    let mut unknown = run(later(2), LoopStep::Fix);
    if let StepPart::Ended { spent, .. } = &mut unknown[1].part {
        *spent = None;
    }
    let opened = |began| step(began, LoopStep::Open, Yield::Opened(pr_of(REPO)), 0);
    let steps = [
        run(later(0), LoopStep::Build),
        run(day_before, LoopStep::Build),
        run(later(3), LoopStep::Commit),
        step(later(4), LoopStep::Fix, Yield::Nothing, 0),
        check,
        unknown,
        opened(day_before),
        opened(later(5)),
    ];

    let read = read_works(&past(steps.concat()));

    let times: Vec<_> = read.agent_time.iter().map(|time| time.at).collect();
    assert_eq!(times, [later(0)]);
    let lacks: Vec<_> = read.unread.iter().map(|unread| unread.what).collect();
    assert_eq!(lacks, [Missing::RunningTime]);
    let opened: Vec<_> = read.items.iter().map(|item| item.at).collect();
    assert_eq!(opened, [Some(later(6))]);
}

#[test]
fn a_lost_work_is_named_if_it_did_something_then() {
    let id = work(None).work.id;
    let read = |began: &str| {
        let steps = step(at(began), LoopStep::Build, Yield::Nothing, 60);
        let past = Past {
            lost: vec![id],
            steps: [(id, steps.into())].into(),
            ..Past::default()
        };
        let read = read_works(&past);
        // Nobody knows which story the time is for.
        assert_eq!(read.agent_time, []);
        read.unread.len()
    };

    assert_eq!(read("2026-12-06T12:00:00Z"), 0);
    // It ended a minute later.
    assert_eq!(read("2026-12-06T23:59:30Z"), 2);
    assert_eq!(read(NOON), 2);
}

#[test]
fn a_work_is_known_by_its_pull_request_or_its_branch() {
    let trace = Trace {
        repo: REPO.into(),
        branch: BRANCH.into(),
        pr: Some(pr_of(REPO)),
        ..Trace::default()
    };
    let is_it = |repo: &str, number, branch: &str| {
        trace.has(&ActivePr {
            id: PrId {
                repo: repo.into(),
                number,
            },
            title: String::new(),
            branch: branch.into(),
            names: Vec::new(),
            issues: PrIssues::default(),
            commits: Vec::new(),
        })
    };

    assert!(is_it("Shop/Pay", 7, "renamed"));
    assert!(is_it("Shop/Pay", 8, BRANCH));
    assert!(!is_it(REPO, 8, "renamed"));
    assert!(!is_it("shop/web", 7, BRANCH));
}

/// The name of this repo of our log, if GitHub tells this.
fn name_now(did: &GitHubActivity, ours: &[Item], traces: &[Trace]) -> String {
    let mut trace = Trace {
        repo: REPO.into(),
        ..Trace::default()
    };
    Names::find(did, ours, traces).renew_trace(&mut trace);
    trace.repo
}

const NEW: &str = "store/payments";

#[test]
fn a_new_name_of_a_repo_is_found_by_what_is_the_same() {
    let trace = Trace {
        repo: "Shop/Pay".into(),
        branch: BRANCH.into(),
        pr: Some(pr_of(REPO)),
        commits: [Sha("a1".into())].into(),
        ..Trace::default()
    };
    let trace = [trace];
    let nothing = GitHubActivity::default();
    let by_commit = GitHubActivity {
        prs: Vec::new(),
        facts: moves([commit(later(0), NEW, "a1")]),
    };
    let by_pr = github(NEW, BRANCH, []);
    let approved = |repo: &str| {
        let done = Did::Deployed {
            repo: repo.into(),
            run: 9,
            environments: vec!["test".into()],
        };
        item(later(0), None, done)
    };
    let by_run = GitHubActivity {
        prs: Vec::new(),
        facts: moves([approved(NEW), opened(later(0), "shop/web")]),
    };

    assert_eq!(name_now(&nothing, &[approved(REPO)], &trace), REPO);
    assert_eq!(name_now(&by_commit, &[], &trace), NEW);
    assert_eq!(name_now(&by_pr, &[], &trace), NEW);
    assert_eq!(name_now(&by_run, &[approved(REPO)], &[]), NEW);
    // Two repos can have the same number at the same time.
    assert_eq!(name_now(&by_run, &[opened(later(0), REPO)], &[]), REPO);
    // Many repos have a pull request with this number, or a branch with this name.
    let other_branch = github(NEW, "patch-1", []);
    assert_eq!(name_now(&other_branch, &[], &trace), REPO);
    let mut other_number = github(NEW, BRANCH, []);
    other_number.prs[0].id.number = 8;
    assert_eq!(name_now(&other_number, &[], &trace), REPO);
}

/// Two repos can have the same number and the same branch.
#[test]
fn a_repo_that_github_still_names_has_no_new_name() {
    let trace = Trace {
        repo: REPO.into(),
        commits: [Sha("a1".into())].into(),
        ..Trace::default()
    };
    let trace = [trace];
    let same = commit(later(0), NEW, "a1");
    let with_item = GitHubActivity {
        prs: Vec::new(),
        facts: moves([same.clone(), commit(later(0), "Shop/Pay", "b2")]),
    };
    let with_pr = GitHubActivity {
        facts: moves([same]),
        ..github("Shop/Pay", BRANCH, [])
    };

    assert_eq!(name_now(&with_item, &[], &trace), REPO);
    assert_eq!(name_now(&with_pr, &[], &trace), REPO);
}
