//! Hours that the user enters in the report.

use crossterm::event::KeyCode;
use cruisectl::domain::report::{Facts, Hours, HoursSource, Missing, Period, Report, Unread};
use cruisectl::domain::*;
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::{App, Effect, NewFile, SavedFile};
use cruisectl::ui::keymap::KeyMap;
use jiff::{SignedDuration, Timestamp};
use uuid::Uuid;

use super::lists::*;
use super::posts_support::{ID, answer, asked, dropped, page};
use super::report::{facts, report, showing};
use super::support::*;

const NOW: &str = "2026-03-10 13:00";
const UNCLEAR: &str = "2h of work, unclear whether Jira has it";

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
    ui.keys("d");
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
    assert_shows(&ui, &["Logged 1h", UNCLEAR]);
}

#[test]
fn an_unclear_answer_keeps_the_typed_hours_and_says_so() {
    let unclear = |ui: &Ui| {
        assert_shows(ui, &[UNCLEAR, "3h 30m of work"]);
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
    assert_shows(&ui, &[UNCLEAR]);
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
    receive(&mut ui, with_unsent("2h"));
    go_to(&mut ui, UNCLEAR);
    let (ask, request) = asked(&ui.keys("T"));
    assert_eq!(request, PostRequest::Open { id: ID });
    let mut page = form();
    (page.input.spent, page.is_kept, page.may_be_there) = ("2h".into(), true, true);
    answer(&mut ui, ask, PostAnswer::Page(Box::new(page)));
    assert!(!ui.shows("Only here"), "{}", ui.text());
    let ask = log(&mut ui);
    receive(&mut ui, real_snapshot());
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
    ui.keys("d");
    let file = saved(&mut ui);
    ui.app.on_saved(file, Ok(SavedFile::Done));
    assert!(!quits(&mut ui));
}

#[test]
fn all_days_in_a_file_have_the_hours_too() {
    let mut ui = showing(facts());
    keep(&mut ui, "2h");
    ui.keys("d");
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

/// The engine has this draft.
fn with_unsent(spent: &str) -> Snapshot {
    let mut data = real_snapshot();
    data.posts = vec![UnsentPost {
        id: ID,
        key: story_key("PAY-142"),
        kind: PostKind::Time,
        start: spent.into(),
        stage: PostStage::Missing,
        since: now(),
        is_on_disk: true,
    }];
    data
}

fn without_logged_time() -> Facts {
    let mut facts = facts();
    facts.hours.clear();
    facts.unread.push(Unread {
        what: Missing::Hours,
        place: None,
        why: "Jira took too long.".into(),
    });
    facts
}

fn draft_that_jira_may_have() -> PostPage {
    let mut page = form();
    (page.input.spent, page.is_kept, page.may_be_there) = ("2h".into(), true, true);
    page
}

fn lost() -> PostAnswer {
    PostAnswer::Failed("Jira's answer got lost.".into())
}

fn done(text: &str) -> PostAnswer {
    PostAnswer::Done(text.into())
}

/// 2h that stood in the report before, and whose answer got lost.
fn with_unclear_hours() -> Ui {
    let mut ui = showing(facts());
    lose_hours(&mut ui);
    ui
}

fn lose_hours(ui: &mut Ui) {
    ui.size = (120, 40);
    keep(ui, "2h");
    enter(ui, "of work, not logged", form());
    let ask = log(ui);
    answer(ui, ask, lost());
    receive(ui, with_unsent("2h"));
    assert_shows(ui, &[UNCLEAR, "3h 30m of work"]);
}

/// Opens the draft of the unclear hours.
#[track_caller]
fn open_unclear(ui: &mut Ui, reply: PostAnswer) {
    go_to(ui, UNCLEAR);
    let (ask, request) = asked(&ui.keys("T"));
    assert_eq!(request, PostRequest::Open { id: ID });
    answer(ui, ask, reply);
}

/// Logs these hours as an entry of its own.
fn log_new(ui: &mut Ui, number: u128, spent: &str) {
    let id = Uuid::from_u128(number);
    enter(ui, "Merged", PostPage { id, ..form() });
    ui.keys(spent);
    let ask = log_as(ui, id);
    answer(ui, ask, done("Logged."));
}

fn in_jira(minutes: u32) -> Facts {
    with(logged(minutes, "2026-03-10T13:00:00Z"))
}

/// The engine looks by itself, and then its draft is gone. A new form would log them twice.
#[test]
fn hours_that_jira_may_have_by_now_are_not_filled_in_again() {
    let mut ui = with_unclear_hours();
    receive(&mut ui, real_snapshot());
    go_to(&mut ui, UNCLEAR);
    assert_eq!(ui.keys("T"), []);
    assert_shows(
        &ui,
        &["2h on PAY-142: Jira has it by now, or it was thrown away. Read the report again"],
    );
    // One that was only slow comes back.
    receive(&mut ui, with_unsent("2h"));
    open_unclear(
        &mut ui,
        PostAnswer::Page(Box::new(draft_that_jira_may_have())),
    );
    ui.key(ESC);

    receive(&mut ui, real_snapshot());
    read_again(&mut ui, 1, facts());
    go_to(&mut ui, UNCLEAR);
    assert_eq!(ui.keys("T"), [], "the search of Jira can be late");
    read_again(&mut ui, 1, in_jira(120));
    assert!(!ui.shows("unclear"), "{}", ui.text());
    assert_shows(&ui, &["3h 30m of work"]);
}

/// So Jira never had them, and they are as before.
#[test]
fn hours_whose_draft_was_thrown_away_are_only_here_again() {
    let mut ui = with_unclear_hours();
    receive(&mut ui, real_snapshot());
    read_again(&mut ui, 3, facts());
    assert_shows(&ui, &["2h of work, not logged in Jira", "3h 30m of work"]);
    enter(&mut ui, "of work, not logged", form());
    assert_shows(&ui, &["Only here"]);

    // New snapshots change nothing about since when it is gone.
    let mut ui = with_unclear_hours();
    receive(&mut ui, real_snapshot());
    read_again(&mut ui, 1, facts());
    ui.buffer_at(now() + SignedDuration::from_mins(3));
    receive(&mut ui, real_snapshot());
    read_again(&mut ui, 4, facts());
    assert_shows(&ui, &["2h of work, not logged in Jira"]);

    // A report without logged time says nothing about them.
    let mut ui = with_unclear_hours();
    receive(&mut ui, real_snapshot());
    read_again(&mut ui, 3, without_logged_time());
    assert_shows(&ui, &[UNCLEAR]);
}

/// They were in no report before.
#[test]
fn lost_hours_that_were_never_shown_stay_out() {
    let mut ui = showing(facts());
    enter(&mut ui, "Merged", form());
    ui.keys("2h");
    let ask = log(&mut ui);
    answer(&mut ui, ask, lost());
    receive(&mut ui, with_unsent("2h"));
    receive(&mut ui, real_snapshot());
    read_again(&mut ui, 3, facts());
    assert!(!ui.shows("not logged"), "{}", ui.text());
    assert_shows(&ui, &["1h 30m of work"]);
}

/// Then a new one that looks the same is no longer taken for it.
#[test]
fn hours_that_were_deleted_in_jira_make_room_for_others() {
    let mut ui = showing(facts());
    ui.size = (120, 40);
    log_new(&mut ui, 6, "2h");
    read_again(&mut ui, 1, in_jira(120));
    read_again(&mut ui, 30, facts());
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    let ask = log(&mut ui);
    answer(&mut ui, ask, lost());
    assert_shows(&ui, &[UNCLEAR]);
    read_again(&mut ui, 31, in_jira(120));
    assert!(!ui.shows("unclear"), "{}", ui.text());
}

#[test]
fn a_question_that_nobody_agreed_to_leaves_the_entry_to_the_others() {
    let mut ui = with_unclear_hours();
    let id = Uuid::from_u128(6);
    enter(&mut ui, "Merged", PostPage { id, ..form() });
    ui.keys("2h");
    asked(&ui.ctrl('s'));
    ui.key(ESC);
    read_again(&mut ui, 1, in_jira(120));
    assert!(!ui.shows("unclear"), "{}", ui.text());
}

#[test]
fn hours_that_look_different_have_nothing_to_do_with_each_other() {
    let mut ui = showing(facts());
    log_new(&mut ui, 6, "2h");
    log_new(&mut ui, 7, "1h");
    let mut both = in_jira(120);
    both.hours.push(logged(60, "2026-03-10T15:00:00Z"));
    read_again(&mut ui, 1, both);
    assert_shows(&ui, &["4h 30m of work"]);
}

/// Nobody counted before the first ones were logged, and Jira had one already.
#[test]
fn the_newest_entry_is_taken_for_hours_that_nobody_counted() {
    let mut ui = showing(without_logged_time());
    ui.size = (120, 40);
    log_new(&mut ui, 6, "2h");
    read_again(&mut ui, 1, in_jira(120));
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    let ask = log(&mut ui);
    answer(&mut ui, ask, lost());
    let mut both = in_jira(120);
    both.hours.push(logged(120, "2026-03-10T14:00:00Z"));
    read_again(&mut ui, 1, both);
    assert_shows(&ui, &[UNCLEAR]);
}

/// The answer comes last, and it knows less than the report.
#[test]
fn hours_in_the_report_are_not_unclear_after_a_lost_answer() {
    let mut ui = showing(facts());
    ui.size = (120, 40);
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    let ask = log(&mut ui);
    ui.key(ESC);
    read_again(&mut ui, 1, in_jira(120));
    answer(&mut ui, ask, lost());
    assert!(!ui.shows("unclear"), "{}", ui.text());
    assert!(quits(&mut ui));
}

/// The report that is open doesn't have their new day, so nobody knows what Jira has there.
#[test]
fn an_entry_of_a_day_outside_of_the_report_makes_nothing_clear() {
    let mut ui = showing(facts());
    ui.size = (120, 40);
    let mut page = form();
    page.is_kept = true;
    page.input.started = "2026-02-10 09:00".into();
    page.input.spent = "1h 30m".into();
    enter(&mut ui, "Merged", page);
    ui.ctrl('o');
    ui.command(":report 2026-02-10");
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let day = "2026-02-10".parse().expect("a day");
    let period = Period::of_days(day, day, &jiff::tz::TimeZone::UTC).expect("a day");
    let empty = Report {
        period,
        facts: Facts::default(),
    };
    let answer_with = Ok(Box::new(Content::Report(Box::new(empty))));
    let answer_with = ToUi::Look {
        ask,
        at,
        answer: answer_with,
    };
    ui.app.on_message(answer_with);

    enter(&mut ui, "of work, not logged", form());
    ui.key(TAB);
    for _ in NOW.chars() {
        ui.key(KeyCode::Backspace);
    }
    ui.keys(NOW);
    let ask = log(&mut ui);
    answer(&mut ui, ask, lost());
    ui.command(":report");
    if let Some((ask, at)) = ui.looks_for(now() + SignedDuration::from_mins(5)) {
        let answer = Ok(Box::new(Content::Report(Box::new(report(facts())))));
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
    assert_shows(&ui, &["1h 30m of work, unclear", "3h of work"]);
}

/// The form stays open if the engine ends, and it doesn't know what became of its hours.
#[test]
fn an_open_form_knows_that_its_hours_were_sent() {
    let sent = |is_new: bool| {
        let mut ui = showing(facts());
        ui.size = (120, 40);
        if is_new {
            enter(&mut ui, "Merged", form());
            ui.keys("2h");
        } else {
            keep(&mut ui, "2h");
            enter(&mut ui, "of work, not logged", form());
        }
        log(&mut ui);
        ui.app.on_disconnect();
        ui.app.on_message(same_version());
        receive(&mut ui, with_unsent("2h"));
        assert!(!ui.shows("Only here"), "{}", ui.text());
        assert_eq!(ui.ctrl('o'), []);
        assert_shows(&ui, &["Time spent"]);
        ui
    };
    for is_new in [false, true] {
        let mut ui = sent(is_new);
        let (ask, _) = asked(&ui.ctrl('s'));
        receive(&mut ui, real_snapshot());
        answer(&mut ui, ask, done("Jira has it."));
        assert_shows(&ui, &["Logged 2h", "3h 30m of work"]);
        assert!(!ui.shows("unclear"), "{}", ui.text());
    }

    let mut ui = sent(false);
    ui.ctrl('x');
    assert_shows(&ui, &["Jira may have 2h on PAY-142 already"]);
    ui.keys("y");
    assert_shows(&ui, &["1h 30m of work"]);
    assert!(!ui.shows("unclear"), "{}", ui.text());

    let mut ui = sent(true);
    ui.key(ESC);
    assert_shows(&ui, &["1h 30m of work"]);
    assert!(!ui.shows("unclear"), "{}", ui.text());
}

/// Before the user has said yes, nothing was sent.
#[test]
fn a_question_that_got_lost_makes_nothing_unclear() {
    let mut ui = showing(facts());
    ui.size = (120, 40);
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    asked(&ui.ctrl('s'));
    ui.app.on_disconnect();
    ui.app.on_message(same_version());
    assert_shows(&ui, &["Only here"]);
    ui.key(ESC);
    assert_shows(&ui, &["2h of work, not logged in Jira"]);
}

#[test]
fn the_report_has_the_hours_that_jira_got() {
    let mut ui = with_unclear_hours();
    let page = PostAnswer::Page(Box::new(draft_that_jira_may_have()));
    open_unclear(&mut ui, page.clone());
    ui.keys(" 45m");
    let ask = log(&mut ui);
    receive(&mut ui, real_snapshot());
    answer(&mut ui, ask, done("Logged 2h 45m on PAY-142."));
    assert_shows(&ui, &["Logged 2h 45m", "4h 15m of work"]);
    assert!(!ui.shows("unclear"), "{}", ui.text());

    // The engine found the older ones, and the changed ones are still a draft.
    let mut ui = with_unclear_hours();
    open_unclear(&mut ui, page);
    ui.keys(" 45m");
    let (ask, _) = asked(&ui.ctrl('s'));
    receive(&mut ui, with_unsent("2h 45m"));
    answer(
        &mut ui,
        ask,
        done("What you changed since is kept on its own."),
    );
    assert_shows(&ui, &["Logged 2h", "3h 30m of work"]);
    assert!(!ui.shows("unclear"), "{}", ui.text());

    // The one that it found had other hours than those in the report.
    let mut ui = with_unclear_hours();
    let page = PostAnswer::Page(Box::new(draft_that_jira_may_have()));
    open_unclear(&mut ui, page);
    let (ask, _) = asked(&ui.ctrl('s'));
    answer(
        &mut ui,
        ask,
        done("What you changed since is kept on its own."),
    );
    assert_shows(&ui, &[UNCLEAR]);
}

/// The same draft, opened with another key or from the list of all drafts.
#[test]
fn every_way_to_the_draft_is_about_the_hours_in_the_report() {
    let mut ui = with_unclear_hours();
    enter(&mut ui, "Merged", draft_that_jira_may_have());
    let ask = log(&mut ui);
    receive(&mut ui, real_snapshot());
    answer(&mut ui, ask, done("Logged."));
    assert_shows(&ui, &["Logged 2h", "3h 30m of work"]);
    assert!(!ui.shows("unclear"), "{}", ui.text());
}

/// Another draft from before, which was never in the report.
#[test]
fn an_older_try_is_not_shown_with_the_new_time() {
    let mut ui = showing(facts());
    enter(&mut ui, "Merged", draft_that_jira_may_have());
    ui.keys(" 45m");
    let (ask, _) = asked(&ui.ctrl('s'));
    receive(&mut ui, with_unsent("2h 45m"));
    answer(
        &mut ui,
        ask,
        done("What you changed since is kept on its own."),
    );
    assert!(!ui.shows("Logged 2h"), "{}", ui.text());
    assert_shows(&ui, &["1h 30m of work"]);
}

#[test]
fn hours_that_look_the_same_dont_hide_unclear_ones() {
    let mut ui = with_unclear_hours();
    log_new(&mut ui, 6, "2h");
    assert_shows(&ui, &[UNCLEAR, "Logged 2h", "5h 30m of work"]);
    read_again(&mut ui, 30, in_jira(120));
    assert_shows(&ui, &[UNCLEAR, "Logged 2h", "5h 30m of work"]);
    let mut both = in_jira(120);
    both.hours.push(logged(120, "2026-03-10T14:00:00Z"));
    read_again(&mut ui, 31, both);
    assert!(!ui.shows("unclear"), "{}", ui.text());
    assert_shows(&ui, &["5h 30m of work"]);
}

/// The search of Jira has only the first so far.
#[test]
fn hours_that_were_logged_twice_count_twice() {
    let mut ui = showing(facts());
    log_new(&mut ui, 6, "2h");
    log_new(&mut ui, 7, "2h");
    assert_shows(&ui, &["5h 30m of work"]);
    read_again(&mut ui, 1, in_jira(120));
    assert_shows(&ui, &["5h 30m of work"]);
}

/// New ones that nobody has heard of either stay out of the report, but they are no proof.
#[test]
fn an_entry_that_can_be_of_other_lost_hours_makes_nothing_clear() {
    let mut ui = with_unclear_hours();
    let id = Uuid::from_u128(6);
    enter(&mut ui, "Merged", PostPage { id, ..form() });
    ui.keys("2h");
    let ask = log_as(&mut ui, id);
    answer(&mut ui, ask, lost());
    assert_shows(&ui, &["3h 30m of work"]);
    read_again(&mut ui, 30, in_jira(120));
    assert_shows(&ui, &[UNCLEAR, "5h 30m of work"]);
}

/// The form is closed, and the report comes before the answer.
#[test]
fn a_report_that_comes_before_the_answer_has_them_once() {
    let mut ui = showing(facts());
    enter(&mut ui, "Merged", form());
    ui.keys("2h");
    let ask = log(&mut ui);
    ui.key(ESC);
    read_again(&mut ui, 1, in_jira(120));
    answer(&mut ui, ask, done("Logged."));
    assert_shows(&ui, &["3h 30m of work"]);

    let mut ui = showing(facts());
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    let ask = log(&mut ui);
    ui.key(ESC);
    read_again(&mut ui, 1, in_jira(120));
    assert_shows(&ui, &["3h 30m of work"]);
    answer(&mut ui, ask, done("Logged."));
    assert_shows(&ui, &["3h 30m of work"]);
}

/// Without a number from before, an entry that looks the same can be an older one.
#[test]
fn an_older_entry_that_nobody_counted_makes_nothing_clear() {
    let unread = |what, place: Option<&str>| {
        let mut facts = facts();
        facts.hours.clear();
        facts.unread = vec![Unread {
            what,
            place: place.map(Into::into),
            why: "GitHub or Jira took too long.".into(),
        }];
        facts
    };
    for (facts_before, is_clear) in [
        (unread(Missing::Hours, None), false),
        (unread(Missing::Stories, None), false),
        (unread(Missing::Stories, Some("shop/pay")), true),
        (unread(Missing::Commits, None), true),
    ] {
        let mut ui = showing(facts_before);
        ui.size = (120, 40);
        keep(&mut ui, "1h 30m");
        enter(&mut ui, "of work, not logged", form());
        let ask = log(&mut ui);
        answer(&mut ui, ask, lost());
        read_again(&mut ui, 2, facts());
        assert_eq!(!ui.shows("unclear"), is_clear, "{}", ui.text());
    }

    // Once the draft is gone, one that looks the same is enough.
    let mut ui = showing(unread(Missing::Hours, None));
    ui.size = (120, 40);
    keep(&mut ui, "1h 30m");
    enter(&mut ui, "of work, not logged", form());
    let ask = log(&mut ui);
    answer(&mut ui, ask, lost());
    receive(&mut ui, real_snapshot());
    read_again(&mut ui, 3, facts());
    assert!(!ui.shows("unclear"), "{}", ui.text());
    assert!(!ui.shows("not logged"), "{}", ui.text());

    // The report that is open doesn't have the day.
    let mut ui = showing(facts());
    ui.size = (120, 40);
    let mut page = form();
    page.input.started = "2026-02-10 09:00".into();
    page.input.spent = "2h".into();
    page.is_kept = true;
    enter(&mut ui, "Merged", page);
    let ask = log(&mut ui);
    answer(&mut ui, ask, lost());
    assert!(quits(&mut ui), "they never were in the report");
}

/// Else an hour that Jira has just got would be missing.
#[test]
fn logged_hours_stay_if_jira_can_not_be_read() {
    let mut ui = showing(facts());
    ui.size = (120, 40);
    log_new(&mut ui, 6, "2h");
    read_again(&mut ui, 10, without_logged_time());
    assert_shows(&ui, &["Logged 2h"]);
}

/// Jira has the first ones by now, so the row is about the others.
#[test]
fn the_form_is_about_the_row_with_the_cursor() {
    let mut ui = with_unclear_hours();
    let id = Uuid::from_u128(6);
    enter(&mut ui, "Merged", PostPage { id, ..form() });
    ui.keys("2h");
    ui.ctrl('o');
    read_again(&mut ui, 61, in_jira(120));
    assert_shows(&ui, &["2h of work, not logged", "5h 30m of work"]);
    enter(&mut ui, "of work, not logged", form());
    ui.ctrl('x');
    ui.keys("y");
    assert!(!ui.shows("not logged"), "{}", ui.text());

    // Lost ones that aren't shown are no row.
    let mut ui = showing(facts());
    ui.size = (120, 40);
    let id = Uuid::from_u128(6);
    enter(&mut ui, "Merged", PostPage { id, ..form() });
    ui.keys("2h");
    let ask = log_as(&mut ui, id);
    answer(&mut ui, ask, lost());
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    let ask = log(&mut ui);
    answer(&mut ui, ask, lost());
    let mut data = with_unsent("2h");
    data.posts.push(UnsentPost {
        id,
        ..data.posts[0].clone()
    });
    receive(&mut ui, data);
    open_unclear(&mut ui, lost());

    // Of two that look the same, it is the second one.
    let mut ui = showing(facts());
    keep(&mut ui, "2h");
    keep(&mut ui, "2h");
    go_to(&mut ui, "of work, not logged");
    ui.keys("j");
    let (ask, _) = asked(&ui.keys("T"));
    answer(&mut ui, ask, PostAnswer::Page(Box::new(form())));
    ui.keys(" 5m");
    ui.ctrl('o');
    let first = ui.place_of("2h of work, not logged").1;
    assert!(first < ui.place_of("2h 5m of work, not logged").1);
}

/// All logged time was read, so nothing is missing in the report.
#[test]
fn unclear_hours_are_only_in_their_own_row() {
    let mut ui = with_unclear_hours();
    assert!(!ui.shows("could be read"), "{}", ui.text());
    let text = saved(&mut ui).text;
    assert!(
        text.contains("Time: 3h 30m (2h of it unclear whether Jira has it)"),
        "{text}"
    );
    ui.keys("h");
    assert!(!ui.shows("unclear"), "{}", ui.text());
    ui.keys("l");
    ui.command(":report client");
    assert_shows(&ui, &["2h of work", "3h 30m of work"]);
    let text = saved(&mut ui).text;
    for text in [ui.text(), text] {
        assert!(!text.contains("unclear"), "{text}");
        assert!(!text.contains("Not everything"), "{text}");
        assert!(!text.contains("ogged time"), "{text}");
    }
}

/// The engine finds them when it opens the draft.
#[test]
fn hours_that_are_found_when_the_form_opens_are_clear() {
    let mut ui = with_unclear_hours();
    go_to(&mut ui, UNCLEAR);
    let (ask, _) = asked(&ui.keys("T"));
    receive(&mut ui, real_snapshot());
    answer(&mut ui, ask, done("PAY-142 has your logged time."));
    assert!(!ui.shows("unclear"), "{}", ui.text());
    assert_shows(&ui, &["Logged 2h", "3h 30m of work"]);
}

#[test]
fn leaving_asks_only_about_hours_that_are_nowhere_else() {
    let mut ui = with_unclear_hours();
    assert!(!quits(&mut ui));
    ui.keys("n");
    read_again(&mut ui, 61, in_jira(120));
    assert!(quits(&mut ui));

    // A file has them, and sending them changes nothing about that.
    let mut ui = showing(facts());
    keep(&mut ui, "2h");
    let file = saved(&mut ui);
    ui.app.on_saved(file, Ok(SavedFile::Done));
    enter(&mut ui, "of work, not logged", form());
    let ask = log(&mut ui);
    answer(&mut ui, ask, lost());
    assert_shows(&ui, &[UNCLEAR]);
    assert!(quits(&mut ui));
}

#[test]
fn a_page_without_stories_says_where_to_enter_hours() {
    let mut ui = showing(facts());
    ui.keys("h");
    assert_eq!(ui.keys("T"), []);
    assert_shows(&ui, &["Go to one on another day, press T there"]);

    let mut ui = open(":report", real_snapshot());
    assert_eq!(ui.keys("T"), []);
    assert_shows(&ui, &["The report isn't here yet."]);
    assert!(!ui.shows("no story on this page"), "{}", ui.text());
}

/// Messages name the keys that the user has chosen.
#[test]
fn hours_name_the_keys_of_the_user() {
    let own = [("log_time", ["alt+y", "T"]), ("reload", ["alt+u", "R"])];
    let own = own.map(|(name, keys)| (name.to_string(), keys.map(String::from).to_vec()));
    let keymap = KeyMap::with(&own.into()).expect("valid keys");
    let mut ui = Ui::with(App::new(keymap));
    ui.app.on_message(same_version());
    receive(&mut ui, real_snapshot());
    ui.command(":report");
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let answer = Ok(Box::new(Content::Report(Box::new(report(facts())))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    ui.keys("h");
    ui.keys("T");
    assert_shows(&ui, &["press Alt+y there"]);

    ui.keys("l");
    lose_hours(&mut ui);
    receive(&mut ui, real_snapshot());
    go_to(&mut ui, UNCLEAR);
    ui.keys("T");
    assert_shows(&ui, &["with Alt+u."]);
}

/// Jira can take a while to answer, and a second form would log them twice.
#[test]
fn hours_on_their_way_open_no_second_form() {
    let mut ui = showing(facts());
    ui.size = (120, 40);
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    let ask = log(&mut ui);
    ui.key(ESC);
    go_to(&mut ui, "of work, not logged");
    assert_eq!(ui.keys("T"), []);
    assert_shows(&ui, &["This is on its way to Jira."]);

    // Other hours have nothing to do with them.
    let id = Uuid::from_u128(7);
    enter(&mut ui, "Merged", PostPage { id, ..form() });
    ui.keys("1h");
    ui.ctrl('o');
    enter(&mut ui, " 1h of work, not logged", form());
    ui.ctrl('x');
    ui.keys("y");
    let id = Uuid::from_u128(6);
    enter(&mut ui, "Merged", PostPage { id, ..form() });
    ui.key(ESC);
    answer(&mut ui, ask, lost());
    receive(&mut ui, with_unsent("2h"));

    // The same if they are sent once more.
    open_unclear(
        &mut ui,
        PostAnswer::Page(Box::new(draft_that_jira_may_have())),
    );
    log(&mut ui);
    ui.key(ESC);
    go_to(&mut ui, UNCLEAR);
    assert_eq!(ui.keys("T"), []);
    assert_shows(&ui, &["This is on its way to Jira."]);
}

/// The user hasn't agreed to anything yet, so nothing is on its way.
#[test]
fn hours_before_the_question_can_be_opened_again() {
    let mut ui = showing(facts());
    ui.size = (120, 40);
    keep(&mut ui, "2h");
    enter(&mut ui, "of work, not logged", form());
    asked(&ui.ctrl('s'));
    ui.key(ESC);
    enter(&mut ui, "of work, not logged", form());
    assert_shows(&ui, &["Time spent"]);
}

#[test]
fn taking_out_unclear_hours_says_that_jira_may_have_them() {
    let mut ui = with_unclear_hours();
    let page = || PostAnswer::Page(Box::new(draft_that_jira_may_have()));
    open_unclear(&mut ui, page());
    ui.ctrl('x');
    assert_shows(
        &ui,
        &["Jira may have 2h on PAY-142 already", "out of the report"],
    );
    dropped(&ui.keys("y"));
    assert_shows(&ui, &["1h 30m of work"]);
    assert!(!ui.shows("unclear"), "{}", ui.text());

    // Those that were in no report can't be taken out of it.
    let mut ui = showing(facts());
    ui.size = (120, 40);
    enter(&mut ui, "Merged", form());
    ui.keys("2h");
    let ask = log(&mut ui);
    answer(&mut ui, ask, lost());
    receive(&mut ui, with_unsent("2h"));
    enter(&mut ui, "Merged", draft_that_jira_may_have());
    ui.ctrl('x');
    assert_shows(&ui, &["Jira may have this already"]);
    assert!(!ui.shows("out of the report"), "{}", ui.text());
}

/// The form can be older than what is known now.
#[test]
fn throwing_a_sent_text_away_says_that_jira_may_have_it() {
    let mut ui = showing(facts());
    ui.size = (120, 40);
    enter(&mut ui, "Merged", form());
    ui.keys("2h");
    log(&mut ui);
    ui.app.on_disconnect();
    ui.app.on_message(same_version());
    receive(&mut ui, with_unsent("2h"));
    ui.ctrl('x');
    assert_shows(&ui, &["Jira may have this already"]);
}

/// A client reads the same in all of these rows.
#[test]
fn the_row_with_the_cursor_counts_for_a_client_too() {
    let of_client = |row: usize| {
        let mut ui = showing(facts());
        ui.size = (120, 40);
        log_new(&mut ui, 6, "2h");
        keep(&mut ui, "2h");
        ui.command(":report client");
        go_to(&mut ui, " 2h of work");
        for _ in 0..row {
            ui.keys("j");
        }
        let (ask, _) = asked(&ui.keys("T"));
        answer(&mut ui, ask, PostAnswer::Page(Box::new(form())));
        super::posts_support::typed(&ui.ctrl('s')).input.spent
    };
    let mut both = [of_client(0), of_client(1)];
    both.sort();
    assert_eq!(both, ["", "2h"], "only one of them is the user's");
}

/// The engine goes on with the old draft, whatever row the form was opened in.
#[test]
fn hours_that_another_row_finds_are_clear() {
    let mut ui = with_unclear_hours();
    // Other drafts can go at the same time, and they have nothing to do with it.
    let mut data = with_unsent("2h");
    let draft = data.posts[0].clone();
    data.posts.push(UnsentPost {
        id: Uuid::from_u128(6),
        kind: PostKind::Comment,
        ..draft.clone()
    });
    data.posts.push(UnsentPost {
        id: Uuid::from_u128(7),
        key: story_key("OLD-7"),
        ..draft
    });
    receive(&mut ui, data);
    go_to(&mut ui, "Merged");
    let (ask, _) = asked(&ui.keys("T"));
    receive(&mut ui, real_snapshot());
    answer(&mut ui, ask, done("PAY-142 has your logged time."));
    assert!(!ui.shows("unclear"), "{}", ui.text());
    assert_shows(&ui, &["Logged 2h", "3h 30m of work"]);

    // An answer with a form has found nothing.
    let mut ui = with_unclear_hours();
    go_to(&mut ui, "Merged");
    let (ask, _) = asked(&ui.keys("T"));
    receive(&mut ui, real_snapshot());
    answer(&mut ui, ask, PostAnswer::Page(Box::new(form())));
    ui.key(ESC);
    assert_shows(&ui, &[UNCLEAR]);
}

/// The oldest one is found, and nobody says which one that is.
#[test]
fn of_two_drafts_only_the_one_that_is_gone_was_found() {
    let other = Uuid::from_u128(6);
    let two = || {
        let mut ui = with_unclear_hours();
        enter(
            &mut ui,
            "Merged",
            PostPage {
                id: other,
                ..form()
            },
        );
        ui.keys("1h");
        ui.ctrl('o');
        enter(
            &mut ui,
            "1h of work, not logged",
            PostPage {
                id: other,
                ..form()
            },
        );
        let ask = log_as(&mut ui, other);
        answer(&mut ui, ask, lost());
        let mut data = with_unsent("2h");
        let post = UnsentPost {
            id: other,
            ..data.posts[0].clone()
        };
        data.posts.push(post);
        receive(&mut ui, data);
        assert_shows(&ui, &[UNCLEAR, "1h of work, unclear"]);
        go_to(&mut ui, "Merged");
        let (ask, _) = asked(&ui.keys("T"));
        (ui, ask)
    };
    let (mut ui, ask) = two();
    let mut data = with_unsent("1h");
    data.posts[0].id = other;
    receive(&mut ui, data);
    answer(&mut ui, ask, done("PAY-142 has your logged time."));
    assert_shows(&ui, &["Logged 2h", "1h of work, unclear"]);

    // Somebody has thrown the other one away meanwhile, so it could be either.
    let (mut ui, ask) = two();
    receive(&mut ui, real_snapshot());
    answer(&mut ui, ask, done("PAY-142 has your logged time."));
    assert_shows(&ui, &[UNCLEAR, "1h of work, unclear"]);
}

/// Jira has the time, and the new words are a draft of their own.
#[test]
fn hours_with_another_comment_are_found_too() {
    let mut ui = with_unclear_hours();
    let page = PostAnswer::Page(Box::new(draft_that_jira_may_have()));
    open_unclear(&mut ui, page);
    ui.key(TAB);
    ui.key(TAB);
    ui.keys("Pair work");
    let (ask, _) = asked(&ui.ctrl('s'));
    receive(&mut ui, with_unsent("2h"));
    answer(
        &mut ui,
        ask,
        done("PAY-142 has your logged time. What you changed since is kept on its own."),
    );
    assert!(!ui.shows("unclear"), "{}", ui.text());
    assert_shows(&ui, &["Logged 2h", "3h 30m of work"]);
}

/// Reading it again would change nothing, so the user decides.
#[test]
fn hours_that_no_report_can_clear_up_can_be_taken_out() {
    let mut ui = with_unclear_hours();
    receive(&mut ui, real_snapshot());
    read_again(&mut ui, 1, without_logged_time());
    go_to(&mut ui, UNCLEAR);
    assert_eq!(ui.keys("T"), []);
    assert_shows(&ui, &["Read the report again"]);

    read_again(&mut ui, 10, without_logged_time());
    go_to(&mut ui, UNCLEAR);
    assert_eq!(ui.keys("T"), []);
    assert_shows(
        &ui,
        &["the report can't tell", "Take it out of the report?"],
    );
    ui.keys("n");
    assert_shows(&ui, &[UNCLEAR]);
    ui.keys("T");
    assert_eq!(ui.keys("y"), []);
    assert!(!ui.shows("unclear"), "{}", ui.text());
}
