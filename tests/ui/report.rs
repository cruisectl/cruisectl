//! What was done on each day.

use std::path::PathBuf;

use cruisectl::domain::report::{
    AgentTime, Day, Done, Facts, Hours, HoursSource, Item, Missing, Period, Place, Report,
    ReportOf, Source, StoryLine, To, Unread, Who, Zone,
};
use cruisectl::domain::{BoardId, Content, PrId, Sha, Snapshot, Subject};
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::{App, Effect, NewFile, SavedFile};
use cruisectl::ui::keymap::KeyMap;
use cruisectl::ui::screens::looks::Looks;
use jiff::civil::Date;
use jiff::tz::{Offset, TimeZone};
use jiff::{SignedDuration, Timestamp};

use super::lists::*;
use super::support::*;

const JIRA: &str = "https://shop.atlassian.net/browse";
const GITHUB: &str = "https://github.com/shop/billing-api";

fn date(text: &str) -> Date {
    text.parse().expect("a date")
}

fn at(text: &str) -> Timestamp {
    text.parse().expect("a time")
}

pub fn days(first: &str, last: &str) -> Period {
    Period::of_days(date(first), date(last), &TimeZone::UTC).expect("a period")
}

/// As the window asks, which is in UTC here.
pub fn sprint(id: u64) -> ReportOf {
    ReportOf::Sprint(id, Zone::of(&TimeZone::UTC))
}

fn pr(number: u32) -> PrId {
    PrId {
        repo: "shop/billing-api".into(),
        number,
    }
}

fn item(when: &str, story: Option<&str>, done: Done, link: &str) -> Item {
    Item {
        at: Some(at(when)),
        who: Who::Me,
        story: story.map(story_key),
        done,
        link: Some(link.into()),
        source: Source::Service,
    }
}

fn line(name: &str, title: &str) -> StoryLine {
    StoryLine {
        key: story_key(name),
        title: Some(title.into()),
        link: Some(format!("{JIRA}/{name}")),
    }
}

fn unread(what: Missing, place: Option<&str>, why: &str) -> Unread {
    Unread {
        what,
        place: place.map(Into::into),
        why: why.into(),
    }
}

/// The last three days before [`now`], with nothing on the one in the middle.
pub fn facts() -> Facts {
    let merged = Done::Merged {
        pr: pr(93),
        title: "Retry failed webhooks".into(),
    };
    let committed = Done::Committed {
        repo: "shop/billing-api".into(),
        sha: Sha("4f2a9c1d77".into()),
        title: "Wait longer after each try".into(),
    };
    let reviewed = Done::Reviewed {
        pr: pr(88),
        title: "Audit log endpoint".into(),
        verdict: cruisectl::domain::Verdict::Approved,
    };
    let moved = Done::Moved(To::Status("In Review".into()));
    let mut commit = item(
        "2026-03-10T09:12:00Z",
        Some("PAY-142"),
        committed,
        &format!("{GITHUB}/commit/4f2a9c1d77"),
    );
    commit.who = Who::Agent("claude".into());
    let hours = |day: &str, minutes| Hours {
        story: story_key("PAY-142"),
        day: Day::At(at(day)),
        minutes,
        source: HoursSource::Jira,
    };
    Facts {
        stories: vec![
            line("PAY-142", "Retry failed webhooks"),
            line("OLD-7", "Not on this board"),
        ],
        items: vec![
            item(
                "2026-03-08T10:00:00Z",
                Some("PAY-142"),
                moved,
                &format!("{JIRA}/PAY-142"),
            ),
            item(
                "2026-03-10T08:30:00Z",
                None,
                reviewed,
                &format!("{GITHUB}/pull/88"),
            ),
            commit,
            item(
                "2026-03-10T10:05:00Z",
                Some("PAY-142"),
                merged,
                &format!("{GITHUB}/pull/93"),
            ),
            item(
                "2026-03-10T11:00:00Z",
                Some("OLD-7"),
                Done::Answered(Place::Story),
                &format!("{JIRA}/OLD-7?focusedCommentId=5"),
            ),
        ],
        undone: Vec::new(),
        hours: vec![
            hours("2026-03-08T09:00:00Z", 60),
            hours("2026-03-10T09:00:00Z", 90),
        ],
        agent_time: vec![AgentTime {
            story: story_key("PAY-142"),
            agent: "claude".into(),
            at: at("2026-03-10T09:00:00Z"),
            seconds: 3900,
        }],
        unread: Vec::new(),
        names: Vec::new(),
    }
}

pub fn report(facts: Facts) -> Report {
    Report {
        period: days("2026-03-08", "2026-03-10"),
        facts,
    }
}

fn with_gaps() -> Facts {
    Facts {
        unread: vec![
            unread(
                Missing::Commits,
                Some("shop/billing-api"),
                "GitHub took too long.",
            ),
            unread(Missing::WhoDidIt, None, "The log is damaged."),
        ],
        ..facts()
    }
}

fn asked(ui: &mut Ui) -> Option<ReportOf> {
    match ui.looks_for(now()) {
        Some((_, Subject::Report(of))) => Some(of),
        Some(other) => panic!("{other:?}"),
        None => None,
    }
}

/// Lets the engine answer the question that is due.
#[track_caller]
pub fn answer(ui: &mut Ui, answer: Result<Report, &str>) {
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let answer = answer.map(|report| Box::new(Content::Report(Box::new(report))));
    let answer = answer.map_err(Into::into);
    ui.app.on_message(ToUi::Look { ask, at, answer });
}

pub fn showing(facts: Facts) -> Ui {
    let mut ui = open(":report", real_snapshot());
    answer(&mut ui, Ok(report(facts)));
    ui
}

fn without_sprints() -> Snapshot {
    Snapshot {
        sprints: Vec::new(),
        ..real_snapshot()
    }
}

pub fn copied(ui: &mut Ui) -> String {
    match &ui.keys("y")[..] {
        [Effect::Copy(text)] => text.clone(),
        other => panic!("{other:?}\n{}", ui.text()),
    }
}

#[track_caller]
pub fn written(effects: &[Effect]) -> NewFile {
    match effects {
        [Effect::Save(file)] => (**file).clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn it_opens_the_sprint_on_the_page_of_today() {
    let ui = showing(facts());

    assert_shows(
        &ui,
        &[
            "Today",
            "Tue 10 March 2026",
            "1h 30m of work",
            "PAY-142  Retry failed webhooks",
            "10:05",
            "Merged shop/billing-api#93: Retry failed webhooks",
            "claude",
            "ran for 1h 5m, which is no time of work",
            "Without a story",
        ],
    );
    assert!(!ui.shows("Moved to In Review"), "{}", ui.text());
    insta::assert_snapshot!("report_80x24", ui.text());
}

#[test]
fn the_question_is_about_the_active_sprint() {
    let mut ui = open(":report", real_snapshot());
    assert_eq!(asked(&mut ui), Some(sprint(42)));
    assert!(ui.shows("Putting the report together"), "{}", ui.text());
}

#[test]
fn a_board_without_sprints_takes_the_last_days() {
    let mut ui = open(":report", without_sprints());
    let expected = ReportOf::Days(days("2026-02-25", "2026-03-10"));
    assert_eq!(asked(&mut ui), Some(expected));
}

#[test]
fn the_days_are_those_of_the_user() {
    let west = TimeZone::fixed(Offset::constant(-11));
    // It is still the 10th there, but only since an hour.
    let mut ui = open_in(west.clone(), ":report", without_sprints());
    let (first, last) = (date("2026-02-25"), date("2026-03-10"));
    let expected = Period::of_days(first, last, &west).expect("a period");
    assert_eq!(asked(&mut ui), Some(ReportOf::Days(expected)));
}

#[test]
fn any_days_can_be_typed() {
    for (typed, first, last) in [
        (":report 2026-01-05 2026-01-09", "2026-01-05", "2026-01-09"),
        ("  :report   2026-01-05  ", "2026-01-05", "2026-01-05"),
    ] {
        let mut ui = Ui::real();
        ui.command(typed.trim());
        let expected = ReportOf::Days(days(first, last));
        assert_eq!(asked(&mut ui), Some(expected), "{typed}");
    }
}

#[test]
fn a_mistyped_date_says_how_to_write_it() {
    for (typed, why) in [
        (":report 5.1.2026", "Write a day like 2026-12-01"),
        (":report 2026-02-30", "Write a day like 2026-12-01"),
        (":report yesterday", "Write a day like 2026-12-01"),
        (
            ":report 2026-01-01 2026-01-02 2026-01-03",
            "Write a day like 2026-12-01",
        ),
        (":report 2026-01-09 2026-01-05", "The last day has to be"),
        (":report 2025-01-01 2026-01-05", "92 days at most"),
    ] {
        let mut ui = Ui::real();
        ui.command(typed);
        assert_shows(&ui, &[why]);
        assert_eq!(asked(&mut ui), None, "{typed}");
    }
}

#[test]
fn a_report_isnt_read_again_by_itself() {
    let mut ui = showing(facts());
    for minutes in [1, 60, 24 * 60] {
        let later = now() + SignedDuration::from_mins(minutes);
        assert_eq!(ui.looks_for(later), None, "after {minutes} minutes");
    }

    ui.keys("R");
    assert_shows(&ui, &["Putting the report together again."]);
    assert!(ui.shows("Merged"), "the old one stays:\n{}", ui.text());
    assert_eq!(asked(&mut ui), Some(sprint(42)));
    // Once is enough.
    ui.keys("R");
    assert_eq!(asked(&mut ui), None);
}

#[test]
fn a_report_that_failed_waits_for_the_user_too() {
    let mut ui = open(":report", real_snapshot());
    answer(&mut ui, Err("Jira is down.\u{1b}[31m GitHub is down."));

    assert_shows(&ui, &["! Jira is down.", "GitHub is down."]);
    let later = now() + SignedDuration::from_mins(60);
    assert_eq!(ui.looks_for(later), None);
    ui.keys("R");
    answer(&mut ui, Ok(report(facts())));
    assert!(ui.shows("Merged") && !ui.shows("is down"), "{}", ui.text());
}

#[test]
fn an_old_report_says_from_when_it_is() {
    let mut ui = showing(facts());
    let later = now() + SignedDuration::from_mins(5);
    let text = lines(&ui.buffer_at(later)).join("\n");
    assert!(text.contains("read 5m ago"), "{text}");

    ui.keys("R");
    answer(&mut ui, Err("Jira is down."));
    assert_shows(&ui, &["This is from", "Jira is down.", "Merged"]);
}

/// Else the user would wait for an answer that never comes.
#[test]
fn without_the_engine_nothing_is_promised() {
    let mut ui = showing(facts());
    ui.app.on_disconnect();
    ui.keys("R");
    assert!(!ui.shows("together again"), "{}", ui.text());

    let mut ui = open(":report", real_snapshot());
    assert!(asked(&mut ui).is_some());
    ui.app.on_disconnect();
    assert_shows(&ui, &["The report isn't here yet."]);
    assert!(!ui.shows("Putting"), "{}", ui.text());
}

#[test]
fn each_opening_reads_it_anew() {
    let mut ui = showing(facts());
    ui.command(":log");
    ui.command(":report");
    assert_eq!(asked(&mut ui), Some(sprint(42)));
}

/// It would be read again, which takes long and asks for much.
#[test]
fn many_other_pages_dont_push_the_report_out() {
    let mut looks = Looks::default();
    let ask = |looks: &mut Looks, number: u64, at: Subject| {
        looks.ask(number, at.clone(), std::slice::from_ref(&at), now());
        let content = Content::Report(Box::new(report(facts())));
        looks.answer(number, Ok(Box::new(content)));
    };
    let day = |day: &str| Subject::Report(ReportOf::Days(days(day, day)));
    let (old, open) = (day("2026-03-09"), day("2026-03-10"));
    ask(&mut looks, 1, old.clone());
    ask(&mut looks, 2, open.clone());
    for number in 3..=60 {
        ask(&mut looks, number, Subject::Changes(pr(100)));
        let run = u32::try_from(number).expect("small");
        ask(&mut looks, number + 100, Subject::Changes(pr(run)));
    }
    assert!(looks.report(&open).is_some());
    // Of all that were typed, only that one stays.
    assert!(looks.report(&old).is_none());
}

/// The engine answers only the last question, and a story asks too.
#[test]
fn a_story_in_between_doesnt_lose_the_report() {
    let other = |ui: &mut Ui| {
        // The engine answers only the last question.
        let (_, other) = ui.looks_for(now()).expect("a question about the story");
        assert!(!matches!(other, Subject::Report(_)), "{other:?}");
    };
    let mut ui = open(":report", real_snapshot());
    assert!(asked(&mut ui).is_some());
    ui.command(":work");
    go_to(&mut ui, "PAY-129");
    ui.key(ENTER);
    other(&mut ui);
    ui.command(":report");
    answer(&mut ui, Ok(report(facts())));

    // The same with an old one that is being read again.
    ui.keys("R");
    assert!(asked(&mut ui).is_some());
    assert_shows(&ui, &["reading it again...", "Merged"]);
    go_to(&mut ui, "Merged");
    ui.key(ENTER);
    ui.keys("4");
    other(&mut ui);
    ui.key(ESC);
    assert_shows(&ui, &["Today", "Merged"]);
    assert_eq!(asked(&mut ui), Some(sprint(42)));
}

#[test]
fn a_report_that_is_on_its_way_isnt_asked_for_twice() {
    let mut ui = open(":report", real_snapshot());
    assert!(asked(&mut ui).is_some());
    ui.command(":report");
    assert_eq!(asked(&mut ui), None);
}

#[test]
fn another_report_doesnt_show_the_old_one() {
    let mut ui = showing(facts());
    ui.command(":report 2026-01-05");
    assert!(!ui.shows("Merged"), "{}", ui.text());
    let expected = ReportOf::Days(days("2026-01-05", "2026-01-05"));
    assert_eq!(asked(&mut ui), Some(expected));
    // New data of the board changes nothing about it.
    receive(&mut ui, real_snapshot());
    assert_eq!(asked(&mut ui), None);
    assert_shows(&ui, &["Putting the report together"]);
}

#[test]
fn a_sprint_that_hasnt_started_isnt_taken() {
    let mut data = real_snapshot();
    data.sprints.sort_by_key(|sprint| sprint.active);
    assert!(!data.sprints[0].active);
    let mut ui = open(":report", data);
    assert_eq!(asked(&mut ui), Some(sprint(42)));
}

#[test]
fn a_new_day_comes_by_itself() {
    let mut ui = showing(facts());
    ui.keys("hl");
    ui.keys("R");
    let longer = Report {
        period: days("2026-03-08", "2026-03-11"),
        facts: facts(),
    };
    answer(&mut ui, Ok(longer.clone()));
    let tomorrow = now() + SignedDuration::from_hours(24);
    let text = lines(&ui.buffer_at(tomorrow)).join("\n");
    assert!(text.contains("Today  Wed 11 March"), "{text}");

    // Who looks at a certain day stays there.
    let mut ui = showing(facts());
    ui.keys("h");
    ui.keys("R");
    answer(&mut ui, Ok(longer));
    assert_shows(&ui, &["Yesterday"]);
    assert!(!ui.shows("of work"), "{}", ui.text());
}

#[test]
fn the_filter_stays_from_day_to_day() {
    let mut ui = showing(facts());
    ui.keys("/moved");
    ui.key(ENTER);
    assert!(!ui.shows("Merged"), "{}", ui.text());
    ui.keys("hh");
    assert_shows(&ui, &["Moved to In Review"]);
    assert!(!ui.shows("Logged"), "{}", ui.text());
}

#[test]
fn a_long_problem_leaves_room_for_the_list() {
    let mut ui = showing(facts());
    ui.keys("R");
    answer(&mut ui, Err(&"Jira is down. ".repeat(200)));
    assert_shows(&ui, &["Today", "Jira is down.", "Merged"]);
}

#[test]
fn a_small_window_keeps_what_matters_most() {
    let mut ui = Ui::real();
    ui.command(":report 2025-12-30 2026-02-28");
    let mut data = facts();
    data.hours[0].minutes = 60_000;
    data.hours[0].day = Day::On(date("2026-01-02"));
    let period = days("2025-12-30", "2026-02-28");
    let long = Report {
        period,
        facts: data,
    };
    answer(&mut ui, Ok(long));
    ui.keys("R");
    assert!(asked(&mut ui).is_some());
    let title = "All 61 days  30 December 2025 to 28 February 2026";
    assert_shows(&ui, &[title, "reading it again..."]);

    let mut data = facts();
    data.stories[0].title = Some("A very long title ".repeat(12));
    let ui = showing(data);
    let line = &ui.lines()[line_of(&ui, "PAY-142")];
    assert!(line.ends_with("1h 30m of work"), "{line}");
}

#[test]
fn days_of_two_years_name_both() {
    let mut ui = Ui::real();
    ui.command(":report 2025-12-30 2026-01-02");
    let empty = Report {
        period: days("2025-12-30", "2026-01-02"),
        facts: Facts::default(),
    };
    answer(&mut ui, Ok(empty));
    let title = "30 December 2025 to 2 January 2026";
    assert_shows(&ui, &["All 4 days", title, "Nothing was found."]);
}

#[test]
fn the_cursor_passes_rows_that_look_the_same() {
    let answered = |minutes: i64| Item {
        at: Some(at("2026-03-10T10:00:00Z") + SignedDuration::from_secs(minutes)),
        ..item(
            "2026-03-10T10:00:00Z",
            Some("PAY-142"),
            Done::Answered(Place::Story),
            &format!("{JIRA}/PAY-142?focusedCommentId={minutes}"),
        )
    };
    let mut last = answered(3);
    last.done = Done::Moved(To::Status("Done".into()));
    let ui = &mut showing(Facts {
        items: vec![answered(1), answered(2), last],
        ..Facts::default()
    });
    ui.keys("jj");
    assert!(cursor_row(ui).contains("Moved to Done"), "{}", ui.text());
}

#[test]
fn it_says_who_did_it_and_what_isnt_known() {
    let mut data = facts();
    data.items[3].who = Who::With("codex".into());
    data.items[4].at = None;
    data.hours.push(Hours {
        story: story_key("OLD-7"),
        day: Day::On(date("2026-03-10")),
        minutes: 20,
        source: HoursSource::Typed,
    });
    // Nothing else is known about this one.
    data.agent_time[0].story = story_key("PAY-151");
    data.stories.push(line("PAY-151", "Add rate limit"));
    let mut ui = showing(data);
    assert_shows(&ui, &["with codex", "20m of work, not logged in Jira"]);
    assert_shows(&ui, &["PAY-151"]);
    ui.keys("d");
    assert_shows(&ui, &["no day"]);

    ui.command(":report client");
    assert!(!ui.shows("PAY-151") && !ui.shows("codex"), "{}", ui.text());
}

#[test]
fn enter_says_what_isnt_on_the_board() {
    let merged = Done::Merged {
        pr: pr(93),
        title: "Tidy up".into(),
    };
    let when = "2026-03-10T10:00:00Z";
    let without_link = |mut item: Item| {
        item.link = None;
        item
    };
    let moved = Done::Moved(To::Status("Done".into()));
    let mut ui = showing(Facts {
        items: vec![
            item(when, None, merged, &format!("{GITHUB}/pull/93")),
            without_link(item(when, Some("OLD-9"), moved, "")),
        ],
        ..Facts::default()
    });
    go_to(&mut ui, "Merged");
    ui.key(ENTER);
    let why = "shop/billing-api#93 isn't on the board. Press o for its page.";
    assert_shows(&ui, &[why]);
    go_to(&mut ui, "Moved");
    ui.key(ENTER);
    assert_shows(&ui, &["There is nothing to open here."]);
}

#[test]
fn a_story_on_top_isnt_the_report() {
    let mut ui = in_folder(showing(facts()));
    go_to(&mut ui, "Merged");
    ui.key(ENTER);
    assert_eq!(ui.command(":report save week.md"), []);
    assert_shows(&ui, &["Open the report first, with :report."]);
}

#[test]
fn a_long_folder_shows_its_end() {
    let long = format!("/home/alex/{}/invoices/2026", "very-long-name".repeat(3));
    let mut ui = showing(facts());
    ui.app = ui.app.with_folder(PathBuf::from(long));
    ui.command(":report save");
    assert_shows(&ui, &["Save in .../invoices/2026", "report-2026-03-10.md"]);
}

/// The answer for the old login can come late. Another site can have a sprint with the same
/// number.
#[test]
fn an_answer_for_another_login_is_dropped() {
    for sprint in [42, 7] {
        let mut ui = open(":report", real_snapshot());
        let (ask, old) = ui.looks_for(now()).expect("a question");
        let mut other = real_snapshot();
        let me = other.github_me.as_mut().expect("a login");
        me.id = "U_somebody".into();
        other.sprints[0].id = sprint;
        receive(&mut ui, other);
        assert_eq!(asked(&mut ui), Some(self::sprint(sprint)));

        let content = Content::Report(Box::new(report(facts())));
        let late = ToUi::Look {
            ask,
            at: old,
            answer: Ok(Box::new(content)),
        };
        ui.app.on_message(late);
        assert!(!ui.shows("Merged"), "{}", ui.text());
    }
}

/// In between, nobody is logged in.
#[test]
fn a_report_doesnt_outlive_a_logout_and_another_login() {
    let with_login = |name: Option<&str>| {
        let mut data = real_snapshot();
        let me = data.github_me.take();
        data.github_me = name.and_then(|name| {
            Some(cruisectl::domain::Person {
                id: name.into(),
                ..me?
            })
        });
        data
    };
    let mut ui = open(":report", with_login(Some("U_first")));
    answer(&mut ui, Ok(report(facts())));
    let mut ui = in_folder(ui);
    let file = written(&ui.command(":report save week.md"));
    ui.app.on_saved(file, Ok(SavedFile::IsThere(None)));

    // After a start of the engine, the login comes a little later.
    receive(&mut ui, with_login(None));
    receive(&mut ui, with_login(Some("U_first")));
    assert_shows(&ui, &["Merged", "Replace it?"]);

    receive(&mut ui, with_login(None));
    receive(&mut ui, with_login(Some("U_second")));
    assert!(!ui.shows("Merged"), "{}", ui.text());
    assert!(!ui.shows("Replace it?"), "{}", ui.text());
    assert_eq!(ui.command(":report save week.md"), []);
    assert_eq!(asked(&mut ui), Some(sprint(42)));
}

#[test]
fn keys_and_clicks_go_from_day_to_day() {
    let mut ui = showing(facts());
    ui.keys("h");
    assert_shows(&ui, &["Yesterday", "Nothing was found."]);
    ui.key(crossterm::event::KeyCode::Left);
    assert_shows(
        &ui,
        &["Sun 8 March  2026   1h of work", "Moved to In Review"],
    );
    ui.keys("h");
    assert_shows(&ui, &["Sun 8 March", "This is the first day."]);

    ui.keys("lll");
    assert_shows(
        &ui,
        &["All 3 days", "Moved to In Review", "8 Mar", "Merged"],
    );
    assert_shows(&ui, &["8 March to 10 March 2026   2h 30m of work"]);
    ui.keys("l");
    assert_shows(&ui, &["All 3 days", "There is nothing later."]);
    ui.keys("d");
    assert_shows(&ui, &["Today"]);
    ui.keys("d");
    assert_shows(&ui, &["All 3 days"]);
}

#[test]
fn a_report_with_days_to_come_starts_today() {
    let mut ui = open(":report 2026-03-09 2026-03-12", real_snapshot());
    let period = days("2026-03-09", "2026-03-12");
    let mut data = facts();
    data.hours[0].day = Day::On(date("2026-03-12"));
    answer(
        &mut ui,
        Ok(Report {
            period,
            facts: data,
        }),
    );
    assert_shows(&ui, &["All 4 days"]);
    ui.keys("h");
    assert_shows(&ui, &["Today", "Merged"]);
    ui.keys("d");
    ui.keys("d");
    assert_shows(&ui, &["Today", "Merged"]);

    ui.keys("l");
    let not_yet = "This day hadn't come yet when the report was made.";
    assert_shows(&ui, &["Wed 11 March", not_yet]);
    assert!(!ui.shows("Nothing was found"), "{}", ui.text());
    let text = copied(&mut ui);
    assert!(
        text.contains(not_yet) && !text.contains("Nothing"),
        "{text}"
    );
    // Time can be logged ahead.
    ui.keys("l");
    assert_shows(&ui, &["Thu 12 March", "Logged 1h"]);
    assert!(!ui.shows("hadn't come"), "{}", ui.text());
    ui.keys("l");
    assert_shows(&ui, &["All 4 days"]);
    ui.keys("hhh");
    assert_shows(&ui, &["Yesterday", "Nothing was found."]);
}

/// The report was made before, so it can't know.
#[test]
fn a_day_that_has_come_since_doesnt_look_empty() {
    let mut ui = open(":report 2026-03-10 2026-03-11", real_snapshot());
    let period = days("2026-03-10", "2026-03-11");
    let report = Report {
        period,
        facts: facts(),
    };
    answer(&mut ui, Ok(report));
    ui.keys("d");
    let tomorrow = now() + SignedDuration::from_hours(24);
    let text = lines(&ui.buffer_at(tomorrow)).join("\n");
    assert!(text.contains("Today  Wed 11 March"), "{text}");
    assert!(
        text.contains("hadn't come yet when the report was made"),
        "{text}"
    );
}

/// Even if it brings the same.
#[test]
fn reading_it_again_on_that_day_says_what_was_found() {
    let period = days("2026-03-10", "2026-03-11");
    let report = Report {
        period,
        facts: facts(),
    };
    let mut ui = open(":report 2026-03-10 2026-03-11", real_snapshot());
    answer(&mut ui, Ok(report.clone()));
    ui.keys("d");
    let tomorrow = now() + SignedDuration::from_hours(24);
    ui.buffer_at(tomorrow);
    ui.keys("R");
    let (ask, at) = ui.looks_for(tomorrow).expect("a question");
    let answer = Ok(Box::new(Content::Report(Box::new(report))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    let text = lines(&ui.buffer_at(tomorrow)).join("\n");
    assert!(text.contains("Today  Wed 11 March"), "{text}");
    assert!(text.contains("Nothing was found."), "{text}");
}

#[test]
fn days_that_are_all_to_come_begin_with_the_first() {
    let mut ui = open(":report 2026-03-20 2026-03-22", real_snapshot());
    let period = days("2026-03-20", "2026-03-22");
    let report = Report {
        period,
        facts: Facts::default(),
    };
    answer(&mut ui, Ok(report));
    ui.keys("d");
    assert_shows(&ui, &["Fri 20 March", "hadn't come yet"]);
}

/// The engine of an older start can count in the zone from before a journey.
#[test]
fn days_of_another_time_zone_are_not_shown_as_whole() {
    let mut ui = open(":report", real_snapshot());
    let zone = TimeZone::fixed(Offset::constant(-5));
    let period = Period::of_days(date("2026-03-08"), date("2026-03-10"), &zone);
    let report = Report {
        period: period.expect("a period"),
        facts: facts(),
    };
    answer(&mut ui, Ok(report));
    assert_shows(&ui, &["Today", "Merged", "! Not everything could be read."]);
    let text = copied(&mut ui);
    assert!(text.contains("another time zone"), "{text}");
}

#[test]
fn a_day_stays_open_when_the_report_is_read_again() {
    let mut ui = showing(facts());
    ui.keys("hhR");
    answer(&mut ui, Ok(report(facts())));
    assert_shows(&ui, &["Sun 8 March"]);

    // And if it is gone, the newest one is there.
    ui.keys("R");
    let period = days("2026-03-10", "2026-03-10");
    let shorter = Report {
        period,
        facts: facts(),
    };
    answer(&mut ui, Ok(shorter));
    assert_shows(&ui, &["Today"]);
}

#[test]
fn a_single_day_has_no_page_for_all() {
    let mut ui = open(":report 2026-03-10", real_snapshot());
    let period = days("2026-03-10", "2026-03-10");
    answer(
        &mut ui,
        Ok(Report {
            period,
            facts: facts(),
        }),
    );
    assert_shows(&ui, &["Today"]);
    ui.keys("l");
    assert_shows(&ui, &["Today", "There is nothing later."]);
    ui.keys("d");
    assert_shows(&ui, &["Today", "This is the only day."]);
}

#[test]
fn typed_days_open_with_all_of_them() {
    let mut ui = open(":report 2026-03-08 2026-03-10", real_snapshot());
    answer(&mut ui, Ok(report(facts())));
    assert_shows(&ui, &["All 3 days"]);
}

#[test]
fn what_could_not_be_read_stands_above_the_list() {
    let mut ui = showing(with_gaps());
    assert_order(
        &ui,
        &[
            "! Not everything could be read.",
            "Could not be read",
            "Commits in shop/billing-api: GitHub took too long.",
            "What was done by agents and what by you: The log is damaged.",
            "PAY-142",
        ],
    );
    // A filter hides the reasons, but not that something is missing.
    ui.keys("/audit");
    ui.key(ENTER);
    assert_shows(&ui, &["! Not everything could be read.", "Audit log"]);
    assert!(!ui.shows("took too long"), "{}", ui.text());
}

#[test]
fn a_long_reason_can_be_read_to_its_end() {
    let why = format!("{} and this is the end.", "GitHub took too long".repeat(8));
    let gap = unread(Missing::Commits, None, &why);
    let ui = showing(Facts {
        unread: vec![gap],
        ..facts()
    });
    // The last words can stand in the next line.
    assert_shows(&ui, &["and this is", "the end."]);
}

#[test]
fn an_empty_day_with_a_gap_doesnt_look_like_a_free_day() {
    let mut ui = showing(with_gaps());
    ui.keys("h");
    assert_shows(
        &ui,
        &["Yesterday", "Nothing was found in what could be read."],
    );
    assert!(!ui.shows("Nothing was found.\n"), "{}", ui.text());
}

#[test]
fn enter_opens_the_story_or_the_pull_request() {
    let mut ui = showing(facts());
    go_to(&mut ui, "Merged");
    ui.key(ENTER);
    assert_shows(&ui, &["PAY-142", "Overview"]);
    ui.key(ESC);
    assert_shows(&ui, &["Today", "Merged"]);

    go_to(&mut ui, "Answered a comment");
    ui.key(ENTER);
    assert_shows(&ui, &["OLD-7 isn't on the board. Press o for its page."]);
}

#[test]
fn only_pages_of_jira_and_github_open_in_the_browser() {
    let page = |story: Option<&str>, link: &str| {
        let moved = Done::Moved(To::Status("Done".into()));
        let mut ui =
            Ui::with(App::new(KeyMap::default()).with_site(Some("shop.atlassian.net".into())));
        ui.app.on_message(same_version());
        receive(&mut ui, real_snapshot());
        ui.command(":report");
        let items = vec![item("2026-03-10T10:00:00Z", story, moved, link)];
        let facts = Facts {
            items,
            ..Facts::default()
        };
        answer(&mut ui, Ok(report(facts)));
        ui.keys("o")
    };
    let story = format!("{JIRA}/PAY-142");
    let commit = format!("{GITHUB}/commit/4f2a");
    for link in [&story, &commit] {
        let opened = page(Some("PAY-142"), link);
        assert_eq!(opened, [Effect::Browse(link.clone())]);
    }
    for link in [
        "https://evil.example/shop/pull/1",
        "http://github.com/shop/billing-api/pull/1",
        "https://github.com.evil.example/x",
        "https://me:secret@github.com/x",
        "https://github.com:8443/x",
        "javascript:alert(1)",
    ] {
        assert_eq!(page(Some("PAY-142"), link), [], "{link}");
    }
}

#[test]
fn the_demo_has_no_pages_to_open() {
    let mut ui = open(":report", snapshot());
    ui.app = App::new(KeyMap::default()).for_demo(true);
    ui.app.on_message(same_version());
    receive(&mut ui, snapshot());
    ui.command(":report");
    answer(&mut ui, Ok(report(facts())));
    assert_eq!(ui.keys("o"), []);
    assert_shows(&ui, &["What was done in the demo has no page."]);
}

#[test]
fn copying_takes_the_page_that_is_open() {
    let mut ui = showing(facts());
    let today = copied(&mut ui);
    assert!(today.starts_with("# 2026-03-10\n"), "{today}");
    assert!(today.contains("4f2a9c1"), "{today}");
    assert_shows(&ui, &["Copied 2026-03-10 as Markdown."]);

    ui.keys("/audit");
    ui.key(ENTER);
    assert_eq!(copied(&mut ui), today);
    assert_shows(&ui, &["The filter doesn't count for it."]);
    ui.key(ESC);
    ui.keys("d");
    let all = copied(&mut ui);
    assert!(all.starts_with("# 2026-03-08 to 2026-03-10\n"), "{all}");
}

#[test]
fn copying_keeps_the_choice_for_a_client() {
    let mut ui = showing(facts());
    ui.command(":report client");
    assert_shows(
        &ui,
        &["For a client: without agents, commit IDs and names of repos."],
    );
    for hidden in ["claude", "4f2a9c1", "shop/billing-api", "ran for"] {
        assert!(!ui.shows(hidden), "{hidden}\n{}", ui.text());
    }
    // Another day and a new reading change nothing about it.
    ui.keys("hlR");
    answer(&mut ui, Ok(report(facts())));
    let text = copied(&mut ui);
    for hidden in ["claude", "4f2a9c1", "shop/billing-api"] {
        assert!(!text.contains(hidden), "{hidden}\n{text}");
    }
    ui.command(":report");
    answer(&mut ui, Ok(report(facts())));
    assert_shows(&ui, &["For a client"]);

    // Whoever types it each week gets the same each week.
    ui.command(":report client");
    assert_shows(&ui, &["For a client"]);
    assert!(!copied(&mut ui).contains("4f2a9c1"));

    ui.command(":report full");
    assert!(!ui.shows("For a client"), "{}", ui.text());
    assert!(copied(&mut ui).contains("4f2a9c1"));
    ui.command(":report full");
    assert!(copied(&mut ui).contains("4f2a9c1"));
}

#[test]
fn copying_and_saving_say_that_it_is_for_a_client() {
    let mut ui = in_folder(showing(facts()));
    copied(&mut ui);
    assert!(!ui.shows("for a client"), "{}", ui.text());
    let file = written(&ui.command(":report save week.md"));
    ui.app.on_saved(file, Ok(SavedFile::Done));
    assert_shows(&ui, &["Saved /home/alex/work/week.md"]);
    assert!(!ui.shows("for a client"), "{}", ui.text());

    ui.command(":report client");
    copied(&mut ui);
    assert_shows(&ui, &["Copied 2026-03-10 as Markdown, for a client."]);
    let file = written(&ui.command(":report save week.md"));
    // What is on the screen meanwhile says nothing about the file.
    ui.command(":report full");
    ui.app.on_saved(file.clone(), Ok(SavedFile::Done));
    assert_shows(&ui, &["Saved for a client: /home/alex/work/week.md"]);

    ui.app.on_saved(file, Ok(SavedFile::IsThere(None)));
    let again = written(&ui.keys("y"));
    ui.app.on_saved(again, Ok(SavedFile::Done));
    assert_shows(&ui, &["Saved for a client: /home/alex/work/week.md"]);
}

#[test]
fn a_client_hears_nothing_of_gaps_about_agents() {
    let mut data = facts();
    data.unread = vec![unread(Missing::WhoDidIt, None, "The log is damaged.")];
    let mut ui = showing(data);
    assert_shows(&ui, &["Not everything could be read."]);
    ui.command(":report client");
    assert!(!ui.shows("could be read"), "{}", ui.text());
}

#[test]
fn a_client_gets_no_page_of_a_repo_either() {
    let mut ui = showing(facts());
    ui.command(":report client");
    go_to(&mut ui, "Merged");
    let app = std::mem::replace(&mut ui.app, App::new(KeyMap::default()));
    ui.app = app.with_site(Some("shop.atlassian.net".into()));
    assert_eq!(ui.keys("o"), [Effect::Browse(format!("{JIRA}/PAY-142"))]);
}

pub fn in_folder(mut ui: Ui) -> Ui {
    let app = std::mem::replace(&mut ui.app, App::new(KeyMap::default()));
    let folders = app.with_folders(Vec::new(), PathBuf::from("/home/alex"));
    ui.app = folders.with_folder(PathBuf::from("/home/alex/work"));
    ui
}

#[test]
fn a_report_is_saved_as_markdown_or_csv() {
    for (typed, path) in [
        (":report save week.md", "/home/alex/work/week.md"),
        (":report save My week.CSV", "/home/alex/work/My week.CSV"),
        (":report save ~/week.csv", "/home/alex/week.csv"),
        (":report save /tmp/week.md", "/tmp/week.md"),
        (":report save ../week.md", "/home/alex/work/../week.md"),
    ] {
        let mut ui = in_folder(showing(facts()));
        let file = written(&ui.command(typed));
        assert_eq!(file.path, PathBuf::from(path), "{typed}");
        assert!(!file.replaces);
        let is_csv = path.to_lowercase().ends_with(".csv");
        assert_eq!(file.text.starts_with('\u{feff}'), is_csv, "{typed}");
        let start = if is_csv { "day,story" } else { "# 2026-03-10" };
        let text = file.text.trim_start_matches('\u{feff}');
        assert!(text.starts_with(start), "{text}");

        ui.app.on_saved(file, Ok(SavedFile::Done));
        assert_shows(&ui, &[&format!("Saved {path}")]);
    }
}

#[test]
fn another_kind_of_file_is_refused() {
    for typed in [
        ":report save week",
        ":report save week.txt",
        ":report save .md",
        ":report save folder/",
        ":report save week.md/",
    ] {
        let mut ui = in_folder(showing(facts()));
        assert_eq!(ui.command(typed), [], "{typed}");
        assert_shows(&ui, &["The name has to end with .md or .csv"]);
    }
}

#[test]
fn a_name_is_offered_for_keys_and_the_mouse() {
    let mut ui = in_folder(showing(facts()));
    assert_eq!(ui.command(":report save"), []);
    assert_shows(
        &ui,
        &[
            "Save in /home/alex/work",
            "1  report-2026-03-10.md (text)",
            "2  report-2026-03-10.csv (table)",
        ],
    );
    let file = written(&ui.click("report-2026-03-10.csv"));
    let path = "/home/alex/work/report-2026-03-10.csv";
    assert_eq!(file.path, PathBuf::from(path));

    ui.keys("d");
    ui.command(":report client");
    ui.command(":report save");
    let file = written(&ui.keys("1"));
    let path = "/home/alex/work/report-2026-03-08-to-2026-03-10-client.md";
    assert_eq!(file.path, PathBuf::from(path));
}

#[test]
fn an_existing_file_is_asked_about() {
    let mut ui = in_folder(showing(facts()));
    let file = written(&ui.command(":report save week.md"));
    ui.app.on_saved(file.clone(), Ok(SavedFile::IsThere(None)));
    assert_shows(
        &ui,
        &["/home/alex/work/week.md is there already.", "Replace it?"],
    );
    assert_eq!(ui.keys("n"), []);
    assert_shows(&ui, &["The file stays as it was."]);

    ui.app.on_saved(file.clone(), Ok(SavedFile::IsThere(None)));
    let again = written(&ui.keys("y"));
    assert_eq!(
        again,
        NewFile {
            replaces: true,
            ..file
        }
    );
}

#[test]
fn a_folder_that_isnt_there_is_named() {
    let mut ui = in_folder(showing(facts()));
    let file = written(&ui.command(":report save old/week.md"));
    let why = "The folder /home/alex/work/old isn't there.";
    ui.app.on_saved(file, Err(why.into()));
    assert_shows(&ui, &[why]);
}

/// The user has to know which file gets the new text.
#[test]
fn the_question_names_the_file_behind_a_link() {
    let mut ui = in_folder(showing(facts()));
    let file = written(&ui.command(":report save week.md"));
    let behind = PathBuf::from("/srv/shared/week.md");
    ui.app
        .on_saved(file, Ok(SavedFile::IsThere(Some(behind.clone()))));
    assert_shows(
        &ui,
        &[
            "/home/alex/work/week.md is a link to",
            "/srv/shared/week.md.",
            "Replace that file?",
        ],
    );
    let again = written(&ui.keys("y"));
    assert_eq!((again.path, again.replaces), (behind, true));
}

/// Half a second is enough to lose it.
#[test]
fn closing_waits_for_a_file_that_is_being_saved() {
    let mut ui = in_folder(showing(facts()));
    let file = written(&ui.command(":report save week.md"));
    assert_eq!(ui.command(":q"), []);
    assert_shows(&ui, &["A file is still being saved. Quit anyway?"]);
    ui.keys("n");
    ui.app.on_saved(file, Ok(SavedFile::Done));
    assert!(ui.command(":q").contains(&Effect::Quit));
}

#[test]
fn nothing_is_saved_or_copied_before_the_report_is_there() {
    let mut ui = open(":report", real_snapshot());
    assert_eq!(ui.keys("y"), []);
    assert_shows(&ui, &["The report isn't here yet."]);
    for typed in [":report save", ":report save week.md"] {
        assert_eq!(ui.command(typed), [], "{typed}");
        assert_shows(&ui, &["The report isn't here yet."]);
    }
}

#[test]
fn elsewhere_the_commands_lead_to_the_report() {
    for typed in [
        ":report save",
        ":report save week.md",
        ":report client",
        ":report full",
    ] {
        let mut ui = in_folder(Ui::real());
        assert_eq!(ui.command(typed), [], "{typed}");
        assert_shows(&ui, &["Open the report first, with :report."]);
        ui.click(":report");
        assert_shows(&ui, &["The report isn't here yet."]);
        assert_eq!(asked(&mut ui), Some(sprint(42)));
    }
}

#[test]
fn a_narrow_window_still_shows_the_day() {
    let mut data = with_gaps();
    for story in &mut data.stories {
        story.title = Some("A very long title ".repeat(12));
    }
    let ui = showing(data);
    assert_eq!(ui.size, (80, 24));
    assert_shows(&ui, &["Today", "PAY-142", "Merged", "1h 30m of work"]);
}

#[test]
fn every_size_draws() {
    let mut data = with_gaps();
    for story in &mut data.stories {
        story.title = Some("日本語 👨‍👩‍👧‍👦 e\u{301}".repeat(9));
    }
    let mut ui = showing(data);
    for keys in ["", "h", "l", "l"] {
        ui.keys(keys);
        for width in (80..=170).step_by(7) {
            for height in [24, 25, 30, 45] {
                ui.size = (width, height);
                ui.buffer();
            }
        }
    }
}

#[test]
fn what_others_wrote_is_only_text() {
    let evil = "\u{1b}[31mred\u{202e}\nnext";
    let mut data = with_gaps();
    data.stories[0].title = Some(evil.into());
    data.stories[1].key = story_key(evil);
    data.items[4].story = Some(story_key(evil));
    data.unread[0].why = evil.into();
    data.unread[0].place = Some(evil.into());
    data.agent_time[0].agent = evil.into();
    for item in &mut data.items {
        item.who = Who::Agent(evil.into());
        if let Done::Merged { title, .. } = &mut item.done {
            *title = evil.into();
        }
    }
    let ui = showing(data);
    assert_shows(&ui, &["[31mred"]);
    assert!(
        !ui.shows("\u{1b}") && !ui.shows("\u{202e}"),
        "{}",
        ui.text()
    );
}

/// Its stories can have the same keys.
#[test]
fn another_account_doesnt_see_the_report() {
    let mut ui = showing(facts());
    let account = |site: &str| cruisectl::domain::JiraAccount {
        site: site.into(),
        email: "alex@shop.example".into(),
        board: BoardId::Jira(1),
    };
    let mut other = real_snapshot();
    other.account = Some(account("other.atlassian.net"));
    receive(&mut ui, other);
    assert!(!ui.shows("Merged"), "{}", ui.text());
    answer(&mut ui, Ok(report(facts())));

    let mut other = real_snapshot();
    other.account = Some(account("other.atlassian.net"));
    let me = other.github_me.as_mut().expect("a login");
    me.id = "U_somebody".into();
    receive(&mut ui, other);
    assert!(!ui.shows("Merged"), "{}", ui.text());
}

#[test]
fn the_tab_is_only_there_while_the_report_is_open() {
    let mut ui = Ui::real();
    assert!(!ui.lines()[0].contains("Report"));
    ui.command(":report");
    assert!(ui.lines()[0].contains("[Report]"));
    ui.command(":board");
    assert!(!ui.lines()[0].contains("[Report]"));

    // How old the board is still has its place.
    let old = Snapshot {
        synced_at: Some(now() - SignedDuration::from_mins(12)),
        ..real_snapshot()
    };
    let ui = open(":report", old);
    assert!(ui.hints().ends_with("! synced 12m ago"), "{}", ui.hints());
}

#[test]
fn a_report_asks_the_engine_for_nothing_else() {
    let mut ui = showing(facts());
    let sent = ui.app.on_tick(now());
    let is_look = |x: &Effect| matches!(x, Effect::Send(ToEngine::Look { .. }));
    assert!(!sent.iter().any(is_look), "{sent:?}");
}

/// The list can be open when the story under the cursor leaves the board.
#[test]
fn a_kind_of_file_still_counts_after_the_board_has_changed() {
    let mut ui = in_folder(showing(facts()));
    go_to(&mut ui, "Merged");
    ui.command(":report save");
    let mut data = real_snapshot();
    data.stories.clear();
    receive(&mut ui, data);

    written(&ui.click("report-2026-03-10.csv"));
}
