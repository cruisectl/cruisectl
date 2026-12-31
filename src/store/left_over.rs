//! What a deleted board leaves in the files, for tests.

use std::fs;
use std::path::Path;

use jiff::Timestamp;

use super::{MIGRATIONS, Store};
use crate::domain::{Actor, IssueId, LogEntry, Person, Readiness, Stage, Story, StoryKey, samples};

pub const TITLE: &str = "A title that nobody else may read";

/// Whether any file in the folder has this text.
pub fn files_hold(folder: &Path, text: &str) -> bool {
    let files = fs::read_dir(folder).expect("list");
    files.map(|file| file.expect("entry").path()).any(|file| {
        let bytes = fs::read(&file).unwrap_or_default();
        bytes
            .windows(text.len())
            .any(|part| part == text.as_bytes())
    })
}

/// Enough for several pages, also of the kind for long texts.
pub fn board() -> Vec<Story> {
    let story = |number: usize| Story {
        title: TITLE.into(),
        description: TITLE.repeat(number),
        ..story(&format!("PAY-{number}"))
    };
    (1..200).map(story).collect()
}

/// Another migration that empties the cache, as a later version might add it.
pub fn open_next(path: &Path) -> Store {
    let next = "DELETE FROM cache WHERE kind <> 'account'";
    Store::open_with(path, &[MIGRATIONS, &[next]].concat()).expect("upgrade")
}

/// A database from before the board had an account.
pub fn save_without_account(path: &Path) {
    let mut old = Store::open_with(path, &MIGRATIONS[..3]).expect("open");
    old.replace(&board()).expect("save");
    old.append_log(&entry("moved")).expect("log");
}

pub fn story(key: &str) -> Story {
    Story {
        id: IssueId(key.into()),
        key: StoryKey(key.into()),
        title: "Pay by card".into(),
        kind: "Story".into(),
        status: samples::status("To Do"),
        epic: None,
        sub_task_of: None,
        assignee: Some(lena()),
        points: Some(3.0),
        sprint: Some(1),
        rank: 1,
        description: "A card form".into(),
        criteria: vec!["It takes cards".into()],
        comments: Vec::new(),
        readiness: Readiness::Ready,
        updated: None,
        mark: None,
        on_github: None,
    }
}

pub fn entry(what: &str) -> LogEntry {
    LogEntry {
        at: at(5),
        actor: Actor::Agent("claude".into()),
        what: what.into(),
        target: Some("PAY-1".into()),
        result: "ok".into(),
        id: None,
        stage: Stage::Finished,
        site: None,
        undoes: None,
    }
}

pub fn at(second: i64) -> Timestamp {
    Timestamp::from_second(second).expect("valid timestamp")
}

pub fn lena() -> Person {
    Person {
        id: "lena".into(),
        name: "Lena".into(),
    }
}
