//! The start of the page of a story: what the user has to do, how far the story is on its
//! way, and which criteria are proven.

use cruisectl::domain::work::{Hold, Phase, SeenTests, Step, TestsEnd, WorkPage};
use cruisectl::domain::{Snapshot, StoryKey};
use ratatui::style::Modifier;

use super::detail_support::*;
use super::lists::{assert_order, assert_shows};
use super::split_support::*;
use super::support::*;
use super::works_support::*;

fn overview(number: u32) -> Ui {
    tab(snapshot(), story(number), "1")
}

/// The Overview of PAY-155, whose work is in this phase, with this page about it.
fn at_work(phase: Phase, page: Option<WorkPage>) -> Ui {
    let mut ui = detail(one(|work| work.phase = phase), story(155));
    ui.size = (80, 60);
    ui.keys("1");
    let (ask, at) = ui.looks_for(now()).expect("a question about the proofs");
    let answer = Err("The engine is busy.".into());
    ui.app
        .on_message(cruisectl::protocol::ToUi::Look { ask, at, answer });
    if let Some(page) = page {
        tell_page(&mut ui, Ok(page));
    }
    ui
}

fn tested(how: TestsEnd, command: Option<&str>) -> WorkPage {
    let page = red_page();
    let tests = page.tests.clone().map(|tests| SeenTests {
        command: command.map(String::from),
        how,
        ..tests
    });
    WorkPage { tests, ..page }
}

#[test]
fn what_needs_the_user_comes_before_what_others_do() {
    let ui = overview(139);

    assert_order(
        &ui,
        &[
            "Needs you",
            "! Answer 2 comments on #85   8m",
            "Waiting for others",
            "○ Jonas         Review #85",
            "● CI            Runs for #85",
            "Pull request  #85",
            "Facts",
            "Status        In Review",
        ],
    );
    assert!(!ui.shows(" You "), "{}", ui.text());
}

#[test]
fn without_anybody_to_wait_for_it_says_so() {
    let ui = overview(130);

    assert_order(&ui, &["Waiting for", "Nobody. This story is done."]);
    assert!(!ui.shows("Needs you"), "{}", ui.text());
    assert!(!ui.shows("Waiting for others"), "{}", ui.text());
}

#[test]
fn the_next_step_stands_below_with_its_key() {
    let ui = overview(142);

    assert_order(
        &ui,
        &[
            "Needs you",
            "! Check what claude did",
            "p  Send to the team",
            "4  See the changes",
            "Pull request  #88",
        ],
    );
    // The same as the first hint.
    let hints = hints(&ui);
    assert!(hints.trim().starts_with("p Send to the team"), "{hints}");
}

#[test]
fn a_double_click_on_the_next_step_does_it() {
    let mut ui = overview(139);
    ui.double_click("Read the comments");
    assert!(ui.shows("#85 Rename export columns"), "{}", ui.text());
    assert!(open_tab(&ui).contains("Review"), "{}", ui.text());

    let mut ui = overview(142);
    ui.double_click("See the changes");
    assert!(open_tab(&ui).contains("Changes"), "{}", ui.text());
}

#[test]
fn enter_on_the_next_step_does_it_too() {
    let mut ui = overview(142);
    ui.keys("jj");
    assert!(cursor(&ui).contains("Send to the team"), "{}", ui.text());
    assert!(ui.shows("Enter Do it"), "{}", ui.text());

    let mut by_key = overview(142);
    by_key.keys("p");
    ui.key(ENTER);

    assert!(ui.shows("Reviewers > "), "{}", ui.text());
    assert_eq!(ui.text(), by_key.text());
}

#[test]
fn a_story_without_a_next_step_offers_none() {
    let ui = overview(151);

    assert_order(&ui, &["Waiting for others", "● claude        Works on it"]);
    let start = ui.place_of("Works on it").1;
    let below = &ui.lines()[usize::from(start) + 1];
    assert_eq!(below.trim(), "", "{}", ui.text());
}

#[test]
fn one_row_shows_how_far_the_story_is() {
    let way = "✓ Plan  ● Build  ○ Test  ○ Checks  ○ Your check  ○ Team  ○ Merge";
    let ui = at_work(Phase::Doing(Step::Build), None);
    assert_order(&ui, &["Waiting for others", way, "Facts"]);

    // Where it is can be seen without a color.
    let (x, y) = ui.place_of("● Build");
    let is_bold = |x| ui.buffer()[(x, y)].modifier.contains(Modifier::BOLD);
    assert!(is_bold(x + 2) && !is_bold(ui.place_of("○ Test").0 + 2));
}

#[test]
fn a_narrow_pane_shows_the_whole_way_on_several_rows() {
    let mut split = Split::columns((100, 45), &["alpha"]);
    let work = one(|work| {
        work.phase = Phase::Doing(Step::Build);
        // It has a session too, which the list beside the shell can open.
        work.story = StoryKey("PAY-151".into());
    });
    let both = Snapshot {
        works: work.works,
        ..with_shells(1)
    };
    show(&mut split.ui, both);
    split.window("v");
    split.keys("/PAY-151");
    split.key(ENTER);
    split.keys("gs1");

    let first = "✓ Plan  ● Build  ○ Test  ○ Checks  ○ Your check";
    let at = usize::from(split.ui.place_of(first).1);
    let rows = split.ui.lines();
    let ours = |row: &str| row.split('│').next().unwrap_or_default().trim().to_string();
    assert_eq!(ours(&rows[at]), first);
    assert_eq!(ours(&rows[at + 1]), "○ Team  ○ Merge");
}

/// A command that is missing in the settings tests nothing.
#[test]
fn the_way_calls_only_those_tests_done_that_passed() {
    let clean = |page| at_work(Phase::Clean, page);
    for (page, test) in [
        (None, "~ Test"),
        (Some(tested(TestsEnd::Passed, None)), "~ Test"),
        (Some(tested(TestsEnd::Code(1), Some("just test"))), "~ Test"),
        (Some(tested(TestsEnd::Passed, Some("just test"))), "✓ Test"),
    ] {
        let ui = clean(page);
        let way = format!("✓ Plan  ✓ Build  {test}  ✓ Checks  ! Your check  ○ Team  ○ Merge");
        assert_shows(&ui, &[&way]);
    }
}

#[test]
fn a_question_stands_where_the_story_is() {
    let s = one(|work| {
        work.phase = Phase::Doing(Step::Build);
        work.hold = Some(Hold::Paused);
    });
    let ui = tab(s, story(155), "1");

    assert_shows(&ui, &["✓ Plan  ! Build  ○ Test", "! Let claude go on"]);
}

#[test]
fn a_story_that_no_agent_builds_by_itself_has_no_way() {
    for number in [139, 142, 157] {
        assert!(!overview(number).shows("Your check"), "PAY-{number}");
    }
}
