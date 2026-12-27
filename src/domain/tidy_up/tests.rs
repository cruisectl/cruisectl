//! When it is due. The change itself is in `tests/change.rs`.

use super::*;

mod change;

const NOW: &str = "2026-03-16T09:00:00Z";

fn at(time: &str) -> Timestamp {
    time.parse().expect("a time")
}

fn days(days: i64) -> SignedDuration {
    SignedDuration::from_hours(24 * days)
}

fn topic(text: &str) -> Topic {
    Topic::of(text).expect("a topic")
}

fn weekly() -> TidyUps {
    TidyUps {
        every: Every::Weekly,
        topics: Topics::of(&["duplicate code", "outdated docs"]).expect("topics"),
    }
}

fn began(at: Timestamp, about: &str) -> LastRun {
    let topic = topic(about);
    LastRun::Began { at, topic }
}

/// Nothing else goes on.
fn quiet() -> Around {
    Around {
        waiting_stories: 0,
        free_agents: 1,
        free_prs: 1,
        earlier: Earlier::Over,
    }
}

fn first(settings: Option<&TidyUps>, around: &Around) -> Result<String, NotDue> {
    let due = due(settings, &LastRun::Never, around, at(NOW));
    due.map(|topic| topic.as_str().into())
}

fn after(last: &LastRun, now: Timestamp) -> Result<String, NotDue> {
    let settings = weekly();
    let due = due(Some(&settings), last, &quiet(), now);
    due.map(|topic| topic.as_str().into())
}

#[test]
fn it_is_off_without_a_setting() {
    assert_eq!(first(None, &quiet()), Err(NotDue::Off));
}

#[test]
fn the_first_one_starts_at_once_with_the_first_topic() {
    assert_eq!(
        first(Some(&weekly()), &quiet()),
        Ok("duplicate code".into())
    );
}

#[test]
fn a_story_goes_before_a_tidy_up() {
    let around = Around {
        waiting_stories: 1,
        ..quiet()
    };
    assert_eq!(first(Some(&weekly()), &around), Err(NotDue::StoryWaits));
}

#[test]
fn a_story_that_comes_later_goes_before_the_next_step() {
    let quiet = quiet();
    assert!(quiet.lets_go_on());
    // Its own pull request and its own agent don't stop it.
    let own = Around {
        free_agents: 0,
        free_prs: 0,
        earlier: Earlier::Open,
        ..quiet
    };
    assert!(own.lets_go_on());
    let with_story = Around {
        waiting_stories: 1,
        ..quiet
    };
    assert!(!with_story.lets_go_on());
}

#[test]
fn it_needs_a_free_agent_and_room_for_a_pull_request() {
    let no_agent = Around {
        free_agents: 0,
        ..quiet()
    };
    assert_eq!(first(Some(&weekly()), &no_agent), Err(NotDue::NoFreeAgent));
    let no_room = Around {
        free_prs: 0,
        ..quiet()
    };
    assert_eq!(first(Some(&weekly()), &no_room), Err(NotDue::TooManyPrs));
}

#[test]
fn an_open_one_stops_the_next() {
    let around = Around {
        earlier: Earlier::Open,
        ..quiet()
    };
    assert_eq!(first(Some(&weekly()), &around), Err(NotDue::EarlierOpen));
}

#[test]
fn an_unknown_one_counts_as_open() {
    let around = Around {
        earlier: Earlier::Unknown,
        ..quiet()
    };
    assert_eq!(first(Some(&weekly()), &around), Err(NotDue::EarlierUnknown));
}

#[test]
fn an_unknown_last_run_starts_nothing() {
    assert_eq!(after(&LastRun::Unknown, at(NOW)), Err(NotDue::LastUnknown));
}

#[test]
fn the_next_one_waits_until_its_time() {
    let second = SignedDuration::from_secs(1);
    for (every, length) in [
        (Every::Daily, days(1)),
        (Every::Weekly, days(7)),
        (Every::Monthly, days(30)),
    ] {
        let settings = TidyUps { every, ..weekly() };
        let last = began(at(NOW), "duplicate code");
        let next = at(NOW) + length;
        let run = |now| due(Some(&settings), &last, &quiet(), now).cloned();
        assert_eq!(run(at(NOW)), Err(NotDue::Until(next)), "{every:?}");
        assert_eq!(run(next - second), Err(NotDue::Until(next)), "{every:?}");
        assert_eq!(run(next), Ok(topic("outdated docs")), "{every:?}");
    }
}

#[test]
fn three_missed_weeks_make_one_run() {
    let last = began(at(NOW), "duplicate code");
    let back = at(NOW) + days(22);
    assert_eq!(after(&last, back), Ok("outdated docs".into()));
    let last = began(back, "outdated docs");
    let until = Err(NotDue::Until(back + days(7)));
    assert_eq!(after(&last, back + days(1)), until);
    assert_eq!(after(&last, back + days(6)), until);
}

#[test]
fn a_clock_that_was_wrong_does_not_stop_it_for_years() {
    let last = began(at("2031-01-01T00:00:00Z"), "duplicate code");
    assert_eq!(after(&last, at(NOW)), Ok("outdated docs".into()));
    // A small step back is none.
    let last = began(at(NOW) + days(1), "duplicate code");
    assert_eq!(after(&last, at(NOW)), Err(NotDue::Until(at(NOW) + days(8))));
    let last = began(Timestamp::MAX, "duplicate code");
    assert_eq!(
        after(&last, Timestamp::MAX),
        Err(NotDue::Until(Timestamp::MAX))
    );
}

#[test]
fn the_topics_take_turns() {
    let now = at(NOW) + days(7);
    for (last, next) in [
        ("duplicate code", "outdated docs"),
        ("outdated docs", "duplicate code"),
        ("Duplicate Code", "outdated docs"),
        // The user took it out.
        ("broken rules", "duplicate code"),
    ] {
        assert_eq!(after(&began(at(NOW), last), now), Ok(next.into()), "{last}");
    }
}

fn texts(topics: &Topics) -> Vec<&str> {
    topics.all().iter().map(Topic::as_str).collect()
}

#[test]
fn three_topics_are_there_without_a_setting() {
    let topics = Topics::default();
    assert_eq!(
        texts(&topics),
        ["duplicate code", "outdated docs", "broken rules"]
    );
}

/// Otherwise the topics after the second one would never get their turn.
#[test]
fn a_topic_counts_only_once() {
    let topics = Topics::of(&["docs", "rules", "DOCS ", "tests"]).expect("topics");
    assert_eq!(texts(&topics), ["docs", "rules", "tests"]);
}

#[test]
fn a_topic_is_one_clean_line_that_says_something() {
    assert_eq!(
        topic(" old\u{1b}\n\n \u{202e}names\t in docs ").as_str(),
        "old names in docs"
    );
    for nothing in ["", " \n", "\u{200b}"] {
        let why = Topic::of(nothing).expect_err("nothing");
        assert!(why.contains("empty"), "{nothing:?}: {why}");
        assert!(Topics::of(&["docs", nothing]).is_err(), "{nothing:?}");
    }
    let why = Topics::of(&[]).expect_err("no topic");
    assert!(why.contains("at least one"), "{why}");
}

#[test]
fn a_topic_that_is_too_long_is_refused_and_never_cut() {
    let longest = "ä".repeat(Topic::MOST);
    assert_eq!(topic(&longest).as_str(), longest);
    let why = Topic::of(&(longest + "x")).expect_err("too long");
    assert!(why.contains("at most 200 characters"), "{why}");
}

#[test]
fn a_topic_is_never_printed() {
    assert_eq!(format!("{:?}", topic("secret plan")), "Topic(***)");
}

#[test]
fn what_is_saved_can_be_read_again() {
    let saved = serde_json::to_string(&(topic("docs"), Every::Weekly)).expect("JSON");
    assert_eq!(saved, r#"["docs","weekly"]"#);
    let read: (Topic, Every) = serde_json::from_str(&saved).expect("the same");
    assert_eq!(read, (topic("docs"), Every::Weekly));
}
