//! What agents have done by themselves in the demo, so that everybody can see its pages without
//! an agent of their own.

use cruisectl::domain::Snapshot;
use cruisectl::domain::work::{Phase, WorkView};
use cruisectl_demo::demo;

use super::detail_support::*;
use super::support::*;

/// As the engine of the demo tells it.
fn demo_with_works() -> Snapshot {
    let works = demo::ports(now()).agents.works_of_demo();
    with(|s| s.works = Some(works))
}

fn number(work: &WorkView) -> u32 {
    let number = work.story.0.rsplit('-').next();
    number.and_then(|x| x.parse().ok()).expect("a number")
}

/// The story of the work in this phase, with one of its tabs in front.
fn story_with(phase: Phase, tab: &str) -> Ui {
    let s = demo_with_works();
    let mut works = s.works.iter().flatten();
    let work = works.find(|work| work.phase == phase).expect("a work");
    let mut ui = detail(s.clone(), story(number(work)));
    ui.keys(tab);
    ui.size = (80, 62);
    ui.read();
    ui
}

#[test]
fn a_proof_of_the_demo_opens_at_its_test() {
    let mut ui = story_with(Phase::Clean, "1");
    assert!(ui.shows("2 of 3 have a proof"), "{}", ui.text());
    insta::assert_snapshot!("demo_works_proofs_80x62", ui.text());

    ui.click("Retry up to 5 times");
    ui.key(ENTER);
    ui.read();

    ui.size = (80, 24);
    insta::assert_snapshot!("demo_works_proof_80x24", ui.text());
}

#[test]
fn a_merge_waits_in_a_work_folder_of_the_demo() {
    let mut ui = story_with(Phase::Dropped, "3");
    assert!(ui.shows("A merge of the main branch isn't finished here"));
    ui.size = (80, 30);
    insta::assert_snapshot!("demo_works_dropped_80x30", ui.text());

    ui.click("A merge of the main branch isn't finished here");
    ui.key(ENTER);
    ui.read();

    assert!(ui.shows("Undo puts all files back"), "{}", ui.text());
    insta::assert_snapshot!("demo_works_merge_80x30", ui.text());
}

#[test]
fn the_folder_of_the_demo_shows_the_marks_of_the_merge() {
    let ui = story_with(Phase::Dropped, "4");
    assert!(ui.shows("Pull request #82 is closed."), "{}", ui.text());
    assert!(ui.shows("<<<<<<< 6ab3f07"), "{}", ui.text());
}

#[test]
fn the_demo_lists_saved_work_and_opens_it() {
    let mut ui = Ui::showing(demo_with_works());
    ui.command(":saved");
    ui.read();
    insta::assert_snapshot!("demo_works_saved_80x24", ui.text());

    ui.key(ENTER);
    ui.read();

    assert!(ui.shows("Compare dates in the time zone"), "{}", ui.text());
}

#[test]
fn my_work_of_the_demo_says_what_is_ready_for_the_team() {
    let ui = Ui::showing(demo_with_works());
    let lines = ui.lines();
    let line = lines.iter().find(|line| line.contains("PAY-142"));
    let line = line.expect("the story");
    assert!(line.contains("ready for the team"), "{line}");
}
