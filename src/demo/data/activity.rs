//! What Alex did in Jira since the sprint began.

use jiff::Timestamp;

use super::{IN_PROGRESS, IN_REVIEW, ago, key};
use crate::domain::Story;
use crate::domain::report::{
    Day, Done, Facts, Hours, HoursSource, Item, Place, Source, StoryLine, To, Who,
};

const DAY: i64 = 24 * 60;

/// Minutes ago, the story, and its new status.
const MOVES: [(i64, u32, &str); 7] = [
    (9 * DAY, 133, IN_PROGRESS),
    (6 * DAY, 133, IN_REVIEW),
    (5 * DAY, 139, IN_PROGRESS),
    (2 * DAY, 142, IN_PROGRESS),
    (DAY + 90, 139, IN_REVIEW),
    (130, 151, IN_PROGRESS),
    (125, 148, IN_PROGRESS),
];
/// Minutes ago, and the story.
const ANSWERS: [(i64, u32); 2] = [(DAY + 60, 142), (70, 139)];
/// Minutes ago, the story, and the minutes of work.
const HOURS: [(i64, u32, u32); 6] = [
    (8 * DAY, 133, 5 * 60),
    (7 * DAY, 133, 4 * 60),
    (5 * DAY, 139, 3 * 60),
    (2 * DAY, 142, 2 * 60 + 30),
    (DAY + 120, 139, 60 + 30),
    (150, 142, 90),
];

/// Without what somebody does in the demo itself.
pub(in crate::demo) fn activity(now: Timestamp, stories: &[Story]) -> Facts {
    let item = |minutes: i64, story: u32, done: Done| Item {
        at: Some(ago(now, minutes)),
        who: Who::Me,
        story: Some(key(story)),
        done,
        link: None,
        source: Source::Service,
    };
    let moves = MOVES.map(|(minutes, story, status)| {
        let to = To::Status(status.into());
        item(minutes, story, Done::Moved(to))
    });
    let answers =
        ANSWERS.map(|(minutes, story)| item(minutes, story, Done::Answered(Place::Story)));
    let hours = HOURS.map(|(minutes, story, worked)| Hours {
        story: key(story),
        day: Day::At(ago(now, minutes)),
        minutes: worked,
        source: HoursSource::Jira,
    });
    Facts {
        stories: stories.iter().map(line).collect(),
        items: moves.into_iter().chain(answers).collect(),
        hours: hours.into(),
        ..Facts::default()
    }
}

fn line(story: &Story) -> StoryLine {
    StoryLine {
        key: story.key.clone(),
        title: Some(story.title.clone()),
        link: None,
    }
}
