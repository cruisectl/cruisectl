//! The form before an agent starts: what the user decides comes first, and a last row starts it.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEventKind};
use cruisectl::domain::work::TestsEnd;
use cruisectl::domain::{AgentAnswer, AgentOffer, BoardKind, Snapshot, StoryKey};
use cruisectl::protocol::ToUi;

use super::form_rows::{SEND_ROW, chosen, row_with};
use super::handing_over::{both, by_itself};
use super::kanban::kanban;
use super::starting::{answer, asked, form, offer, starts, with_form};
use super::starting_care::{LEFT, needs_fresh, needs_login};
use super::starting_setup::failed;
use super::support::*;

const FOLDED: &str = "It also gets the rules and the story (30 rows)";
const EARLY: u64 = 100;

/// Goes on with `Tab` until the row with this text has the keys.
#[track_caller]
fn goes_to(ui: &mut Ui, text: &str) {
    for _ in 0..9 {
        if chosen(ui).iter().any(|row| row.contains(text)) {
            return;
        }
        assert_eq!(ui.key(TAB), []);
    }
    panic!("no way to {text}\n{}", ui.text());
}

#[test]
fn the_form_has_the_whole_window_and_no_frame() {
    for ui in [form(), by_itself(both())] {
        assert!(!ui.shows("┌") && !ui.shows("│"), "{}", ui.text());
        assert!(ui.shows(" Start an agent for PAY-155"), "{}", ui.text());
        assert_eq!(chosen(&ui).len(), 1, "{}", ui.text());
    }
    // Its columns are those of the other forms.
    assert_eq!(row_with(&form(), "Claude Code"), "   Agent    Claude Code");
}

/// Nobody decides anything there, and it took half of a small window.
#[test]
fn the_rules_and_the_story_are_one_row_until_somebody_opens_them() {
    let mut ui = form();
    assert!(ui.shows(FOLDED), "{}", ui.text());
    assert!(!ui.shows("Line 1 of the story"), "{}", ui.text());

    for open in [ENTER, KeyCode::Right, KeyCode::Char(' ')] {
        goes_to(&mut ui, FOLDED);
        assert!(ui.shows("→ Unfold"), "{}", ui.text());
        ui.key(open);
        assert!(ui.shows("Line 1 of the story"), "{open:?}\n{}", ui.text());
        assert!(ui.shows("It also gets this (rows 1 to "), "{}", ui.text());
        assert!(ui.shows("← Fold"), "{}", ui.text());
        ui.key(KeyCode::Left);
        assert!(ui.shows(FOLDED), "{}", ui.text());
    }

    ui.click(FOLDED);
    assert!(ui.shows("Line 1 of the story"), "{}", ui.text());
    ui.click("It also gets this");
    assert!(ui.shows(FOLDED), "{}", ui.text());
}

/// Whoever hears that it has changed shouldn't have to look for it.
#[test]
fn a_story_that_changed_is_open() {
    let mut ui = form();
    let (ask, _) = starts(&ui.ctrl('s'));
    let new = AgentOffer {
        task: "Another story".into(),
        ..offer("PAY-155")
    };
    answer(&mut ui, ask, AgentAnswer::Changed(Box::new(new.clone())));
    assert!(ui.shows("because the story changed meanwhile"));
    assert!(ui.shows("Another story"), "{}", ui.text());

    let mut other = new;
    other.repos[0].branch = Ok("feat/other".into());
    let mut ui = form();
    let (ask, _) = starts(&ui.ctrl('s'));
    other.task = offer("PAY-155").task;
    answer(&mut ui, ask, AgentAnswer::Changed(Box::new(other)));
    assert!(ui.shows("because the branch changed meanwhile"));
    assert!(ui.shows(FOLDED), "{}", ui.text());
}

#[test]
fn the_last_row_starts_the_agent() {
    let mut ui = form();
    goes_to(&mut ui, SEND_ROW);
    assert!(chosen(&ui)[0].contains("Start the agent"), "{}", ui.text());
    assert!(ui.shows("Enter Start"), "{}", ui.text());
    starts(&ui.key(ENTER));

    starts(&form().click("Start the agent"));

    let mut ui = by_itself(both());
    goes_to(&mut ui, SEND_ROW);
    assert_ne!(ui.key(ENTER), [], "{}", ui.text());
}

/// Whoever types on doesn't look where the keys go.
#[test]
fn after_a_letter_on_the_last_row_enter_starts_nothing() {
    let typed = "Shift+Tab goes back, Ctrl+s or F2 does it.";
    for mut ui in [form(), by_itself(both())] {
        goes_to(&mut ui, SEND_ROW);
        assert_eq!(ui.keys("and more"), []);
        assert!(chosen(&ui)[0].contains(typed), "{}", ui.text());
        assert!(ui.shows("Ctrl+s Start"), "{}", ui.text());
        for _ in 0..3 {
            assert_eq!(ui.key(ENTER), [], "{}", ui.text());
        }
        ui.key(KeyCode::BackTab);
        assert!(!ui.shows(typed), "{}", ui.text());
        goes_to(&mut ui, SEND_ROW);
        assert_ne!(ui.key(ENTER), [], "{}", ui.text());
    }
}

/// The rows between are a text and one that opens, so nobody gets there with `Enter` alone.
#[test]
fn enter_alone_never_starts_an_agent() {
    for mut ui in [form(), by_itself(both())] {
        for press in 0..40 {
            assert_eq!(ui.key(ENTER), [], "press {press}\n{}", ui.text());
        }
    }
    let mut ui = form();
    goes_to(&mut ui, FOLDED);
    for press in 0..40 {
        assert_eq!(ui.key(ENTER), [], "press {press}\n{}", ui.text());
    }
}

#[test]
fn a_key_that_came_too_early_starts_nothing_on_the_last_row() {
    let mut ui = form();
    let (ask, _) = starts(&ui.ctrl('s'));
    answer(
        &mut ui,
        ask,
        AgentAnswer::Failed("The disk is full.".into()),
    );
    goes_to(&mut ui, SEND_ROW);
    let (ask, _) = starts(&ui.key(ENTER));
    let changed = AgentAnswer::Changed(Box::new(offer("PAY-155")));
    answer(&mut ui, ask, changed);
    assert!(chosen(&ui)[0].contains(SEND_ROW), "{}", ui.text());
    assert_eq!(ui.key_after(EARLY, ENTER), [], "{}", ui.text());
    starts(&ui.key(ENTER));
}

/// The keys go back to a row that is there.
#[test]
fn what_can_not_start_has_no_row_for_it() {
    let mut ui = with_form(offer("PAY-155"));
    ui.click("shop/billing-api");
    ui.click("Claude Code, model");
    assert!(ui.shows("It can't start yet."), "{}", ui.text());
    assert!(!ui.shows(SEND_ROW), "{}", ui.text());
    for _ in 0..8 {
        assert_eq!(chosen(&ui).len(), 1, "{}", ui.text());
        ui.key(TAB);
    }

    // Somebody has logged out of GitHub meanwhile.
    let mut ui = by_itself(both());
    goes_to(&mut ui, SEND_ROW);
    let mut data = snapshot();
    data.github_me = None;
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    assert!(!ui.shows(SEND_ROW), "{}", ui.text());
    assert_eq!(chosen(&ui).len(), 1, "{}", ui.text());
    ui.keys("x");
    assert_eq!(chosen(&ui), [" ❯ x"]);
}

#[test]
fn while_it_starts_nothing_else_is_offered() {
    let mut ui = form();
    goes_to(&mut ui, SEND_ROW);
    starts(&ui.key(ENTER));
    assert!(ui.shows("Starting."), "{}", ui.text());
    assert!(!ui.shows(SEND_ROW), "{}", ui.text());
    assert!(ui.shows("Esc Close"), "{}", ui.text());
}

/// In a small window, the login needs three texts beside the names.
#[test]
fn the_last_row_is_there_beside_a_reason() {
    let mut ui = form();
    let (ask, _) = starts(&ui.ctrl('s'));
    answer(&mut ui, ask, needs_login());
    assert_eq!(ui.size, (80, 24));
    assert!(ui.shows("There is no login"), "{}", ui.text());
    assert!(ui.shows(SEND_ROW), "{}", ui.text());
}

fn of_backlog(data: Snapshot) -> Ui {
    let mut ui = Ui::showing(data);
    ui.command(":backlog");
    ui.click("PAY-160");
    let (ask, _) = asked(&ui.keys("s"));
    answer(&mut ui, ask, AgentAnswer::Offer(Box::new(offer("PAY-160"))));
    ui
}

#[test]
fn a_story_of_the_backlog_says_that_it_stays_there_and_why() {
    let mut ui = of_backlog(snapshot());
    let told = "stays in the backlog, because it is in no sprint";
    assert!(row_with(&ui, "Story ").contains(told), "{}", ui.text());
    // There is nothing to choose.
    for _ in 0..8 {
        assert!(!chosen(&ui)[0].contains(told), "{}", ui.text());
        ui.key(TAB);
    }

    // Somebody takes it into the sprint. Nobody has seen yet that it could move.
    let mut data = snapshot();
    let sprint = data.stories.iter().find_map(|story| story.sprint);
    let mut stories = data.stories.iter_mut();
    let key = StoryKey("PAY-160".into());
    let story = stories.find(|story| story.key == key).expect("a story");
    story.sprint = sprint;
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    assert!(!ui.shows("in the backlog"), "{}", ui.text());
    assert!(ui.shows("now, so it stays there"), "{}", ui.text());
}

/// There, the team plans without sprints.
#[test]
fn on_a_board_without_sprints_a_story_of_the_backlog_waits_for_the_board() {
    let ui = of_backlog(kanban(BoardKind::ColumnsAndBacklog));
    let told = "stays in the backlog, until you move it to the board";
    assert!(row_with(&ui, "Story ").contains(told), "{}", ui.text());
}

/// It would say that it goes to In Progress, and stays in a column where it isn't any more.
#[test]
fn a_story_that_goes_to_the_backlog_while_the_form_is_open_says_so() {
    let mut ui = form();
    assert!(row_with(&ui, "Story ").contains("goes from"));
    let mut data = snapshot();
    let mut stories = data.stories.iter_mut();
    let key = StoryKey("PAY-155".into());
    let story = stories.find(|story| story.key == key).expect("a story");
    story.sprint = None;
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    let told = "stays in the backlog, because it is in no sprint";
    assert!(row_with(&ui, "Story ").contains(told), "{}", ui.text());
}

/// Whoever reads on with it doesn't look where the keys go, and the next `Enter` would start
/// the agent.
#[test]
fn the_wheel_never_moves_the_keys_to_another_row() {
    // One row, so that the cursor in it has nowhere to go either.
    let mut data = offer("PAY-155");
    data.instructions = "Fix it".into();
    for mut ui in [with_form(data), by_itself(both())] {
        for _ in 0..9 {
            let row = chosen(&ui);
            for way in [MouseEventKind::ScrollDown, MouseEventKind::ScrollUp] {
                for height in 4..21 {
                    assert_eq!(ui.mouse(way, (20, height)), []);
                }
                assert_eq!(chosen(&ui), row, "{way:?}\n{}", ui.text());
            }
            ui.key(TAB);
        }
    }
}

#[test]
fn the_wheel_scrolls_the_text_under_the_pointer() {
    let mut data = offer("PAY-155");
    let orders = (1..=30).map(|number| format!("Order {number}"));
    data.instructions = orders.collect::<Vec<_>>().join("\n");
    let mut ui = with_form(data);
    ui.size = (80, 30);
    goes_to(&mut ui, FOLDED);
    ui.key(ENTER);
    let names = |ui: &Ui| ["You tell the agent", "It also gets this"].map(|x| row_with(ui, x));
    let before = names(&ui);
    let story = ui.place_of("Line 1 of the story");
    ui.mouse(MouseEventKind::ScrollDown, story);
    let [told, task] = names(&ui);
    assert_eq!(told, before[0]);
    assert_ne!(task, before[1]);

    let order = ui.place_of("Order 30");
    for _ in 0..5 {
        ui.mouse(MouseEventKind::ScrollUp, order);
    }
    let after = names(&ui);
    assert_ne!(after[0], told);
    assert_eq!(after[1], task);
    assert!(
        chosen(&ui)[0].contains("It also gets this"),
        "{}",
        ui.text()
    );
}

#[test]
fn a_held_key_starts_no_agent() {
    let mut ui = form();
    goes_to(&mut ui, SEND_ROW);
    let later = now() + jiff::SignedDuration::from_secs(1);
    let held = KeyEvent::new_with_kind(ENTER, KeyModifiers::NONE, KeyEventKind::Repeat);
    assert_eq!(ui.app.on_key(held, later), []);
    let other = KeyEvent::new(ENTER, KeyModifiers::ALT);
    assert_eq!(ui.app.on_key(other, later), []);
    starts(&ui.key(ENTER));
}

/// Nobody agrees to what they can't see.
#[test]
fn enter_starts_nothing_in_a_window_that_is_too_small() {
    let mut data = offer("PAY-155");
    data.repos[0].name = format!("shop/{}", "billing-".repeat(150));
    let mut ui = form();
    goes_to(&mut ui, SEND_ROW);
    let (ask, _) = starts(&ui.key(ENTER));
    answer(&mut ui, ask, AgentAnswer::Changed(Box::new(data)));
    assert!(ui.shows("Make the window larger"), "{}", ui.text());
    assert_eq!(ui.key(ENTER), []);
    ui.size = (160, 45);
    assert!(chosen(&ui)[0].contains(SEND_ROW), "{}", ui.text());
    starts(&ui.key(ENTER));
}

/// The arrows open nothing, they go past it.
#[test]
fn the_arrows_go_past_the_row_that_is_folded() {
    let mut ui = form();
    goes_to(&mut ui, FOLDED);
    ui.key(KeyCode::Down);
    assert!(chosen(&ui)[0].contains(SEND_ROW), "{}", ui.text());
    ui.key(KeyCode::Up);
    assert!(chosen(&ui)[0].contains(FOLDED), "{}", ui.text());
    ui.key(KeyCode::Up);
    assert!(!chosen(&ui)[0].contains(FOLDED), "{}", ui.text());

    // Also if its end was visible before somebody has folded it.
    goes_to(&mut ui, FOLDED);
    ui.key(ENTER);
    ui.key(KeyCode::End);
    ui.key(KeyCode::Left);
    ui.key(KeyCode::Up);
    assert!(!chosen(&ui)[0].contains(FOLDED), "{}", ui.text());
}

#[test]
fn a_folded_row_says_what_the_setup_wrote_and_how_much() {
    let mut ui = form();
    let (ask, _) = starts(&ui.ctrl('s'));
    answer(&mut ui, ask, failed(TestsEnd::Code(1), &[], "One line"));
    assert!(ui.shows("The setup wrote this"), "{}", ui.text());
    ui.key(KeyCode::Left);
    let folded = "The setup wrote something (1 row)";
    assert!(chosen(&ui)[0].contains(folded), "{}", ui.text());
}

/// The question has its own key. A second `Enter` would only ask it again, and must not
/// agree to it either.
#[test]
fn beside_the_question_about_a_fresh_git_folder_there_is_no_last_row() {
    let mut ui = form();
    goes_to(&mut ui, SEND_ROW);
    let (ask, _) = starts(&ui.key(ENTER));
    answer(&mut ui, ask, needs_fresh(LEFT));
    assert!(ui.shows("Start with a fresh Git folder"), "{}", ui.text());
    assert!(!ui.shows(SEND_ROW), "{}", ui.text());
    assert!(chosen(&ui)[0].contains(FOLDED), "{}", ui.text());
    // Its key for this row would need the room of the others.
    assert!(!ui.shows("Unfold"), "{}", ui.text());
    for _ in 0..9 {
        assert_eq!(ui.key(ENTER), [], "{}", ui.text());
    }
    assert!(ui.shows("Start with a fresh Git folder"), "{}", ui.text());
    let (_, start) = starts(&ui.ctrl('f'));
    assert_eq!(start.fresh.as_deref(), Some(LEFT));

    // Whoever changes something has another question.
    let mut ui = form();
    let (ask, _) = starts(&ui.ctrl('s'));
    answer(&mut ui, ask, needs_fresh(LEFT));
    ui.keys(" x");
    assert!(ui.shows(SEND_ROW), "{}", ui.text());
}

/// An empty row is worth less than a row of the text.
#[test]
fn no_row_stays_empty_below_the_title_while_a_text_is_cut() {
    let below_title = |ui: &Ui| {
        let lines = ui.lines();
        let title = lines
            .iter()
            .position(|row| row.contains("Start an agent for"));
        lines[title.expect("a title") + 1].trim().to_owned()
    };
    let with_orders = |count: usize| {
        let mut data = offer("PAY-155");
        let orders = (1..=count).map(|number| format!("Order {number}"));
        data.instructions = orders.collect::<Vec<_>>().join("\n");
        with_form(data)
    };
    let mut seen = [0, 0];
    for count in 1..=20 {
        let ui = with_orders(count);
        let is_cut = row_with(&ui, "You tell the agent").contains("rows");
        let is_empty = below_title(&ui).is_empty();
        assert!(!(is_cut && is_empty), "{count}\n{}", ui.text());
        seen[usize::from(is_empty)] += 1;
    }
    assert!(seen.iter().all(|times| *times > 0), "{seen:?}");
    // The other text is longer than any window here.
    let mut ui = with_orders(1);
    goes_to(&mut ui, FOLDED);
    ui.key(ENTER);
    assert!(!below_title(&ui).is_empty(), "{}", ui.text());
}

#[test]
fn a_pasted_text_goes_to_the_agent_from_every_row() {
    for mut ui in [form(), by_itself(both())] {
        for _ in 0..8 {
            let row = chosen(&ui);
            assert_eq!(ui.app.on_paste("PASTED"), []);
            assert!(chosen(&ui)[0].contains("PASTED"), "{row:?}\n{}", ui.text());
            for _ in 0..6 {
                ui.key(KeyCode::Backspace);
            }
            for _ in 0..20 {
                if chosen(&ui) == row {
                    break;
                }
                ui.key(TAB);
            }
            ui.key(TAB);
        }
    }
}
