//! News of the engine where they could lead to the wrong place, hide something or come too
//! late.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use cruisectl::domain::work::Phase;
use cruisectl::domain::*;
use cruisectl::protocol::ToUi;

use super::detail_support::{detail, open_tab, pr, pr_in, session_in, two_prs, with};
use super::news::*;
use super::split_support::Split;
use super::support::*;
use super::terminal_support::Running;
use super::works_support::{asks_about_tests, id};
use super::{new_story_support, posts_support};

/// Draws it this many seconds after the first look.
fn look(ui: &Ui, seconds: u64) {
    ui.buffer_at(after(seconds));
}

fn key_at(ui: &mut Ui, seconds: u64, letter: char) {
    let event = KeyEvent::from(KeyCode::Char(letter));
    ui.app.on_key(event, after(seconds));
}

/// It was new 4 seconds after the first look, so it has to stay for a key one second later,
/// and goes with one after another 3 seconds.
#[track_caller]
fn has_its_full_time(mut ui: Ui, text: &str) {
    look(&ui, 4);
    key_at(&mut ui, 5, 'j');
    says(&ui, text);
    look(&ui, 5);
    key_at(&mut ui, 9, 'j');
    let bottom = ui.bottom();
    assert!(!bottom.contains(text), "{bottom}");
}

#[test]
fn while_the_user_types_in_a_program_the_news_say_how_to_get_out_first() {
    let mut open = Running::typing("$ ", (100, 24));
    let ui = &mut open.ui;
    tell(ui, AGENT);
    tell(ui, COMMENT);
    let expected = " PAY-142: claude has finished. Press Ctrl+q and then gm to open it. (1 more)";
    assert_eq!(ui.bottom(), expected);

    // These keys lead there, also if the next message is there by then.
    ui.app.on_key(way_out(), after(LATER));
    says(ui, COMMENT);
    key_later(ui, KeyCode::Char('g'));
    key_later(ui, KeyCode::Char('m'));
    let told = format!("{:?}", ui.app.on_tick(now()));
    assert!(told.contains(&session().to_string()), "{told}");
    says(ui, COMMENT);
}

fn way_out() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL)
}

/// The next message says how to open it, and that is what its keys do.
#[track_caller]
fn the_pipelines_open_with(ui: &mut Ui, seconds: u64, keys: &str) {
    tell(ui, RED);
    ui.buffer_at(after(seconds));
    says(ui, RED);
    for letter in keys.chars() {
        key_at(ui, seconds, letter);
    }
    assert!(!ui.shows("Reviewers"), "{}", ui.text());
    is_silent(ui);
    tell(ui, RED);
    is_silent(ui);
}

#[test]
fn news_that_came_after_the_user_left_a_program_open_and_not_older_ones() {
    // It went while they typed.
    let mut open = Running::typing("$ ", (100, 24));
    let ui = &mut open.ui;
    tell(ui, COMMENT);
    key_later(ui, KeyCode::Char('x'));
    is_silent(ui);
    ui.app.on_key(way_out(), after(LATER + 1));
    the_pipelines_open_with(ui, 60, "gm");

    // And also at once.
    let mut open = Running::typing("$ ", (100, 24));
    let ui = &mut open.ui;
    tell(ui, COMMENT);
    key_later(ui, KeyCode::Char('x'));
    ui.app.on_key(way_out(), after(LATER + 1));
    the_pipelines_open_with(ui, LATER + 2, "gm");

    // It went with the way out, but that is long ago.
    let mut open = Running::typing("$ ", (100, 24));
    let ui = &mut open.ui;
    tell(ui, COMMENT);
    ui.buffer();
    ui.app.on_key(way_out(), after(LATER));
    is_silent(ui);
    the_pipelines_open_with(ui, 600, "gm");
}

#[test]
fn news_that_came_after_the_menu_opened_open_and_not_older_ones() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    key_later(&mut ui, KeyCode::Char('j'));
    key_at(&mut ui, 60, ' ');
    is_silent(&ui);
    for letter in "open the last news".chars() {
        key_at(&mut ui, 61, letter);
    }
    tell(&mut ui, RED);
    says(&ui, RED);
    ui.app.on_key(KeyEvent::from(ENTER), after(62));
    assert!(!ui.shows("Reviewers"), "{}", ui.text());
    is_silent(&ui);
    tell(&mut ui, RED);
    is_silent(&ui);
}

#[test]
fn news_that_came_between_the_two_keys_can_be_opened_again() {
    for has_seen_another in [false, true] {
        let mut ui = Ui::real();
        if has_seen_another {
            tell(&mut ui, COMMENT);
            key_later(&mut ui, KeyCode::Char('j'));
        }
        ui.keys("g");
        tell(&mut ui, RED);
        says(&ui, RED);
        ui.keys("m");
        is_silent(&ui);

        ui.command(":board");
        ui.keys("gm");
        // Whoever looks at the pipelines doesn't hear of them.
        tell(&mut ui, RED);
        is_silent(&ui);
        assert!(!ui.shows("Reviewers"), "{}", ui.text());
    }
}

#[test]
fn a_click_in_the_menu_opens_the_news_that_was_there_before_it() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    tell(&mut ui, RED);
    key_later(&mut ui, KeyCode::Char(' '));
    ui.keys("open the last news");
    says(&ui, RED);
    let place = ui.place_of("Open the last news");
    ui.blind_mouse(LEFT, place, LATER * 1000);
    assert!(ui.shows("Reviewers"), "{}", ui.text());
    says(&ui, RED);
}

#[test]
fn what_is_settled_on_the_way_out_of_a_program_does_not_change_what_the_keys_open() {
    let mut open = Running::typing("$ ", (100, 24));
    let ui = &mut open.ui;
    tell(ui, COMMENT);
    tell(ui, AGENT);
    ui.buffer();
    ui.app.on_key(way_out(), after(LATER));
    says(ui, AGENT);
    receive(
        ui,
        with(|s| session_in(s, 142).state = SessionState::Working),
    );
    is_silent(ui);
    key_later(ui, KeyCode::Char('g'));
    key_later(ui, KeyCode::Char('m'));
    assert!(ui.shows("Reviewers"), "{}", ui.text());
}

#[test]
fn the_open_agent_of_a_story_is_no_news_whichever_pull_request_was_read_before() {
    let asks = [("PAY-142", Phase::Checking, Some(asks_about_tests()))];
    let mut ui = detail(showing_works(two_prs(), &asks), pr(77));
    let about = Cause {
        from: Caller::Work(id(1)),
        why: Reason::Asks,
    };
    let text = "PAY-142: claude asks you";
    let tell_of_work = |ui: &mut Ui| tell_of(ui, text, snapshot().account, Some(about.clone()));
    ui.keys("5");
    tell_of_work(&mut ui);
    says(&ui, text);
    ui.keys("3");
    assert_eq!(open_tab(&ui), "3 Agent");
    ui.app.on_tick(now());
    tell_of_work(&mut ui);
    let bottom = ui.bottom();
    assert!(!bottom.contains(text), "{bottom}");
}

#[test]
fn in_a_form_the_news_promise_nothing_and_go_with_a_key_after_a_while() {
    let mut ui = posts_support::form();
    tell(&mut ui, AGENT);
    assert_eq!(ui.bottom(), " PAY-142: claude has finished.");
    ui.keys("a");
    says(&ui, AGENT);
    key_later(&mut ui, KeyCode::Char('b'));
    is_silent(&ui);
    assert!(ui.shows("ab"), "{}", ui.text());
}

#[test]
fn the_advice_how_to_send_comes_before_the_news() {
    const ADVICE: &str = "If Zellij keeps Ctrl+s for itself, press F2.";
    let mut ui = new_story_support::form();
    let app = std::mem::replace(&mut ui.app, Ui::fresh().app);
    ui.app = app.in_zellij(true);
    tell(&mut ui, AGENT);
    assert!(ui.shows(ADVICE), "{}", ui.text());
    key_later(&mut ui, ESC);
    says(&ui, AGENT);
}

#[test]
fn news_lead_to_the_tab_that_shows_what_they_are_about() {
    let mut ui = Ui::showing(failing());
    tell(&mut ui, COMMENT);
    ui.keys("gm");
    assert!(ui.shows("Reviewers"), "{}", ui.text());

    // Nothing on this tab says that.
    tell(&mut ui, RED_PR);
    says(&ui, RED_PR);
    ui.keys("gm");
    assert!(!ui.shows("Reviewers"), "{}", ui.text());
    assert!(ui.shows("failed"), "{}", ui.text());

    tell(&mut ui, RED_PR);
    is_silent(&ui);
    tell(&mut ui, COMMENT);
    says(&ui, COMMENT);

    // One of a colleague shows what to review.
    tell(&mut ui, REVIEW);
    key_later(&mut ui, KeyCode::Char('j'));
    ui.keys("gm");
    assert!(ui.shows("PAY-129"), "{}", ui.text());
    assert!(ui.shows("4 Changes"), "{}", ui.text());
    tell(&mut ui, REVIEW);
    is_silent(&ui);
}

#[test]
fn a_stopped_engine_counts_more_than_its_news() {
    let mut ui = Ui::real();
    tell(&mut ui, AGENT);
    tell(&mut ui, COMMENT);
    says(&ui, AGENT);
    ui.app.on_message(ToUi::Bye);
    says(&ui, "The engine stopped. Press r to restart it.");
    key_later(&mut ui, KeyCode::Char('j'));
    says(&ui, "The engine stopped.");

    // They wait for the next one.
    ui.app.on_message(same_version());
    receive(&mut ui, real_snapshot());
    has_its_full_time(ui, AGENT);
}

#[test]
fn a_double_click_opens_only_the_news_that_the_user_saw() {
    // An agent opens in a pane, and the others on a page.
    for first in [COMMENT, AGENT] {
        let mut ui = Ui::real();
        tell(&mut ui, first);
        tell(&mut ui, RED);
        ui.double_click(first);
        assert!(!ui.shows("Nightly e2e"), "{}", ui.text());
        says(&ui, RED);

        ui.click(RED);
        assert!(ui.shows("Nightly e2e"), "{}", ui.text());
    }
}

#[test]
fn whoever_mutes_hears_of_nothing_more() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    tell(&mut ui, RED);
    says(&ui, COMMENT);
    let muted = Snapshot {
        mute: Mute::On,
        ..real_snapshot()
    };
    receive(&mut ui, muted);
    is_silent(&ui);
    // One that was on its way.
    tell(&mut ui, AGENT);
    is_silent(&ui);

    ui.keys("gm");
    assert!(ui.shows("Reviewers"), "{}", ui.text());
}

/// A shell on the left with the focus, and on the right what these news are about.
fn beside(text: &str) -> Split {
    let shells = super::split_support::with_shells(1).shells;
    let mut ui = Ui::showing(Snapshot {
        shells,
        ..failing()
    });
    ui.size = (160, 45);
    let mut split = Split::of(ui);
    split.open("alpha");
    split.write("alpha", "here is alpha");
    split.list_beside('v');
    tell(&mut split.ui, text);
    split.keys("gm");
    split.window("h");
    is_silent(&split.ui);
    split
}

#[test]
fn a_story_in_another_pane_is_open_too() {
    let mut split = beside(COMMENT);
    assert!(split.ui.shows("Reviewers"), "{}", split.ui.text());
    tell(&mut split.ui, COMMENT);
    is_silent(&split.ui);

    // Its other tab is shown in the same pane.
    tell(&mut split.ui, RED_PR);
    says(&split.ui, RED_PR);
    split.keys("gm");
    assert!(split.ui.shows("here is alpha"), "{}", split.ui.text());
    assert!(!split.ui.shows("Reviewers"), "{}", split.ui.text());
    tell(&mut split.ui, RED_PR);
    is_silent(&split.ui);
    // It has the focus now, so its keys work.
    split.keys("5");
    assert!(split.ui.shows("Reviewers"), "{}", split.ui.text());
}

#[test]
fn an_agent_in_another_pane_gets_the_focus_and_no_second_pane() {
    let mut split = beside(AGENT);
    split.ui.app.on_focus(false);
    tell(&mut split.ui, AGENT);
    says(&split.ui, AGENT);
    split.ui.app.on_focus(true);
    split.keys("gm");
    assert!(split.ui.shows("here is alpha"), "{}", split.ui.text());
    split.window("q");
    assert!(split.is_open("alpha"), "{}", split.ui.text());
    assert!(split.ui.shows("here is alpha"), "{}", split.ui.text());
}

#[test]
fn news_that_wait_go_when_the_user_gets_there_without_them() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    tell(&mut ui, RED);
    ui.command(":pipelines");
    ui.app.on_tick(now());
    says(&ui, COMMENT);
    let bottom = ui.bottom();
    assert!(!bottom.contains("more"), "{bottom}");

    // The keys are still for what the user read last.
    ui.keys("gm");
    assert!(ui.shows("Reviewers"), "{}", ui.text());
}

#[test]
fn what_the_user_read_last_opens_also_if_they_go_to_the_next_one_by_themselves() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    tell(&mut ui, RED);
    look(&ui, 0);
    let place = ui.place_of("Pipelines");
    ui.blind_mouse(LEFT, place, LATER * 1000);
    ui.app.on_tick(now());
    is_silent(&ui);
    ui.keys("gm");
    assert!(ui.shows("Reviewers"), "{}", ui.text());
}

#[test]
fn a_pull_request_can_call_for_two_reasons() {
    let mut ui = Ui::showing(failing());
    tell(&mut ui, COMMENT);
    tell(&mut ui, RED_PR);
    tell(&mut ui, RED_PR);
    says(&ui, COMMENT);
    says(&ui, "(1 more)");
    key_later(&mut ui, KeyCode::Char('j'));
    says(&ui, RED_PR);
}

#[test]
fn what_is_settled_is_no_news_any_more() {
    let working = || {
        with(|s| {
            session_in(s, 142).state = SessionState::Working;
            s.demo = false;
        })
    };
    let mut ui = Ui::real();
    tell(&mut ui, AGENT);
    tell(&mut ui, COMMENT);
    says(&ui, AGENT);
    receive(&mut ui, working());
    has_its_full_time(ui, COMMENT);

    // A window that was behind hears of it afterwards.
    let mut ui = Ui::showing(working());
    tell(&mut ui, AGENT);
    is_silent(&ui);

    // The user has read it and presses its keys in this moment.
    let mut ui = Ui::real();
    tell(&mut ui, AGENT);
    says(&ui, AGENT);
    receive(&mut ui, working());
    is_silent(&ui);
    ui.keys("gm");
    let told = format!("{:?}", ui.app.on_tick(now()));
    assert!(told.contains(&session().to_string()), "{told}");
}

#[test]
fn what_is_settled_between_two_keys_does_not_change_what_they_open() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    tell(&mut ui, AGENT);
    key_later(&mut ui, KeyCode::Char('g'));
    says(&ui, AGENT);
    receive(
        &mut ui,
        with(|s| session_in(s, 142).state = SessionState::Working),
    );
    is_silent(&ui);
    ui.keys("m");
    assert!(ui.shows("Reviewers"), "{}", ui.text());
}

#[test]
fn news_about_many_go_when_nothing_calls_any_more() {
    let mut ui = Ui::real();
    tell_of(&mut ui, "4 things need you", snapshot().account, None);
    says(&ui, "4 things need you. Press gm to see them.");
    let rest = with(|s| {
        s.sessions.clear();
        s.runs.clear();
    });
    receive(&mut ui, rest.clone());
    says(&ui, "4 things need you");
    receive(
        &mut ui,
        Snapshot {
            prs: Vec::new(),
            ..rest
        },
    );
    is_silent(&ui);
}

#[test]
fn a_message_has_its_full_time_after_the_one_before_it_was_opened() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    tell(&mut ui, RED);
    look(&ui, 0);
    key_at(&mut ui, 1, 'g');
    key_at(&mut ui, 1, 'm');
    has_its_full_time(ui, RED);
}

#[test]
fn a_message_has_its_full_time_after_the_one_before_it_went() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    tell(&mut ui, RED);
    look(&ui, 0);
    key_at(&mut ui, 4, 'j');
    has_its_full_time(ui, RED);
}

#[test]
fn a_newer_message_has_its_full_time_in_the_place_of_an_older_one() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    look(&ui, 0);
    tell(&mut ui, COMMENT);
    has_its_full_time(ui, COMMENT);
}

#[test]
fn the_message_about_many_has_its_full_time() {
    let mut ui = Ui::real();
    for text in [AGENT, COMMENT, REVIEW] {
        tell(&mut ui, text);
    }
    look(&ui, 0);
    tell(&mut ui, RED);
    has_its_full_time(ui, "More than 3 things need you");
}

#[test]
fn a_message_has_its_full_time_after_a_prompt_has_covered_it() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    look(&ui, 0);
    key_at(&mut ui, 1, ':');
    look(&ui, 2);
    ui.app.on_key(KeyEvent::from(ESC), after(3));
    has_its_full_time(ui, COMMENT);
}

#[test]
fn a_message_has_its_full_time_after_a_question_has_covered_it() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    look(&ui, 0);
    key_at(&mut ui, 1, 'q');
    says(&ui, "quit");
    look(&ui, 2);
    key_at(&mut ui, 3, 'j');
    has_its_full_time(ui, COMMENT);
}

#[test]
fn news_do_not_stay_for_hours_if_the_clock_goes_back() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    look(&ui, 3600);
    key_at(&mut ui, 5, 'j');
    is_silent(&ui);
}

#[test]
fn news_go_with_a_click_after_a_while() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    let place = ui.place_of("Needs you");
    ui.blind_mouse(LEFT, place, 1000);
    says(&ui, COMMENT);
    ui.blind_mouse(LEFT, place, LATER * 1000);
    is_silent(&ui);

    let mut open = Running::open("here it runs", (80, 24));
    tell(&mut open.ui, COMMENT);
    let place = open.ui.place_of("here it runs");
    open.ui.blind_mouse(LEFT, place, 1000);
    says(&open.ui, COMMENT);
    open.ui.blind_mouse(LEFT, place, LATER * 1000);
    is_silent(&open.ui);
}

#[test]
fn a_comment_that_was_answered_elsewhere_is_no_news() {
    let mut ui = Ui::real();
    tell(&mut ui, COMMENT);
    let answered = with(|s| {
        let remarks = pr_in(s, 85).remarks.as_mut().expect("known remarks");
        for remark in remarks {
            remark.open = false;
        }
    });
    receive(&mut ui, answered);
    is_silent(&ui);
}
