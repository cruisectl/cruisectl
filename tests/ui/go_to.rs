//! `g` and a letter: from anywhere to each screen, and back with `Esc`.

use std::collections::BTreeMap;

use cruisectl::domain::ItemRef;
use cruisectl::protocol::ToUi;
use cruisectl::ui::app::App;
use cruisectl::ui::keymap::KeyMap;

use super::accounts;
use super::detail_support::title_of_page;
use super::new_story_support::answer as answer_form;
use super::news::{REVIEW, tell};
use super::read_after_change::{saved, send_edit};
use super::reading::key;
use super::split_kept::with_pane_of;
use super::split_support::{LARGE, Split, with_shells};
use super::support::*;
use super::way_back::{asked, first, follow};

/// The key after `g`, the command for the same, and the open tab.
const SCREENS: [(&str, &str, &str); 7] = [
    ("w", ":work", "[My work"),
    ("b", ":board", "[Board"),
    ("l", ":backlog", "[Backlog"),
    ("p", ":pipelines", "[Pipelines"),
    ("a", ":agents", "[Agents"),
    ("q", ":queue", "[Queue"),
    ("o", ":log", "[Log"),
];
const FOLLOWING: &str =
    "w My work   b Board   l Backlog   p Pipelines   a Agents   q Queue   o Log";

fn ui() -> Ui {
    let mut ui = Ui::showing(with_works(snapshot()));
    ui.size = (120, 30);
    ui
}

fn with_keys(own: &[(&str, &[&str])]) -> Ui {
    let keys = |keys: &[&str]| keys.iter().map(ToString::to_string).collect();
    let own: BTreeMap<_, _> = own
        .iter()
        .map(|(name, x)| (name.to_string(), keys(x)))
        .collect();
    let mut ui = Ui::with(App::new(KeyMap::with(&own).expect("valid keys")));
    ui.size = (120, 30);
    ui.app.on_message(same_version());
    ui.app.on_message(ToUi::Snapshot(Box::new(snapshot())));
    ui
}

fn is_on(ui: &Ui, tab: &str) -> bool {
    ui.lines()[0].contains(tab)
}

/// The story of the demo that most tests use, on top of the backlog.
fn story() -> Ui {
    let mut ui = ui();
    ui.command(":backlog");
    ui.double_click("PAY-142");
    assert!(has_story(&ui), "{}", ui.text());
    ui
}

fn has_story(ui: &Ui) -> bool {
    title_of_page(ui).starts_with(" PAY-142 ")
}

#[test]
fn g_and_a_letter_go_to_each_screen_from_each_screen() {
    for (_, from, _) in SCREENS {
        let others = SCREENS
            .into_iter()
            .filter(|(_, command, _)| *command != from);
        for (letter, command, tab) in others {
            let (mut ui, mut other) = (ui(), ui());
            ui.command(from);
            other.command(from);

            ui.keys(&format!("g{letter}"));
            other.command(command);

            assert!(is_on(&ui, tab), "g{letter} from {from}:\n{}", ui.text());
            assert_eq!(ui.text(), other.text(), "g{letter} from {from}");
        }
    }
}

#[test]
fn g_and_a_letter_leave_a_story_a_pull_request_and_the_help() {
    let pull_request = || {
        let mut ui = ui();
        ui.double_click("Token refresh");
        assert!(ui.shows("Checks"), "{}", ui.text());
        ui
    };
    let help = || {
        let mut ui = ui();
        ui.keys("?");
        ui
    };
    let places: [fn() -> Ui; 3] = [story, pull_request, help];
    for place in places {
        let mut ui = place();
        ui.keys("gb");
        assert!(is_on(&ui, "[Board"), "{}", ui.text());
        assert!(ui.shows("In Progress"), "{}", ui.text());
    }
}

#[test]
fn g_and_a_letter_leave_a_program_that_nobody_types_in() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.ui.keys("gb");
    assert!(is_on(&split.ui, "[Board"), "{}", split.ui.text());
}

#[test]
fn gg_and_gs_stay() {
    let mut ui = ui();
    ui.command(":backlog");
    let top = ui.text();
    ui.keys("jjj");
    assert_ne!(ui.text(), top);
    ui.keys("gg");
    assert_eq!(ui.text(), top);

    ui.command(":agents");
    ui.keys("gs");
    assert!(title_of_page(&ui).starts_with(" PAY-"), "{}", ui.text());
}

#[test]
fn nothing_happens_while_typing() {
    for start in ["/", ":", "w"] {
        let mut ui = ui();
        ui.command(":backlog");
        ui.keys(start);
        ui.keys("gb");
        assert!(is_on(&ui, "[Backlog"), "after {start}:\n{}", ui.text());
        assert!(!ui.hints().contains("w My work"), "{}", ui.hints());
    }
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.ui.keys("i");
    split.ui.keys("gb");
    assert!(is_on(&split.ui, "[Agents"), "{}", split.ui.text());
}

#[test]
fn after_g_the_hints_say_where_it_can_lead() {
    for command in SCREENS.map(|(_, command, _)| command) {
        let mut ui = ui();
        ui.command(command);
        ui.keys("g");
        assert!(ui.hints().contains(FOLLOWING), "{command}: {}", ui.hints());
        assert!(ui.hints().contains("g Top"), "{}", ui.hints());
        // Only the list of agents has stories to go to.
        assert_eq!(ui.hints().contains("s Story"), command == ":agents");
        ui.key(ESC);
        assert!(!ui.hints().contains("w My work"), "{}", ui.hints());
    }
    let mut ui = story();
    ui.keys("g");
    assert!(ui.hints().contains(FOLLOWING), "{}", ui.hints());
}

#[test]
fn a_program_that_nobody_types_in_has_these_hints_too() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.ui.keys("g");
    let hints = split.ui.hints();
    assert!(hints.contains("w My work   b Board"), "{hints}");
}

#[test]
fn what_follows_g_can_be_clicked() {
    for (letter, _, tab) in SCREENS {
        let mut ui = ui();
        ui.command(if letter == "b" { ":work" } else { ":board" });
        ui.keys("g");
        let row = ui.size.1 - 1;
        let hint = format!(" {letter} {}", &tab[1..]);
        let mut places = ui.places_of(&hint).into_iter();
        let place = places.rfind(|(_, y)| *y == row);
        let (x, y) = place.unwrap_or_else(|| panic!("no {hint}: {}", ui.hints()));

        ui.mouse(LEFT, (x + 1, y));

        assert!(is_on(&ui, tab), "{hint}:\n{}", ui.text());
        assert!(!ui.hints().contains("w My work"), "{}", ui.hints());
    }
}

#[test]
fn a_small_window_has_room_for_all_screens() {
    let mut ui = Ui::demo();
    ui.size = (80, 24);
    ui.keys("g");
    let closer = FOLLOWING.replace("   ", "  ");
    assert!(ui.hints().contains(&closer), "{}", ui.text());

    // What stands closer together is still where the mouse finds it.
    ui.click("o Log");
    assert!(is_on(&ui, "[Log"), "{}", ui.text());
}

#[test]
fn your_own_keys_are_shown() {
    let mut ui = with_keys(&[("go_to_board", &["g z"]), ("go_to_log", &["z"])]);
    ui.keys("g");
    assert!(ui.hints().contains("z Board"), "{}", ui.hints());
    assert!(!ui.hints().contains(" Log"), "{}", ui.hints());
    ui.keys("z");
    assert!(is_on(&ui, "[Board"), "{}", ui.text());
    ui.keys("z");
    assert!(is_on(&ui, "[Log"), "{}", ui.text());

    ui.size = (120, 90);
    ui.keys("?");
    let lines = ui.lines();
    let is_there = lines.iter().any(|line| {
        let rest = line.split_once(" gz ").map(|(_, rest)| rest.trim_start());
        rest.is_some_and(|rest| rest.starts_with("Go to the board"))
    });
    assert!(is_there, "{}", ui.text());
}

#[test]
fn all_your_own_keys_that_can_follow_are_shown() {
    let own: &[(&str, &[&str])] = &[
        ("comment", &["g c"]),
        ("approve", &["g y"]),
        ("go_to_log", &["z o"]),
        ("edit", &["z e"]),
    ];
    let mut ui = with_keys(own);
    ui.size = (160, 30);
    ui.command(":backlog");
    ui.keys("g");
    let hints = ui.hints();
    assert!(hints.contains("w My work"), "{hints}");
    assert!(hints.contains("c Comment"), "{hints}");
    // There is no pull request to approve.
    assert!(!hints.contains("y Approve"), "{hints}");
    ui.key(ESC);
    ui.keys("z");
    let hints = ui.hints();
    assert!(hints.contains("o Log"), "{hints}");
    assert!(hints.contains("e Edit"), "{hints}");
    ui.click("e Edit");
    assert!(ui.shows("Edit PAY-"), "{}", ui.text());
}

/// What is chosen behind the help is out of sight.
#[test]
fn in_the_help_only_what_works_there_can_follow() {
    let mut ui = with_keys(&[("comment", &["g c"]), ("mute", &["g x"])]);
    ui.size = (160, 30);
    ui.command(":agents");
    ui.keys("?");
    ui.keys("g");
    let hints = ui.hints();
    assert!(hints.contains("w My work"), "{hints}");
    assert!(!hints.contains("s Story"), "{hints}");
    assert!(!hints.contains("c Comment"), "{hints}");
}

/// Its numbers are for what was clicked, and who knows them doesn't look again.
#[test]
fn the_way_back_is_not_in_the_list_of_a_right_click() {
    let list = |mut ui: Ui| {
        ui.keys("gb");
        ui.right_click("PAY-155");
        assert!(ui.shows("Card right"), "{}", ui.text());
        ui.lines()[1..28].to_vec()
    };
    assert_eq!(list(story()), list(ui()));
}

#[test]
fn esc_leads_back_to_where_i_was() {
    for (letter, _, tab) in SCREENS.into_iter().filter(|(x, ..)| *x != "l") {
        let mut ui = ui();
        ui.command(":backlog");
        ui.keys("jjj");
        let before = ui.lines()[1..20].to_vec();

        ui.keys(&format!("g{letter}"));
        assert!(is_on(&ui, tab));
        ui.key(ESC);

        assert_eq!(ui.lines()[1..20], before, "after g{letter}");
    }
}

#[test]
fn esc_leads_back_to_the_open_story() {
    let mut ui = story();
    ui.keys("3");
    let before = ui.text();

    ui.keys("gb");
    assert!(!has_story(&ui));
    ui.key(ESC);
    assert_eq!(ui.text(), before);

    // And from there on as before.
    ui.key(ESC);
    assert!(is_on(&ui, "[Backlog") && !has_story(&ui), "{}", ui.text());
}

#[test]
fn a_command_and_a_click_on_a_tab_lead_back_the_same_way() {
    let mut ui = story();
    ui.command(":board");
    ui.key(ESC);
    assert!(has_story(&ui), "{}", ui.text());

    // The names of the screens stand above the help, but not above a story.
    ui.keys("?");
    ui.click("Pipelines");
    assert!(is_on(&ui, "[Pipelines"), "{}", ui.text());
    ui.key(ESC);
    assert!(has_story(&ui), "{}", ui.text());
}

#[test]
fn esc_goes_through_several_screens_and_shows_each_once() {
    let mut ui = ui();
    for keys in ["gb", "gl", "gb", "gl", "gp"] {
        ui.keys(keys);
    }
    for tab in ["[Backlog", "[Board", "[My work", "[My work"] {
        ui.key(ESC);
        assert!(is_on(&ui, tab), "{tab}:\n{}", ui.text());
    }
}

#[test]
fn esc_clears_a_filter_first() {
    let mut ui = story();
    ui.keys("gb");
    ui.command("/PAY-1");
    assert!(
        ui.hints().contains("Esc Clear the filter"),
        "{}",
        ui.hints()
    );
    ui.key(ESC);
    assert!(is_on(&ui, "[Board"), "{}", ui.text());
    ui.key(ESC);
    assert!(has_story(&ui), "{}", ui.text());
}

/// Esc is what many people press to put a message away.
#[test]
fn esc_puts_a_refusal_away_first() {
    let mut ui = story();
    ui.keys("gb");
    ui.click("PAY-155");
    assert_eq!(ui.keys("L").len(), 1, "{}", ui.text());
    ui.app.on_message(failed(1, "Jira refused it."));
    assert!(!ui.hints().contains("Esc Back"), "{}", ui.hints());
    assert!(ui.shows("Jira refused it."), "{}", ui.text());
    ui.key(ESC);
    assert!(is_on(&ui, "[Board"), "{}", ui.text());
    assert!(!ui.shows("Jira refused it."), "{}", ui.text());
    ui.key(ESC);
    assert!(has_story(&ui), "{}", ui.text());
}

/// In a small window, a run covers the list.
#[test]
fn esc_leads_from_a_run_to_the_list_first() {
    let mut ui = story();
    ui.size = (80, 24);
    ui.keys("gp");
    let list = ui.text();
    ui.ctrl('w');
    ui.keys("l");
    assert_ne!(ui.text(), list);
    ui.key(ESC);
    assert_eq!(ui.text(), list);
    ui.key(ESC);
    assert!(has_story(&ui), "{}", ui.text());
}

#[test]
fn half_a_sequence_is_taken_back_and_nothing_else() {
    let mut ui = ui();
    ui.keys("gbg");
    ui.key(ESC);
    assert!(is_on(&ui, "[Board"), "{}", ui.text());
}

/// The stories beside the agents are in their panes.
#[test]
fn esc_leads_back_to_the_panes_as_they_were() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    let before = split.ui.lines()[1..40].to_vec();
    split.ui.keys("gb");
    assert!(split.ui.hints().contains("Esc Back"));
    split.ui.key(ESC);
    split.tick();
    assert_eq!(split.ui.lines()[1..40], before);
}

#[test]
fn esc_leads_back_to_a_story_beside_the_agents() {
    let mut ui = ui();
    ui.command(":agents");
    ui.keys("gs");
    let before = ui.lines()[..28].to_vec();
    assert!(title_of_page(&ui).starts_with(" PAY-"), "{}", ui.text());
    ui.keys("gb");
    assert!(ui.hints().contains("Esc Back"), "{}", ui.hints());
    ui.key(ESC);
    assert_eq!(ui.lines()[..28], before);
}

/// The new account can have a story with the same key.
#[test]
fn another_account_leaves_no_story_to_go_back_to() {
    let of = |site: &str| {
        let mut data = with_works(snapshot());
        data.account = Some(accounts::account(site));
        ToUi::Snapshot(Box::new(data))
    };
    let mut ui = ui();
    ui.app.on_message(of("one.example"));
    ui.command(":backlog");
    ui.double_click("PAY-142");
    ui.keys("gb");
    ui.app.on_message(of("two.example"));
    ui.key(ESC);
    assert!(is_on(&ui, "[Backlog") && !has_story(&ui), "{}", ui.text());
}

#[test]
fn the_same_screen_again_is_no_step() {
    let mut ui = ui();
    ui.keys("gbgb");
    assert_eq!(ui.bottom(), " This screen is open already.");
    ui.keys("gb");
    ui.command(":board");
    ui.key(ESC);
    assert!(is_on(&ui, "[My work"), "{}", ui.text());
}

#[test]
fn the_key_of_the_open_screen_closes_what_lies_on_it() {
    let mut help = ui();
    help.keys("?");
    help.keys("gw");
    assert!(help.shows("Needs you"), "{}", help.text());

    let mut terminal = Split::columns(LARGE, &["alpha", "bravo"]);
    terminal.ui.keys("ga");
    assert_eq!(terminal.titles(), ["alpha"], "{}", terminal.ui.text());

    let mut waiting = with_pane_of(&ItemRef::Story(key(9999)));
    let mut early = with_shells(6);
    early.synced_at = None;
    waiting.app.on_message(ToUi::Snapshot(Box::new(early)));
    waiting.command(":agents");
    assert!(waiting.shows("Loading..."), "{}", waiting.text());
    waiting.keys("ga");
    assert!(!waiting.shows("Loading..."), "{}", waiting.text());
}

#[test]
fn from_a_program_esc_leads_to_the_list_first() {
    let mut split = Split::new(LARGE);
    split.open("alpha");
    split.ui.key(ESC);
    assert!(is_on(&split.ui, "[Agents"), "{}", split.ui.text());
    // Its filter goes next.
    assert!(split.ui.shows("1 shown"), "{}", split.ui.text());
    split.ui.key(ESC);
    assert!(split.ui.shows("/work/bravo"), "{}", split.ui.text());
    split.ui.key(ESC);
    assert!(is_on(&split.ui, "[My work"), "{}", split.ui.text());
}

/// Its own screen behind the story is a step, so nothing is lost by a wrong key.
#[test]
fn the_screen_behind_a_story_leads_back_to_it() {
    let mut ui = story();
    ui.keys("gl");
    assert!(is_on(&ui, "[Backlog") && !has_story(&ui), "{}", ui.text());
    ui.key(ESC);
    assert!(has_story(&ui), "{}", ui.text());
}

#[test]
fn a_story_that_is_gone_leaves_its_screen() {
    let mut ui = story();
    ui.keys("gb");
    let mut data = with_works(snapshot());
    data.stories.retain(|story| story.key.0 != "PAY-142");
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    ui.key(ESC);
    assert!(is_on(&ui, "[Backlog"), "{}", ui.text());
    assert!(!has_story(&ui), "{}", ui.text());
    assert_eq!(ui.bottom(), " PAY-142 isn't there any more.");
}

/// The list is open already, so Esc goes on to the screen before it.
#[test]
fn a_story_that_is_gone_from_the_open_screen_is_no_step() {
    let mut ui = story();
    ui.keys("gl");
    let mut data = with_works(snapshot());
    data.stories.retain(|story| story.key.0 != "PAY-142");
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    ui.key(ESC);
    assert!(is_on(&ui, "[My work"), "{}", ui.text());
    assert_eq!(ui.bottom(), " PAY-142 isn't there any more.");
}

#[test]
fn several_stories_of_another_account_are_no_steps() {
    let of = |site: &str| {
        let mut data = with_works(snapshot());
        data.account = Some(accounts::account(site));
        ToUi::Snapshot(Box::new(data))
    };
    let open_three = |ui: &mut Ui, back: &str| {
        for number in [142, 151, 155] {
            ui.double_click(&format!("PAY-{number}"));
            assert!(title_of_page(ui).starts_with(" PAY-"), "{}", ui.text());
            ui.keys(back);
        }
    };
    let mut on_backlog = ui();
    on_backlog.app.on_message(of("one.example"));
    on_backlog.command(":backlog");
    open_three(&mut on_backlog, "gl");
    on_backlog.app.on_message(of("two.example"));
    assert!(!on_backlog.hints().contains("Esc Back"));
    on_backlog.key(ESC);
    assert!(is_on(&on_backlog, "[My work"), "{}", on_backlog.text());

    // Without another screen there is no way back at all.
    let mut on_board = ui();
    on_board.app.on_message(of("one.example"));
    open_three(&mut on_board, "gw");
    on_board.app.on_message(of("two.example"));
    on_board.keys(" ");
    on_board.keys("back");
    assert!(
        on_board.shows("there is nothing to close"),
        "{}",
        on_board.text()
    );
}

#[test]
fn the_hints_say_when_esc_leads_back_to_a_story() {
    let mut ui = story();
    ui.keys("gb");
    assert!(ui.hints().contains("Esc Back"), "{}", ui.hints());
    ui.click("Esc Back");
    assert!(has_story(&ui), "{}", ui.text());
}

#[test]
fn the_menu_knows_the_way_back() {
    let mut ui = ui();
    ui.keys("gb");
    ui.keys(" ");
    ui.keys("back");
    assert!(!ui.shows("there is nothing to close"), "{}", ui.text());
}

/// The way through the links is as it was, too.
#[test]
fn esc_leads_back_to_a_story_and_to_those_before_it() {
    let mut ui = first(snapshot());
    follow(&mut ui, 151);
    ui.keys("gb");
    for number in ["151", "142"] {
        ui.key(ESC);
        let name = format!(" PAY-{number} ");
        assert!(title_of_page(&ui).starts_with(&name), "{}", ui.text());
    }
    ui.key(ESC);
    assert!(is_on(&ui, "[Backlog") && !has_story(&ui), "{}", ui.text());
}

#[test]
fn a_double_click_on_back_is_one_step_here_too() {
    let mut ui = story();
    ui.keys("gb");
    ui.double_click("Esc Back");
    assert!(has_story(&ui), "{}", ui.text());
}

/// Its answer came while the board was open.
#[test]
fn a_story_with_an_open_question_is_asked_for_again() {
    let mut ui = first(snapshot());
    asked(&mut ui, 20).expect("a newer text");
    ui.keys("gb");
    ui.key(ESC);
    assert_eq!(asked(&mut ui, 21).map(|(_, about)| about), Some(key(142)));
}

#[test]
fn a_story_that_changed_meanwhile_is_read_again() {
    let mut ui = first(snapshot());
    let sent = send_edit(&mut ui);
    ui.key(ESC);
    ui.keys("gb");
    answer_form(&mut ui, sent, saved());
    ui.key(ESC);
    assert_eq!(asked(&mut ui, 2).map(|(_, about)| about), Some(key(142)));
}

#[test]
fn the_way_back_has_at_most_20_steps() {
    let mut ui = Ui::showing(long());
    ui.size = (120, 60);
    ui.keys("gl");
    let is_open = |ui: &Ui| title_of_page(ui).starts_with(" PAY-9");
    for number in 901..925 {
        ui.double_click(&format!("PAY-{number}"));
        assert!(is_open(&ui), "{number}\n{}", ui.text());
        ui.keys("gl");
    }
    let mut steps = 0;
    for _ in 0..60 {
        ui.key(ESC);
        steps += usize::from(is_open(&ui));
    }
    assert_eq!(steps, 20, "{}", ui.text());
    assert!(is_on(&ui, "[Backlog"), "{}", ui.text());
}

#[test]
fn news_can_follow_g_only_if_there_is_some() {
    let mut ui = Ui::showing(snapshot());
    ui.size = (120, 30);
    ui.keys("g");
    assert!(!ui.hints().contains("m News"), "{}", ui.hints());
    ui.key(ESC);

    tell(&mut ui, REVIEW);
    ui.keys("g");
    assert!(ui.hints().contains("m News"), "{}", ui.hints());
    ui.keys("m");
    assert!(title_of_page(&ui).starts_with(" PAY-129 "), "{}", ui.text());
}
