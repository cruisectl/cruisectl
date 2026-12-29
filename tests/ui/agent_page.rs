//! The tab of the agent, from what needs the user down to where it works.

use cruisectl::domain::work::{AgentNow, Hold, Need, Phase, Running, Step, UserWish, WorkRequest};
use cruisectl::domain::{Cleanliness, ReadyAnswer, Snapshot, StoryKey};
use jiff::SignedDuration;

use super::detail_support::*;
use super::lists::assert_order;
use super::support::*;
use super::works_support::*;

fn asking(hold: Hold) -> Snapshot {
    one(|work| {
        work.hold = Some(hold);
        work.since = ago(27);
        work.spent = spent(Some(1_234_567), true);
    })
}

/// The rows of the answers, as they are.
fn answers(ui: &Ui) -> Vec<String> {
    let rows = ui.lines().into_iter();
    let rows = rows.map(|row| row.replacen('❯', " ", 1).trim_end().to_owned());
    let keys = ["a", "r", "A", "C", "t", "S", "x", "p", "4"];
    let is_answer = |row: &String| {
        keys.iter()
            .any(|key| row.starts_with(&format!("   {key}  ")))
    };
    rows.filter(is_answer).collect()
}

#[test]
fn a_question_has_its_answers_below_with_their_keys() {
    let ui = open_work(asking(asks_about_tests()), red_page());

    assert_eq!(
        answers(&ui),
        [
            "   a  Go on",
            "   C  Tell it what to do",
            "   t  Take over by hand",
            "   x  Drop it",
        ],
        "{}",
        ui.text()
    );
    assert_order(
        &ui,
        &[
            "The tests failed 3 times",
            "a  Go on",
            "x  Drop it",
            "Last tests",
        ],
    );
}

#[test]
fn the_likeliest_answer_comes_first_as_in_the_last_line() {
    let gave_up = Hold::Needs(Need::GaveUp("Which currency?".into()));
    let ui = open_work(asking(gave_up), red_page());

    let first = answers(&ui).first().cloned();
    assert_eq!(
        first.as_deref(),
        Some("   C  Tell it what to do"),
        "{}",
        ui.text()
    );
    assert!(hints(&ui).trim().starts_with("C "), "{}", hints(&ui));
}

#[test]
fn whoever_has_taken_over_sees_the_folder_at_once() {
    let mut ui = open_work(asking(Hold::TakenOver), red_page());
    ui.size = (80, 24);

    assert_order(
        &ui,
        &["t  Hand it back", "/home/alex/work/feat-PAY-155", "Steps"],
    );
    assert_eq!(ui.places_of("Branch").len(), 1, "{}", ui.text());
}

#[test]
fn only_what_is_possible_is_an_answer() {
    let taken = open_work(asking(Hold::TakenOver), red_page());
    let offered = answers(&taken).join("\n");
    assert!(offered.contains("t  Hand it back"), "{}", taken.text());
    assert!(offered.contains("S  Open a shell there"), "{offered}");
    assert!(!offered.contains("Go on"), "{offered}");
    assert!(!offered.contains("Tell it"), "{offered}");

    let not_ready = Hold::Needs(Need::NotReady(ReadyAnswer::default()));
    let ui = open_work(asking(not_ready), red_page());
    let offered = answers(&ui).join("\n");
    assert!(offered.contains("r  Check the story again"), "{offered}");

    // Without the engine it would do nothing.
    let mut alone = open_work(asking(asks_about_tests()), red_page());
    alone.app.on_disconnect();
    assert!(alone.shows("The tests failed 3 times"), "{}", alone.text());
    assert_eq!(answers(&alone), [""; 0], "{}", alone.text());
}

#[test]
fn an_agent_at_work_asks_for_no_answer() {
    let ui = open_work(one(|_| {}), red_page());

    assert_eq!(answers(&ui), [""; 0], "{}", ui.text());
}

#[test]
fn a_double_click_on_an_answer_gives_it() {
    let mut ui = open_work(asking(Hold::Paused), red_page());
    let effects = ui.double_click("Go on  ");
    let asked = asked_for(&effects);
    let is_go = |(_, request): &(u64, _)| {
        matches!(
            request,
            WorkRequest::Tell {
                what: UserWish::Go,
                ..
            }
        )
    };
    assert!(asked.iter().any(is_go), "{asked:?}\n{}", ui.text());
}

#[test]
fn enter_on_an_answer_gives_it_too() {
    let mut ui = open_work(asking(asks_about_tests()), red_page());
    let rows = 0..ui.lines().len();
    let is_there = |ui: &Ui| ui.lines().iter().any(|row| row.starts_with("❯  C  "));
    for _ in rows {
        if !is_there(&ui) {
            ui.keys("j");
        }
    }
    assert!(is_there(&ui), "{}", ui.text());
    ui.key(ENTER);

    assert!(ui.shows("Answer claude"), "{}", ui.text());
}

/// A key works on the one under the cursor, so rows between them could promise another one.
#[test]
fn several_works_have_their_answers_only_in_the_last_line() {
    let mut s = asking(asks_about_tests());
    let mut other = works_in(&mut s)[0].clone();
    other.id = id(2);
    other.repo = "shop/web".into();
    works_in(&mut s).push(other);
    let mut ui = detail(s, story(155));
    ui.size = (80, 90);
    for _ in 0..2 {
        tell_page(&mut ui, Ok(red_page()));
    }

    assert_eq!(answers(&ui), [""; 0], "{}", ui.text());
    assert!(hints(&ui).contains("a Go on"), "{}", ui.text());
}

#[test]
fn what_is_finished_can_be_sent_from_here() {
    let mut s = one(|work| {
        work.story = StoryKey("PAY-133".into());
        work.pr = Some(pr_id(83));
        work.phase = Phase::Clean;
    });
    let shown = |s: &Snapshot| {
        let mut ui = detail(s.clone(), story(133));
        ui.size = (80, 90);
        ui.keys("3");
        tell_page(&mut ui, Ok(red_page()));
        answers(&ui)
    };
    let send = "   p  Send to the team";
    let look = "   4  See the changes";
    let back = "   C  Send it back with an order";

    // The first one is the same as in the last line. Somebody has reviewed this one already.
    assert_eq!(shown(&s), [look, send, back]);
    let pr = pr_in(&mut s, 83);
    pr.clean = Cleanliness::Clean(pr.head.clone());
    pr.reviewers.clear();
    assert_eq!(shown(&s), [send, look, back]);
}

#[test]
fn the_steps_stand_in_columns_below_what_all_of_them_used() {
    let ui = open_work(asking(asks_about_tests()), red_page());

    assert_order(
        &ui,
        &[
            "Steps  22m 5s, 41 turns, $1.23",
            "! testing              3m 2s   $0.20   30m ago",
            "✓ building the story   3m 2s   $0.20   40m ago",
            "✓ planning             3m 2s   $0.20   50m ago",
        ],
    );
}

#[test]
fn a_part_that_is_not_known_keeps_its_column_free() {
    let mut page = red_page();
    let began = page.steps[1].began;
    let end = page.steps[1].end.as_mut().expect("an end");
    end.spent = None;
    end.at = began + SignedDuration::from_mins(12);
    page.steps[2].end = None;
    let ui = open_work(one(|_| {}), page);

    assert_order(
        &ui,
        &[
            "~ testing                               30m ago",
            "✓ building the story   12m 0s           40m ago",
            "✓ planning              3m 2s   $0.20   50m ago",
        ],
    );
}

#[test]
fn an_agent_at_work_says_first_what_it_does_now() {
    let s = one(|work| {
        work.step = Some(Step::Build);
        work.spent = spent(Some(1_230_000), true);
        work.running = Some(Running {
            step: Step::Build,
            began: ago(52),
            limit: Some(2 * 60 * 60),
            heard: Some(ago(3)),
            agent: AgentNow::default(),
        });
    });
    let ui = open_work(s, red_page());

    assert_order(
        &ui,
        &[
            "● working",
            "Runs for",
            "last sign 3m ago",
            "Steps  22m 5s, 41 turns, $1.23 before this one",
            "Last tests",
            "Work folder",
            "Plan",
        ],
    );
}

#[test]
fn the_tests_name_their_command_beside_the_title() {
    let ui = open_work(asking(asks_about_tests()), red_page());

    assert_order(
        &ui,
        &[
            "Last tests  27m ago   just test",
            "✗ failed with exit code 101",
        ],
    );
    assert!(!ui.shows("Command"), "{}", ui.text());
}

#[test]
fn an_agent_in_a_terminal_has_the_next_step_at_its_end() {
    let ui = tab(snapshot(), story(142), "3");

    assert_order(
        &ui,
        &[
            "Finished. Waiting for your check.",
            "p  Send to the team",
            "4  See the changes",
        ],
    );
}
