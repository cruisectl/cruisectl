//! What a report about the demo shows.

use std::collections::HashSet;

use jiff::ToSpan;
use jiff::tz::TimeZone;
use uuid::Uuid;

use super::*;
use crate::domain::report::{Done, Facts, Item, Period};
use crate::ports::{GitHubActivity, NewPost, WorkEntry};

fn since(hours: i64) -> std::ops::Range<Timestamp> {
    now() - hours.hours()..now() + 1.hour()
}

async fn in_jira(ports: &Ports, hours: i64) -> Facts {
    ports.jira.activity(since(hours)).await.expect("facts")
}

async fn on_github(ports: &Ports, hours: i64) -> GitHubActivity {
    ports.github.activity(since(hours)).await.expect("facts")
}

#[tokio::test]
async fn only_the_wanted_time_is_told() {
    let ports = ports(now());
    let few = in_jira(&ports, 3).await;
    let all = in_jira(&ports, 240).await;
    assert!(!few.items.is_empty() && !few.hours.is_empty());
    assert!(few.items.len() < all.items.len() && few.hours.len() < all.hours.len());

    let few = on_github(&ports, 3).await.facts;
    let all = on_github(&ports, 240).await.facts;
    assert!(!few.items.is_empty() && !few.agent_time.is_empty());
    assert!(few.items.len() < all.items.len() && few.agent_time.len() < all.agent_time.len());
    assert!(
        few.items
            .iter()
            .all(|item| since(3).contains(&item.at.expect("a time")))
    );
}

#[tokio::test]
async fn what_was_done_fits_the_board() {
    let ports = ports(now());
    let board = snapshot(&ports).await;
    let jira = in_jira(&ports, 240).await;
    let of = |name: &StoryKey| board.stories.iter().find(|story| story.key == *name);
    // The last move of a story leads to where it is now.
    for item in &jira.items {
        let key = item.story.as_ref().expect("a story");
        let story = of(key).unwrap_or_else(|| panic!("no {key}"));
        let moves = jira.items.iter().filter(|x| x.story == item.story);
        let moves = moves.filter(|x| matches!(x.done, Done::Moved(_)));
        let last: Option<&Item> = moves.max_by_key(|x| x.at);
        if let Some(Done::Moved(to)) = last.map(|item| &item.done) {
            let now = crate::domain::report::To::Status(story.status.name.clone());
            assert_eq!(*to, now, "{key}");
        }
    }

    let github = on_github(&ports, 240).await;
    let known: HashSet<_> = github.prs.iter().map(|pr| &pr.id).collect();
    for item in &github.facts.items {
        if let Done::Opened { pr, title } = &item.done {
            let open = board.prs.iter().find(|open| open.id == *pr);
            assert_eq!(open.map(|open| &open.title), Some(title));
            assert!(known.contains(pr));
        }
    }
    let names = github.prs.iter().flat_map(|pr| &pr.names);
    let times = github.facts.agent_time.iter().map(|time| &time.story);
    for name in names.chain(times) {
        assert!(of(name).is_some(), "no {name}");
    }
    let commits = github.prs.iter().map(|pr| pr.commits.len()).sum::<usize>();
    let made = |item: &&Item| matches!(item.done, Done::Committed { .. });
    assert_eq!(commits, github.facts.items.iter().filter(made).count());
}

#[tokio::test]
async fn time_that_is_logged_in_the_demo_counts() {
    let ports = ports(now());
    let before = in_jira(&ports, 3).await.hours;
    let entry = WorkEntry {
        key: key("PAY-155"),
        mark: Uuid::new_v4(),
        minutes: 25,
        started: (now() - 30.minutes()).to_zoned_datetime(TimeZone::UTC),
        text: String::new(),
        people: Vec::new(),
    };
    let posted = ports.jira.post(&NewPost::Time(entry)).await;
    assert!(posted.is_ok(), "{posted:?}");

    let after = in_jira(&ports, 3).await.hours;
    assert_eq!(after.len(), before.len() + 1);
    let new = after.last().expect("the new one");
    assert_eq!((&*new.story.0, new.minutes), ("PAY-155", 25));
    assert_eq!(in_jira(&ports, 0).await.hours, []);
}

/// Else the demo could show an empty page to everybody who looks in the morning.
#[tokio::test]
async fn the_sprint_of_the_demo_fits_into_a_report() {
    let ports = ports(now());
    let sprint = ports.jira.sprint(42).await.expect("a sprint");
    let starts = sprint.starts.expect("a start");
    let period = Period::end_of(starts, now(), &TimeZone::UTC).expect("a period");
    assert!(!period.1);
    let jira = in_jira(&ports, 300).await;
    let github = on_github(&ports, 300).await.facts;
    for item in jira.items.iter().chain(&github.items) {
        assert!(item.at.is_some_and(|at| at >= starts), "{item:?}");
    }
}
