//! What came out of a sprint, for a demo of it.

use super::sprint_ends::mixed;
use super::*;
use crate::domain::{SprintFinish, SprintStory};

const CLOSED: &str = "2026-12-20T10:00:00Z";
const BEFORE: &str = "2026-12-20T09:59:59Z";
const AFTER: &str = "2026-12-20T10:00:01Z";
const LATER: &str = "2026-12-22T10:00:00Z";

fn status(id: &str, category: &str) -> Value {
    let name = format!("Status {id}");
    json!({"id": id, "name": name, "statusCategory": {"key": category}})
}

/// The story is moved from one status to the next at these times.
fn moved(data: &mut Data, number: u64, first: &str, moves: &[(&str, &str)]) {
    let category = |id: &str| if id == "4" { "done" } else { "indeterminate" };
    data.set(number, "status", status(first, category(first)));
    for (to, at) in moves {
        data.lena_writes(number, "status", status(to, category(to)));
        let mut entries = data.issue(number).history.iter_mut();
        let is_new =
            |entry: &&mut Value| entry["items"][0]["to"] == *to && entry["dated"].is_null();
        let entry = entries.find(is_new).expect("the entry");
        entry["created"] = json!(at);
        entry["dated"] = json!(true);
    }
}

async fn stories(reader: &Reader, closed: Option<&str>) -> Vec<SprintStory> {
    let closed = closed.map(|at| at.parse().expect("a time"));
    let stories = reader.jira.sprint_stories(1, closed).await;
    stories.expect("the stories")
}

async fn finishes(data: Data, closed: Option<&str>) -> Vec<(String, SprintFinish)> {
    let stories = stories(&Reader::new(data), closed).await.into_iter();
    stories.map(|story| (story.key.0, story.finish)).collect()
}

fn known(all: &[(&str, SprintFinish)]) -> Vec<(String, SprintFinish)> {
    let all = all.iter();
    all.map(|(key, finish)| ((*key).into(), *finish)).collect()
}

fn criteria(promise: &str) -> Value {
    let text = |text: &str| json!([{"type": "text", "text": text}]);
    json!({"type": "doc", "content": [
        {"type": "heading", "attrs": {"level": 2}, "content": text("Acceptance criteria")},
        {"type": "paragraph", "content": text(promise)},
    ]})
}

#[tokio::test(start_paused = true)]
async fn a_sprint_tells_what_its_stories_are_and_promise() {
    let mut data = mixed();
    data.set(1, "customfield_10016", json!(2.5));
    data.set(1, "issuetype", json!({"name": "Bug", "hierarchyLevel": 0}));
    data.set(1, "description", criteria("Visa works"));
    let epic = |summary: Value| {
        let kind = json!({"name": "Epic", "hierarchyLevel": 1});
        json!({"key": "PAY-90", "fields": {"summary": summary, "issuetype": kind}})
    };
    data.set(1, "parent", epic(json!("Refunds")));
    data.set(8, "parent", epic(Value::Null));

    let found = stories(&Reader::new(data), None).await;

    let first = SprintStory {
        key: key(1),
        title: "Story 1".into(),
        kind: "Bug".into(),
        points: Some(2.5),
        epic: Some("Refunds".into()),
        criteria: vec!["Visa works".into()],
        finish: SprintFinish::Done,
    };
    assert_eq!(found[0], first);
    let rest = found[1..].iter();
    let rest: Vec<_> = rest
        .map(|story| {
            (
                &*story.key.0,
                story.finish,
                story.points,
                story.epic.clone(),
            )
        })
        .collect();
    // Without the sub-task. The last one is only on another board.
    let expected = [
        ("PAY-2", SprintFinish::Open, None, None),
        ("OPS-7", SprintFinish::Open, None, None),
        ("OPS-8", SprintFinish::Done, None, None),
    ];
    assert_eq!(rest, expected);
}

/// Such as "Released", which many boards leave out. "Won't do" is of the same category.
#[tokio::test(start_paused = true)]
async fn a_status_without_a_column_is_neither_done_nor_open() {
    let mut data = Data::scrum();
    data.set(1, "status", status("88", "done"));
    data.set(2, "status", status("89", "indeterminate"));

    let known = known(&[
        ("PAY-1", SprintFinish::NoColumn),
        ("PAY-2", SprintFinish::Open),
    ]);
    assert_eq!(finishes(data, None).await, known);
}

/// The next sprint has the same story, and finished it.
#[tokio::test(start_paused = true)]
async fn a_closed_sprint_has_only_what_was_finished_by_its_end() {
    let mut data = Data::scrum();
    for number in 5..9 {
        data.add(number, Some(1));
    }
    moved(&mut data, 1, "1", &[("4", BEFORE)]);
    moved(&mut data, 2, "1", &[("2", BEFORE), ("4", AFTER)]);
    // It was finished by then, and once more after that.
    moved(
        &mut data,
        5,
        "1",
        &[("4", BEFORE), ("2", AFTER), ("4", LATER)],
    );
    moved(&mut data, 6, "2", &[("3", AFTER), ("4", LATER)]);
    moved(&mut data, 7, "1", &[("4", CLOSED)]);
    // Nothing tells when, so it was always there.
    moved(&mut data, 8, "4", &[]);
    let known = known(&[
        ("PAY-1", SprintFinish::Done),
        ("PAY-2", SprintFinish::Later),
        ("PAY-5", SprintFinish::Done),
        ("PAY-6", SprintFinish::Later),
        ("PAY-7", SprintFinish::Done),
        ("PAY-8", SprintFinish::Done),
    ]);

    // However many pages the changes have.
    for page in [100, 1] {
        let data = Data {
            page,
            ..data.clone()
        };
        assert_eq!(finishes(data, Some(CLOSED)).await, known);
    }
}

/// Jira doesn't promise an order.
#[tokio::test(start_paused = true)]
async fn the_first_change_after_the_end_counts_wherever_it_is_in_the_answer() {
    let reader = Reader::new(Data::scrum());
    reader.fake.edit(|data| data.finish(1));
    let entry = |at: &str, from: &str| {
        let item = json!({"fieldId": "status", "from": from, "to": "4"});
        json!({"created": at, "items": [item]})
    };
    let entries = [entry(LATER, "2"), entry(AFTER, "4"), entry(BEFORE, "1")];
    let log = json!({"issueId": "10001", "changeHistories": entries});
    let page = Reply::json(200, &json!({"issueChangeLogs": [log]}));
    let changes = "/rest/api/3/changelog/bulkfetch";
    reader.fake.edit(|data| data.once(changes, page));

    let stories = stories(&reader, Some(CLOSED)).await;

    assert_eq!(stories[0].finish, SprintFinish::Done);
}

/// Many teams release after the sprint, and their boards have no column for that.
#[tokio::test(start_paused = true)]
async fn what_was_released_after_the_end_was_finished_in_the_sprint() {
    let mut data = Data::scrum();
    data.add(5, Some(1));
    data.add(6, Some(1));
    moved(&mut data, 1, "1", &[("4", BEFORE), ("88", LATER)]);
    moved(
        &mut data,
        2,
        "1",
        &[("2", BEFORE), ("4", AFTER), ("88", LATER)],
    );
    moved(&mut data, 5, "1", &[("88", BEFORE)]);
    moved(&mut data, 6, "1", &[("88", BEFORE), ("89", LATER)]);
    for (number, released) in [(1, "88"), (2, "88"), (5, "88"), (6, "89")] {
        data.set(number, "status", status(released, "done"));
    }

    let known = known(&[
        ("PAY-1", SprintFinish::Done),
        ("PAY-2", SprintFinish::Later),
        ("PAY-5", SprintFinish::NoColumn),
        ("PAY-6", SprintFinish::NoColumn),
    ]);
    assert_eq!(finishes(data, Some(CLOSED)).await, known);
}

#[tokio::test(start_paused = true)]
async fn a_status_of_then_without_a_column_leaves_it_open_whether_it_was_finished() {
    let mut data = Data::scrum();
    moved(&mut data, 1, "88", &[("4", AFTER)]);

    let finishes = finishes(data, Some(CLOSED)).await;

    assert_eq!(finishes[0], ("PAY-1".into(), SprintFinish::Unclear));
}

/// This board doesn't know the columns of another one, only Jira's own idea of done.
#[tokio::test(start_paused = true)]
async fn a_story_of_another_board_was_finished_when_jira_says_so() {
    let mut data = Data::scrum();
    for (number, since) in [(5, Some(CLOSED)), (6, Some(AFTER)), (7, None)] {
        data.add_elsewhere(number, Some(1));
        data.set(number, "status", status("77", "done"));
        data.set(number, "statuscategorychangedate", json!(since));
    }

    let finishes = finishes(data, Some(CLOSED)).await;

    let known = known(&[
        ("OPS-5", SprintFinish::Done),
        ("OPS-6", SprintFinish::Later),
        ("OPS-7", SprintFinish::Unclear),
    ]);
    assert_eq!(finishes[2..], known);
}

#[tokio::test(start_paused = true)]
async fn changes_that_cant_be_read_are_an_error() {
    const CHANGES: &str = "/rest/api/3/changelog/bulkfetch";
    let entry = |entry: Value| json!({"issueId": "10001", "changeHistories": [entry]});
    let item = json!([{"fieldId": "status", "to": "4"}]);
    let odd = [
        json!({"changeHistories": []}),
        json!({"issueId": "10001"}),
        entry(json!({"created": "yesterday", "items": item})),
        entry(json!({"created": AFTER})),
        entry(json!({"created": AFTER, "items": item})),
    ];
    for log in odd {
        let reader = Reader::new(mixed());
        let page = Reply::json(200, &json!({"issueChangeLogs": [log]}));
        reader.fake.edit(|data| data.once(CHANGES, page));

        let read = reader.jira.sprint_stories(1, CLOSED.parse().ok()).await;

        assert!(matches!(read, Err(PortError::Other(_))), "{log} {read:?}");
    }

    let mut data = mixed();
    data.activity.is_endless = true;
    let read = Reader::new(data);
    let read = read.jira.sprint_stories(1, CLOSED.parse().ok()).await;
    assert!(matches!(read, Err(PortError::Other(_))), "{read:?}");
}

/// Otherwise nobody would miss it on the slides.
#[tokio::test(start_paused = true)]
async fn a_story_that_cant_be_read_is_an_error_for_a_demo_too() {
    let reader = Reader::new(mixed());
    let gone = json!({"issues": [], "issueErrors": [{"id": "10002"}]});
    let stories = "/rest/api/3/issue/bulkfetch";
    reader
        .fake
        .edit(|data| data.once(stories, Reply::json(200, &gone)));

    let error = reader.jira.sprint_stories(1, None).await;

    assert!(matches!(error, Err(PortError::NotYet(_))), "{error:?}");
}

/// Each question counts for the limit of the whole team.
#[tokio::test(start_paused = true)]
async fn many_stories_cost_no_more_questions_than_a_few() {
    let asked = async |more: u64, closed: Option<&str>| {
        let mut data = mixed();
        for number in 10..10 + more {
            data.add(number, Some(1));
            data.finish(number);
        }
        let reader = Reader::new(data);
        stories(&reader, closed).await;
        let seen = reader.fake.seen().into_iter();
        let seen = seen.map(|seen| seen.url.path().to_string());
        seen.collect::<Vec<String>>()
    };

    let few = asked(0, None).await;
    let many = asked(80, None).await;

    assert_eq!(few, many);
    let count = |all: &[String], part: &str| all.iter().filter(|x| x.contains(part)).count();
    assert_eq!(count(&few, "bulkfetch"), 1, "{few:?}");
    // What is in the sprint. Nobody looks for its sub-tasks.
    assert_eq!(count(&few, "/search/jql"), 1, "{few:?}");
    // The engine knows the sprint already.
    assert_eq!(count(&few, "/rest/agile/1.0/sprint/"), 0, "{few:?}");

    let closed = asked(80, Some(CLOSED)).await;
    assert_eq!(closed.len(), many.len() + 1);
    assert_eq!(count(&closed, "changelog"), 1);
}

#[tokio::test(start_paused = true)]
async fn the_criteria_of_many_stories_come_together() {
    let mut data = Data::scrum();
    data.set(1, "description", criteria("Visa works"));
    for number in 10..130 {
        data.add(number, Some(1));
        data.set(number, "description", criteria(&format!("Number {number}")));
    }
    let reader = Reader::new(data);
    let mut keys: Vec<StoryKey> = (10..130).map(key).collect();
    // One without a text, and one that is gone.
    keys.extend([key(2), key(500)]);

    let found = reader.jira.criteria(&keys).await.expect("criteria");

    assert_eq!(found.len(), 121);
    assert_eq!(found[&key(129)], ["Number 129"]);
    assert_eq!(found[&key(2)], [""; 0]);
    assert_eq!(reader.fake.seen().len(), 2);
}
