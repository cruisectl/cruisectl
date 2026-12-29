//! The tab of the agent, from what needs the user down to where it works.

use cruisectl::domain::work::{AgentNow, Hold, Need, Phase, Running, Step, UserWish, WorkRequest};
use cruisectl::domain::{
    Check, CheckState, Cleanliness, MergeState, ReadyAnswer, Snapshot, StoryKey,
};
use jiff::SignedDuration;

use super::detail_support::*;
use super::lists::assert_order;
use super::split_support::{Split, with_shells};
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
            "   C  Answer it",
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
    assert_eq!(first.as_deref(), Some("   C  Answer it"), "{}", ui.text());
    assert!(hints(&ui).trim().starts_with("C "), "{}", hints(&ui));
}

/// The text of the question names no other one that helps.
#[test]
fn an_order_comes_first_where_the_question_wants_one() {
    let with_team = Need::NotCleanWithTeam(Vec::new());
    for need in [Need::NoChange, with_team] {
        let ui = open_work(asking(Hold::Needs(need)), red_page());

        let all = answers(&ui);
        assert_eq!(
            all[..2],
            ["   C  Answer it", "   a  Go on"],
            "{}",
            ui.text()
        );
        assert!(
            hints(&ui).trim().starts_with("C Answer it"),
            "{}",
            hints(&ui)
        );
    }
}

fn cursor(ui: &Ui) -> String {
    let row = ui.lines().into_iter().find(|row| row.starts_with('❯'));
    row.expect("a cursor").trim_end().to_owned()
}

/// Moves the cursor down to the row with this text.
fn go_to(ui: &mut Ui, text: &str) {
    for _ in 0..ui.lines().len() {
        if cursor(ui).contains(text) {
            return;
        }
        ui.keys("j");
    }
    panic!("no {text}\n{}", ui.text());
}

/// Whoever presses `Enter` in that moment would give an answer that they didn't choose.
#[test]
fn the_cursor_never_moves_to_another_answer_by_itself() {
    let gave_up = Hold::Needs(Need::GaveUp("Which currency?".into()));
    let changes = [
        ("t  Take over by hand", Hold::TakenOver),
        ("a  Go on", Hold::TakenOver),
        ("C  Answer it", Hold::TakenOver),
    ];
    for (answer, then) in changes {
        let mut ui = open_work(asking(asks_about_tests()), red_page());
        go_to(&mut ui, answer);
        show(&mut ui, asking(then));
        assert!(cursor(&ui).contains("claude"), "{answer}\n{}", ui.text());
    }

    // The same answer has another place now.
    for answer in ["C  Answer it", "a  Go on", "x  Drop it"] {
        let mut ui = open_work(asking(asks_about_tests()), red_page());
        go_to(&mut ui, answer);
        show(&mut ui, asking(gave_up.clone()));
        assert!(cursor(&ui).contains(answer), "{}", ui.text());
    }
}

#[test]
fn on_the_overview_the_cursor_keeps_to_its_step_too() {
    let mut ui = tab(snapshot(), story(142), "1");
    go_to(&mut ui, "p  Send to the team");
    let mut s = snapshot();
    for pr in s
        .prs
        .iter_mut()
        .filter(|pr| pr.story == Some(StoryKey("PAY-142".into())))
    {
        pr.merge = MergeState::Ready;
        pr.draft = false;
    }
    show(&mut ui, s);

    assert!(ui.shows("Merge it"), "{}", ui.text());
    assert_eq!(cursor(&ui), "❯Needs you", "{}", ui.text());
}

/// It goes on by itself, or says what to do elsewhere.
#[test]
fn what_is_only_stuck_has_no_answers() {
    let phases = [Phase::Queued, Phase::Doing(Step::Build), Phase::Clean];
    for phase in phases {
        let s = one(|work| {
            work.phase = phase;
            work.trouble = Some("The disk is full. Make room, then it goes on.".into());
        });
        let ui = open_work(s, red_page());
        assert!(ui.shows("The disk is full."), "{}", ui.text());
        assert_eq!(answers(&ui), [""; 0], "{}", ui.text());
    }
}

#[test]
fn a_shell_is_offered_once_the_last_step_has_ended() {
    let s = one(|work| {
        work.hold = Some(Hold::TakenOver);
        work.step = Some(Step::Build);
    });
    let ui = open_work(s, red_page());
    let offered = answers(&ui).join("\n");
    assert!(!offered.contains("Open a shell"), "{offered}");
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

    // Without the engine it would do nothing.
    let mut alone = open_work(asking(asks_about_tests()), red_page());
    alone.app.on_disconnect();
    assert!(alone.shows("The tests failed 3 times"), "{}", alone.text());
    assert_eq!(answers(&alone), [""; 0], "{}", alone.text());
}

/// Some of these checks are about how to check the story, not about the story itself.
#[test]
fn another_check_has_one_name_whatever_it_is_about() {
    let not_ready = Need::NotReady(ReadyAnswer::default());
    let not_checked = Need::NotChecked("the agent gave no answer".into());
    let not_settled = |step| Need::ChecksNotSettled {
        step,
        why: "it isn't installed".into(),
    };
    let all = [
        not_ready,
        not_checked,
        not_settled(Step::Agree),
        not_settled(Step::Reply),
    ];
    for need in all {
        let ui = open_work(asking(Hold::Needs(need)), red_page());
        let offered = answers(&ui).join("\n");
        assert!(offered.contains("r  Check again"), "{offered}");
    }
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

/// The keys are for what the cursor is on, which can be the terminal.
#[test]
fn beside_a_terminal_a_work_has_no_answers_in_the_text() {
    let mut s = asking(asks_about_tests());
    let mut session = snapshot().sessions.first().cloned().expect("a session");
    session.story = StoryKey("PAY-155".into());
    s.sessions = vec![session];
    let mut ui = detail(s, story(155));
    ui.size = (80, 90);
    ui.keys("3");
    tell_page(&mut ui, Ok(red_page()));

    assert!(ui.shows("The tests failed 3 times"), "{}", ui.text());
    assert_eq!(answers(&ui), [""; 0], "{}", ui.text());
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

/// It is no answer itself, but the last line begins with it.
#[test]
fn a_look_elsewhere_comes_before_the_answers() {
    let mut s = one(|work| {
        work.story = StoryKey("PAY-133".into());
        work.pr = Some(pr_id(83));
        work.phase = Phase::Clean;
    });
    let all = snapshot().prs;
    let check = all
        .iter()
        .flat_map(|pr| &pr.checks)
        .next()
        .expect("a check");
    let failed = Check {
        state: CheckState::Failed,
        run: None,
        ..check.clone()
    };
    let pr = pr_in(&mut s, 83);
    pr.clean = Cleanliness::Clean(pr.head.clone());
    pr.reviewers.clear();
    pr.checks = vec![failed];
    let mut ui = detail(s, story(133));
    ui.size = (80, 90);
    ui.keys("3");
    tell_page(&mut ui, Ok(red_page()));

    assert_order(&ui, &["6  See what failed", "p  Send to the team"]);
    assert!(
        hints(&ui).trim().starts_with("6 See what failed"),
        "{}",
        hints(&ui)
    );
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

/// A question on the tab, in a pane beside a shell.
fn beside_a_shell(size: (u16, u16)) -> Split {
    let mut split = Split::columns(size, &["alpha"]);
    split.list_beside('v');
    split.window("L");
    split.keys("/PAY-151");
    split.key(ENTER);
    split.keys("gs3");
    let mut s = one(|work| {
        work.story = StoryKey("PAY-151".into());
        work.hold = Some(asks_about_tests());
        work.spent = spent(Some(1_234_567), false);
    });
    s.shells = with_shells(1).shells;
    let others = snapshot().sessions.into_iter();
    s.sessions = others.filter(|x| x.story.0 != "PAY-151").collect();
    show(&mut split.ui, s);
    split.tick();
    split
}

#[test]
fn only_the_pane_with_the_focus_shows_the_answers() {
    let mut split = beside_a_shell((200, 45));
    assert!(
        split.ui.shows("t  Take over by hand"),
        "{}",
        split.ui.text()
    );

    split.window("h");
    assert!(
        split.ui.shows("The tests failed 3 times"),
        "{}",
        split.ui.text()
    );
    assert!(
        !split.ui.shows("t  Take over by hand"),
        "{}",
        split.ui.text()
    );

    // Beside the same tab of another story, they aren't for that one.
    split.list_beside('v');
    split.keys("/PAY-142");
    split.key(ENTER);
    split.keys("gs3");
    split.window("l");
    split.window("l");
    let answers = split.ui.places_of("t  Take over by hand");
    assert_eq!(answers.len(), 1, "{}", split.ui.text());
}

/// The price is at the end.
#[test]
fn what_all_steps_used_goes_below_the_title_if_it_is_too_long() {
    let used = "22m 5s, 41 turns, 90,000 tokens counted";
    let ui = beside_a_shell((200, 45)).ui;
    assert!(ui.shows(&format!("Steps  {used}")), "{}", ui.text());

    let ui = beside_a_shell((100, 60)).ui;
    assert!(ui.shows(&format!(" {used}")), "{}", ui.text());
    assert!(!ui.shows(&format!("Steps  {used}")), "{}", ui.text());
}

#[test]
fn a_column_that_nothing_fills_takes_no_room() {
    let mut page = red_page();
    let ends = page.steps.iter_mut().filter_map(|step| step.end.as_mut());
    ends.for_each(|end| end.spent = None);
    let ui = open_work(asking(asks_about_tests()), page);

    let row = "✓ planning             3m 2s   50m ago";
    assert!(ui.shows(row), "{}", ui.text());
}
