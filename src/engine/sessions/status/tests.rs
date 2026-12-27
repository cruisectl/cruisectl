use super::*;

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(second).expect("a time")
}

fn report(id: &str, status: Reported, message: &str) -> Report {
    Report {
        id: id.into(),
        status,
        message: message.into(),
    }
}

const QUIET: i64 = 5;
const STALLED: i64 = 600;

fn new() -> Status {
    Status::new(Patience::default(), at(0))
}

#[test]
fn without_a_report_it_runs_and_says_since_when_it_is_quiet() {
    let mut status = new();
    status.wrote(at(100));

    let state = |second| status.state(at(second));
    assert_eq!(
        state(99 + QUIET),
        SessionState::Running { quiet_since: None }
    );
    let quiet = SessionState::Running {
        quiet_since: Some(at(100)),
    };
    assert_eq!(state(100 + QUIET), quiet);
}

#[test]
fn a_report_only_decides_between_working_and_waiting() {
    let cases = [
        (Reported::Working, None),
        (Reported::Blocked(Blocked::Unknown), Some(Wants::Unknown)),
        (
            Reported::Blocked(Blocked::Permission),
            Some(Wants::Permission),
        ),
        (Reported::Blocked(Blocked::Question), Some(Wants::Answer)),
        (Reported::Blocked(Blocked::Login), Some(Wants::Login)),
        (Reported::Idle, Some(Wants::Turn)),
        (Reported::Done, Some(Wants::Turn)),
        (Reported::Error, Some(Wants::Turn)),
    ];
    for (reported, wants) in cases {
        let mut status = new();
        status.reported(report("", reported, "text"), at(0));

        let expected = wants.map_or(SessionState::Working, |wants| waiting(wants, "text"));
        assert_eq!(status.state(at(1)), expected, "{reported:?}");
    }
}

#[test]
fn a_question_of_one_part_counts_before_the_work_of_another() {
    let mut status = new();
    let asks = Reported::Blocked(Blocked::Question);
    status.reported(report("a", Reported::Working, ""), at(0));
    status.reported(report("b/c", asks, "Which?"), at(0));
    assert_eq!(status.state(at(1)), waiting(Wants::Answer, "Which?"));

    status.reported(report("b", Reported::Clear, ""), at(1));
    assert_eq!(status.state(at(1)), SessionState::Working);

    status.reported(report("", Reported::Clear, ""), at(1));
    assert_eq!(
        status.state(at(1)),
        SessionState::Running { quiet_since: None }
    );
}

#[test]
fn after_typing_only_the_next_report_counts() {
    let mut status = new();
    let asks = || report("", Reported::Blocked(Blocked::Permission), "May I?");
    status.reported(asks(), at(0));

    status.typed(at(1));
    assert_eq!(
        status.state(at(1)),
        SessionState::Running { quiet_since: None }
    );

    status.reported(asks(), at(2));
    assert_eq!(status.state(at(2)), waiting(Wants::Permission, "May I?"));
}

#[test]
fn typing_does_not_end_the_work() {
    let mut status = new();
    status.reported(report("", Reported::Working, ""), at(0));

    status.typed(at(1));

    assert_eq!(status.state(at(1)), SessionState::Working);
}

#[test]
fn output_alone_is_no_news() {
    let mut status = new();
    status.wrote(at(STALLED - 1));

    assert_eq!(status.silent_since(at(STALLED - 1)), None);
    assert_eq!(status.silent_since(at(STALLED)), Some(at(0)));
    status.has_news(at(STALLED));
    assert_eq!(status.silent_since(at(STALLED + 1)), None);
}

#[test]
fn news_end_a_stall() {
    let mut status = new();
    status.reported(report("", Reported::Working, ""), at(0));
    status.stalled();
    assert_eq!(status.state(at(STALLED)), SessionState::Stalled);

    status.has_news(at(STALLED + 1));

    assert_eq!(status.state(at(STALLED + 1)), SessionState::Working);
}

#[test]
fn whoever_waits_for_the_user_never_stalls() {
    let mut status = new();
    status.reported(report("", Reported::Idle, ""), at(0));

    assert_eq!(status.silent_since(at(10 * STALLED)), None);
}

#[test]
fn a_clock_that_is_set_back_makes_nothing_old() {
    let status = Status::new(Patience::default(), at(1000));

    assert_eq!(status.silent_since(at(0)), None);
    assert_eq!(
        status.state(at(0)),
        SessionState::Running { quiet_since: None }
    );
}

#[test]
fn a_flood_of_parts_stays_small() {
    let mut status = new();
    for number in 0..10_000 {
        status.reported(report(&number.to_string(), Reported::Idle, ""), at(0));
    }

    assert_eq!(status.parts.len(), MAX_PARTS);
    status.reported(report("0", Reported::Working, ""), at(0));
    assert_eq!(status.state(at(0)), SessionState::Working);
}

#[test]
fn only_another_report_is_news() {
    let mut status = new();
    let works = |message| report("", Reported::Working, message);
    status.reported(works("Building"), at(0));

    status.reported(works("Building"), at(STALLED - 1));
    assert_eq!(status.silent_since(at(STALLED)), Some(at(0)));
    status.stalled();
    status.reported(works("Building"), at(STALLED));
    assert_eq!(status.state(at(STALLED)), SessionState::Stalled);

    status.reported(works("Testing"), at(STALLED + 1));
    assert_eq!(status.state(at(STALLED + 1)), SessionState::Working);
    assert_eq!(status.silent_since(at(STALLED + 2)), None);
}

#[test]
fn a_report_that_clears_nothing_is_no_news() {
    let mut status = new();
    status.reported(report("a", Reported::Working, ""), at(0));

    status.reported(report("b", Reported::Clear, ""), at(STALLED - 1));
    assert_eq!(status.silent_since(at(STALLED)), Some(at(0)));

    status.reported(report("a", Reported::Clear, ""), at(STALLED));
    assert_eq!(status.silent_since(at(STALLED + 1)), None);
}

#[test]
fn with_too_many_files_it_never_stalls_but_says_since_when_nothing_came() {
    let mut status = new();
    status.reported(report("", Reported::Working, ""), at(0));
    assert_eq!(status.unwatched_since(), None);

    status.unwatched();
    assert_eq!(status.state(at(STALLED)), SessionState::Working);
    assert_eq!(status.unwatched_since(), Some(at(0)));

    status.has_news(at(STALLED));
    assert_eq!(status.unwatched_since(), None);
}

#[test]
fn after_a_sleep_of_the_computer_the_time_starts_anew() {
    let mut status = new();
    status.slept(at(10 * STALLED));

    assert_eq!(status.silent_since(at(11 * STALLED - 1)), None);
    assert_eq!(
        status.silent_since(at(11 * STALLED)),
        Some(at(10 * STALLED))
    );

    status.stalled();
    status.slept(at(20 * STALLED));
    assert_eq!(status.state(at(20 * STALLED)), SessionState::Stalled);
}

fn limited(text: &str, goes_on: bool) -> SessionState {
    SessionState::Limited(limit(text, goes_on))
}

fn limit(text: &str, goes_on: bool) -> Limit {
    Limit {
        text: text.into(),
        goes_on,
    }
}

const RESETS: &str = "It resets at 3 pm.";

#[test]
fn a_limit_counts_until_it_is_over() {
    let mut status = new();
    status.reported(report("", Reported::Idle, ""), at(0));
    status.limit(LimitNews::Reached(limit(RESETS, true)), at(1));
    // The program is quiet for as long as the limit lasts, and that is no stall.
    status.reported(report("", Reported::Working, ""), at(2));
    status.wrote(at(3));
    assert_eq!(status.silent_since(at(100 * STALLED)), None);
    assert_eq!(status.state(at(100 * STALLED)), limited(RESETS, true));

    status.limit(LimitNews::Over, at(100 * STALLED));

    assert_eq!(status.state(at(100 * STALLED)), SessionState::Working);
    assert_eq!(status.silent_since(at(100 * STALLED + 1)), None);
}

#[test]
fn a_limit_after_a_stall_is_no_stall() {
    let mut status = new();
    status.stalled();

    status.limit(LimitNews::Reached(limit(RESETS, true)), at(STALLED));
    assert_eq!(status.state(at(STALLED)), limited(RESETS, true));

    status.limit(LimitNews::Over, at(STALLED + 1));
    assert_ne!(status.state(at(STALLED + 1)), SessionState::Stalled);
}

#[test]
fn whoever_no_longer_goes_on_by_itself_waits_for_the_user() {
    let waits = || {
        let mut status = new();
        status.limit(LimitNews::Reached(limit(RESETS, true)), at(0));
        status
    };
    let mut status = waits();
    status.limit(LimitNews::Stays, at(1));
    assert_eq!(status.state(at(1)), limited(RESETS, false));

    // Escape does that, for example.
    let mut status = waits();
    status.typed(at(1));
    assert_eq!(status.state(at(1)), limited(RESETS, false));

    let mut status = waits();
    // Another part of it may have been at work when the limit came.
    status.reported(report("part", Reported::Working, ""), at(0));
    status.limit(LimitNews::Reset, at(1));
    assert_eq!(status.state(at(1)), waiting(Wants::GoOn, LIMIT_IS_OVER));
    assert_eq!(status.silent_since(at(2 * STALLED)), None);
    status.reported(report("part", Reported::Clear, ""), at(1));
    // Only with one key it goes on, and then it says so.
    status.typed(at(2));
    assert_eq!(status.state(at(2)), waiting(Wants::GoOn, LIMIT_IS_OVER));
    status.limit(LimitNews::Over, at(3));
    let runs = SessionState::Running { quiet_since: None };
    assert_eq!(status.state(at(3)), runs);
}

#[test]
fn without_a_limit_nothing_stays_or_ends() {
    let mut status = new();
    status.reported(report("", Reported::Idle, ""), at(0));
    for news in [LimitNews::Stays, LimitNews::Over] {
        status.limit(news.clone(), at(1));
        assert_eq!(status.state(at(1)), waiting(Wants::Turn, ""));
    }
}

const HOUR: i64 = 60 * 60;

/// It has reached this limit and goes on by itself, as far as it knows.
fn waits_for(text: &str, status: &mut Status, second: i64) {
    status.limit(LimitNews::Reached(limit(text, true)), at(second));
}

#[test]
fn a_question_comes_before_a_limit_that_ends_by_itself() {
    let mut status = new();
    waits_for(RESETS, &mut status, 0);
    let asks = Reported::Blocked(Blocked::Permission);
    status.reported(report("", asks, "May I?"), at(1));
    assert_eq!(status.state(at(1)), waiting(Wants::Permission, "May I?"));

    status.reported(report("", Reported::Idle, ""), at(2));
    assert_eq!(status.state(at(2)), limited(RESETS, true));
}

/// Its end can get lost on the way.
#[test]
fn nobody_goes_on_by_itself_after_more_than_a_day() {
    let mut status = new();
    waits_for(RESETS, &mut status, 0);
    assert_eq!(status.state(at(24 * HOUR)), limited(RESETS, true));
    let left = status.wait_ends_in(at(24 * HOUR)).expect("an end");
    let left = i64::try_from(left.as_secs()).expect("a short time");
    assert!(0 < left && left <= HOUR, "{left}");

    let end = at(24 * HOUR + left);
    assert_eq!(status.state(end), limited(RESETS, false));
    assert_eq!(status.wait_ends_in(end), None);
}

#[test]
fn a_clock_that_is_set_back_does_not_make_a_wait_longer() {
    let mut status = new();
    waits_for(RESETS, &mut status, 100 * HOUR);

    status.clock_went_back(Duration::from_secs(90 * 60 * 60));

    assert_eq!(status.state(at(34 * HOUR)), limited(RESETS, true));
    assert_eq!(status.state(at(36 * HOUR)), limited(RESETS, false));
}

/// Once the user has ended a wait, Claude Code begins no new one for the same limit.
#[test]
fn the_same_limit_again_is_not_waited_for_after_somebody_typed() {
    let (session, weekly) = (
        "You've hit your session limit · resets 3pm",
        "You've hit your weekly limit · resets 3pm",
    );
    let again = |text: &str, hours| {
        let mut status = new();
        waits_for(session, &mut status, 0);
        status.typed(at(1));
        status.limit(LimitNews::Over, at(2));
        waits_for(text, &mut status, hours * HOUR + 3);
        status.state(at(hours * HOUR + 3))
    };
    assert_eq!(again(session, 0), limited(session, false));
    assert_eq!(again(weekly, 0), limited(weekly, false));
    let next = "You've hit your session limit · resets 8pm";
    assert_eq!(again(next, 0), limited(next, true));
    // On the next day, the same time is another one.
    assert_eq!(again(session, 26), limited(session, true));
}

/// Two hooks at once may end in any order.
#[test]
fn a_wait_that_was_refused_before_it_was_told_does_not_count() {
    let mut status = new();
    status.limit(LimitNews::Stays, at(0));
    waits_for(RESETS, &mut status, 0);
    assert_eq!(status.state(at(0)), limited(RESETS, false));

    let mut status = new();
    status.limit(LimitNews::Stays, at(0));
    status.limit(LimitNews::Over, at(1));
    waits_for(RESETS, &mut status, 2);
    assert_eq!(status.state(at(2)), limited(RESETS, true));
}
