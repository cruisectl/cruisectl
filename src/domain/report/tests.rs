use super::*;
use crate::domain::{PrId, Sha, StoryKey, Verdict};

mod export;
mod merge;
mod pages;
mod period;
mod random;
mod told;

/// Central Europe, without asking the computer for its list of time zones.
fn zone() -> TimeZone {
    TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3").expect("a time zone")
}

fn at(text: &str) -> Timestamp {
    text.parse().expect("a time")
}

fn date(text: &str) -> Date {
    text.parse().expect("a date")
}

fn key(name: &str) -> StoryKey {
    StoryKey(name.into())
}

/// From the 7th to the 9th of December, as the user counts.
fn period() -> Period {
    Period::of_days(date("2026-12-07"), date("2026-12-09"), &zone()).expect("a period")
}

fn item(when: &str, done: Done) -> Item {
    Item {
        at: Some(at(when)),
        who: Who::Me,
        story: Some(key("PAY-1")),
        done,
        link: None,
        source: Source::Service,
    }
}

fn from_log(item: Item) -> Item {
    Item {
        source: Source::Log,
        ..item
    }
}

fn by(who: Who, item: Item) -> Item {
    Item { who, ..item }
}

fn agent() -> Who {
    Who::Agent("claude".into())
}

fn moved(to: &str) -> Done {
    Done::Moved(To::Status(to.into()))
}

/// As our log has it.
fn moved_into(name: &str, statuses: &[&str]) -> Done {
    Done::Moved(To::Column {
        name: name.into(),
        statuses: statuses.iter().map(|&name| name.into()).collect(),
    })
}

fn pr(number: u32) -> PrId {
    PrId {
        repo: "shop/pay".into(),
        number,
    }
}

fn commit(sha: &str) -> Done {
    Done::Committed {
        repo: "shop/pay".into(),
        sha: Sha(sha.into()),
        title: "Try again after an error".into(),
    }
}

fn opened(number: u32) -> Done {
    Done::Opened {
        pr: pr(number),
        title: "Try again after an error".into(),
    }
}

fn reviewed(number: u32, verdict: Verdict) -> Done {
    Done::Reviewed {
        pr: pr(number),
        title: "Show the total".into(),
        verdict,
    }
}

fn deployed(environments: &[&str]) -> Done {
    Done::Deployed {
        repo: "shop/pay".into(),
        run: 7,
        environments: environments.iter().map(|&name| name.into()).collect(),
    }
}

fn story(name: &str, title: &str) -> StoryLine {
    StoryLine {
        key: key(name),
        title: Some(title.into()),
        link: Some(format!("https://example.atlassian.net/browse/{name}")),
    }
}

fn logged(name: &str, when: &str, minutes: u32) -> Hours {
    Hours {
        story: key(name),
        day: Day::At(at(when)),
        minutes,
        source: HoursSource::Jira,
    }
}

fn ran(when: &str, seconds: u64) -> AgentTime {
    AgentTime {
        story: key("PAY-1"),
        agent: "claude".into(),
        at: at(when),
        seconds,
    }
}

fn unread() -> Unread {
    Unread {
        what: Missing::Reviews,
        place: Some("shop/pay".into()),
        why: "GitHub gave no answer in time.".into(),
    }
}

fn items(items: Vec<Item>) -> Facts {
    Facts {
        items,
        ..Facts::default()
    }
}

fn missing(what: Missing) -> Facts {
    Facts {
        unread: vec![Unread { what, ..unread() }],
        ..Facts::default()
    }
}

fn report(facts: Facts) -> Report {
    Report::new(period(), vec![facts])
}

/// The page of the whole period.
fn whole(facts: Facts) -> Page {
    report(facts).pages(&zone(), Date::MAX).remove(0)
}
