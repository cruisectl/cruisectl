//! Hours that the user enters in the report.

use cruisectl::domain::report::{Facts, Hours, HoursSource};
use cruisectl::domain::*;
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::{Effect, NewFile, SavedFile};
use jiff::{SignedDuration, Timestamp};
use uuid::Uuid;

use super::lists::*;
use super::posts_support::{ID, answer, asked, dropped, page};
use super::report::{facts, report, showing};
use super::support::*;

const NOW: &str = "2026-03-10 13:00";

fn form() -> PostPage {
    let mut page = page(PostKind::Time);
    page.input.started = NOW.into();
    page
}

/// Opens the form for the row with this text.
#[track_caller]
fn enter(ui: &mut Ui, row: &str, page: PostPage) {
    go_to(ui, row);
    let (ask, request) = asked(&ui.keys("T"));
    let kind = PostKind::Time;
    let key = page.key.clone();
    assert_eq!(request, PostRequest::Start { key, kind });
    answer(ui, ask, PostAnswer::Page(Box::new(page)));
}

/// Types this time and keeps it in the report.
fn keep(ui: &mut Ui, spent: &str) {
    enter(ui, "Merged", form());
    ui.keys(spent);
    dropped(&ui.ctrl('o'));
}

/// Says yes to the question of the engine, and gives the number of the last request.
fn log(ui: &mut Ui) -> u64 {
    log_as(ui, ID)
}

fn log_as(ui: &mut Ui, id: Uuid) -> u64 {
    let (ask, request) = asked(&ui.ctrl('s'));
    assert!(matches!(request, PostRequest::Send { agreed: None, .. }));
    let agree = super::posts_support::AGREE;
    let question = PostAnswer::Ask {
        id,
        question: "Log 2h on PAY-142?".into(),
        agree,
        audience: None,
    };
    answer(ui, ask, question);
    let (ask, request) = asked(&ui.keys("y"));
    let is_agreed =
        matches!(request, PostRequest::Send { agreed: Some(number), .. } if number == agree);
    assert!(is_agreed);
    ask
}

fn logged(minutes: u32, at: &str) -> Hours {
    Hours {
        story: story_key("PAY-142"),
        day: cruisectl::domain::report::Day::At(at.parse().expect("a time")),
        minutes,
        source: HoursSource::Jira,
    }
}

fn with(hours: Hours) -> Facts {
    let mut facts = facts();
    facts.hours.push(hours);
    facts
}

/// Reads the report again so many minutes later.
#[track_caller]
fn read_again(ui: &mut Ui, minutes: i64, facts: Facts) {
    ui.keys("R");
    let at: Timestamp = now() + SignedDuration::from_mins(minutes);
    let (ask, at) = ui.looks_for(at).expect("a question");
    let answer = Ok(Box::new(Content::Report(Box::new(report(facts)))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
}

fn quits(ui: &mut Ui) -> bool {
    ui.command(":q").contains(&Effect::Quit)
}

fn saved(ui: &mut Ui) -> NewFile {
    match &ui.command(":report save week.md")[..] {
        [Effect::Save(file)] => (**file).clone(),
        other => panic!("{other:?}"),
    }
}

/// Nobody guesses how long something took.
#[test]
fn the_time_is_never_filled_in() {
    let mut ui = showing(facts());
    enter(&mut ui, "Merged", form());
    let input = super::posts_support::typed(&ui.ctrl('s')).input;
    assert_eq!(input.spent, "");
}

#[test]
fn the_day_of_the_page_is_filled_in() {
    let mut ui = showing(facts());
    ui.keys("hh");
    enter(&mut ui, "In Review", form());
    assert_shows(&ui, &["Log time on PAY-142", "2026-03-08 13:00"]);
    ui.key(ESC);

    // With all days on the page, the row has the day.
    ui.key(TAB);
    enter(&mut ui, "In Review", form());
    assert_shows(&ui, &["2026-03-08 13:00"]);
}

#[test]
fn a_story_that_is_not_on_the_board_gets_hours_too() {
    let mut ui = showing(facts());
    let mut page = form();
    page.key = story_key("OLD-7");
    ui.size = (160, 40);
    go_to(&mut ui, "Answered");
    assert_shows(&ui, &["Enter hours"]);
    enter(&mut ui, "Answered", page);
    ui.keys("45m");
    ui.ctrl('o');
    assert_shows(&ui, &["45m of work, not logged in Jira", "2h 15m of work"]);
}

#[test]
fn what_has_no_story_gets_no_hours() {
    let mut ui = showing(facts());
    go_to(&mut ui, "Audit log endpoint");
    assert_eq!(ui.keys("T"), []);
    assert_shows(&ui, &["Go to a story first"]);
}

#[test]
fn typed_hours_are_marked_as_typed() {
    let mut ui = showing(facts());
    keep(&mut ui, "2h");
    assert!(!ui.shows("Time spent"), "{}", ui.text());
    assert_shows(
        &ui,
        &[
            "2h of work, not logged in Jira",
            "3h 30m of work",
            "Added 2h on PAY-142 for 10 March 2026.",
        ],
    );
    assert!(saved(&mut ui).text.contains("2h of it not logged in Jira"));

    // The page of another day doesn't have them.
    ui.keys("h");
    assert!(!ui.shows("not logged"), "{}", ui.text());
}

/// The form tells it before, and so do its buttons.
#[test]
fn the_form_has_two_ends() {
    for size in [(80, 24), (120, 40)] {
        let mut ui = showing(facts());
        ui.size = size;
        enter(&mut ui, "Merged", form());
        assert_shows(&ui, &["Ctrl+s Log it", "Ctrl+o Only here", "Esc Close"]);
        assert_shows(&ui, &["Jira doesn't get it then"]);
        ui.keys("1h");
        ui.click("Ctrl+o");
        assert_shows(&ui, &["1h of work, not logged in Jira"]);
        assert!(!ui.shows("doesn't have that day"), "{}", ui.text());
    }
}

/// Elsewhere there is no report that could have them.
#[test]
fn outside_of_the_report_the_form_has_one_end() {
    let mut ui = super::posts_support::form_with(form());
    assert!(!ui.shows("Only here"), "{}", ui.text());
    ui.keys("1h");
    assert_eq!(ui.ctrl('o'), []);
    assert_shows(&ui, &["Time spent"]);
}

#[test]
fn a_mistake_is_said_in_the_form() {
    let mut ui = showing(facts());
    enter(&mut ui, "Merged", form());
    assert_eq!(ui.ctrl('o'), []);
    assert_shows(&ui, &["Say how long it took, such as 1h 30m."]);
    ui.keys("soon");
    assert_eq!(ui.ctrl('o'), []);
    assert_shows(&ui, &["\"soon\" is no time."]);

    let mut ui = showing(facts());
    let mut page = form();
    page.input.started = "yesterday".into();
    enter(&mut ui, "Merged", page);
    ui.keys("1h");
    ui.key(TAB);
    ui.keys("x");
    assert_eq!(ui.ctrl('o'), []);
    assert_shows(&ui, &["is no day and time"]);
}

#[test]
fn nothing_is_logged_without_the_question() {
    let mut ui = showing(facts());
    enter(&mut ui, "Merged", form());
    ui.keys("2h");
    let sent = |effects: &[Effect]| {
        let is_send = |effect: &&Effect| match effect {
            Effect::Send(ToEngine::Post { request, .. }) => {
                matches!(**request, PostRequest::Send { .. })
            }
            _ => false,
        };
        effects.iter().filter(is_send).count()
    };
    assert_eq!(sent(&ui.ctrl('o')), 0);

    enter(&mut ui, "of work, not logged", form());
    let (_, request) = asked(&ui.ctrl('s'));
    assert!(matches!(request, PostRequest::Send { agreed: None, .. }));
}

/// The form has what was typed, and the new hours take the place of the old ones.
#[test]
fn typed_hours_can_be_changed_and_taken_out() {
    let mut ui = showing(facts());
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    assert_shows(&ui, &["2h", NOW]);
    ui.keys(" 15m");
    ui.ctrl('o');
    assert_shows(&ui, &["2h 15m of work, not logged", "3h 45m of work"]);

    enter(&mut ui, "of work, not logged", form());
    ui.ctrl('x');
    assert_shows(&ui, &["Take 2h 15m on PAY-142 out of the report?"]);
    ui.keys("n");
    assert_shows(&ui, &["Time spent"]);
    ui.ctrl('x');
    ui.keys("y");
    assert!(!ui.shows("not logged"), "{}", ui.text());
    assert!(!ui.shows("Time spent"), "{}", ui.text());
    assert_shows(&ui, &["1h 30m of work"]);
}

#[test]
fn logged_hours_count_once() {
    let mut ui = showing(facts());
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    let ask = log(&mut ui);
    answer(
        &mut ui,
        ask,
        PostAnswer::Done("Logged 2h on PAY-142.".into()),
    );
    assert!(!ui.shows("not logged"), "{}", ui.text());
    assert_shows(&ui, &["Logged 2h", "3h 30m of work"]);

    // The search of Jira can be behind for a moment.
    read_again(&mut ui, 1, facts());
    assert_shows(&ui, &["3h 30m of work"]);
    let entry = || with(logged(120, "2026-03-10T13:00:00Z"));
    read_again(&mut ui, 2, entry());
    assert_shows(&ui, &["3h 30m of work"]);
    // Somebody has deleted it there.
    read_again(&mut ui, 30, facts());
    assert_shows(&ui, &["1h 30m of work"]);
}

/// One that looks the same was there before.
#[test]
fn an_older_entry_is_not_taken_for_the_new_one() {
    let mut ui = showing(facts());
    keep(&mut ui, "1h 30m");
    enter(&mut ui, "of work, not logged", form());
    let ask = log(&mut ui);
    answer(&mut ui, ask, PostAnswer::Done("Logged.".into()));
    assert_shows(&ui, &["3h of work"]);
    read_again(&mut ui, 1, facts());
    assert_shows(&ui, &["3h of work"]);
    read_again(&mut ui, 1, with(logged(90, "2026-03-10T13:00:00Z")));
    assert_shows(&ui, &["3h of work"]);
}

/// Whoever logs time at once doesn't have to read the report again.
#[test]
fn what_is_logged_from_the_report_is_in_it() {
    let mut ui = showing(facts());
    enter(&mut ui, "Merged", form());
    ui.keys("2h");
    let ask = log(&mut ui);
    answer(
        &mut ui,
        ask,
        PostAnswer::Done("Logged 2h on PAY-142.".into()),
    );
    assert_shows(&ui, &["Logged 2h", "3h 30m of work"]);
    assert!(quits(&mut ui));

    // More time is another entry, so nothing of the last one is filled in.
    enter(&mut ui, "Logged 2h", form());
    assert_eq!(super::posts_support::typed(&ui.ctrl('s')).input.spent, "");
}

/// Else hours would be missing, because Jira has others.
#[test]
fn other_entries_are_not_taken_for_the_new_one() {
    let others = |change: fn(&mut Hours)| {
        let mut hours = logged(120, "2026-03-10T13:00:00Z");
        change(&mut hours);
        with(hours)
    };
    let of_another_story = others(|hours| hours.story = story_key("OLD-7"));
    let of_another_day = logged(120, "2026-03-08T13:00:00Z");
    for (facts_now, sum) in [
        (of_another_story, "5h 30m of work"),
        (with(logged(60, "2026-03-10T13:00:00Z")), "4h 30m of work"),
        (with(of_another_day), "3h 30m of work"),
    ] {
        let mut ui = showing(facts());
        enter(&mut ui, "Merged", form());
        ui.keys("2h");
        let ask = log(&mut ui);
        answer(&mut ui, ask, PostAnswer::Done("Logged.".into()));
        read_again(&mut ui, 1, facts_now);
        assert_shows(&ui, &[sum]);
    }
}

/// They were never in the report, and the form that was sent stays with those not sent.
#[test]
fn an_unclear_answer_puts_nothing_new_into_the_report() {
    let mut ui = showing(facts());
    enter(&mut ui, "Merged", form());
    ui.keys("2h");
    let ask = log(&mut ui);
    answer(&mut ui, ask, PostAnswer::Failed("It got lost.".into()));
    ui.key(ESC);
    assert_shows(&ui, &["1h 30m of work"]);
    assert!(!ui.shows("not logged"), "{}", ui.text());
}

#[test]
fn an_answer_about_other_hours_makes_nothing_clear() {
    let mut ui = showing(facts());
    ui.size = (120, 40);
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    let ask = log(&mut ui);
    answer(&mut ui, ask, PostAnswer::Failed("It got lost.".into()));
    ui.key(ESC);

    let id = Uuid::from_u128(6);
    enter(&mut ui, "Merged", PostPage { id, ..form() });
    ui.keys("1h");
    let ask = log_as(&mut ui, id);
    answer(&mut ui, ask, PostAnswer::Done("Logged.".into()));
    assert_shows(&ui, &["Logged 1h", "It's unclear whether Jira has 2h"]);
}

#[test]
fn an_unclear_answer_keeps_the_typed_hours_and_says_so() {
    let unclear = |ui: &Ui| {
        assert_shows(
            ui,
            &[
                "It's unclear whether Jira has 2h on PAY-142",
                "2h of work, not logged in Jira",
                "3h 30m of work",
            ],
        );
    };
    let mut ui = showing(facts());
    ui.size = (120, 40);
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    let ask = log(&mut ui);
    answer(
        &mut ui,
        ask,
        PostAnswer::Failed("Jira's answer got lost.".into()),
    );
    unclear(&ui);
    assert!(!quits(&mut ui));
    ui.keys("n");

    read_again(&mut ui, 60, facts());
    unclear(&ui);
    // Jira had it after all.
    read_again(&mut ui, 61, with(logged(120, "2026-03-10T13:00:00Z")));
    assert!(!ui.shows("unclear"), "{}", ui.text());
    assert!(!ui.shows("not logged"), "{}", ui.text());
    assert_shows(&ui, &["3h 30m of work"]);
}

#[test]
fn hours_on_their_way_are_unclear_if_the_engine_ends() {
    let mut ui = showing(facts());
    ui.size = (120, 40);
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    log(&mut ui);
    ui.app.on_disconnect();
    ui.app.on_message(same_version());
    ui.key(ESC);
    assert_shows(&ui, &["It's unclear whether Jira has 2h on PAY-142"]);
}

/// The engine still looks for it, and its form knows more than a new one.
#[test]
fn unclear_hours_open_the_form_that_was_sent() {
    let mut ui = showing(facts());
    ui.size = (120, 40);
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    let ask = log(&mut ui);
    answer(
        &mut ui,
        ask,
        PostAnswer::Failed("Jira's answer got lost.".into()),
    );
    let mut data = real_snapshot();
    data.posts = vec![UnsentPost {
        id: ID,
        key: story_key("PAY-142"),
        kind: PostKind::Time,
        start: "2h".into(),
        stage: PostStage::Missing,
        since: now(),
        is_on_disk: true,
    }];
    receive(&mut ui, data);
    go_to(&mut ui, "of work, not logged");
    let (ask, request) = asked(&ui.keys("T"));
    assert_eq!(request, PostRequest::Open { id: ID });
    let mut page = form();
    (page.input.spent, page.is_kept, page.may_be_there) = ("2h".into(), true, true);
    answer(&mut ui, ask, PostAnswer::Page(Box::new(page)));
    assert!(!ui.shows("Only here"), "{}", ui.text());
    let ask = log(&mut ui);
    answer(
        &mut ui,
        ask,
        PostAnswer::Done("Logged 2h on PAY-142.".into()),
    );
    assert!(!ui.shows("unclear"), "{}", ui.text());
    assert_shows(&ui, &["Logged 2h", "3h 30m of work"]);
}

/// It was never sent, so it is as before.
#[test]
fn hours_that_jira_refuses_stay_typed() {
    let mut ui = showing(facts());
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    let ask = log(&mut ui);
    let why = "Jira refused it.".into();
    answer(&mut ui, ask, PostAnswer::NotSent { id: ID, why });
    assert_shows(&ui, &["Jira refused it."]);
    ui.key(ESC);
    assert_shows(&ui, &["2h of work, not logged in Jira"]);
    assert!(!ui.shows("unclear"), "{}", ui.text());
}

/// A draft from before can be about another day.
#[test]
fn a_draft_from_before_is_not_filled_in() {
    let draft = |started: &str| {
        let mut page = form();
        page.is_kept = true;
        page.input.spent = "4h".into();
        page.input.started = started.into();
        page
    };
    let mut ui = showing(facts());
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", draft("2026-03-08 09:00"));
    assert_shows(&ui, &["4h", "2026-03-08 09:00", "You began this before"]);
    ui.ctrl('o');
    // It is no change of the hours of today.
    assert_shows(&ui, &["2h of work, not logged"]);
    ui.keys("hh");
    assert_shows(&ui, &["4h of work, not logged"]);

    ui.keys("ll");
    enter(&mut ui, "of work, not logged", draft(NOW));
    ui.ctrl('o');
    assert_shows(&ui, &["4h of work, not logged", "5h 30m of work"]);
}

/// Jira may have it, so it can't count only here.
#[test]
fn a_draft_that_jira_may_have_is_not_kept_here() {
    let mut ui = showing(facts());
    let mut page = form();
    (page.is_kept, page.may_be_there) = (true, true);
    page.input.spent = "2h".into();
    enter(&mut ui, "Merged", page);
    assert!(!ui.shows("Only here"), "{}", ui.text());
    assert_eq!(ui.ctrl('o'), []);
    assert_shows(&ui, &["Time spent"]);
}

#[test]
fn a_day_outside_of_the_report_is_said() {
    let mut ui = showing(facts());
    let mut page = form();
    page.is_kept = true;
    page.input.spent = "2h".into();
    page.input.started = "2026-02-10 09:00".into();
    enter(&mut ui, "Merged", page);
    ui.ctrl('o');
    assert_shows(
        &ui,
        &["Added 2h on PAY-142 for 10 February 2026. This report doesn't have that day."],
    );
    assert!(!quits(&mut ui));
    ui.keys("n");

    // All days of the report don't have it either.
    ui.key(TAB);
    let file = saved(&mut ui);
    ui.app.on_saved(file, Ok(SavedFile::Done));
    assert!(!quits(&mut ui));
}

#[test]
fn all_days_in_a_file_have_the_hours_too() {
    let mut ui = showing(facts());
    keep(&mut ui, "2h");
    ui.key(TAB);
    let file = saved(&mut ui);
    assert!(file.text.contains("2h"), "{}", file.text);
    ui.app.on_saved(file, Ok(SavedFile::Done));
    assert!(quits(&mut ui));
}

#[test]
fn leaving_with_typed_hours_asks() {
    let mut ui = showing(facts());
    assert!(quits(&mut ui));
    // Each story is named once.
    keep(&mut ui, "1h");
    keep(&mut ui, "1h");
    assert!(!quits(&mut ui));
    assert_shows(
        &ui,
        &["Your hours for PAY-142 are in no file yet.", "Quit anyway?"],
    );
    ui.keys("n");
    assert_eq!(ui.command(":connect"), []);
    assert_shows(&ui, &["Your hours for PAY-142 are in no file yet."]);
    ui.keys("n");

    // A page without them saves nothing of them.
    ui.keys("h");
    let file = saved(&mut ui);
    ui.app.on_saved(file, Ok(SavedFile::Done));
    assert!(!quits(&mut ui));
    ui.keys("n");
    ui.keys("l");
    let file = saved(&mut ui);
    ui.app
        .on_saved(file.clone(), Err("The disk is full.".into()));
    assert!(!quits(&mut ui));
    ui.keys("n");
    ui.app.on_saved(file, Ok(SavedFile::Done));
    assert!(quits(&mut ui));

    // They aren't the ones in the file any more.
    enter(&mut ui, "of work, not logged", form());
    ui.keys(" 5m");
    ui.ctrl('o');
    assert!(!quits(&mut ui));
}

#[test]
fn a_window_without_room_warns_too() {
    let mut ui = showing(facts());
    keep(&mut ui, "2h");
    ui.size = (20, 5);
    assert!(!quits(&mut ui));
    assert!(quits(&mut ui));
}

/// They live as long as the window, whatever is read or shown meanwhile.
#[test]
fn typed_hours_stay_with_every_report() {
    let mut ui = showing(facts());
    keep(&mut ui, "2h");
    read_again(&mut ui, 60, facts());
    assert_shows(&ui, &["2h of work, not logged", "3h 30m of work"]);
    let mut other = real_snapshot();
    other.github_me.as_mut().expect("a login").id = "U_somebody".into();
    receive(&mut ui, other);
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let answer = Ok(Box::new(Content::Report(Box::new(
        report(Facts::default()),
    ))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert_shows(
        &ui,
        &["PAY-142  Retry failed webhooks", "2h of work, not logged"],
    );
}

/// The other one can have stories with the same keys.
#[test]
fn another_account_gets_no_hours() {
    let mut ui = showing(facts());
    keep(&mut ui, "2h");
    let mut other = real_snapshot();
    other.account = Some(JiraAccount {
        site: "other.atlassian.net".into(),
        email: "alex@shop.example".into(),
        board: BoardId::Jira(1),
    });
    receive(&mut ui, other);
    assert_shows(
        &ui,
        &["The login changed, so your hours in the report are gone."],
    );
    assert!(quits(&mut ui));
}

#[test]
fn another_account_without_hours_hears_nothing_of_them() {
    let mut ui = showing(facts());
    enter(&mut ui, "Merged", form());
    ui.keys("2h");
    let ask = log(&mut ui);
    let mut other = real_snapshot();
    other.account = Some(JiraAccount {
        site: "other.atlassian.net".into(),
        email: "alex@shop.example".into(),
        board: BoardId::Jira(1),
    });
    receive(&mut ui, other);
    assert!(!ui.shows("your hours"), "{}", ui.text());
    // The answer is for the account from before.
    answer(&mut ui, ask, PostAnswer::Done("Logged.".into()));
    ui.command(":report");
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let answer = Ok(Box::new(Content::Report(Box::new(report(facts())))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert_shows(&ui, &["1h 30m of work"]);
    assert!(!ui.shows("Logged 2h"), "{}", ui.text());
}

/// The question goes to the terminal, and the key comes from Jira.
#[test]
fn keys_are_made_safe() {
    let key = || StoryKey("OLD\u{202e}-7".into());
    let mut strange = facts();
    strange.stories[1].key = key();
    strange.items[4].story = Some(key());
    let mut ui = showing(strange);
    let mut page = form();
    page.key = key();
    enter(&mut ui, "Answered", page);
    ui.keys("2h");
    ui.ctrl('o');
    assert_shows(&ui, &["Added 2h on OLD-7 for 10 March 2026."]);
    assert!(!quits(&mut ui));
    assert_shows(&ui, &["Your hours for OLD-7 are in no file yet."]);
}

#[test]
fn without_the_engine_the_form_stays() {
    let mut ui = showing(facts());
    enter(&mut ui, "Merged", form());
    ui.keys("2h");
    ui.app.on_disconnect();
    assert_eq!(ui.ctrl('o'), []);
    assert_shows(&ui, &["Time spent"]);
}

#[test]
fn a_client_reads_no_word_about_jira() {
    let mut ui = showing(facts());
    keep(&mut ui, "2h");
    ui.command(":report client");
    assert_shows(&ui, &["2h of work", "3h 30m of work"]);
    assert!(!ui.shows("not logged"), "{}", ui.text());
}
