use super::*;
use crate::domain::StoryKey;
use crate::domain::report::Missing;

mod choice;
mod deck;
mod markdown;
mod pick;
mod room;
mod text;

fn line(key: &str, title: &str) -> StoryLine {
    StoryLine {
        key: StoryKey(key.into()),
        title: Some(title.into()),
        link: Some(format!("https://shop.example/browse/{key}")),
    }
}

/// A finished task without anything that stands out.
fn done(key: &str, title: &str) -> DemoStory {
    DemoStory {
        story: line(key, title),
        kind: "Task".into(),
        points: None,
        criteria: Vec::new(),
        epic: None,
        prs: Vec::new(),
        by_agent: false,
        state: StoryState::Done,
    }
}

fn open(key: &str, title: &str) -> DemoStory {
    DemoStory {
        state: StoryState::Open,
        ..done(key, title)
    }
}

fn unknown(key: &str, title: &str) -> DemoStory {
    DemoStory {
        state: StoryState::Unknown,
        ..done(key, title)
    }
}

fn material(stories: Vec<DemoStory>) -> DemoMaterial {
    DemoMaterial {
        title: "Sprint 12".into(),
        goal: None,
        stories,
        unread: Vec::new(),
    }
}

fn unread_stories() -> Unread {
    Unread {
        what: Missing::Stories,
        place: None,
        why: "Jira didn't answer.".into(),
    }
}

fn keys(lines: &[StoryLine]) -> Vec<&str> {
    lines.iter().map(|line| line.key.0.as_str()).collect()
}
