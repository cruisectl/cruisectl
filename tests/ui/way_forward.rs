//! `Ctrl+o` and `Alt+Left` go back without ending anything first, and `Alt+Right` and
//! `Ctrl+i` go forward again, as in Neovim and in a browser.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use cruisectl::protocol::ToUi;
use cruisectl::ui::app::{App, Effect, Outer};
use cruisectl::ui::keymap::KeyMap;

use super::accounts;
use super::clicks::without;
use super::detail_support::{open_tab, session_in, show, title_of_page};
use super::split_support::{LARGE, Split};
use super::support::*;
use super::way_back::{first, follow, read};

const NOTHING_BACK: &str = " There is nothing to go back to. Space shows what you can do.";
const NOTHING_AHEAD: &str = " There is nothing to go forward to. This works after a step back.";
const CTRL_I_IS_TAB: &str =
    " Ctrl+i is Tab here: Alt+Right goes forward, Tab again goes to the next tab.";

fn ui() -> Ui {
    let mut ui = Ui::showing(with_works(snapshot()));
    ui.size = (120, 30);
    ui
}

fn story() -> Ui {
    let mut ui = ui();
    ui.command(":backlog");
    ui.double_click("PAY-142");
    assert!(has_story(&ui, 142), "{}", ui.text());
    ui
}

pub fn alt(ui: &mut Ui, code: KeyCode) -> Vec<Effect> {
    ui.buffer();
    let at = now() + std::time::Duration::from_secs(1);
    ui.app.on_key(KeyEvent::new(code, KeyModifiers::ALT), at)
}

fn forward(ui: &mut Ui) {
    alt(ui, KeyCode::Right);
}

fn has_story(ui: &Ui, number: u32) -> bool {
    title_of_page(ui).starts_with(&format!(" PAY-{number} "))
}

fn is_on(ui: &Ui, screen: &str) -> bool {
    ui.lines()[0].contains(screen)
}

/// Each leads back as far as `Esc` does.
#[test]
fn ctrl_o_and_alt_left_go_back_step_by_step() {
    type Back<'a> = &'a dyn Fn(&mut Ui);
    let ways: [Back<'_>; 3] = [
        &|ui| drop(ui.ctrl('o')),
        &|ui| drop(alt(ui, KeyCode::Left)),
        &|ui| drop(ui.key(ESC)),
    ];
    for back in ways {
        let mut ui = story();
        ui.keys("gb");
        back(&mut ui);
        assert!(has_story(&ui, 142), "{}", ui.text());
        back(&mut ui);
        assert!(is_on(&ui, "[Backlog"), "{}", ui.text());
        back(&mut ui);
        assert!(is_on(&ui, "[My work"), "{}", ui.text());
    }
}

#[test]
fn ctrl_o_leaves_a_filter_on() {
    let mut ui = story();
    ui.keys("gb");
    ui.command("/PAY-1");
    let board = ui.lines()[..28].to_vec();
    ui.ctrl('o');
    assert!(has_story(&ui, 142), "{}", ui.text());

    forward(&mut ui);
    assert_eq!(ui.lines()[..28], board);
}

#[test]
fn ctrl_o_leaves_the_search_in_a_story_on() {
    let mut ui = story();
    ui.command("/the");
    let page = ui.text();
    assert!(ui.shows("Search: the"), "{page}");
    ui.ctrl('o');
    assert!(is_on(&ui, "[Backlog"), "{}", ui.text());

    forward(&mut ui);
    assert_eq!(ui.text(), page);
}

#[test]
fn a_story_opens_again_as_it_was() {
    type Leave<'a> = (&'a str, &'a dyn Fn(&mut Ui));
    let mut ui = story();
    ui.keys("2jjj");
    let page = ui.text();
    let ways: [Leave<'_>; 3] = [
        ("Esc", &|ui| drop(ui.key(ESC))),
        ("Ctrl+o", &|ui| drop(ui.ctrl('o'))),
        ("a click on the way back", &|ui| drop(ui.click("Backlog"))),
    ];
    for (name, leave) in ways {
        leave(&mut ui);
        assert!(is_on(&ui, "[Backlog"), "{name}:\n{}", ui.text());
        // Looking around is no step.
        ui.keys("jj");
        forward(&mut ui);
        assert_eq!(ui.text(), page, "{name}");
    }
}

#[test]
fn each_story_on_the_way_opens_again() {
    let mut ui = first(snapshot());
    let one = ui.text();
    follow(&mut ui, 151);
    read(&mut ui, 151, &[133]);
    let two = ui.text();
    follow(&mut ui, 133);
    let three = ui.text();

    for _ in 0..3 {
        ui.ctrl('o');
    }
    assert!(ui.shows("Sprint 42  active"), "{}", ui.text());
    for page in [&one, &two, &three] {
        forward(&mut ui);
        assert_eq!(title_of(&ui), page.lines().next().unwrap_or_default());
    }
    forward(&mut ui);
    assert_eq!(ui.bottom(), NOTHING_AHEAD);
    // And the same way back.
    ui.key(ESC);
    assert_eq!(title_of(&ui), two.lines().next().unwrap_or_default());
}

fn title_of(ui: &Ui) -> String {
    ui.lines().swap_remove(0)
}

#[test]
fn screens_open_again_too() {
    let mut ui = story();
    ui.keys("gb");
    ui.keys("gp");
    for _ in 0..3 {
        ui.ctrl('o');
    }
    assert!(is_on(&ui, "[Backlog"), "{}", ui.text());
    forward(&mut ui);
    assert!(has_story(&ui, 142), "{}", ui.text());
    forward(&mut ui);
    assert!(is_on(&ui, "[Board"), "{}", ui.text());
    forward(&mut ui);
    assert!(is_on(&ui, "[Pipelines"), "{}", ui.text());
    ui.key(ESC);
    assert!(is_on(&ui, "[Board"), "{}", ui.text());
    ui.key(ESC);
    assert!(has_story(&ui, 142), "{}", ui.text());
}

/// The bare list behind a story is a step of its own.
#[test]
fn the_screen_behind_a_story_opens_again() {
    let mut ui = story();
    ui.keys("gl");
    ui.ctrl('o');
    assert!(has_story(&ui, 142), "{}", ui.text());
    forward(&mut ui);
    assert!(is_on(&ui, "[Backlog"), "{}", ui.text());
    ui.ctrl('o');
    assert!(has_story(&ui, 142), "{}", ui.text());
}

#[test]
fn a_number_goes_that_many_steps() {
    let mut ui = story();
    ui.keys("gb");
    ui.keys("gp");
    ui.keys("3");
    ui.ctrl('o');
    assert!(is_on(&ui, "[Backlog"), "{}", ui.text());
    ui.keys("2");
    forward(&mut ui);
    assert!(is_on(&ui, "[Board"), "{}", ui.text());
    // As far as it goes.
    ui.keys("999");
    ui.ctrl('o');
    assert!(is_on(&ui, "[My work"), "{}", ui.text());
    assert_eq!(ui.bottom(), NOTHING_BACK);
}

#[test]
fn a_new_step_ends_the_way_forward() {
    type Step<'a> = &'a dyn Fn(&mut Ui);
    let steps: [Step<'_>; 3] = [
        &|ui| {
            ui.double_click("PAY-139");
            ui.key(ESC);
            ui.key(ESC);
        },
        &|ui| {
            ui.keys("gb");
        },
        &|ui| {
            ui.key(TAB);
        },
    ];
    for step in steps {
        let mut ui = story();
        ui.key(ESC);
        step(&mut ui);
        let before = ui.lines()[..28].to_vec();
        forward(&mut ui);
        assert!(!has_story(&ui, 142), "{}", ui.text());
        if before == ui.lines()[..28] {
            assert_eq!(ui.bottom(), NOTHING_AHEAD);
        }
    }
}

/// Not what was closed before it either: the user has been elsewhere since.
#[test]
fn a_step_back_from_elsewhere_begins_the_way_anew() {
    let mut ui = story();
    ui.key(ESC);
    ui.double_click("PAY-139");
    ui.key(ESC);
    forward(&mut ui);
    assert!(has_story(&ui, 139), "{}", ui.text());
    forward(&mut ui);
    assert!(has_story(&ui, 139), "{}", ui.text());
    assert_eq!(ui.bottom(), NOTHING_AHEAD);
}

/// The user stands where the step back led to, but has been elsewhere since.
#[test]
fn another_screen_in_between_ends_the_way_forward() {
    let mut ui = story();
    ui.key(ESC);
    ui.keys("gb");
    ui.keys("gl");
    forward(&mut ui);
    assert!(is_on(&ui, "[Backlog"), "{}", ui.text());
    assert_eq!(ui.bottom(), NOTHING_AHEAD);
}

#[test]
fn a_program_on_the_way_keeps_what_is_behind_it() {
    let mut split = Split::new(LARGE);
    split.open("alpha");
    split.ui.keys("gb");
    split.ui.ctrl('o');
    assert_eq!(split.titles(), ["alpha"], "{}", split.ui.text());
    split.ui.ctrl('o');
    assert!(split.titles().is_empty(), "{}", split.ui.text());

    forward(&mut split.ui);
    split.tick();
    assert_eq!(split.titles(), ["alpha"], "{}", split.ui.text());
    forward(&mut split.ui);
    assert!(is_on(&split.ui, "[Board"), "{}", split.ui.text());
}

#[test]
fn a_step_forward_closes_the_help() {
    let mut ui = story();
    let page = ui.text();
    ui.key(ESC);
    ui.keys("?");
    forward(&mut ui);
    assert_eq!(ui.text(), page);
}

#[test]
fn without_a_step_the_keys_say_so() {
    let mut ui = ui();
    ui.ctrl('o');
    assert_eq!(ui.bottom(), NOTHING_BACK);
    forward(&mut ui);
    assert_eq!(ui.bottom(), NOTHING_AHEAD);
    assert!(is_on(&ui, "[My work"), "{}", ui.text());
}

#[test]
fn a_program_opens_again() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    let before = split.ui.lines()[..40].to_vec();
    split.ctrl('o');
    assert_eq!(split.titles(), ["alpha"], "{}", split.ui.text());
    split.ui.keys("jj");
    forward(&mut split.ui);
    split.tick();
    assert_eq!(split.ui.lines()[..40], before);

    // While typing, these keys are for the program.
    split.keys("i");
    split.told();
    split.ctrl('o');
    assert_eq!(split.titles(), ["alpha", "bravo"]);
    assert_eq!(split.typed()["bravo"], "^o");
}

/// What was closed in one pane must not take the place of another.
#[test]
fn the_way_forward_belongs_to_its_pane() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.key(ESC);
    assert_eq!(split.titles(), ["alpha"]);
    split.window("h");
    forward(&mut split.ui);
    split.tick();
    assert_eq!(split.titles(), ["alpha"], "{}", split.ui.text());
    assert_eq!(split.ui.bottom(), NOTHING_AHEAD);
    split.window("l");
    forward(&mut split.ui);
    split.tick();
    assert_eq!(split.titles(), ["alpha", "bravo"], "{}", split.ui.text());
}

/// It is closed by hand and not by a step back, and what was closed before it is long past.
#[test]
fn another_program_in_the_pane_ends_the_way_forward() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.ctrl('o');
    split.open("alpha");
    split.ui.keys("ga");
    let before = split.titles();
    forward(&mut split.ui);
    split.tick();
    assert_eq!(split.titles(), before, "{}", split.ui.text());
    assert_eq!(split.ui.bottom(), NOTHING_AHEAD);
}

#[test]
fn a_program_in_a_new_pane_ends_the_way_forward() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.ctrl('o');
    split.keys("/coral");
    split.key(KeyCode::Enter);
    split.window("v");
    split.window("h");
    let before = split.titles();
    assert_eq!(before, ["alpha", "coral"], "{}", split.ui.text());
    forward(&mut split.ui);
    split.tick();
    assert_eq!(split.titles(), before, "{}", split.ui.text());
    assert_eq!(split.ui.bottom(), NOTHING_AHEAD);
}

#[test]
fn a_program_that_is_gone_says_so() {
    let mut split = Split::new(LARGE);
    split.open("alpha");
    split.key(ESC);
    let mut data = snapshot();
    data.shells.clear();
    show(&mut split.ui, data);
    forward(&mut split.ui);
    let text = " That terminal isn't there any more.";
    assert_eq!(split.ui.bottom(), text, "{}", split.ui.text());
}

#[test]
fn a_story_beside_the_agents_opens_again() {
    let mut ui = ui();
    ui.command(":agents");
    ui.keys("gs");
    ui.key(TAB);
    let before = ui.lines()[..28].to_vec();
    ui.ctrl('o');
    assert_ne!(ui.lines()[..28], before);
    forward(&mut ui);
    assert_eq!(ui.lines()[..28], before);
}

/// How many panes show a story.
fn stories(split: &Split) -> usize {
    split.ui.places_of("1 Overview").len()
}

/// Its pane closes with it, so the way forward begins in the list beside.
#[test]
fn a_story_in_a_pane_beside_the_list_opens_again() {
    // Without a terminal, all there is of an agent is its recorded output in the story.
    for has_terminal in [true, false] {
        for is_escape in [true, false] {
            let mut split = Split::new(LARGE);
            split.keys("/PAY-151");
            split.key(KeyCode::Enter);
            if has_terminal {
                split.window("v");
                split.keys("gs");
            } else {
                split.without_terminal = vec![session_in(&mut snapshot(), 151).id];
                split.window("v");
            }
            let case = format!("terminal: {has_terminal}, Esc: {is_escape}");
            assert_eq!((split.lists(), stories(&split)), (1, 1), "{case}");

            if is_escape {
                split.key(ESC);
            } else {
                split.ctrl('o');
            }
            assert_eq!((split.lists(), stories(&split)), (1, 0), "{case}");
            forward(&mut split.ui);
            split.tick();
            let text = split.ui.text();
            assert_eq!(stories(&split), 1, "{case}\n{text}");
            assert!(!text.contains(NOTHING_AHEAD), "{case}\n{text}");
            split.key(ESC);
            assert_eq!((split.lists(), stories(&split)), (1, 0), "{case}");
        }
    }
}

#[test]
fn a_story_that_is_gone_is_skipped() {
    let mut ui = first(snapshot());
    follow(&mut ui, 151);
    ui.key(ESC);
    ui.key(ESC);
    show(&mut ui, without("PAY-142"));
    forward(&mut ui);
    assert!(has_story(&ui, 151), "{}", ui.text());
    assert_eq!(ui.bottom(), " PAY-142 isn't there any more.");
}

/// The new account can have a story with the same key.
#[test]
fn another_account_leaves_nothing_ahead() {
    let of = |site: &str| {
        let mut data = with_works(snapshot());
        data.account = Some(accounts::account(site));
        ToUi::Snapshot(Box::new(data))
    };
    let mut ui = ui();
    ui.app.on_message(of("one.example"));
    ui.command(":backlog");
    ui.double_click("PAY-142");
    ui.key(ESC);
    ui.app.on_message(of("two.example"));
    forward(&mut ui);
    assert!(!has_story(&ui, 142), "{}", ui.text());
    assert_eq!(ui.bottom(), NOTHING_AHEAD);
}

#[test]
fn the_help_closes_with_ctrl_o() {
    let mut ui = story();
    let page = ui.text();
    ui.keys("?");
    ui.ctrl('o');
    assert_eq!(ui.text(), page);
}

/// Only some terminals tell it from Tab, which it is in all others.
#[test]
fn ctrl_i_goes_forward_and_is_tab_in_a_form() {
    let mut ui = story();
    ui.key(ESC);
    ui.ctrl('i');
    assert!(has_story(&ui, 142), "{}", ui.text());

    let (mut one, mut other) = (story(), story());
    for ui in [&mut one, &mut other] {
        ui.keys("e");
        assert!(ui.shows("Edit PAY-142"), "{}", ui.text());
    }
    one.ctrl('i');
    other.key(TAB);
    assert_eq!(one.text(), other.text());
}

/// Whoever gives that action another key has Tab twice there, as in every other terminal.
#[test]
fn ctrl_i_without_a_meaning_is_tab() {
    let mut ui = with_own_keys(&["alt+right"]);
    ui.ctrl('i');
    assert!(is_on(&ui, "[Board"), "{}", ui.text());
    // So nobody expects anything else of Tab.
    ui.ctrl('o');
    ui.key(TAB);
    assert!(is_on(&ui, "[Board"), "{}", ui.text());
}

/// These keys lead forward.
fn with_own_keys(keys: &[&str]) -> Ui {
    let keys = keys.iter().map(ToString::to_string).collect();
    let own = [("way_forward".to_string(), keys)];
    let keymap = KeyMap::with(&own.into()).expect("valid keys");
    let mut ui = Ui::with(App::new(keymap));
    ui.app.on_message(same_version());
    show(&mut ui, snapshot());
    ui
}

/// Who knows Vim presses Ctrl+i after Ctrl+o, and most terminals send Tab for it. That must not
/// lead somewhere else without a word.
#[test]
fn tab_right_after_ctrl_o_can_be_ctrl_i() {
    let mut ui = story();
    ui.keys("gb");
    ui.ctrl('o');
    ui.ctrl('o');
    let list = ui.lines()[..28].to_vec();
    ui.key(TAB);
    assert_eq!(ui.lines()[..28], list);
    assert_eq!(ui.bottom(), CTRL_I_IS_TAB);
    forward(&mut ui);
    assert!(has_story(&ui, 142), "{}", ui.text());
    forward(&mut ui);
    assert!(is_on(&ui, "[Board"), "{}", ui.text());

    // The second one is meant as Tab, also in a story.
    ui.ctrl('o');
    ui.key(TAB);
    assert_eq!(open_tab(&ui), "1 Overview");
    assert_eq!(ui.bottom(), CTRL_I_IS_TAB);
    ui.key(TAB);
    assert_eq!(open_tab(&ui), "2 Story");
    ui.ctrl('o');
    ui.key(TAB);
    ui.key(TAB);
    assert!(is_on(&ui, "[Pipelines"), "{}", ui.text());
}

/// The last line must not promise a way forward that isn't there.
#[test]
fn tab_is_tab_after_a_ctrl_o_that_led_nowhere() {
    let mut ui = ui();
    ui.ctrl('o');
    ui.key(TAB);
    assert!(is_on(&ui, "[Board"), "{}", ui.text());
    assert_ne!(ui.bottom(), CTRL_I_IS_TAB);
}

/// `q` closes what `Ctrl+o` leaves, so it leads forward again as well.
#[test]
fn what_q_closed_opens_again() {
    for close in ["q", ":q"] {
        let mut ui = story();
        if close == "q" {
            ui.keys(close);
        } else {
            ui.command(close);
        }
        assert!(!has_story(&ui, 142), "{close}:\n{}", ui.text());
        forward(&mut ui);
        assert!(has_story(&ui, 142), "{close}:\n{}", ui.text());
    }
}

#[test]
fn tab_is_tab_when_ctrl_i_cant_be_meant() {
    type Before<'a> = (&'a str, &'a dyn Fn(&mut Ui));
    let ways: [Before<'_>; 4] = [
        ("Esc", &|ui| drop(ui.key(ESC))),
        ("Alt+Left", &|ui| drop(alt(ui, KeyCode::Left))),
        ("another key", &|ui| {
            ui.ctrl('o');
            ui.keys("j");
        }),
        ("a click", &|ui| {
            ui.ctrl('o');
            ui.click("PAY-139");
        }),
    ];
    for (name, before) in ways {
        let mut ui = story();
        before(&mut ui);
        ui.key(TAB);
        assert!(is_on(&ui, "[Pipelines"), "{name}:\n{}", ui.text());
    }

    let mut ui = story();
    ui.app = std::mem::replace(&mut ui.app, Ui::fresh().app).with_outer(Outer {
        has_exact_keys: true,
        ..Outer::default()
    });
    ui.ctrl('o');
    ui.key(TAB);
    assert!(is_on(&ui, "[Pipelines"), "{}", ui.text());
}

#[test]
fn it_names_the_own_key_that_goes_forward() {
    let says = [
        (["ctrl+i", "ctrl+n"].as_slice(), "Ctrl+n goes forward"),
        (&["ctrl+i"], "Space leads forward"),
    ];
    for (keys, says) in says {
        let mut ui = with_own_keys(keys);
        ui.keys("gb");
        ui.ctrl('o');
        ui.key(TAB);
        let says = format!(" Ctrl+i is Tab here: {says}, Tab again goes to the next tab.");
        assert_eq!(ui.bottom(), says);
        assert!(is_on(&ui, "[My work"), "{}", ui.text());
    }
}

/// What needs you is one step, and it opens again with its place in the round.
#[test]
fn what_needs_you_opens_again() {
    let mut ui = ui();
    ui.keys("gngn");
    let page = title_of(&ui);
    ui.key(ESC);
    assert!(is_on(&ui, "[My work"), "{}", ui.text());
    forward(&mut ui);
    assert_eq!(title_of(&ui), page);
    ui.keys("gn");
    assert!(ui.bottom().starts_with(" 3 of "), "{}", ui.bottom());
}

/// The menu names both, so nobody has to know the keys.
#[test]
fn the_menu_offers_what_leads_somewhere() {
    let mut ui = story();
    ui.key(ESC);
    ui.keys(" ");
    ui.keys("forward");
    ui.key(ENTER);
    assert!(has_story(&ui, 142), "{}", ui.text());
    assert_eq!(open_tab(&ui).chars().next(), Some('1'), "{}", ui.text());
}
