//! What the chosen repo lacks, on the form before an agent starts.

use crossterm::event::KeyCode;
use cruisectl::domain::repo_check::{RepoPage, RepoPointState};
use cruisectl::domain::work::TestsEnd;
use cruisectl::domain::{AgentAnswer, Cleanliness, Content, MergeState, Subject};
use cruisectl::protocol::{ActionOutcome, ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use jiff::SignedDuration;

use super::repos_runs::{after, last_run};
use super::starting::*;
use super::support::*;

/// Its page asks GitHub about more.
const WITH_PULL_REQUEST: &str = "PAY-142";
const SAYS_WHAT_TO_DO: &str = ":repos says what to do.";

fn page_of(repo: &str) -> RepoPage {
    let at = Subject::Repo(repo.into());
    match wait(cruisectl::demo::ports(now()).github.look(&at)) {
        Ok(Content::Repo(page)) => *page,
        other => panic!("{other:?}"),
    }
}

/// The form asks about its repo, and gets the page of the demo after this change.
#[track_caller]
fn tell(ui: &mut Ui, repo: &str, change: impl Fn(&mut RepoPage)) {
    let (ask, at) = ui.looks_for(now()).expect("a question");
    assert_eq!(at, Subject::Repo(repo.into()));
    let mut page = page_of(repo);
    change(&mut page);
    let answer = Ok(Box::new(Content::Repo(Box::new(page))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
}

/// The gaps take a row that was empty, and all others stay as they were.
#[track_caller]
fn assert_same_but_for_an_empty_row(before: &[String], after: &[String]) {
    assert_eq!(before.len(), after.len());
    let changed: Vec<_> = before.iter().zip(after).filter(|(x, y)| x != y).collect();
    let [(before, after)] = changed[..] else {
        panic!("{changed:#?}");
    };
    assert_eq!(before.trim_matches([' ', '\u{2502}']), "");
    assert!(after.contains(SAYS_WHAT_TO_DO), "{after}");
}

#[test]
fn the_form_says_what_the_chosen_repo_lacks() {
    let mut ui = form();
    tell(&mut ui, "shop/billing-api", |_| {});
    assert!(ui.shows("1 gap. :repos says"), "{}", ui.text());

    // The other repo has gaps of its own, and until they are known, nobody names any.
    ui.key(KeyCode::Right);
    assert!(!ui.shows(SAYS_WHAT_TO_DO), "{}", ui.text());
    tell(&mut ui, "shop/web-shop", |_| {});
    assert!(ui.shows("3 gaps, 2 not read. :repos"), "{}", ui.text());
}

#[test]
fn gaps_never_stop_a_start() {
    // Before the answer.
    let mut ui = form();
    assert!(ui.looks_for(now()).is_some());
    starts(&ui.ctrl('s'));
    // After it.
    let mut ui = form();
    tell(&mut ui, "shop/billing-api", |_| {});
    starts(&ui.ctrl('s'));
    // And if nobody could check it.
    let mut ui = form();
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let answer = Err("The disk is full.".into());
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert!(!ui.shows("The disk is full."), "{}", ui.text());
    starts(&ui.ctrl('s'));
}

/// The answer can come right before a click.
#[test]
fn the_gaps_move_nothing_on_the_form() {
    for size in [(80, 24), (160, 45)] {
        let mut ui = form();
        ui.size = size;
        let before = ui.lines();
        tell(&mut ui, "shop/billing-api", |_| {});
        assert_same_but_for_an_empty_row(&before, &ui.lines());
    }
}

/// What the user agrees to needs the room more.
#[test]
fn without_room_the_form_leaves_the_gaps_out() {
    let mut are_shown = Vec::new();
    for length in (100..800).step_by(66) {
        let mut long = offer(STORY);
        long.repos.truncate(1);
        long.repos[0].branch = Ok(format!("feat/{STORY}-{}-end", "x".repeat(length)));
        let mut ui = with_form(long);
        ui.size = (80, 24);
        let before = ui.lines();
        let can_start = ui.shows("Ctrl+s Start");
        tell(&mut ui, "shop/billing-api", |_| {});
        let is_shown = ui.shows(SAYS_WHAT_TO_DO);
        if is_shown {
            assert_same_but_for_an_empty_row(&before, &ui.lines());
        } else {
            assert_eq!(ui.lines(), before);
        }
        are_shown.push((is_shown, can_start));
    }
    // With room, without it, and where nobody can agree to all of it.
    are_shown.dedup();
    assert_eq!(are_shown, [(true, true), (false, true), (false, false)]);
}

#[test]
fn a_repo_without_a_gap_says_nothing() {
    let mut ui = form();
    let before = ui.text();
    tell(&mut ui, "shop/billing-api", |page| {
        for point in &mut page.points {
            point.state = RepoPointState::Hint;
        }
        page.runs.last = None;
        // Some logins may never read the rules, and nobody can do something about it.
        page.points[0].state = RepoPointState::NotRead("Nobody knows.".into());
    });
    assert_eq!(ui.text(), before);
}

/// A commit on the main branch makes each result an old one, and repairs nothing by that.
#[test]
fn tests_that_failed_are_named_until_they_pass() {
    const FAILED: &str = "The tests didn't pass in the last run. :repos says what to do.";
    for (last, is_old, text) in [
        (last_run(None, Some(TestsEnd::Code(1))), true, Some(FAILED)),
        (last_run(Some(TestsEnd::TimeUp), None), true, Some(FAILED)),
        (
            last_run(None, Some(TestsEnd::Code(1))),
            false,
            Some("1 gap. :repos"),
        ),
        (last_run(None, Some(TestsEnd::Passed)), true, None),
        // Nobody knows whether they pass.
        (last_run(None, Some(TestsEnd::Signal)), true, None),
        (last_run(None, Some(TestsEnd::Signal)), false, None),
    ] {
        let mut ui = form();
        let before = ui.text();
        tell(&mut ui, "shop/billing-api", |page| {
            *page = after(last.clone(), is_old);
        });
        match text {
            Some(text) => assert!(ui.shows(text), "{}", ui.text()),
            None => assert_eq!(ui.text(), before),
        }
    }
}

/// A form that was sent can come back, behind what is open by then.
#[test]
fn a_form_that_comes_back_waits_until_the_gaps_are_known() {
    let mut ui = Ui::showing(snapshot());
    ui.command(":work");
    ui.click(WITH_PULL_REQUEST);
    ui.key(ENTER);
    ui.command(":merge");
    ui.read_changed(|content| {
        if let Content::MergePlan(plan) = content {
            plan.merge = MergeState::Ready;
            plan.clean = Cleanliness::Clean(plan.head.clone());
        }
    });
    let sent = ui.ctrl('s');
    let [Effect::Send(ToEngine::Do { id, .. })] = sent[..] else {
        panic!("{sent:?}");
    };
    // It goes on without the user.
    ui.key(KeyCode::Esc);
    let (at_first, _) = asked(&ui.keys("s"));
    let offer = AgentAnswer::Offer(Box::new(offer(WITH_PULL_REQUEST)));
    answer(&mut ui, at_first, offer);
    let failed = ActionOutcome::Failed("GitHub is away.".into());
    ui.app.on_message(outcome(id, failed));

    tell(&mut ui, "shop/billing-api", |_| {});
    assert!(ui.shows(SAYS_WHAT_TO_DO), "{}", ui.text());
    let later = now() + SignedDuration::from_secs(21);
    let (_, at) = ui.looks_for(later).expect("a question");
    assert!(matches!(at, Subject::MergePlan(_)), "{at:?}");
}

/// The engine answers only the last question, and the screen behind asks again and again.
#[test]
fn the_screen_behind_does_not_take_the_question_away() {
    let mut ui = Ui::showing(snapshot());
    ui.command(":work");
    ui.click(WITH_PULL_REQUEST);
    ui.key(ENTER);
    ui.keys("5");
    assert!(ui.looks_for(now()).is_some(), "{}", ui.text());
    let (at_first, _) = asked(&ui.keys("s"));
    let offer = AgentAnswer::Offer(Box::new(offer(WITH_PULL_REQUEST)));
    answer(&mut ui, at_first, offer);
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let later = now() + SignedDuration::from_secs(50);
    assert_eq!(ui.looks_for(later), None);
    let page = Box::new(page_of("shop/billing-api"));
    let answer = Ok(Box::new(Content::Repo(page)));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert!(ui.shows(SAYS_WHAT_TO_DO), "{}", ui.text());
}

/// Nobody answers the question of before.
#[test]
fn after_a_lost_connection_the_form_asks_again() {
    let mut ui = form();
    let first = ui.looks_for(now()).expect("a question");
    ui.app.on_disconnect();
    ui.app.on_message(same_version());
    let again = ui.looks_for(now()).expect("a question");
    assert_eq!(again.1, first.1);
    assert_ne!(again.0, first.0);
}
