//! What the user did in some time, against a small Jira that holds data.
//!
//! In that Jira it is 09:00 UTC on 23 December, and the stories were last changed a day
//! before.

use std::ops::Range;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::{TimeZone, offset};
use serde_json::Value;

use super::reading::Reader;
use super::*;
use crate::domain::StoryKey;
use crate::domain::report::{
    Day, Done, Facts, Hours, HoursSource, Item, Missing, Place, Source, To, Unread, Who,
};
use crate::jira::activity::before;
use crate::jira::fake::data::Data;
use crate::ports::{Jira, LOOK_LIMIT, LoginProblem};

const SEARCH: &str = "/rest/api/3/search/jql";
const CHANGES: &str = "/rest/api/3/changelog/bulkfetch";
const CONFIGURATION: &str = "/rest/api/3/configuration";
const ME: &str = "alex-1";
const LENA: &str = "lena-2";

fn at(time: &str) -> Timestamp {
    time.parse().expect("a time")
}

/// 23 December in UTC, with two minutes more at both ends.
fn day() -> Range<Timestamp> {
    at("2026-12-22T23:58:00Z")..at("2026-12-24T00:02:00Z")
}

fn key(number: u64) -> StoryKey {
    StoryKey(format!("PAY-{number}"))
}

fn work_path(number: u64) -> String {
    format!("/rest/api/3/issue/PAY-{number}/worklog")
}

fn thread_path(number: u64) -> String {
    format!("/rest/api/3/issue/PAY-{number}/comment")
}

fn status(name: &str) -> Value {
    json!({"id": "2", "name": name})
}

fn said(id: u64, author: &str, at: &str) -> Value {
    json!({
        "id": id.to_string(),
        "author": {"accountId": author, "displayName": author, "accountType": "atlassian"},
        "created": at,
    })
}

fn logged(id: u64, author: &str, at: &str, seconds: u64) -> Value {
    let author = json!({"accountId": author, "displayName": author});
    json!({"id": id.to_string(), "author": author, "started": at, "timeSpentSeconds": seconds})
}

/// So many that they don't come with the story.
fn many_logged(author: &str) -> Vec<Value> {
    let entry = |id| logged(id, author, "2026-12-23T08:00:00.000+0000", 60);
    (1..=25).map(entry).collect()
}

fn hours(number: u64, at_time: &str, minutes: u32) -> Hours {
    Hours {
        story: key(number),
        day: Day::At(at(at_time)),
        minutes,
        source: HoursSource::Jira,
    }
}

fn moves(facts: &Facts) -> Vec<String> {
    let items = facts.items.iter().filter_map(|item| match &item.done {
        Done::Moved(To::Status(name)) => {
            let key = item.story.as_ref().expect("a story");
            Some(format!("{key} to {name}"))
        }
        _ => None,
    });
    items.collect()
}

/// The IDs of the comments that are answers.
fn answers(facts: &Facts) -> Vec<String> {
    let items = facts.items.iter();
    let items = items.filter(|item| item.done == Done::Answered(Place::Story));
    let links = items.map(|item| item.link.clone().expect("a link"));
    links
        .map(|link| link.split_once('=').expect("an ID").1.to_string())
        .collect()
}

fn unread(what: Missing, place: Option<&str>, why: &str) -> Unread {
    Unread {
        what,
        place: place.map(String::from),
        why: why.into(),
    }
}

async fn read(data: Data) -> (Reader, Facts) {
    let reader = Reader::new(data);
    let facts = reader.jira.activity(day()).await.expect("facts");
    (reader, facts)
}

fn asked(reader: &Reader, path: &str) -> usize {
    let seen = reader.fake.seen();
    seen.iter().filter(|x| x.url.path() == path).count()
}

/// The searches for all stories that changed.
fn searches(reader: &Reader) -> Vec<Value> {
    let seen = reader.fake.seen().into_iter();
    let seen = seen.filter(|x| x.url.path() == SEARCH);
    let bodies = seen.map(|x| serde_json::from_slice::<Value>(&x.body).expect("JSON"));
    let is_for_all = |body: &Value| {
        body["jql"]
            .as_str()
            .is_some_and(|x| x.contains("updated >="))
    };
    bodies.filter(is_for_all).collect()
}

#[tokio::test(start_paused = true)]
async fn a_move_made_in_the_browser_is_found() {
    for has_texts in [false, true] {
        let mut data = Data::scrum();
        data.activity.has_texts = has_texts;
        data.i_write(1, "status", status("In Progress"));

        let (_reader, facts) = read(data).await;

        let mut facts = facts;
        // The clock of this Jira goes on by itself.
        let moved = facts.items[0].at.take().expect("a time");
        assert!(moved.duration_since(at("2026-12-23T09:00:00Z")).as_secs() < 60);
        let item = Item {
            at: None,
            who: Who::Me,
            story: Some(key(1)),
            done: Done::Moved(To::Status("In Progress".into())),
            link: None,
            source: Source::Service,
        };
        assert_eq!(facts.items, [item]);
        assert_eq!(facts.unread, []);
        let [story] = facts.stories.as_slice() else {
            panic!("only the story that moved: {:?}", facts.stories);
        };
        assert_eq!(
            (&story.key, story.title.as_deref()),
            (&key(1), Some("Story 1"))
        );
        let link = format!("https://{SITE}/browse/PAY-1");
        assert_eq!(story.link, Some(link));
    }
}

#[tokio::test(start_paused = true)]
async fn a_colleagues_move_on_my_story_is_left_out() {
    let mut data = Data::scrum();
    data.issue(1).fields["assignee"] = json!({"accountId": ME, "displayName": "Alex"});
    data.lena_writes(1, "status", status("In Progress"));

    let (_reader, facts) = read(data).await;

    assert_eq!(facts, Facts::default());
}

#[tokio::test(start_paused = true)]
async fn another_field_that_changed_is_no_move() {
    let mut data = Data::scrum();
    data.i_write(1, "summary", json!("Pay by card"));

    let (_reader, facts) = read(data).await;

    assert_eq!(facts, Facts::default());
}

#[tokio::test(start_paused = true)]
async fn a_move_just_before_the_period_is_given_too() {
    let mut data = Data::scrum();
    for name in ["One", "Two", "Three", "Four"] {
        data.i_write(1, "status", status(name));
    }
    let times = [
        "2026-12-24T00:02:00Z",
        "2026-12-24T00:01:59Z",
        "2026-12-22T23:58:00Z",
        "2026-12-22T23:57:59Z",
    ];
    // The newest entry is the first one.
    for (entry, time) in data.issue(1).history.iter_mut().zip(times) {
        entry["created"] = json!(time);
    }

    let (_reader, facts) = read(data).await;

    assert_eq!(moves(&facts), ["PAY-1 to Two", "PAY-1 to Three"]);
}

#[tokio::test(start_paused = true)]
async fn the_second_page_of_changes_is_read() {
    let mut data = Data::scrum();
    for name in ["In Progress", "Review", "Done"] {
        data.clock.sleep(Duration::from_secs(60));
        data.i_write(1, "status", status(name));
    }
    data.page = 1;

    let (reader, facts) = read(data).await;

    let all = ["PAY-1 to In Progress", "PAY-1 to Review", "PAY-1 to Done"];
    assert_eq!(moves(&facts), all);
    assert_eq!((asked(&reader, CHANGES), facts.unread), (3, vec![]));
}

#[tokio::test(start_paused = true)]
async fn a_move_that_two_pages_have_counts_once() {
    let mut data = Data::scrum();
    for name in ["In Progress", "Review", "Done"] {
        data.clock.sleep(Duration::from_secs(60));
        data.i_write(1, "status", status(name));
    }
    data.page = 1;
    data.activity.repeats = true;

    let (_reader, facts) = read(data).await;

    let all = ["PAY-1 to In Progress", "PAY-1 to Review", "PAY-1 to Done"];
    assert_eq!(moves(&facts), all);
}

#[tokio::test(start_paused = true)]
async fn a_page_that_fails_is_named_and_the_rest_stays() {
    let mut data = Data::scrum();
    data.i_write(1, "status", status("In Progress"));
    let mut page = json!({"issueChangeLogs": [
        {"issueId": "10001", "changeHistories": [data.issue(1).history[0].clone()]},
    ]});
    page["nextPageToken"] = json!("1");
    data.once(CHANGES, Reply::json(200, &page));
    data.once(CHANGES, Reply::error(400, "The token is too old."));
    let work = logged(1, ME, "2026-12-23T08:00:00.000+0000", 3600);
    data.posts.work.insert(10_002, vec![work]);

    let (_reader, facts) = read(data).await;

    assert_eq!(moves(&facts), ["PAY-1 to In Progress"]);
    assert_eq!(facts.hours, [hours(2, "2026-12-23T08:00:00Z", 60)]);
    let why = "The token is too old.";
    assert_eq!(facts.unread, [unread(Missing::Moves, None, why)]);
}

#[tokio::test(start_paused = true)]
async fn an_endless_page_token_ends() {
    let mut data = Data::scrum();
    data.i_write(1, "status", status("In Progress"));
    data.activity.is_endless = true;

    let (reader, facts) = read(data).await;

    assert_eq!(moves(&facts), ["PAY-1 to In Progress"]);
    let why = "Jira's list was too long to read all of it.";
    assert_eq!(facts.unread, [unread(Missing::Moves, None, why)]);
    assert_eq!(asked(&reader, CHANGES), 20);
}

#[tokio::test(start_paused = true)]
async fn changes_that_cannot_be_read_are_named() {
    let entry = |change: fn(&mut Value)| {
        let mut data = Data::scrum();
        data.i_write(1, "status", status("In Progress"));
        let mut entry = data.issue(1).history[0].clone();
        change(&mut entry);
        let log = json!({"issueId": "10001", "changeHistories": [entry]});
        (data, json!({"issueChangeLogs": [log]}))
    };
    let odd: [fn(&mut Value); 4] = [
        |entry| entry["created"] = json!("yesterday"),
        |entry| entry["created"] = Value::Null,
        |entry| entry["items"] = Value::Null,
        |entry| entry["items"][0]["toString"] = Value::Null,
    ];
    let mut all: Vec<_> = odd.into_iter().map(entry).collect();
    for log in [
        json!({"issueId": "10001"}),
        json!({"issueId": "777", "changeHistories": []}),
    ] {
        all.push((Data::scrum(), json!({"issueChangeLogs": [log]})));
    }
    for (mut data, page) in all {
        data.once(CHANGES, Reply::json(200, &page));

        let (_reader, facts) = read(data).await;

        let why = "A part of Jira's answer couldn't be read.";
        let unread = unread(Missing::Moves, None, why);
        assert_eq!(
            (facts.items, facts.unread),
            (vec![], vec![unread]),
            "{page}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn an_odd_change_of_a_colleague_is_no_gap() {
    let mut data = Data::scrum();
    data.lena_writes(1, "status", status("In Progress"));
    data.issue(1).history[0]["created"] = json!("yesterday");

    let (_reader, facts) = read(data).await;

    assert_eq!(facts, Facts::default());
}

#[tokio::test(start_paused = true)]
async fn names_from_jira_control_no_terminal() {
    let mut data = Data::scrum();
    data.i_write(1, "status", status("In\u{1b}[31m Prog\u{202e}ress"));
    data.i_write(1, "summary", json!("Pay\u{1b}]0;x\u{7} now"));

    let (_reader, facts) = read(data).await;

    let texts = format!("{:?}{:?}", moves(&facts), facts.stories[0].title);
    assert!(!texts.contains("\\u{"), "{texts}");
}

#[tokio::test(start_paused = true)]
async fn time_logged_by_a_colleague_is_left_out() {
    let mut data = Data::scrum();
    let work = vec![
        logged(1, LENA, "2026-12-23T07:00:00.000+0000", 7200),
        logged(2, ME, "2026-12-23T09:30:00.000+0100", 5400),
        logged(3, ME, "2026-12-22T23:57:59.000+0000", 60),
        logged(4, ME, "2026-12-24T00:02:00.000+0000", 60),
    ];
    data.posts.work.insert(10_001, work);

    let (reader, facts) = read(data).await;

    assert_eq!(facts.hours, [hours(1, "2026-12-23T08:30:00Z", 90)]);
    assert_eq!((facts.items, facts.unread), (vec![], vec![]));
    // All of it came with the story.
    assert_eq!(asked(&reader, &work_path(1)), 0);
}

#[tokio::test(start_paused = true)]
async fn a_story_with_much_logged_time_is_asked_for_all_of_it() {
    let mut data = Data::scrum();
    let mut work = many_logged(LENA);
    work.push(logged(90, ME, "2026-12-23T08:00:00.000+0000", 1800));
    work.push(logged(91, ME, "2026-12-22T08:00:00.000+0000", 1800));
    data.posts.work.insert(10_001, work);

    let (reader, facts) = read(data).await;

    assert_eq!(facts.hours, [hours(1, "2026-12-23T08:00:00Z", 30)]);
    assert_eq!(asked(&reader, &work_path(1)), 1);
}

#[tokio::test(start_paused = true)]
async fn exactly_as_many_entries_as_jira_sends_are_not_taken_for_all() {
    let mut data = Data::scrum();
    let mut work = many_logged(LENA);
    work.truncate(20);
    data.posts.work.insert(10_001, work);

    let (reader, _) = read(data).await;

    assert_eq!(asked(&reader, &work_path(1)), 1);
}

#[tokio::test(start_paused = true)]
async fn a_worklog_on_two_pages_counts_once() {
    let mut data = Data::scrum();
    data.posts.work.insert(10_001, many_logged(ME));
    let entry = |id| logged(id, ME, "2026-12-23T08:00:00.000+0000", 600);
    for ids in [[1, 2], [2, 3]] {
        let page = json!({"total": 4, "worklogs": ids.map(entry)});
        data.once(&work_path(1), Reply::json(200, &page));
    }

    let (_reader, facts) = read(data).await;

    let one = hours(1, "2026-12-23T08:00:00Z", 10);
    assert_eq!(facts.hours, [one.clone(), one.clone(), one]);
    assert_eq!(facts.unread, []);
}

#[tokio::test(start_paused = true)]
async fn logged_time_that_cannot_be_read_is_named() {
    let good = logged(1, ME, "2026-12-23T08:00:00.000+0000", 600);
    let odd: [fn(&mut Value); 3] = [
        |entry| entry["started"] = json!("today"),
        |entry| entry["timeSpentSeconds"] = Value::Null,
        |entry| entry["timeSpentSeconds"] = json!(u64::MAX),
    ];
    for change in odd {
        let mut data = Data::scrum();
        let mut bad = logged(2, ME, "2026-12-23T08:00:00.000+0000", 600);
        change(&mut bad);
        // The search has them.
        let list = json!({"worklogs": [good.clone(), bad], "total": 2});
        data.issue(1).fields["worklog"] = list;

        let (_reader, facts) = read(data).await;

        assert_eq!(facts.hours, [hours(1, "2026-12-23T08:00:00Z", 10)]);
        let why = "A part of Jira's answer couldn't be read.";
        assert_eq!(facts.unread, [unread(Missing::Hours, Some("PAY-1"), why)]);
    }
}

#[tokio::test(start_paused = true)]
async fn time_tracking_that_is_off_is_named() {
    let mut data = Data::scrum();
    data.posts.configuration = json!({"timeTrackingEnabled": false});
    data.posts.work.insert(10_001, many_logged(ME));

    let (reader, facts) = read(data).await;

    let why = "Time tracking is turned off in this Jira.";
    assert_eq!(facts.unread, [unread(Missing::Hours, None, why)]);
    assert_eq!((facts.hours, asked(&reader, &work_path(1))), (vec![], 0));
}

#[tokio::test(start_paused = true)]
async fn logged_time_is_read_if_nobody_says_whether_it_is_tracked() {
    let mut data = Data::scrum();
    data.broken
        .insert(CONFIGURATION.into(), Reply::error(403, "Not for you."));
    let work = logged(1, ME, "2026-12-23T08:00:00.000+0000", 3600);
    data.posts.work.insert(10_001, vec![work]);

    let (_reader, facts) = read(data).await;

    assert_eq!(facts.hours, [hours(1, "2026-12-23T08:00:00Z", 60)]);
    assert_eq!(facts.unread, []);
}

#[tokio::test(start_paused = true)]
async fn a_comment_after_somebody_elses_is_an_answer() {
    let mut data = Data::scrum();
    data.comment(
        1,
        vec![
            said(1, LENA, "2026-11-02T10:00:00.000+0000"),
            said(2, ME, "2026-12-22T10:00:00.000+0000"),
            said(3, ME, "2026-12-23T07:00:00.000+0000"),
            said(4, LENA, "2026-12-23T07:30:00.000+0000"),
        ],
    );

    let (reader, facts) = read(data).await;

    let item = Item {
        at: Some(at("2026-12-23T07:00:00Z")),
        who: Who::Me,
        story: Some(key(1)),
        done: Done::Answered(Place::Story),
        link: Some(format!("https://{SITE}/browse/PAY-1?focusedCommentId=3")),
        source: Source::Service,
    };
    assert_eq!((facts.items, facts.unread), (vec![item], vec![]));
    assert_eq!(asked(&reader, &thread_path(1)), 0);
}

#[tokio::test(start_paused = true)]
async fn a_first_comment_answers_nobody() {
    let mut data = Data::scrum();
    data.comment(
        1,
        vec![
            said(1, ME, "2026-12-23T07:00:00.000+0000"),
            said(2, ME, "2026-12-23T07:10:00.000+0000"),
            said(3, LENA, "2026-12-23T07:30:00.000+0000"),
        ],
    );
    let mut robot = said(4, "robot-1", "2026-12-23T06:00:00.000+0000");
    robot["author"]["accountType"] = json!("app");
    data.comment(2, vec![robot, said(5, ME, "2026-12-23T07:00:00.000+0000")]);

    let (_reader, facts) = read(data).await;

    assert_eq!(facts, Facts::default());
}

/// 30 comments of mine in the last hours, after `first`.
fn long_thread(first: Value) -> Vec<Value> {
    let mine = |n: u64| said(n, ME, &format!("2026-12-23T07:{n}:00.000+0000"));
    [first].into_iter().chain((10..40).map(mine)).collect()
}

#[tokio::test(start_paused = true)]
async fn a_long_thread_is_read_back_to_the_one_who_was_answered() {
    for (author, count) in [(LENA, 30), (ME, 0)] {
        let mut data = Data::scrum();
        data.comment(
            1,
            long_thread(said(1, author, "2026-12-01T07:00:00.000+0000")),
        );
        data.page = 10;

        let (reader, facts) = read(data).await;

        assert_eq!((answers(&facts).len(), facts.unread), (count, vec![]));
        assert_eq!(asked(&reader, &thread_path(1)), 4);
    }
}

#[tokio::test(start_paused = true)]
async fn a_long_thread_is_only_read_as_far_as_it_matters() {
    let mut data = Data::scrum();
    let old = (1..=60).map(|n| said(n, LENA, "2026-12-01T07:00:00.000+0000"));
    let mine = said(70, ME, "2026-12-23T07:00:00.000+0000");
    data.comment(1, old.chain([mine]).collect());
    data.page = 10;

    let (reader, facts) = read(data).await;

    assert_eq!(answers(&facts), ["70"]);
    assert_eq!(asked(&reader, &thread_path(1)), 1);
}

#[tokio::test(start_paused = true)]
async fn a_thread_that_breaks_off_is_named() {
    let mut data = Data::scrum();
    data.comment(
        1,
        long_thread(said(1, LENA, "2026-12-01T07:00:00.000+0000")),
    );
    let mine = said(39, ME, "2026-12-23T07:39:00.000+0000");
    let page = json!({"comments": [mine], "total": 31});
    data.once(&thread_path(1), Reply::json(200, &page));
    data.once(&thread_path(1), Reply::error(400, "Not now."));

    let (_reader, facts) = read(data).await;

    // Nobody knows whether it answers somebody.
    assert_eq!(facts.items, []);
    let unread = unread(Missing::Answers, Some("PAY-1"), "Not now.");
    assert_eq!(facts.unread, [unread]);
}

#[tokio::test(start_paused = true)]
async fn a_comment_without_a_time_is_named() {
    let mut data = Data::scrum();
    data.comment(1, vec![said(1, LENA, "once"), said(2, ME, "")]);

    let (_reader, facts) = read(data).await;

    let why = "A part of Jira's answer couldn't be read.";
    let unread = unread(Missing::Answers, Some("PAY-1"), why);
    assert_eq!((facts.items, facts.unread), (vec![], vec![unread]));
}

#[tokio::test(start_paused = true)]
async fn the_time_zone_of_the_account_loses_no_story() {
    let mut data = Data::scrum();
    data.activity.zone = TimeZone::fixed(offset(-12));
    data.i_write(1, "status", status("In Progress"));
    data.issue(1).history[0]["created"] = json!("2026-12-23T05:00:00Z");
    data.issue(1).updated = at("2026-12-23T05:00:00Z");
    let reader = Reader::new(data);

    let time = at("2026-12-23T02:58:00Z")..at("2026-12-24T03:02:00Z");
    let facts = reader.jira.activity(time).await.expect("facts");

    assert_eq!(moves(&facts), ["PAY-1 to In Progress"]);
}

#[tokio::test(start_paused = true)]
async fn only_projects_of_the_board_are_searched() {
    let mut data = Data::scrum();
    data.add_elsewhere(7, None);
    data.issue(2).key = "WEB-2".into();
    data.i_write(7, "status", status("In Progress"));
    data.i_write(2, "status", status("In Progress"));
    let (reader, _) = Reader::once(data).await;

    let facts = reader.jira.activity(day()).await.expect("facts");

    assert_eq!(moves(&facts), ["WEB-2 to In Progress"]);
    let query = "project in (\"PAY\", \"WEB\") AND updated >= \"2026-12-21\" \
                 ORDER BY updated DESC";
    assert_eq!(searches(&reader)[0]["jql"], query);
}

#[tokio::test(start_paused = true)]
async fn every_project_is_searched_while_the_board_is_unknown() {
    let mut data = Data::scrum();
    data.add_elsewhere(7, None);
    data.i_write(7, "status", status("In Progress"));

    let (_reader, facts) = read(data).await;

    assert_eq!(moves(&facts), ["OPS-7 to In Progress"]);
}

#[tokio::test(start_paused = true)]
async fn the_search_is_told_what_we_changed_a_moment_ago() {
    let (reader, _) = Reader::once(Data::scrum()).await;
    let id = crate::domain::IssueId("10003".into());
    reader.jira.estimate(&id, 3.0).await.expect("an estimate");

    reader.jira.activity(day()).await.expect("facts");

    let seen = reader.fake.seen().into_iter();
    let seen = seen.filter(|x| x.url.path() == SEARCH);
    let bodies = seen.map(|x| serde_json::from_slice::<Value>(&x.body).expect("JSON"));
    let named: Vec<_> = bodies.map(|body| body["reconcileIssues"].clone()).collect();
    assert_eq!(named, vec![json!([10_003]); 4]);
}

#[tokio::test(start_paused = true)]
async fn the_last_evening_is_searched_in_every_time_zone() {
    for hours in [0, 2, 9, 14] {
        let mut data = long_ago();
        data.activity.zone = TimeZone::fixed(offset(hours));
        data.i_write(1, "status", status("Done"));
        data.issue(1).history[0]["created"] = json!("2026-12-23T23:30:00Z");
        data.issue(1).updated = at("2026-12-23T23:30:00Z");
        // The other search that would find it.
        let refusal = Reply::error(400, "This function does not exist.");
        data.activity.for_mine = Some(("issuekey", refusal));
        let reader = Reader::new(data);

        let time = at("2026-12-22T23:50:00Z")..at("2026-12-23T23:54:00Z");
        let facts = reader.jira.activity(time).await.expect("facts");

        assert_eq!(moves(&facts), ["PAY-1 to Done"], "{hours}");
    }
}

#[tokio::test(start_paused = true)]
async fn more_stories_than_we_read_are_named() {
    for (count, is_named) in [(200, false), (201, true), (350, true)] {
        let mut data = Data::scrum();
        data.issues.clear();
        for number in 1..=count {
            data.add(number, None);
        }
        // The first one changed last.
        data.i_write(1, "status", status("In Progress"));

        let (reader, facts) = read(data).await;

        assert_eq!(searches(&reader).len(), 2);
        assert_eq!(moves(&facts), ["PAY-1 to In Progress"]);
        let why = "More than 200 stories changed since 2026-12-21. Only 200 of them were read, \
                   first those that you changed.";
        let named = unread(Missing::Stories, None, why);
        assert_eq!(facts.unread, Vec::from_iter(is_named.then_some(named)));
    }
}

#[tokio::test(start_paused = true)]
async fn a_second_page_of_stories_that_fails_is_named() {
    let mut data = Data::scrum();
    data.i_write(1, "status", status("In Progress"));
    let issue = json!({"id": "10001", "key": "PAY-1", "fields": {"summary": "Story 1"}});
    let page = json!({"issues": [issue], "nextPageToken": "1"});
    data.activity.once.push_back(Reply::json(200, &page));
    data.activity.once.push_back(Reply::error(400, "Not now."));

    let (_reader, facts) = read(data).await;

    assert_eq!(moves(&facts), ["PAY-1 to In Progress"]);
    assert_eq!(facts.unread, [unread(Missing::Stories, None, "Not now.")]);
}

#[tokio::test(start_paused = true)]
async fn a_story_without_a_key_is_named() {
    let mut data = Data::scrum();
    let page = json!({"issues": [{"id": "10001", "fields": {}}]});
    data.activity.once.push_back(Reply::json(200, &page));

    let (_reader, facts) = read(data).await;

    let why = "A part of Jira's answer couldn't be read.";
    assert_eq!(facts.unread, [unread(Missing::Stories, None, why)]);
}

#[tokio::test(start_paused = true)]
async fn without_any_story_it_is_an_error() {
    let mut data = Data::scrum();
    data.broken
        .insert(SEARCH.into(), Reply::error(400, "Not now."));
    let reader = Reader::new(data);

    let read = reader.jira.activity(day()).await;

    assert_eq!(read, Err(PortError::Refused("Not now.".into())));
    // Fewer fields would change nothing about a no.
    assert_eq!(searches(&reader).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn nothing_that_changed_is_no_error() {
    let mut data = Data::scrum();
    data.issues.clear();

    let (reader, facts) = read(data).await;

    assert_eq!(facts, Facts::default());
    // Jira refuses a question about no story.
    assert_eq!(asked(&reader, CHANGES), 0);
}

#[tokio::test(start_paused = true)]
async fn a_login_that_stops_working_is_an_error() {
    let refusal = || Reply::error(401, "Unauthorized");
    for path in [CHANGES, &work_path(1), &thread_path(2)] {
        let mut data = Data::scrum();
        data.posts.work.insert(10_001, many_logged(ME));
        data.comment(
            2,
            long_thread(said(1, LENA, "2026-12-01T07:00:00.000+0000")),
        );
        data.broken.insert(path.to_string(), refusal());
        let reader = Reader::new(data);

        let read = reader.jira.activity(day()).await;

        let is_login = matches!(
            read,
            Err(PortError::Login {
                problem: LoginProblem::Rejected,
                ..
            })
        );
        assert!(is_login, "{path}: {read:?}");
    }
}

/// Every story has too much logged time to come with it.
fn busy(count: u64) -> Data {
    let mut data = Data::scrum();
    data.issues.clear();
    for number in 1..=count {
        data.add(number, None);
        data.posts.work.insert(10_000 + number, many_logged(ME));
    }
    data
}

#[tokio::test(start_paused = true)]
async fn after_a_refused_login_no_other_story_is_asked() {
    let mut data = busy(30);
    for number in 1..=30 {
        let refusal = Reply::error(401, "Unauthorized");
        data.broken.insert(work_path(number), refusal);
    }
    let reader = Reader::new(data);

    let read = reader.jira.activity(day()).await;

    assert!(read.is_err());
    let asked = (1..=30).map(|number| asked(&reader, &work_path(number)));
    assert!(asked.sum::<usize>() <= 3);
}

#[tokio::test(start_paused = true)]
async fn the_board_keeps_a_place_in_the_line() {
    let mut data = busy(12);
    for number in 1..=12 {
        data.slow.insert(work_path(number), Duration::from_secs(1));
    }
    for path in [CHANGES, SEARCH, CONFIGURATION] {
        data.slow.insert(path.into(), Duration::from_millis(900));
    }

    let (reader, facts) = read(data).await;

    assert_eq!(facts.hours.len(), 12 * 25);
    assert_eq!(reader.fake.most_at_once(), 3);
}

#[tokio::test(start_paused = true)]
async fn stories_with_the_same_problem_share_a_line() {
    let mut data = busy(6);
    for number in 1..=5 {
        let reply = Reply::error(400, "Not now.");
        data.broken.insert(work_path(number), reply);
    }

    let (_reader, facts) = read(data).await;

    assert_eq!(facts.hours.len(), 25);
    let [line] = facts.unread.as_slice() else {
        panic!("one line: {:?}", facts.unread);
    };
    let place = "PAY-1, PAY-2, PAY-3 and 2 more";
    assert_eq!(*line, unread(Missing::Hours, Some(place), "Not now."));
}

#[tokio::test(start_paused = true)]
async fn a_slow_jira_gives_what_it_has() {
    let mut data = busy(3);
    data.i_write(1, "status", status("In Progress"));
    for number in [2, 3] {
        // The client itself waits for one answer no longer than 20 seconds.
        data.slow.insert(work_path(number), Duration::from_secs(19));
        data.slow
            .insert(thread_path(number), Duration::from_secs(19));
        data.comment(
            number,
            long_thread(said(1, LENA, "2026-12-01T07:00:00.000+0000")),
        );
    }
    data.slow.insert(CHANGES.into(), Duration::from_secs(10));
    let start = tokio::time::Instant::now();

    let (_reader, facts) = read(data).await;

    assert!(start.elapsed() < LOOK_LIMIT);
    assert_eq!(moves(&facts), ["PAY-1 to In Progress"]);
    assert_eq!(facts.hours.len(), 3 * 25);
    let why = "Jira didn't answer in time.";
    let missing = unread(Missing::Answers, Some("PAY-2, PAY-3"), why);
    assert_eq!(facts.unread, [missing]);
}

#[tokio::test(start_paused = true)]
async fn a_list_that_lacks_entries_is_not_taken_for_all() {
    let mut data = Data::scrum();
    let work = vec![logged(1, ME, "2026-12-23T08:00:00.000+0000", 600)];
    let list = json!({"worklogs": work.clone(), "total": 2});
    data.issue(1).fields["worklog"] = list;
    let late = logged(2, ME, "2026-12-23T08:30:00.000+0000", 1200);
    data.posts
        .work
        .insert(10_001, work.into_iter().chain([late]).collect());

    let (_reader, facts) = read(data).await;

    let all = [
        hours(1, "2026-12-23T08:00:00Z", 10),
        hours(1, "2026-12-23T08:30:00Z", 20),
    ];
    assert_eq!(facts.hours, all);
}

#[tokio::test(start_paused = true)]
async fn a_total_that_is_too_high_ends_with_an_empty_page() {
    let mut data = Data::scrum();
    data.posts.work.insert(10_001, many_logged(ME));
    let long = long_thread(said(1, LENA, "2026-12-23T07:00:00.000+0000"));
    data.comment(1, long);
    let entry = logged(1, ME, "2026-12-23T08:00:00.000+0000", 600);
    let comment = said(2, ME, "2026-12-23T07:39:00.000+0000");
    let work = json!({"worklogs": [entry], "total": 9});
    let thread = json!({"comments": [comment], "total": 99});
    data.once(&work_path(1), Reply::json(200, &work));
    data.once(
        &work_path(1),
        Reply::json(200, &json!({"worklogs": [], "total": 9})),
    );
    data.once(&thread_path(1), Reply::json(200, &thread));
    data.once(
        &thread_path(1),
        Reply::json(200, &json!({"comments": [], "total": 99})),
    );

    let (reader, facts) = read(data).await;

    assert_eq!((facts.hours.len(), facts.unread), (1, vec![]));
    assert_eq!(asked(&reader, &work_path(1)), 2);
    assert_eq!(asked(&reader, &thread_path(1)), 2);
}

#[tokio::test(start_paused = true)]
async fn a_comment_on_two_pages_counts_once() {
    let mut data = Data::scrum();
    data.comment(
        1,
        long_thread(said(1, LENA, "2026-12-01T07:00:00.000+0000")),
    );
    let mine = || said(39, ME, "2026-12-23T07:39:00.000+0000");
    let hers = said(1, LENA, "2026-12-01T07:00:00.000+0000");
    for comments in [vec![mine()], vec![mine(), hers]] {
        let page = json!({"comments": comments, "total": 3});
        data.once(&thread_path(1), Reply::json(200, &page));
    }

    let (_reader, facts) = read(data).await;

    assert_eq!(answers(&facts), ["39"]);
}

#[tokio::test(start_paused = true)]
async fn an_odd_id_of_a_comment_makes_no_address() {
    let mut data = Data::scrum();
    let mut mine = said(2, ME, "2026-12-23T07:00:00.000+0000");
    mine["id"] = json!("2&next=https://example.com");
    data.comment(1, vec![said(1, LENA, "2026-12-01T07:00:00.000+0000"), mine]);

    let (_reader, facts) = read(data).await;

    assert_eq!((facts.items.len(), &facts.items[0].link), (1, &None));
}

#[tokio::test(start_paused = true)]
async fn an_odd_key_adds_nothing_to_the_search() {
    let mut data = Data::scrum();
    data.projects.push("X\") OR (project = \"OPS");
    data.issue(2).key = "X\") OR (project = \"OPS-1".into();
    let (reader, _) = Reader::once(data).await;

    reader.jira.activity(day()).await.expect("facts");

    let query = searches(&reader)[0]["jql"].clone();
    let query = query.as_str().expect("a query");
    assert!(
        query.starts_with("project in (\"PAY\") AND updated"),
        "{query}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_login_that_stops_working_between_two_pages_is_an_error() {
    let mut data = Data::scrum();
    data.page = 1;
    let issue = json!({"id": "10001", "key": "PAY-1", "fields": {}});
    let page = json!({"issues": [issue], "nextPageToken": "1"});
    data.activity.once.push_back(Reply::json(200, &page));
    data.activity
        .once
        .push_back(Reply::error(401, "Unauthorized"));
    let reader = Reader::new(data);

    let read = reader.jira.activity(day()).await;

    assert!(matches!(read, Err(PortError::Login { .. })), "{read:?}");
}

#[tokio::test(start_paused = true)]
async fn once_the_time_is_over_nothing_else_is_asked() {
    let mut data = busy(9);
    for number in 1..=9 {
        // The first three take all the time there is, and so do the next three.
        data.slow.insert(work_path(number), Duration::from_secs(16));
    }

    let (reader, facts) = read(data).await;

    let asked = (1..=9).map(|number| asked(&reader, &work_path(number)));
    assert_eq!(asked.sum::<usize>(), 6);
    assert_eq!(facts.hours.len(), 3 * 25);
    let place = "PAY-4, PAY-5, PAY-6 and 3 more";
    let why = "Jira didn't answer in time.";
    assert_eq!(facts.unread, [unread(Missing::Hours, Some(place), why)]);
}

#[tokio::test(start_paused = true)]
async fn what_is_too_late_does_not_even_start() {
    let mut has_started = false;
    let asked = async {
        has_started = true;
        Ok::<_, PortError>(())
    };

    let answer = before(tokio::time::Instant::now(), asked).await;

    let why = "Jira didn't answer in time.";
    assert_eq!(answer, Err(PortError::NoAnswer(why.into())));
    assert!(!has_started);
}

#[tokio::test(start_paused = true)]
async fn each_problem_has_its_own_line() {
    let mut data = busy(2);
    for (number, why) in [(1, "Not now."), (2, "Not for you.")] {
        data.broken
            .insert(work_path(number), Reply::error(400, why));
    }

    let (_reader, facts) = read(data).await;

    let lines = [
        unread(Missing::Hours, Some("PAY-1"), "Not now."),
        unread(Missing::Hours, Some("PAY-2"), "Not for you."),
    ];
    assert_eq!(facts.unread, lines);
}

#[tokio::test(start_paused = true)]
async fn a_story_on_two_pages_counts_once() {
    let mut data = Data::scrum();
    let work = logged(1, ME, "2026-12-23T08:00:00.000+0000", 3600);
    let work = json!({"worklogs": [work], "total": 1});
    let issue = json!({"id": "10001", "key": "PAY-1", "fields": {"worklog": work}});
    for next in [json!("1"), Value::Null] {
        let page = json!({"issues": [issue], "nextPageToken": next});
        data.activity.once.push_back(Reply::json(200, &page));
    }

    let (_reader, facts) = read(data).await;

    assert_eq!(facts.hours, [hours(1, "2026-12-23T08:00:00Z", 60)]);
    assert_eq!(facts.stories.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn what_else_changed_with_the_status_is_no_move() {
    let mut data = Data::scrum();
    data.i_write(1, "status", status("Done"));
    let mut entry = data.issue(1).history[0].clone();
    let other = json!({"field": "resolution", "fieldId": "resolution", "toString": "Fixed"});
    entry["items"].as_array_mut().expect("items").push(other);
    let page = json!({"issueChangeLogs": [{"issueId": "10001", "changeHistories": [entry]}]});
    data.once(CHANGES, Reply::json(200, &page));

    let (_reader, facts) = read(data).await;

    assert_eq!(moves(&facts), ["PAY-1 to Done"]);
}

#[tokio::test(start_paused = true)]
async fn all_answers_of_the_day_are_read() {
    let mut data = Data::scrum();
    let turn = |n: u64| {
        let author = if n.is_multiple_of(2) { LENA } else { ME };
        said(n, author, &format!("2026-12-23T07:{n}:00.000+0000"))
    };
    data.comment(1, (10..40).map(turn).collect());
    data.page = 10;

    let (_reader, facts) = read(data).await;

    assert_eq!(answers(&facts).len(), 15);
}

#[tokio::test(start_paused = true)]
async fn somebody_who_was_answered_long_ago_is_looked_for() {
    let mut data = Data::scrum();
    let hers = said(1, LENA, "2026-12-01T07:00:00.000+0000");
    let old = (10..35).map(|n| said(n, ME, &format!("2026-12-10T07:{n}:00.000+0000")));
    let mine = said(70, ME, "2026-12-23T07:00:00.000+0000");
    data.comment(1, [hers].into_iter().chain(old).chain([mine]).collect());
    data.page = 10;

    let (_reader, facts) = read(data).await;

    assert_eq!(answers(&facts), ["70"]);
}

/// PAY-1 changed on 23 December, and many others since then.
fn long_ago() -> Data {
    let mut data = Data::scrum();
    data.issues.clear();
    for number in 1..=251 {
        data.add(number, None);
        data.issue(number).updated = at("2026-12-24T12:00:00Z");
    }
    data.issue(1).updated = at("2026-12-23T12:00:00Z");
    data
}

#[tokio::test(start_paused = true)]
async fn a_report_about_an_older_time_has_what_i_did_then() {
    let mut moved = long_ago();
    moved.i_write(1, "status", status("Done"));
    moved.issue(1).updated = at("2026-12-23T12:00:00Z");
    let mut worked = long_ago();
    let entry = logged(1, ME, "2026-12-23T08:00:00.000+0000", 3600);
    worked.posts.work.insert(10_001, vec![entry]);
    let mut answered = long_ago();
    answered.comment(
        1,
        vec![
            said(1, LENA, "2026-12-01T07:00:00.000+0000"),
            said(2, ME, "2026-12-23T07:00:00.000+0000"),
        ],
    );
    for data in [moved, worked, answered] {
        let (_reader, facts) = read(data).await;

        assert_eq!(facts.items.len() + facts.hours.len(), 1, "{facts:?}");
        // The others are still cut off.
        assert_eq!(facts.unread.len(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn time_that_was_logged_ahead_is_found() {
    let mut data = Data::scrum();
    data.issue(1).updated = at("2026-12-10T12:00:00Z");
    let entry = logged(1, ME, "2026-12-23T08:00:00.000+0000", 3600);
    data.posts.work.insert(10_001, vec![entry]);

    let (_reader, facts) = read(data).await;

    assert_eq!(facts.hours, [hours(1, "2026-12-23T08:00:00Z", 60)]);
}

#[tokio::test(start_paused = true)]
async fn a_jira_that_cannot_search_for_a_person_is_still_read() {
    let mut data = Data::scrum();
    data.i_write(1, "status", status("In Progress"));
    data.issue(2).updated = at("2026-12-10T12:00:00Z");
    let entry = logged(1, ME, "2026-12-23T08:00:00.000+0000", 3600);
    data.posts.work.insert(10_002, vec![entry]);
    for (start, minutes) in [("worklogAuthor", 0), ("status", 60), ("issuekey", 60)] {
        let mut data = data.clone();
        let refusal = Reply::error(400, "This field does not exist.");
        data.activity.for_mine = Some((start, refusal));

        let (_reader, facts) = read(data).await;

        assert_eq!(moves(&facts), ["PAY-1 to In Progress"]);
        // A refused search takes none of the others with it.
        let found = facts.hours.iter().map(|x| x.minutes).sum::<u32>();
        assert_eq!((found, facts.unread), (minutes, vec![]), "{start}");
    }
}

/// What Jira answers to a search that fails, and what the report says about that.
fn failures() -> [(Reply, &'static str); 3] {
    [
        (Reply::error(400, "No."), "No."),
        (
            Reply::text(500, "").after(Duration::from_secs(19)),
            "Jira didn't answer in time.",
        ),
        (Reply::text(500, ""), ""),
    ]
}

#[tokio::test(start_paused = true)]
async fn a_cut_list_does_not_promise_what_a_failed_search_has_lost() {
    for start in ["worklogAuthor", "status", "issuekey"] {
        for (reply, why) in failures() {
            let mut data = long_ago();
            data.activity.for_mine = Some((start, reply));

            let (_reader, facts) = read(data).await;

            let mut unread = facts.unread.iter();
            let unread = unread.find(|unread| unread.what == Missing::Stories);
            let unread = unread.expect(start);
            let text = "More than 200 stories changed since 2026-12-21. Only 200 of them were \
                        read. Some that you changed may be missing, because the search for them \
                        failed: ";
            let told = unread.why.strip_prefix(text).expect(&unread.why);
            assert!(told.contains(why) && !told.is_empty(), "{told}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn answers_on_more_stories_than_we_take_are_not_promised() {
    let why = "More than 200 stories changed since 2026-12-21. Only 200 of them were read. Some \
               that you commented on may be missing, because there are too many of them.";
    let promise = "More than 200 stories changed since 2026-12-21. Only 200 of them were read, \
                   first those that you changed.";
    // How many of them the last search finds, too.
    for (count, found_twice, others, expected) in [
        (50, 0, 250, Some(promise)),
        (60, 0, 250, Some(why)),
        (60, 60, 250, Some(promise)),
        (60, 0, 20, None),
        (300, 0, 250, Some(why)),
        (300, 200, 250, Some(why)),
    ] {
        let mut data = Data::scrum();
        data.issues.clear();
        for number in 1..=count + others {
            data.add(number, None);
            let is_late = number > count || number <= found_twice;
            let day = if is_late { 24 } else { 10 };
            data.issue(number).updated = at(&format!("2026-12-{day}T12:00:00Z"));
            if number <= found_twice {
                data.issue(number).updated = at("2026-12-24T13:00:00Z");
            }
        }
        for number in 1..=count {
            let thread = vec![
                said(1, LENA, "2026-12-01T07:00:00.000+0000"),
                said(2, ME, "2026-12-23T07:00:00.000+0000"),
            ];
            data.comment(number, thread);
        }

        let (_reader, facts) = read(data).await;

        let told: Vec<_> = facts.unread.iter().map(|x| x.why.as_str()).collect();
        assert_eq!(
            told,
            Vec::from_iter(expected),
            "{count} {found_twice} {others}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_search_for_logged_time_is_named() {
    let [_, slow, broken] = failures();
    for (start, reply, is_named) in [
        ("worklogAuthor", slow.0.clone(), true),
        ("worklogAuthor", broken.0, true),
        // The last search finds the same stories.
        ("status", slow.0.clone(), false),
        ("issuekey", slow.0, false),
    ] {
        let mut data = Data::scrum();
        data.activity.for_mine = Some((start, reply));

        let (_reader, facts) = read(data.clone()).await;

        let kinds: Vec<_> = facts.unread.iter().map(|unread| unread.what).collect();
        assert_eq!(kinds, Vec::from_iter(is_named.then_some(Missing::Hours)));
        let why = facts.unread.iter().all(|unread| {
            let start = "Some of it may be missing, because a search for it failed: ";
            unread.why.starts_with(start) && unread.place.is_none()
        });
        assert!(why, "{:?}", facts.unread);

        // Without time tracking there is nothing to miss.
        data.posts.configuration = json!({"timeTrackingEnabled": false});
        let (_reader, facts) = read(data).await;
        let hours = facts.unread.iter().filter(|x| x.what == Missing::Hours);
        assert_eq!(hours.count(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn a_slow_search_for_a_person_leaves_time_for_the_stories() {
    for start in ["worklogAuthor", "status", "issuekey"] {
        let mut data = busy(6);
        for number in 1..=6 {
            data.slow.insert(work_path(number), Duration::from_secs(5));
        }
        let slow = Reply::text(500, "").after(Duration::from_secs(19));
        data.activity.for_mine = Some((start, slow));

        let (_reader, facts) = read(data).await;

        assert_eq!(facts.hours.len(), 6 * 25, "{start}");
        let lacks_stories = facts.unread.iter().any(|x| x.what == Missing::Stories);
        assert!(!lacks_stories, "{start}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_search_that_ignores_the_days_pushes_out_no_other_story() {
    let mut data = Data::scrum();
    let issue = |n: u64| json!({"id": (20_000 + n).to_string(), "key": format!("PAY-{n}")});
    let issues: Vec<_> = (900..1100).map(issue).collect();
    let page = Reply::json(200, &json!({ "issues": issues }));
    data.activity.for_mine = Some(("issuekey", page));
    // Only the usual search finds this one.
    let entry = logged(1, ME, "2026-12-23T08:00:00.000+0000", 3600);
    data.issue(4).fields["worklog"] = json!({"worklogs": [entry], "total": 1});

    let (_reader, facts) = read(data).await;

    assert_eq!(facts.hours, [hours(4, "2026-12-23T08:00:00Z", 60)]);
}

#[tokio::test(start_paused = true)]
async fn a_refused_login_in_a_search_for_a_person_is_an_error() {
    for start in ["worklogAuthor", "status", "issuekey"] {
        let mut data = Data::scrum();
        data.activity.for_mine = Some((start, Reply::error(401, "Unauthorized")));
        let reader = Reader::new(data);

        let read = reader.jira.activity(day()).await;

        assert!(matches!(read, Err(PortError::Login { .. })), "{read:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn hours_that_are_here_already_stay_when_jira_gets_busy() {
    for path in [work_path(2), CHANGES.to_string()] {
        let mut data = busy(3);
        // All of them are still waiting when the first one hears it.
        for slow in [work_path(1), work_path(2), CHANGES.to_string()] {
            data.slow.insert(slow, Duration::from_secs(1));
        }
        for number in 4..=10 {
            data.add(number, None);
            let entry = logged(number, ME, "2026-12-23T08:00:00.000+0000", 3600);
            data.posts.work.insert(10_000 + number, vec![entry]);
        }
        let busy = Reply::error(429, "Slow down.").header("Retry-After", "600");
        data.broken.insert(path.clone(), busy);

        let (reader, facts) = read(data).await;

        let whole = facts.hours.iter().filter(|x| x.minutes == 60);
        assert_eq!(whole.count(), 7, "{path}");
        let missing = facts.unread.iter().filter(|x| x.what == Missing::Hours);
        assert!(missing.count() <= 1, "{:?}", facts.unread);
        let asked = (1..=3).map(|number| asked(&reader, &work_path(number)));
        assert!(asked.sum::<usize>() <= 3);
    }
}

#[tokio::test(start_paused = true)]
async fn after_a_refused_login_for_changes_no_other_story_is_asked() {
    let mut data = busy(30);
    for number in 1..=30 {
        data.slow.insert(work_path(number), Duration::from_secs(1));
    }
    let refusal = Reply::error(401, "Unauthorized");
    data.broken.insert(CHANGES.into(), refusal);
    let reader = Reader::new(data);

    let read = reader.jira.activity(day()).await;

    assert!(matches!(read, Err(PortError::Login { .. })), "{read:?}");
    let asked = (1..=30).map(|number| asked(&reader, &work_path(number)));
    assert!(asked.sum::<usize>() <= 2);
}

#[tokio::test(start_paused = true)]
async fn a_slow_question_takes_no_time_from_the_others() {
    for path in [CONFIGURATION, CHANGES] {
        let mut data = busy(6);
        for number in 1..=6 {
            data.slow.insert(work_path(number), Duration::from_secs(5));
        }
        data.slow.insert(path.into(), Duration::from_secs(19));

        let (_reader, facts) = read(data).await;

        assert_eq!(facts.hours.len(), 6 * 25, "{path}");
        assert_eq!(facts.unread, [], "{path}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_search_that_is_too_much_is_made_smaller() {
    let trouble = || Reply::text(500, "");
    let slow = trouble().after(Duration::from_secs(19));
    // Jira itself would send more than 32 MB here.
    let large = Reply::text(200, vec![b' '; 32 * 1024 * 1024 + 1]);
    for reply in [trouble(), slow, large] {
        let mut data = Data::scrum();
        data.i_write(1, "status", status("In Progress"));
        let entry = logged(1, ME, "2026-12-23T08:00:00.000+0000", 3600);
        data.posts.work.insert(10_001, vec![entry]);
        data.activity.for_entries = Some(reply);
        data.slow.insert(work_path(1), Duration::from_secs(10));

        let (_reader, facts) = read(data).await;

        assert_eq!(moves(&facts), ["PAY-1 to In Progress"]);
        assert_eq!(facts.hours, [hours(1, "2026-12-23T08:00:00Z", 60)]);
        assert_eq!(facts.unread, []);
    }
}

#[tokio::test(start_paused = true)]
async fn what_came_before_a_search_got_too_much_is_not_asked_again() {
    let mut data = Data::scrum();
    let work = logged(1, ME, "2026-12-23T08:00:00.000+0000", 3600);
    let work = json!({"worklogs": [work], "total": 1});
    let issue = json!({"id": "10001", "key": "PAY-1", "fields": {"worklog": work}});
    let page = json!({"issues": [issue], "nextPageToken": "1"});
    let once = [Reply::json(200, &page), Reply::text(500, "")];
    data.activity.once.extend(once);

    let (reader, facts) = read(data).await;

    assert_eq!(facts.hours, [hours(1, "2026-12-23T08:00:00Z", 60)]);
    let asked = [1, 2].map(|number| asked(&reader, &work_path(number)));
    assert_eq!((asked, facts.unread), ([0, 1], vec![]));
}

#[tokio::test(start_paused = true)]
async fn a_board_that_takes_too_long_is_an_error_in_time() {
    let mut data = Data::scrum();
    for part in ["configuration", "sprint"] {
        let path = format!("{BOARD}/{part}");
        data.slow.insert(path, Duration::from_secs(19));
    }
    let reader = Reader::new(data);
    let start = tokio::time::Instant::now();

    let read = reader.jira.activity(day()).await;

    let why = "Jira didn't answer in time.";
    assert_eq!(read, Err(PortError::NoAnswer(why.into())));
    assert!(start.elapsed() < LOOK_LIMIT);
}

#[tokio::test(start_paused = true)]
async fn logged_time_is_asked_for_with_both_ends() {
    let (reader, _) = read(busy(1)).await;

    let seen = reader.fake.seen();
    let request = seen.iter().find(|x| x.url.path() == work_path(1));
    let query: Vec<_> = request.expect("a request").url.query_pairs().collect();
    let value = |name: &str| {
        let pair = query.iter().find(|(other, _)| other == name);
        pair.expect("a value").1.parse::<i64>().expect("a number")
    };
    // Nobody says whether Jira counts the ends themselves.
    assert!(value("startedAfter") < day().start.as_millisecond());
    assert!(value("startedBefore") > day().end.as_millisecond());
}

#[tokio::test(start_paused = true)]
async fn many_changes_of_our_own_do_not_stop_the_search() {
    let reader = Reader::new(Data::scrum());
    let writer = reader.jira.writer(crate::jira::Limit::start());
    let ids = (1..=60).map(|number| crate::domain::IssueId((10_000 + number).to_string()));
    writer.own.note(&ids.collect::<Vec<_>>(), writer.now());

    let facts = reader.jira.activity(day()).await.expect("facts");

    assert_eq!(facts.unread, []);
}

#[tokio::test(start_paused = true)]
async fn the_order_does_not_depend_on_who_answers_first() {
    let mut data = busy(3);
    for (number, seconds) in [(1, 3), (2, 2), (3, 1)] {
        data.slow
            .insert(work_path(number), Duration::from_secs(seconds));
        let hour = 9 - number;
        data.comment(
            number,
            vec![
                said(1, LENA, "2026-12-01T07:00:00.000+0000"),
                said(
                    10 + number,
                    ME,
                    &format!("2026-12-23T0{hour}:00:00.000+0000"),
                ),
            ],
        );
    }

    let (_reader, facts) = read(data).await;

    let mut stories: Vec<_> = facts.hours.iter().map(|x| x.story.clone()).collect();
    stories.dedup();
    assert_eq!(stories, [key(1), key(2), key(3)]);
    let times: Vec<_> = facts.items.iter().map(|item| item.at).collect();
    assert_eq!(times.len(), 3);
    assert!(times.is_sorted(), "{times:?}");
}

#[tokio::test(start_paused = true)]
async fn an_odd_id_of_the_account_adds_nothing_to_the_search() {
    let reader = Reader::new(Data::scrum());
    let writer = reader.jira.writer(crate::jira::Limit::start());
    let writer = crate::jira::Writer {
        me: "712020:a-1\") OR project = (\"OPS",
        ..writer
    };

    writer.activity(SITE, &day()).await.expect("facts");

    let seen = reader.fake.seen();
    let bodies = seen
        .iter()
        .map(|x| String::from_utf8_lossy(&x.body).into_owned());
    let query = bodies.into_iter().find(|body| body.contains("updatedBy"));
    let query = query.expect("a search");
    assert!(
        query.contains("updatedBy(\\\"712020:a-1ORprojectOPS\\\", "),
        "{query}"
    );
}

#[tokio::test(start_paused = true)]
async fn stories_of_mine_count_among_the_ones_we_read() {
    let mut data = Data::scrum();
    data.issues.clear();
    for number in 1..=201 {
        data.add(number, None);
    }
    data.issue(201).updated = at("2026-12-10T12:00:00Z");
    let entry = logged(1, ME, "2026-12-23T08:00:00.000+0000", 3600);
    data.posts.work.insert(10_201, vec![entry]);

    let (reader, facts) = read(data).await;

    assert_eq!(facts.hours, [hours(201, "2026-12-23T08:00:00Z", 60)]);
    assert_eq!(facts.unread.len(), 1);
    let seen = reader.fake.seen();
    let changes = seen.iter().find(|x| x.url.path() == CHANGES);
    let changes = &changes.expect("a request").body;
    let changes: Value = serde_json::from_slice(changes).expect("JSON");
    assert_eq!(
        changes["issueIdsOrKeys"].as_array().map(Vec::len),
        Some(200)
    );
}
