//! The menu of everything that the user can do, to search in.

use std::fmt::Write;
use std::sync::OnceLock;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEventKind};
use cruisectl::domain::proof::SeenCheck;
use cruisectl::domain::slides::StoryState;
use cruisectl::domain::work::{Hold, Phase};
use cruisectl::domain::{
    Actor, AiRequest, AiResult, AiStory, DeedId, Denied, Doubt, How, Mute, PostStage, Right,
    SessionState, Snapshot, StoryAnswer, StoryKey, StoryRequest,
};
use cruisectl::protocol::{PROTOCOL, ToEngine, ToUi};
use cruisectl::ui::app::{App, Effect};
use cruisectl::ui::keymap::KeyMap;
use cruisectl::ui::text::width;
use ratatui::Terminal;
use ratatui::backend::{Backend, TestBackend};
use ratatui::layout::Position;
use uuid::Uuid;

use super::changing_checks::at_criterion;
use super::clicks::{offers, split};
use super::detail_support::{detail, open_tab, pr, show, story, tab, two_prs, with};
use super::lists::{cursor_row, go_to, log_entry, open, with_log, without_cursor};
use super::new_story_support::{answer, asked};
use super::posts_support::{at as click_on, story_with, talk, unsent};
use super::split_kept::with_pane_of;
use super::split_support::Split;
use super::support::*;
use super::terminal_support::{ID as SHELL, Running, with_shell};
use super::works_support::{id, one, open_work, queue, red_page, works_in};
use super::{accounts, report, slides};

const SPACE: KeyCode = KeyCode::Char(' ');
/// Room for every entry at once, and for those that others will add. The menu only takes three
/// fifths of the window.
const HIGH: (u16, u16) = (80, 320);
const CHANGED: &str = "This has changed, so nothing was done.";
const NOT_NOW: &str = "Not possible now";

/// A row of the menu.
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    text: String,
    /// Why it isn't possible now.
    why: Option<String>,
    /// Or its command, if it has no key.
    keys: String,
    place: (u16, u16),
}

/// Where the menu begins.
fn top(ui: &Ui) -> usize {
    let lines = ui.lines();
    let top = lines.iter().position(|line| line.starts_with("━ Menu"));
    top.unwrap_or_else(|| panic!("no menu in\n{}", ui.text()))
}

fn is_open(ui: &Ui) -> bool {
    ui.lines().iter().any(|line| line.starts_with("━ Menu"))
}

/// All that the menu lists, as far as the window has room.
fn entries(ui: &Ui) -> Vec<Entry> {
    let lines = ui.lines();
    // Below the title and the search, and above the hints.
    let first = top(ui) + 3;
    let rows = lines.iter().enumerate().skip(first);
    let rows = rows.take_while(|(_, line)| !line.contains("Enter Do it"));
    let mut is_possible = true;
    let mut all = Vec::new();
    for (y, line) in rows {
        if line.trim() == NOT_NOW {
            is_possible = false;
        }
        let Some(rest) = line
            .strip_prefix("     ")
            .or(line.strip_prefix(" ❯   "))
            .filter(|rest| !rest.is_empty())
        else {
            continue;
        };
        let parts = rest.split("  ").map(str::trim);
        let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
        let (text, why, keys) = match (&parts[..], is_possible) {
            ([text, keys], true) => (text, None, keys),
            ([text, why, keys], false) => (text, Some((*why).to_string()), keys),
            _ => panic!("{line:?} in\n{}", ui.text()),
        };
        all.push(Entry {
            text: (*text).to_string(),
            why,
            keys: (*keys).to_string(),
            place: (6, u16::try_from(y).expect("a row")),
        });
    }
    all
}

/// The menu on this screen, with all that it lists.
fn listed(mut ui: Ui) -> Vec<Entry> {
    // Beside each other, panes need their columns.
    ui.size.1 = HIGH.1;
    ui.key(SPACE);
    entries(&ui)
}

fn texts(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.text.as_str()).collect()
}

/// The entry in the row with the cursor.
fn chosen(ui: &Ui) -> Option<String> {
    let lines = ui.lines();
    let mut rows = lines[top(ui)..].iter();
    let row = rows.find_map(|line| line.strip_prefix(" ❯   "))?;
    row.split("  ").next().map(str::to_string)
}

/// Presses keys as they are shown, or types the command.
fn press(ui: &mut Ui, shown: &str) -> Vec<Effect> {
    let named = |name: &str| {
        let code = match name {
            "Enter" => ENTER,
            "Esc" => ESC,
            "Tab" => TAB,
            "Shift+Tab" => KeyCode::BackTab,
            _ => return None,
        };
        Some(vec![KeyEvent::from(code)])
    };
    let is_command = shown.starts_with(':') && shown.len() > 1;
    let parts = shown.split_inclusive(|c| c == ' ' && !is_command);
    let events = parts.map(str::trim_end).flat_map(|part| {
        if let Some(letter) = part.strip_prefix("Ctrl+") {
            let code = match letter {
                "Down" => KeyCode::Down,
                "Up" => KeyCode::Up,
                _ => KeyCode::Char(letter.chars().next().expect("a letter")),
            };
            return vec![KeyEvent::new(code, KeyModifiers::CONTROL)];
        }
        if part == "Alt+Right" {
            return vec![KeyEvent::new(KeyCode::Right, KeyModifiers::ALT)];
        }
        let letters = || part.chars().map(KeyCode::Char).map(KeyEvent::from);
        named(part).unwrap_or_else(|| letters().collect())
    });
    let end = is_command.then(|| KeyEvent::from(ENTER));
    let events: Vec<_> = events.chain(end).collect();
    let later = now() + std::time::Duration::from_secs(1);
    ui.buffer();
    let press = |event| ui.app.on_key(event, later);
    events.into_iter().flat_map(press).collect()
}

/// Each number of a request is made up anew.
fn told(effects: &[Effect]) -> String {
    let text = format!("{effects:?}");
    let is_part = |c: char| c.is_ascii_hexdigit() || c == '-';
    let mut words = text.split_inclusive(|c| !is_part(c));
    let mut known = String::new();
    words
        .try_for_each(|word| {
            let is_uuid = word.trim_end_matches(|c| !is_part(c)).len() == 36;
            write!(known, "{}", if is_uuid { "ID" } else { word })
        })
        .expect("written");
    known
}

/// A name, and how to get there.
type Place = (&'static str, fn() -> Ui);

/// Made once, because the tests that try everything need it a thousand times.
fn data() -> Snapshot {
    static DATA: OnceLock<Snapshot> = OnceLock::new();
    DATA.get_or_init(real_snapshot).clone()
}

/// Like [`open`], without a look at the screen for each letter.
fn at(command: &str, data: Snapshot) -> Ui {
    let mut ui = Ui::showing(data);
    for letter in command.chars() {
        ui.blind_key(KeyCode::Char(letter));
    }
    ui.blind_key(ENTER);
    ui
}

fn selected() -> Ui {
    let mut ui = at(":backlog", data());
    ui.keys("vjv");
    ui
}

fn filtered() -> Ui {
    let mut ui = at(":backlog", data());
    ui.keys("/PAY-15");
    ui.key(ENTER);
    ui
}

fn of_mine() -> Ui {
    detail(data(), pr(88))
}

fn of_lena(number: &str) -> Ui {
    let mut ui = tab(data(), pr(91), number);
    ui.size = (80, 24);
    ui
}

fn searched() -> Ui {
    let mut ui = detail(data(), story(142));
    ui.keys("/the");
    ui.key(ENTER);
    ui
}

fn settled() -> Ui {
    let mut data = with_log(data());
    let entry = log_entry(3, Actor::Me, "Move to Done", "PAY-133", "Nobody knows");
    data.doubts = vec![Doubt {
        id: DeedId("1".into()),
        since: entry.at,
        is_taken: false,
        at: entry.at,
        what: entry.what.clone(),
        target: "PAY-133".into(),
    }];
    data.log[0] = entry;
    at(":log", data)
}

fn without_engine() -> Ui {
    let mut ui = at(":board", data());
    ui.app.on_disconnect();
    ui
}

/// The Story tab with the cursor on this comment.
fn on_comment(text: &str) -> Ui {
    let mut ui = story_with(talk());
    ui.size = (80, 24);
    click_on(&mut ui, text);
    ui
}

fn a_story_that_can_not_be_undone() -> Ui {
    let mut ui = at(":board", data());
    ui.app.on_message(can_undo(0, "PAY-1 to Done"));
    ui
}

/// The page of a work, which waits for this.
fn work_held(hold: Hold) -> Ui {
    let mut ui = open_work(one(|work| work.hold = Some(hold)), red_page());
    ui.size = (80, 24);
    ui
}

/// The list of works with the only one, in this phase.
fn work_in(phase: Phase) -> Ui {
    at(":queue", one(|work| work.phase = phase))
}

/// An AI has just made PAY-201, which `u` takes back.
fn with_a_made_story() -> Ui {
    let mut ui = at(":board", data());
    let (ask, _) = asked(&ui.command(":ai pay by invoice"));
    answer(&mut ui, ask, made("PAY-201\u{202e}"));
    // The message would go with the next key.
    ui.key(ESC);
    ui
}

fn made(name: &str) -> StoryAnswer {
    StoryAnswer::AiEnded(AiResult {
        made: vec![AiStory {
            id: Uuid::from_u128(1),
            key: StoryKey(name.into()),
        }],
        text: format!("Created {name}, written by Claude Code."),
        is_ok: true,
        unsaved: Vec::new(),
    })
}

fn with_another_version() -> Ui {
    let mut ui = at(":board", data());
    ui.app.on_message(welcome(PROTOCOL + 1, "0.0.9", 0));
    ui.key(ESC);
    ui
}

fn starting() -> Ui {
    let mut ui = without_engine();
    assert_eq!(ui.keys("r"), [Effect::RestartEngine]);
    ui
}

fn with_a_late_engine() -> Ui {
    let mut ui = starting();
    ui.app.on_late_engine();
    ui
}

/// The first agent of the list, in this state.
fn on_agent(state: SessionState, can_resume: bool) -> Ui {
    let mut data = data();
    data.sessions.truncate(1);
    data.sessions[0].state = state;
    data.sessions[0].can_resume = can_resume;
    at(":agents", data)
}

/// On "Send to the team", which `Enter` does there.
fn on_a_step() -> Ui {
    let mut ui = detail(data(), story(142));
    ui.keys("jj");
    ui
}

fn on_running_agent() -> Ui {
    on_agent(SessionState::Running { quiet_since: None }, false)
}

const PLACES: &[Place] = &[
    ("my work", || at(":work", data())),
    ("the board", || at(":board", data())),
    ("a later column", || {
        let mut ui = at(":board", data());
        ui.keys("ll");
        ui
    }),
    ("the backlog", || at(":backlog", data())),
    ("a selection", selected),
    ("a filter", filtered),
    ("the pipelines", || at(":pipelines", data())),
    ("the agents", || at(":agents", data())),
    ("the queue", || at(":queue", queue())),
    ("a work that waits", || {
        let mut ui = at(":queue", queue());
        go_to(&mut ui, "PAY-157");
        ui
    }),
    ("a paused work", || work_held(Hold::Paused)),
    ("a work in the user's hands", || work_held(Hold::TakenOver)),
    ("the log", settled),
    ("a story", || detail(data(), story(142))),
    ("a story with two pull requests", || {
        let mut ui = detail(two_prs(), story(142));
        ui.keys("4");
        ui
    }),
    ("a search in a story", searched),
    ("an own pull request", of_mine),
    ("a pull request", || of_lena("3")),
    ("its changes", || of_lena("4")),
    ("its review", || of_lena("5")),
    ("its checks", || of_lena("6")),
    ("a shell", || Running::open("$ ls", (80, 24)).ui),
    ("two panes", || {
        let mut ui = Running::open("$ ls", (120, 40)).ui;
        press(&mut ui, "Ctrl+w v");
        ui.click("The list of sessions");
        ui
    }),
    ("something to undo", a_story_that_can_not_be_undone),
    ("no engine", without_engine),
    ("no data", Ui::fresh),
    ("nothing at all", || {
        let data = super::lists::without_data(data());
        at(":board", data)
    }),
    ("a step of a story", on_a_step),
    ("a story that an AI made", with_a_made_story),
    ("another version", with_another_version),
    ("an engine that starts", starting),
    ("a late engine", with_a_late_engine),
    ("an agent in the list", on_running_agent),
    (
        "a report",
        || super::report::showing(super::report::facts()),
    ),
    ("a report that isn't here yet", || at(":report", data())),
];

/// The hidden parts of the window don't matter for what is possible.
pub(super) fn everywhere(mut check: impl FnMut(&str, &dyn Fn() -> Ui)) {
    for (name, make) in PLACES {
        check(name, make);
    }
}

#[test]
fn space_opens_it_and_esc_closes_it() {
    everywhere(|name, make| {
        let mut ui = make();
        let before = ui.text();
        assert_eq!(ui.key(SPACE), [], "{name}");
        assert!(is_open(&ui), "{name}\n{}", ui.text());
        assert_eq!(ui.key(ESC), [], "{name}");
        assert_eq!(ui.text(), before, "{name}");
    });
}

#[test]
fn the_command_opens_it_too() {
    let mut ui = open(":board", snapshot());
    assert_eq!(ui.command(":menu"), []);
    assert!(is_open(&ui), "{}", ui.text());
}

#[test]
fn from_the_help_it_takes_the_place_of_that() {
    let mut ui = open(":board", snapshot());
    let before = ui.text();
    ui.keys("?");
    ui.key(SPACE);
    assert!(is_open(&ui), "{}", ui.text());
    ui.key(ESC);
    assert_eq!(ui.text(), before);
}

#[test]
fn it_says_what_it_is_for() {
    let titles: [(&str, &dyn Fn() -> Ui); 5] = [
        ("Menu for PAY-142", &|| detail(real_snapshot(), story(142))),
        ("Menu for 2 selected stories", &selected),
        ("Menu for this work", &|| open(":queue", queue())),
        ("Menu for this run", &|| open(":pipelines", real_snapshot())),
        ("Menu", &Ui::fresh),
    ];
    for (title, make) in titles {
        let mut ui = make();
        ui.key(SPACE);
        let line = ui.lines().swap_remove(top(&ui));
        assert!(line.starts_with(&format!("━ {title} ━")), "{line}");
        assert_eq!(width(&line), 80, "{line}");
    }
}

/// Everything is in it once, wherever it is opened.
#[test]
fn it_lists_the_same_everywhere() {
    let sorted = |ui: Ui| {
        let all = listed(ui);
        let mut all: Vec<_> = all.into_iter().map(|entry| entry.keys).collect();
        all.sort_unstable();
        all
    };
    let texts = listed(open(":board", real_snapshot())).into_iter();
    let mut texts: Vec<_> = texts.map(|entry| entry.text).collect();
    texts.sort_unstable();
    assert!(texts.is_sorted_by(|a, b| a < b), "{texts:?}");
    let first = sorted(open(":board", real_snapshot()));
    let mut once = first.clone();
    once.dedup();
    assert_eq!(once, first);
    everywhere(|name, make| assert_eq!(sorted(make()), first, "{name}"));
}

/// What a key has to do that starts the same as this entry.
fn press_like(ui: &mut Ui, entry: &Entry) -> Vec<Effect> {
    match &*entry.keys {
        // One click is too little to end the work of others.
        ":shutdown" => ui.keys(":shutdown"),
        // The user can still say what should be different.
        ":improve" if entry.why.is_none() => ui.keys(":improve "),
        keys => press(ui, keys),
    }
}

/// The keys of what is possible even without any data, so it's the same on each screen.
fn general_keys() -> Vec<String> {
    let all = listed(Ui::fresh()).into_iter();
    let all = all.filter(|entry| entry.why.is_none());
    all.map(|entry| entry.keys).collect()
}

/// `is_all` is whether to try also what is general, and what isn't possible.
fn check_like_the_key((name, make): &Place, is_all: bool) {
    // The screen behind it remembers how many rows it had.
    let make = || {
        let mut ui = make();
        ui.size = if is_all { HIGH } else { (80, 130) };
        ui
    };
    let general = general_keys();
    let mut ui = make();
    ui.key(SPACE);
    for entry in entries(&ui) {
        if !is_all && (entry.why.is_some() || general.contains(&entry.keys)) {
            continue;
        }
        // Without tabs, a digit says how often to do what follows.
        if entry.why.is_some() && entry.keys.parse::<u8>().is_ok() {
            continue;
        }
        let (mut clicked, mut pressed) = (make(), make());
        clicked.key(SPACE);
        let effects = clicked.mouse(LEFT, entry.place);
        let expected = press_like(&mut pressed, &entry);
        let (effects, expected) = (told(&effects), told(&expected));
        assert_eq!(effects, expected, "{name}: {entry:?}");
        assert_eq!(clicked.text(), pressed.text(), "{name}: {entry:?}");
    }
}

#[test]
fn every_entry_does_what_its_key_does() {
    check_like_the_key(&PLACES[2], true);
}

#[test]
fn every_possible_entry_does_what_its_key_does_in_lists() {
    for place in [1, 4, 6, 7, 8, 10, PLACES.len() - 2] {
        check_like_the_key(&PLACES[place], false);
    }
}

#[test]
fn every_possible_entry_does_what_its_key_does_elsewhere() {
    for place in [12, 14, 16, 17, 19, 20, 22] {
        check_like_the_key(&PLACES[place], false);
    }
}

/// They only read, or take back a word that nobody has given.
fn is_harmless(effect: &Effect) -> bool {
    match effect {
        Effect::Send(ToEngine::Look { .. } | ToEngine::Draft { .. }) => true,
        Effect::Send(ToEngine::NewStory { request, .. }) => matches!(
            **request,
            StoryRequest::SayReady {
                is_ready: false,
                ..
            }
        ),
        _ => false,
    }
}

/// A message can be long, and then it covers a few more rows.
fn above_the_message(ui: &Ui) -> Vec<String> {
    let mut lines = ui.lines();
    lines.truncate(lines.len() - 6);
    lines
}

/// Nobody can ask themselves for changes, but the form is there for a comment. Without an
/// engine, a form can be looked at, but not sent.
fn only_asks(entry: &Entry) -> bool {
    let why = entry.why.as_deref().unwrap_or_default();
    why == "it's your own pull request" || why.contains("the engine")
}

/// At most, the key says why. What is called possible has a use: "Use this in :board." and
/// the like say that there is none.
fn check_what_is_possible(places: &[Place]) {
    const REFUSES: [&str; 8] = [
        "Go to a",
        "Close this",
        "Use this",
        "There is no such tab",
        "There is nothing",
        "Only stories",
        "No filter",
        "No search",
    ];
    let general = general_keys();
    for (name, make) in places {
        for entry in listed(make()) {
            if entry.why.is_none() && general.contains(&entry.keys) {
                continue;
            }
            let mut ui = make();
            let before = above_the_message(&ui);
            let effects = press(&mut ui, &entry.keys);
            if entry.why.is_some() {
                let is_harmless = effects.iter().all(is_harmless);
                assert!(is_harmless, "{name}: {entry:?} {effects:?}");
                let is_same = above_the_message(&ui) == before || only_asks(&entry);
                assert!(is_same, "{name}: {entry:?}\n{}", ui.text());
                continue;
            }
            let bottom = ui.bottom();
            let refuses = |start: &&str| bottom.trim().starts_with(*start);
            assert!(!REFUSES.iter().any(refuses), "{name}: {entry:?} {bottom:?}");
        }
    }
}

#[test]
fn nothing_called_impossible_changes_anything_in_lists() {
    check_what_is_possible(&PLACES[..6]);
}

#[test]
fn nothing_called_impossible_changes_anything_in_more_lists() {
    check_what_is_possible(&PLACES[6..12]);
}

#[test]
fn nothing_called_impossible_changes_anything_in_a_story() {
    check_what_is_possible(&PLACES[12..19]);
}

#[test]
fn nothing_called_impossible_changes_anything_in_terminals() {
    check_what_is_possible(&PLACES[19..25]);
}

#[test]
fn nothing_called_impossible_changes_anything_without_an_engine() {
    check_what_is_possible(&PLACES[25..]);
}

#[test]
fn what_the_hints_offer_is_possible() {
    everywhere(|name, make| {
        let mut ui = make();
        // The hints depend on the room beside each other.
        ui.size = (200, 40);
        let offers = offers(&ui);
        ui.key(SPACE);
        ui.size = (200, 230);
        let all = entries(&ui);
        // The menu doesn't list itself.
        for offer in offers.iter().filter(|offer| *offer != "Space Menu") {
            let (keys, _) = split(offer);
            let entry = all.iter().find(|entry| entry.keys == keys.trim());
            // The key for a new start stands for another one.
            let Some(entry) = entry else {
                assert_eq!(name, "no engine", "{offer}");
                continue;
            };
            assert_eq!(entry.why, None, "{name}: {offer}");
        }
    });
}

#[test]
fn what_a_right_click_offers_is_possible() {
    let mut ui = open(":pipelines", real_snapshot());
    ui.size = HIGH;
    ui.right_click(cursor_row(&ui).trim());
    assert!(ui.shows("Run again (r)"), "{}", ui.text());
    ui.key(ESC);
    ui.key(SPACE);
    let all = entries(&ui);
    let again = all.iter().find(|entry| entry.keys == "r");
    assert_eq!(again.and_then(|entry| entry.why.clone()), None, "{all:?}");
}

/// Where, and for each of these keys why it isn't possible there.
type Reasons = (
    &'static str,
    fn() -> Ui,
    &'static [(&'static str, Option<&'static str>)],
);

fn check_reasons(cases: &[Reasons]) {
    for (name, make, expected) in cases {
        let all = listed(make());
        for (keys, why) in *expected {
            let entry = all.iter().find(|entry| entry.keys == *keys);
            let entry = entry.unwrap_or_else(|| panic!("no {keys} in {all:?}"));
            assert_eq!(entry.why.as_deref(), *why, "{name}: {keys}");
        }
    }
}

const NOT_THIS: &str = "not for what is chosen";
const NO_STORY: &str = "go to a story first";
const ON_AGENTS: &str = "only on the agents screen";

#[test]
fn each_impossible_entry_says_why_for_works() {
    let none: Reasons = (
        "no work",
        || at(":backlog", data()),
        &[
            ("P", Some("only for the work of agents")),
            ("t", Some("only for the work of agents")),
        ],
    );
    let doing: Reasons = (
        "a work that goes on",
        || work_in(Phase::Checking),
        &[("P", None), ("t", None)],
    );
    let queued: Reasons = (
        "a work that hasn't begun",
        || work_in(Phase::Queued),
        &[("P", None), ("t", Some("no work folder is there yet"))],
    );
    let clean: Reasons = (
        "a work with nothing to do",
        || work_in(Phase::Clean),
        &[("P", Some("nothing runs that could wait")), ("t", None)],
    );
    let over: Reasons = (
        "a work that is over",
        || work_in(Phase::Merged),
        &[
            ("P", Some("this work is over")),
            ("t", Some("this work is over")),
        ],
    );
    let paused: Reasons = (
        "a paused work",
        || work_held(Hold::Paused),
        &[("P", Some("it waits already")), ("t", None)],
    );
    let taken: Reasons = (
        "a work in the user's hands",
        || work_held(Hold::TakenOver),
        &[("P", Some("it waits already")), ("t", None), ("S", None)],
    );
    let noticed: Reasons = (
        "nothing that agents noticed",
        || at(":noticed", data()),
        &[("x", Some("there is nothing to put away"))],
    );
    let numbers: Reasons = (
        "numbers without any work",
        || at(":numbers", data()),
        &[
            ("h", Some("no month has numbers yet")),
            ("l", Some("no month has numbers yet")),
        ],
    );
    let months: Reasons = (
        "the numbers of all the time",
        || super::numbers::showing(&super::numbers::team()),
        &[
            ("h", None),
            ("l", Some("there is nothing later")),
            ("Tab", None),
            ("Shift+Tab", None),
        ],
    );
    let story: Reasons = (
        "a story on top of the numbers",
        || {
            let mut ui = super::numbers::showing(&super::numbers::team());
            ui.keys("gn");
            ui
        },
        &[("h", Some("only on the board"))],
    );
    check_reasons(&[
        none, doing, queued, clean, over, paused, taken, noticed, numbers, months, story,
    ]);
}

#[test]
fn each_page_says_itself_why_something_is_impossible() {
    const NO_SLIDES: Option<&str> = Some("the slides aren't here yet");
    let only_day: Reasons = (
        "a report about one day",
        || {
            let mut ui = open(":report 2026-03-10", real_snapshot());
            let mut one_day = report::report(report::facts());
            one_day.period = report::days("2026-03-10", "2026-03-10");
            report::answer(&mut ui, Ok(one_day));
            ui
        },
        &[
            ("h", Some("this is the first day")),
            ("l", Some("there is nothing later")),
            ("d", Some("this is the only day")),
            ("y", None),
            (":demo save", Some("open the slides first")),
        ],
    );
    let nothing_finished: Reasons = (
        "slides without a finished story",
        || {
            let mut material = slides::material();
            for story in &mut material.stories {
                story.state = StoryState::Open;
            }
            slides::showing(material)
        },
        &[
            (":demo save", Some("no story has a slide")),
            ("y", Some("no story has a slide")),
            ("v", Some("only for a finished story")),
            ("J", Some("go to a slide first")),
            ("e", Some("go to a slide first")),
            (":report save", Some("open the report first")),
        ],
    );
    let slides: Reasons = (
        "slides that aren't here yet",
        || at(":demo", data()),
        &[
            (":demo save", NO_SLIDES),
            ("y", NO_SLIDES),
            ("v", NO_SLIDES),
            ("K", NO_SLIDES),
            ("e", NO_SLIDES),
            ("o", Some("this row has no page")),
        ],
    );
    let repos: Reasons = (
        "no repo",
        || at(":repos", data()),
        &[
            ("r", Some("its tests can't run now")),
            ("x", Some("none of its tests run")),
            ("y", Some("nothing here is to copy")),
            ("o", Some("go to a repo first")),
            ("R", Some("go to a repo first")),
        ],
    );
    let rules: Reasons = (
        "no rule",
        || at(":rules", data()),
        &[
            ("r", Some("go to a repo first")),
            ("R", Some("go to a repo first")),
            ("x", Some("go to a suggestion first")),
            ("y", Some("nothing here is to copy")),
            ("o", Some("go to a comment first")),
        ],
    );
    let saved: Reasons = (
        "no saved work",
        || at(":saved", data()),
        &[
            ("r", Some("no saved work is chosen")),
            ("x", Some("no saved work is chosen")),
        ],
    );
    let first_month: Reasons = (
        "the first month",
        || {
            let mut ui = super::numbers::showing(&super::numbers::team());
            ui.keys("hhhhhh");
            ui
        },
        &[("h", Some("this is the first month")), ("l", None)],
    );
    check_reasons(&[
        only_day,
        nothing_finished,
        slides,
        repos,
        rules,
        saved,
        first_month,
    ]);
}

#[test]
fn each_impossible_entry_says_why_in_lists() {
    let board: Reasons = (
        "the board",
        || at(":board", data()),
        &[
            ("h", None),
            ("l", None),
            ("j", None),
            ("e", None),
            (":ready", None),
            (":ready yes", None),
            (":ready no", Some("you didn't call it ready")),
            (":hints", Some("open a pull request first")),
            (":split", Some("open a pull request first")),
            (":ready sprint", None),
            (":ready ask", Some("no open question is known")),
            ("J", Some("only in the backlog")),
            ("u", Some("there is nothing to undo")),
            ("n", Some("search for something first")),
            ("gs", Some(ON_AGENTS)),
            ("Ctrl+w v", Some(ON_AGENTS)),
            (":merge", Some("go to a pull request first")),
            ("o", Some("open it first")),
            ("i", Some("open a terminal first")),
            ("Ctrl+w q", Some(ON_AGENTS)),
            ("1", Some("open a story first")),
            ("r", Some("go to an agent or run first")),
            ("d", Some("open a pull request first")),
            ("C", Some("go to a comment first")),
            ("A", Some("only for the work of agents")),
            ("B", None),
            (":sprint create", None),
            (":sprint start", None),
            (":sprint close", None),
        ],
    );
    let works: Reasons = (
        "the queue",
        || at(":queue", queue()),
        &[
            ("c", Some(NO_STORY)),
            ("H", Some("only on the board")),
            ("h", Some("only on the board")),
            ("C", Some(NOT_THIS)),
            ("A", Some(NOT_THIS)),
            ("b", Some("only in the backlog")),
            (":ready", Some(NO_STORY)),
            (":ready sprint", None),
        ],
    );
    let last_work: Reasons = (
        "a work that is over",
        || {
            let mut ui = at(":queue", queue());
            ui.keys("G");
            ui
        },
        &[("J", Some(NOT_THIS))],
    );
    let selection: Reasons = (
        "a selection",
        selected,
        &[
            (":improve", Some("only for one story at a time")),
            (":ready yes", Some("only for one story at a time")),
            ("W", Some("only for one story at a time")),
            (":ready", None),
        ],
    );
    let undo: Reasons = (
        "something to undo",
        a_story_that_can_not_be_undone,
        &[("u", None)],
    );
    let pipelines: Reasons = (
        "the pipelines",
        || at(":pipelines", data()),
        &[("Ctrl+w h", Some("there is no pane there"))],
    );
    let shells: Reasons = (
        "a shell in the list",
        || {
            let mut ui = at(":agents", with_shell());
            ui.keys("/shell");
            ui.key(ENTER);
            ui
        },
        &[
            ("gs", Some("it belongs to no story")),
            ("Ctrl+w q", Some("it is the last pane")),
            ("Ctrl+w b", Some("choose two panes first")),
            ("i", None),
            ("r", Some("it still runs")),
        ],
    );
    let made: Reasons = ("a story that an AI made", with_a_made_story, &[("u", None)]);
    let all = [
        board, works, last_work, selection, undo, pipelines, shells, made,
    ];
    check_reasons(&all);
}

#[test]
fn each_impossible_entry_says_why_on_an_agent() {
    let running: Reasons = (
        "an agent that works",
        on_running_agent,
        &[("r", Some("it still runs")), ("i", None), ("x", None)],
    );
    let ended: Reasons = (
        "an agent that has ended",
        || on_agent(SessionState::Ended(How::EngineStopped), true),
        &[("r", None)],
    );
    let gone: Reasons = (
        "an agent that can't go on",
        || on_agent(SessionState::Ended(How::EngineStopped), false),
        &[("r", Some("it can't go on"))],
    );
    let shell: Reasons = (
        "a shell that has ended",
        || {
            let mut data = with_shell();
            data.sessions.clear();
            data.shells[0].state = SessionState::Ended(How::EngineStopped);
            at(":agents", data)
        },
        &[("r", Some("a shell can't go on"))],
    );
    let asked: Reasons = (
        "an agent that is about to go on",
        || {
            let mut ui = on_agent(SessionState::Ended(How::EngineStopped), true);
            assert_eq!(ui.keys("r").len(), 1);
            ui
        },
        &[("r", Some("it goes on already"))],
    );
    let none: Reasons = (
        "no agent",
        || {
            let mut data = data();
            data.sessions.clear();
            data.shells.clear();
            at(":agents", data)
        },
        &[
            ("r", Some("go to an agent or run first")),
            ("i", Some("open a terminal first")),
        ],
    );
    check_reasons(&[running, ended, gone, shell, asked, none]);
}

#[test]
fn each_impossible_entry_says_why_in_a_story_and_a_pull_request() {
    let story_of: Reasons = (
        "a story",
        || detail(data(), story(142)),
        &[
            ("2", None),
            ("R", None),
            ("c", None),
            (")", Some("only in the Changes tab")),
            (":hints", Some("only in the Changes tab")),
            (":split", Some("only in the Changes tab")),
        ],
    );
    let without_pr: Reasons = (
        "a story without a pull request",
        || detail(data(), story(155)),
        &[(":merge", Some("go to a pull request first"))],
    );
    let run: Reasons = (
        "a run",
        || {
            let mut ui = at(":work", data());
            ui.key(ENTER);
            ui
        },
        &[
            ("2", Some("there is no such tab")),
            ("6", None),
            ("R", Some("only for stories")),
        ],
    );
    let own: Reasons = (
        "an own pull request",
        of_mine,
        &[
            ("x", Some("it's your own pull request")),
            ("J", Some("only in the backlog")),
        ],
    );
    check_reasons(&[story_of, without_pr, run, own]);
}

#[test]
fn each_impossible_entry_says_why_on_a_criterion() {
    let running: Reasons = (
        "a criterion",
        || at_criterion(one(|_| {}), Some(SeenCheck::Open)),
        &[("E", None)],
    );
    let ended: Reasons = (
        "a criterion of a work that has ended",
        || at_criterion(one(|work| work.phase = Phase::Merged), None),
        &[("E", Some("its work has ended"))],
    );
    let beside: Reasons = (
        "the Overview, above the criteria",
        || {
            let mut ui = at_criterion(one(|_| {}), Some(SeenCheck::Open));
            ui.keys("gg");
            ui
        },
        &[("E", Some("go to a criterion first"))],
    );
    check_reasons(&[running, ended, beside]);
}

#[test]
fn each_impossible_entry_says_why_at_a_place_in_the_text() {
    let comment: Reasons = (
        "a comment of somebody else",
        || on_comment("Does it work offline?"),
        &[("E", Some("it isn't your own comment")), ("C", None)],
    );
    let own_comment: Reasons = (
        "an own comment",
        || on_comment("I will look."),
        &[("E", None), ("Enter", Some("there is nothing to open"))],
    );
    let not_sent: Reasons = (
        "a comment that isn't sent",
        || {
            let mut ui = detail(unsent(PostStage::Missing), story(142));
            ui.keys("2");
            ui.size = (80, 60);
            click_on(&mut ui, "It works offline.");
            ui
        },
        &[("Enter", None)],
    );
    let no_line: Reasons = (
        "the changes, above the first file",
        || {
            let mut ui = tab(data(), story(142), "4");
            ui.keys("gg");
            ui
        },
        &[("e", Some(NOT_THIS)), ("c", None)],
    );
    check_reasons(&[comment, own_comment, not_sent, no_line]);
}

#[test]
fn each_impossible_entry_says_why_in_panes() {
    let awaited: Reasons = (
        "a story that isn't here yet",
        || {
            let mut ui = with_pane_of(&story(9999));
            let mut early = data();
            early.synced_at = None;
            show(&mut ui, early);
            ui.command(":agents");
            ui
        },
        &[
            ("c", Some("the story isn't here yet")),
            ("W", Some("the story isn't here yet")),
            ("Esc", None),
            (":unsent", None),
        ],
    );
    let shell: Reasons = (
        "a shell",
        || Running::open("$ ls", (80, 24)).ui,
        &[
            ("h", None),
            ("i", None),
            ("Enter", None),
            ("c", Some(NO_STORY)),
            ("W", Some(NO_STORY)),
            ("u", Some("close the terminal first")),
            ("n", Some("search for something first")),
            ("r", Some("it still runs")),
            ("Ctrl+w q", None),
            (":ready sprint", Some("close the terminal first")),
            (":ready stop", Some("close the terminal first")),
            (":hints", Some("close the terminal first")),
            (":split", Some("close the terminal first")),
        ],
    );
    let panes: Reasons = (
        "two panes in a small window",
        || {
            let mut ui = Running::open("$ ls", (80, 24)).ui;
            press(&mut ui, "Ctrl+w v");
            ui.click("The list of sessions");
            ui
        },
        &[("Ctrl+w <", Some("the window is too small"))],
    );
    let ended: Reasons = (
        "a shell that has ended",
        || {
            let mut open = Running::open("$ exit", (80, 24));
            open.say(ToUi::SessionEnded { session: SHELL });
            open.ui
        },
        &[
            ("i", Some("this program has ended")),
            ("Enter", Some("this program has ended")),
        ],
    );
    let made: Reasons = (
        "a shell, after an AI made a story",
        || {
            let mut ui = Running::open("$ ls", (80, 24)).ui;
            ui.command(":board");
            let (ask, _) = asked(&ui.command(":ai pay by invoice"));
            answer(&mut ui, ask, made("PAY-201"));
            ui.command(":agents");
            if ui.shows("Running  ") {
                ui.keys("/shell");
                ui.key(ENTER);
                ui.key(ENTER);
            }
            ui
        },
        &[("u", Some("close the terminal first")), ("R", None)],
    );
    let left: Reasons = (
        "the board, after a shell",
        || {
            let mut ui = Running::open("$ ls", (80, 24)).ui;
            ui.command(":board");
            ui
        },
        &[("Ctrl+w q", Some(ON_AGENTS))],
    );
    check_reasons(&[made, left, awaited, shell, panes, ended]);
}

#[test]
fn each_impossible_entry_says_why_without_a_connection() {
    let fresh: Reasons = (
        "no data",
        Ui::fresh,
        &[("c", Some("the data isn't here yet"))],
    );
    let stopped: Reasons = (
        "no engine",
        without_engine,
        &[
            ("w", Some("the engine isn't running")),
            ("c", Some("the engine isn't running")),
            (":shutdown", Some("the engine isn't running")),
            ("j", None),
        ],
    );
    let starting: Reasons = (
        "an engine that starts",
        starting,
        &[
            ("c", Some("the engine is starting")),
            ("r", Some("the engine is starting")),
            (":shutdown", Some("the engine is starting")),
        ],
    );
    let late: Reasons = (
        "a late engine",
        with_a_late_engine,
        &[("c", Some("the engine isn't ready yet")), ("r", None)],
    );
    let other: Reasons = (
        "another version",
        with_another_version,
        &[
            ("c", Some("restart the engine first")),
            ("r", None),
            (":shutdown", None),
        ],
    );
    check_reasons(&[fresh, stopped, starting, late, other]);
}

#[test]
fn sprints_are_only_offered_where_they_can_be_changed() {
    let change = |change: fn(&mut Snapshot)| {
        let mut data = data();
        change(&mut data);
        let all = listed(at(":board", data)).into_iter();
        let sprints = all.filter(|entry| {
            entry.keys == "B" || entry.keys.starts_with(":sprint ") || entry.keys == ":ready sprint"
        });
        sprints.map(|entry| entry.why).collect::<Vec<_>>()
    };
    let none = change(|s| s.sprints.clear());
    let no_start = "there is no sprint to start";
    let no_close = "no sprint is active";
    let no_story = "go to a story of a sprint";
    let reasons = |all: Vec<Option<String>>| {
        let mut all: Vec<_> = all.into_iter().flatten().collect();
        all.sort_unstable();
        all
    };
    assert_eq!(reasons(none), [no_story, no_close, no_start]);
    let active = change(|s| s.sprints.retain(|sprint| sprint.active));
    assert_eq!(reasons(active), [no_start]);
    let planned = change(|s| s.sprints.retain(|sprint| !sprint.active));
    assert_eq!(reasons(planned), [no_story, no_close]);
    let denied = change(|s| {
        s.denied = vec![Denied {
            project: "PAY".into(),
            right: Right::Sprints,
        }];
    });
    let not_allowed = "Jira doesn't allow it here";
    assert_eq!(reasons(denied), [not_allowed; 4]);
}

/// Also with the longest key beside it.
#[test]
fn no_reason_is_cut() {
    everywhere(|name, make| {
        for entry in listed(make()) {
            assert!(!entry.text.contains('…'), "{name}: {entry:?}");
            assert!(!entry.keys.contains('…'), "{name}: {entry:?}");
            let Some(why) = entry.why else { continue };
            assert!(width(&why) <= 28 && !why.contains('…'), "{name}: {why}");
            assert!(!why.ends_with('.'), "{name}: {why}");
        }
    });
}

/// First what is for the story, then what always works, and moves at the end.
#[test]
fn what_is_for_the_chosen_item_comes_first() {
    let all = listed(open(":backlog", real_snapshot()));
    let place = |text: &str| {
        let texts = texts(&all);
        let place = texts.iter().position(|other| *other == text);
        place.unwrap_or_else(|| panic!("no {text:?} in {texts:?}"))
    };
    let order = ["Edit a story or code", "Open the board", "Move down"];
    let places = order.map(place);
    assert!(places.is_sorted(), "{places:?} {:?}", texts(&all));
    assert!(place("Edit a story or code") < 14, "{:?}", texts(&all));
    assert_eq!(all[place("Move down")].why, None);
}

#[test]
fn it_finds_an_entry_by_other_words() {
    for (typed, expected) in [
        ("write comment", "Comment on the story"),
        ("comment on story", "Comment on the story"),
        ("edit ticket", "Edit a story or code"),
        ("stop agent", "Stop or reject"),
        ("cancel run", "Stop or reject"),
        ("refresh story", "Reload the story"),
        ("tiket", "Edit a story or code"),
        ("reject", "Stop or reject"),
        ("drop work", "Stop or reject"),
    ] {
        let mut ui = detail(real_snapshot(), story(142));
        ui.size = HIGH;
        ui.key(SPACE);
        ui.keys(typed);
        let all = entries(&ui);
        assert!(texts(&all).contains(&expected), "{typed}: {all:?}");
        assert!(all.len() < 40, "{typed}: {all:?}");
        let count = format!("{} of ", all.len());
        let row = &ui.lines()[top(&ui) + 1];
        assert!(row.starts_with(&format!(" Search {typed}")), "{row}");
        assert!(row.contains(&count), "{row}");
    }
}

/// How other programs and people call it, where no word of ours means the same.
#[test]
fn it_finds_what_people_call_differently() {
    let mut ui = open(":board", real_snapshot());
    ui.size = HIGH;
    let mut wrong = Vec::new();
    for (typed, keys) in [
        ("sign in", ":connect"),
        ("transition", "m"),
        ("assign", "e"),
        ("label", "e"),
        ("points", "e"),
        ("priority", "e"),
        ("preferences", ":settings"),
        ("config", ":settings"),
        ("token", ":connect"),
        ("home", "gw"),
        ("inbox", "gw"),
        ("kanban", "gb"),
        ("history", "go"),
        ("deployments", "gp"),
        ("deploy", ":run"),
        ("resume", "r"),
        ("continue", "r"),
        ("review", "a"),
        ("request changes", "x"),
        ("diff", "4"),
        ("push", ":pr"),
        ("url", "o"),
        ("status", "m"),
        ("reorder", "J"),
        ("blocked", "W"),
        ("silence", "Q"),
        ("clipboard", "y"),
        ("yank", "y"),
        ("visual", "v"),
        ("revert", "u"),
        ("trash", ":saved"),
        ("stash", ":saved"),
        ("standup", ":report"),
        ("presentation", ":demo"),
        ("export", ":report save"),
        ("suggest", ":ai"),
        ("vsplit", "Ctrl+w v"),
        ("hsplit", "Ctrl+w s"),
        ("resize", "Ctrl+w >"),
        ("manual", "?"),
        ("keybindings", "?"),
        ("track time", "T"),
        ("kill", "x"),
        ("maximize", "Ctrl+w z"),
        ("bash", "S"),
        ("repository", ":repos"),
    ] {
        ui.key(SPACE);
        ui.keys(typed);
        let all = entries(&ui);
        let row = chosen(&ui);
        let meant = all.iter().find(|entry| entry.keys == keys);
        let is_chosen = meant.is_some_and(|entry| Some(&entry.text) == row.as_ref());
        if !is_chosen {
            wrong.push(format!("{typed}: {row:?} of {:?}", texts(&all)));
        }
        ui.key(ESC);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn both_parts_stay_while_searching() {
    let mut ui = of_mine();
    ui.key(SPACE);
    ui.keys("story");
    ui.size = HIGH;
    let all = entries(&ui);
    assert!(all.iter().any(|entry| entry.why.is_none()), "{all:?}");
    assert!(all.iter().any(|entry| entry.why.is_some()), "{all:?}");
}

#[test]
fn it_says_that_nothing_fits() {
    let mut ui = open(":board", snapshot());
    ui.key(SPACE);
    ui.keys("qqqqq");
    assert!(ui.shows("Nothing fits. Try another word."), "{}", ui.text());
    assert!(!ui.shows(NOT_NOW), "{}", ui.text());
    assert_eq!(ui.key(ENTER), []);
    assert!(is_open(&ui));
}

#[test]
fn a_row_is_chosen_at_once() {
    let mut ui = open(":work", real_snapshot());
    ui.key(SPACE);
    let all = entries(&ui);
    assert_eq!(chosen(&ui).as_ref(), Some(&all[0].text));
    // An empty search is none.
    ui.keys("w");
    ui.key(BACKSPACE);
    assert_eq!(chosen(&ui).as_ref(), Some(&all[0].text));
    ui.key(KeyCode::Down);
    assert_eq!(chosen(&ui).as_ref(), Some(&all[1].text));
}

/// Nobody has read the first row when `Enter` slips out.
#[test]
fn a_stray_enter_changes_nothing() {
    everywhere(|name, make| {
        let mut ui = make();
        ui.key(SPACE);
        let row = chosen(&ui);
        for effect in ui.key(ENTER) {
            assert!(is_harmless(&effect), "{name}: {row:?}\n{effect:?}");
        }
    });
}

/// `Enter` would do the step, so another row is chosen.
#[test]
fn a_step_is_named_and_never_chosen_by_itself() {
    let mut ui = on_a_step();
    ui.key(SPACE);
    let first = &entries(&ui)[0];
    assert_eq!((&*first.text, &*first.keys), ("Send to the team", "Enter"));
    let row = chosen(&ui).expect("a row");
    assert_ne!(row, first.text);
    ui.key(ENTER);
    assert!(!ui.shows("Reviewers   "), "{row}\n{}", ui.text());

    // It is still there for those who want it.
    let mut ui = on_a_step();
    ui.key(SPACE);
    ui.keys("enter");
    assert_eq!(chosen(&ui).as_deref(), Some("Send to the team"));
    ui.key(ENTER);
    assert!(ui.shows("Reviewers   "), "{}", ui.text());
}

#[test]
fn the_tabs_of_a_story_are_found_by_their_names() {
    let names = ["Overview", "Story", "Agent", "Changes", "Review", "Checks"];
    for (typed, name) in names
        .map(|name| (name, name))
        .into_iter()
        .chain([("diff", "Changes")])
    {
        let mut ui = detail(data(), story(142));
        ui.key(SPACE);
        ui.keys(&typed.to_lowercase());
        assert_eq!(chosen(&ui), Some(format!("{name} tab")), "{typed}");
        assert_eq!(ui.key(ENTER), [], "{typed}");
        assert!(open_tab(&ui).ends_with(name), "{typed}: {}", ui.text());
    }
    // Where there is no tab, the word means something else.
    let mut ui = open(":board", real_snapshot());
    ui.key(SPACE);
    ui.keys("agent");
    assert_ne!(chosen(&ui).as_deref(), Some("Agent tab"));
}

/// The first moment can still belong to what the user did before.
#[test]
fn an_early_enter_runs_nothing() {
    let mut ui = open(":board", real_snapshot());
    ui.key(SPACE);
    ui.buffer();
    ui.key_after(50, KeyCode::Char('l'));
    ui.key_after(100, KeyCode::Char('o'));
    assert_eq!(ui.key_after(150, ENTER), []);
    assert!(is_open(&ui), "{}", ui.text());
    assert!(ui.shows(" Search lo "), "{}", ui.text());
}

#[test]
fn after_a_word_the_best_one_is_chosen() {
    let mut ui = open(":board", real_snapshot());
    ui.key(SPACE);
    ui.keys("open the log");
    assert_eq!(chosen(&ui).as_deref(), Some("Open the log"));
    assert_eq!(ui.key(ENTER), []);
    assert!(!is_open(&ui));
    assert_eq!(ui.text(), open(":log", real_snapshot()).text());
}

/// Else `Enter` would do something that fits less, but is possible.
#[test]
fn the_best_one_is_chosen_even_if_it_is_not_possible() {
    let mut ui = open(":board", real_snapshot());
    ui.key(SPACE);
    ui.keys("merge");
    assert_eq!(chosen(&ui).as_deref(), Some("Merge a pull request"));
}

/// "about" isn't meant to stop anything.
#[test]
fn a_guess_is_not_chosen_by_itself() {
    let mut ui = open(":board", real_snapshot());
    ui.key(SPACE);
    ui.keys("bcaklog");
    assert!(ui.shows("Open the backlog"), "{}", ui.text());
    assert_eq!(chosen(&ui), None);
    assert_eq!(ui.key(ENTER), []);
    assert!(is_open(&ui));
    ui.key(KeyCode::Down);
    assert!(chosen(&ui).is_some());
}

#[test]
fn an_entry_never_reaches_another_item() {
    let mut ui = open(":backlog", real_snapshot());
    go_to(&mut ui, "PAY-151");
    ui.key(SPACE);
    ui.keys("comment");
    assert_eq!(chosen(&ui).as_deref(), Some("Comment on the story"));
    show(
        &mut ui,
        with(|s| {
            s.demo = false;
            s.stories.retain(|story| story.key.0 != "PAY-151");
        }),
    );

    assert_eq!(ui.key(ENTER), []);

    assert!(!is_open(&ui), "{}", ui.text());
    assert_eq!(ui.bottom().trim(), CHANGED);
}

/// Without a note it is about the epic of the story there, and an AI costs something.
#[test]
fn an_ai_never_looks_in_another_epic() {
    let mut ui = open(":backlog", real_snapshot());
    go_to(&mut ui, "PAY-151");
    ui.key(SPACE);
    ui.keys(":ai");
    assert_eq!(chosen(&ui).as_deref(), Some("Let an AI write new stories"));
    show(
        &mut ui,
        with(|s| {
            s.demo = false;
            s.stories.retain(|story| story.key.0 != "PAY-151");
        }),
    );
    assert_eq!(ui.key(ENTER), []);
    assert_eq!(ui.bottom().trim(), CHANGED);
}

/// The same command starts an AI and stops it.
#[test]
fn an_ai_that_has_ended_is_not_started_again() {
    let mut ui = open(":board", real_snapshot());
    let (ask, _) = asked(&ui.command(":ai"));
    ui.key(SPACE);
    ui.keys(":ai");
    assert_eq!(chosen(&ui).as_deref(), Some("Stop looking for stories"));
    answer(&mut ui, ask, made("PAY-201"));
    assert_eq!(ui.key(ENTER), []);
    assert_eq!(ui.bottom().trim(), CHANGED);
}

/// New data came after the last look at the screen.
#[test]
fn a_change_of_the_moment_is_told() {
    let mut ui = open(":backlog", real_snapshot());
    ui.key(SPACE);
    ui.keys("comment");
    ui.buffer();
    show(&mut ui, real_snapshot());
    assert_eq!(ui.blind_key(ENTER), []);
    assert_eq!(ui.bottom().trim(), CHANGED);
}

/// The lists behind it, from the top of the window to the menu.
#[test]
fn the_chosen_row_stays_in_view_above_it() {
    for command in [
        ":work",
        ":backlog",
        ":pipelines",
        ":log",
        ":queue",
        ":agents",
    ] {
        let data = with_log(with_works(long()));
        let mut ui = open(command, data);
        ui.keys("G");
        let before = ui.text();
        let row = cursor_row(&ui);
        assert!(!row.trim().is_empty(), "{command}\n{before}");
        ui.key(SPACE);
        let lines = ui.lines();
        let above = lines[2..top(&ui)].join("\n");
        assert!(
            above.contains(without_cursor(&row)),
            "{command}\n{}",
            ui.text()
        );
        assert!(!above.contains('❯'), "one cursor is enough\n{above}");
        ui.key(ESC);
        assert_eq!(ui.text(), before, "nothing has moved");
    }
}

#[test]
fn the_whole_chosen_card_stays_in_view() {
    let mut ui = open(":board", long());
    ui.keys("G");
    ui.buffer();
    let place = ui.app.chosen_place().expect("a card");
    let title = ui.lines().swap_remove(usize::from(place.y) + 1);
    ui.key(SPACE);
    let above = ui.lines()[2..top(&ui)].join("\n");
    assert!(above.contains(title.trim()), "{title}\n{}", ui.text());
}

/// Such as an entry of the log with a long result.
#[test]
fn a_long_row_is_whole_above_it() {
    let mut data = with_log(real_snapshot());
    let result = format!("{}end of it", "Jira gave no clear answer. ".repeat(6));
    for number in 0..20 {
        let target = format!("PAY-{number}");
        let entry = log_entry(9000, Actor::Me, "Move up", &target, &result);
        data.log.push(entry);
    }
    let mut ui = open(":log", data);
    ui.keys("G");
    assert!(ui.shows("end of it"), "{}", ui.text());
    ui.key(SPACE);
    let above = ui.lines()[2..top(&ui)].join("\n");
    assert!(above.contains("end of it"), "{}", ui.text());
    assert!(above.contains("PAY-19 "), "{}", ui.text());
}

/// With all of its rows, also those about its pull request and its agents.
#[test]
fn a_long_card_is_whole_above_it() {
    for (size, rows) in [((160, 45), 5), ((100, 45), 6)] {
        check_long_card(size, rows);
    }
}

fn check_long_card(size: (u16, u16), rows: usize) {
    let mut data = long();
    let of = |data: &Snapshot, key: &str| {
        let place = data.stories.iter().position(|story| story.key.0 == key);
        place.expect("a story")
    };
    let other = data.stories[of(&data, "PAY-139")].clone();
    data.stories
        .extend((1..=9).map(|n| cruisectl::domain::Story {
            key: StoryKey(format!("PAY-8{n:02}")),
            ..other.clone()
        }));
    let last = of(&data, "PAY-133");
    data.stories[last].rank = 9999;
    data.stories[last].title =
        "Audit log endpoint for the whole billing api and its reports".into();
    let mut ui = open(":board", data);
    ui.size = size;
    ui.keys("llG");
    ui.buffer();
    let place = ui.app.chosen_place().expect("a card");
    // The menu hides the sign of the cursor.
    let column = usize::from(place.x) + 1;
    let of_column = |line: &String| line.chars().skip(column).take(20).collect::<String>();
    let lines = ui.lines();
    let below = lines.iter().skip(usize::from(place.y)).map(of_column);
    let card: Vec<_> = below
        .take_while(|line| !line.trim().is_empty() && !line.contains("above"))
        .collect();
    assert_eq!(card.len(), rows, "{card:?}\n{}", ui.text());
    ui.key(SPACE);
    let above: Vec<_> = ui.lines()[2..top(&ui)].iter().map(of_column).collect();
    let end = &above[above.len() - card.len()..];
    assert_eq!(end, card, "{}", ui.text());
}

/// The older lines that the user reads there.
#[test]
fn a_line_of_a_terminal_stays_in_view_above_it() {
    let lines: Vec<_> = (1..=60).map(|n| format!("line {n}")).collect();
    let mut open = Running::open(&lines.join("\n"), (80, 24));
    open.ui.keys("k");
    open.load();
    let place = open.ui.buffer();
    drop(place);
    let place = open.ui.app.chosen_place().expect("a line");
    let line = open.ui.lines().swap_remove(usize::from(place.y));
    assert!(usize::from(place.y) > 12, "{}", open.ui.text());
    open.ui.key(SPACE);
    let above = open.ui.lines()[2..top(&open.ui)].join("\n");
    assert!(above.contains(line.trim()), "{line}\n{}", open.ui.text());
}

/// It came first, so it has the keys, and the menu waits behind it for nobody.
#[test]
fn it_opens_in_front_of_a_question() {
    let mut ui = open(":board", real_snapshot());
    ui.keys(":menu");
    ui.app.on_message(welcome(PROTOCOL + 1, "0.0.9", 2));
    ui.key(ENTER);
    assert!(is_open(&ui), "{}", ui.text());
    ui.key(ESC);
    assert!(!is_open(&ui) && ui.shows("Restart"), "{}", ui.text());
}

/// There, a sign marks the row.
#[test]
fn a_page_behind_it_has_no_second_cursor() {
    let mut ui = of_lena("4");
    ui.keys("G");
    assert!(ui.shows("❯"), "{}", ui.text());
    ui.key(SPACE);
    let marks: String = ui.lines()[..top(&ui)].concat();
    assert!(!marks.contains('❯'), "{}", ui.text());
    assert!(chosen(&ui).is_some(), "{}", ui.text());
}

/// The programs in the other panes would move with it.
#[test]
fn panes_stay_where_they_are() {
    let mut split = Split::new((120, 40));
    split.open("alpha");
    split.write("alpha", "one\r\ntwo");
    split.list_beside('s');
    let before = split.ui.lines();
    let cursor = split.ui.app.chosen_place().expect("a row");
    split.ui.key(SPACE);
    let top = top(&split.ui);
    assert!(usize::from(cursor.y) > top, "{}", before.join("\n"));
    assert_eq!(split.ui.lines()[1..top], before[1..top]);
}

/// Else it would draw everything anew, twice.
#[test]
fn a_program_keeps_its_size_below_the_menu() {
    let mut open = Running::open("one\r\ntwo", (80, 24));
    let above = open.ui.lines()[..8].to_vec();
    open.ui.key(SPACE);
    open.ui.buffer();
    let told = open.ui.app.on_tick(now());
    let is_size = |effect: &Effect| format!("{effect:?}").contains("Resize");
    assert!(!told.iter().any(is_size), "{told:?}");
    // The line above the program is thin now, as the menu has the keys.
    assert_eq!(open.ui.lines()[2..8], above[2..8]);
}

#[test]
fn in_a_terminal_the_key_goes_to_the_program() {
    let mut open = Running::typing("$ ", (80, 24));
    let effects = open.ui.key(SPACE);
    assert_eq!(super::terminal_support::typed(&effects), " ");
    assert!(!is_open(&open.ui));
}

#[test]
fn your_own_keys_are_shown() {
    let own = [("menu", "alt+m"), ("comment", "alt+c")];
    let own = own.map(|(name, key)| (name.to_string(), vec![key.to_string()]));
    let keymap = KeyMap::with(&own.into()).expect("valid keys");
    let mut ui = Ui::with(App::new(keymap));
    ui.app.on_message(same_version());
    show(&mut ui, real_snapshot());
    ui.size = HIGH;
    ui.key(SPACE);
    assert!(!is_open(&ui));
    ui.command(":menu");
    let all = entries(&ui);
    let comment = all
        .iter()
        .find(|entry| entry.text == "Comment on the story");
    assert_eq!(comment.expect("an entry").keys, "Alt+c");
}

#[test]
fn a_report_that_isnt_here_yet_is_no_first_day() {
    let all = listed(at(":report", data()));
    for keys in [":report save", "y", "h", "l", "d"] {
        let entry = all.iter().find(|entry| entry.keys == keys);
        let why = entry.expect("an entry").why.as_deref();
        assert_eq!(why, Some("the report isn't here yet"), "{keys}");
    }
}

#[test]
fn what_is_open_already_is_left_out() {
    let all = listed(open(":board", real_snapshot()));
    assert!(all.iter().all(|entry| entry.keys != "Space"));
}

/// Where the user sees a cursor, and where the hidden one is.
fn cursors(ui: &Ui) -> (Option<Position>, Option<Position>) {
    let (width, height) = ui.size;
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a terminal");
    let drawn = terminal.draw(|frame| ui.app.draw(frame, now()));
    drawn.expect("drawn");
    let seen = terminal.backend_mut().get_cursor_position();
    let seen = seen.expect("a place");
    let seen = (seen != Position::ORIGIN).then_some(seen);
    (seen, ui.app.chosen_place())
}

#[test]
fn the_hidden_cursor_follows_the_choice() {
    let mut ui = open(":board", real_snapshot());
    ui.key(SPACE);
    ui.keys("open");
    let row = u16::try_from(top(&ui) + 1).expect("a row");
    let (seen, _) = cursors(&ui);
    assert_eq!(seen, Some(Position::new(12, row)), "in the search");

    ui.key(KeyCode::Down);
    let (seen, chosen_place) = cursors(&ui);
    assert_eq!(seen, None);
    let place = chosen_place.expect("a row");
    let line = ui.lines().swap_remove(usize::from(place.y));
    let chosen = chosen(&ui).expect("an entry");
    assert!(line.contains(&chosen), "{line} {chosen}");

    ui.keys(" t");
    assert!(cursors(&ui).0.is_some(), "typing goes on");
}

#[test]
fn it_works_with_the_mouse_alone() {
    let mut ui = open(":board", real_snapshot());
    ui.key(SPACE);
    let place = (6, u16::try_from(top(&ui) + 5).expect("a row"));
    let first = entries(&ui);
    for _ in 0..4 {
        ui.mouse(MouseEventKind::ScrollDown, place);
    }
    assert_ne!(entries(&ui), first, "the wheel goes through it");
    while !ui.shows("  Open the log") {
        ui.mouse(MouseEventKind::ScrollDown, place);
    }
    ui.click("Open the log");
    assert_eq!(ui.text(), open(":log", real_snapshot()).text());

    ui.key(SPACE);
    ui.click("Esc Close");
    assert!(!is_open(&ui));
}

/// What lies behind it can't be clicked.
#[test]
fn a_click_beside_it_does_nothing() {
    let mut ui = open(":backlog", real_snapshot());
    ui.key(SPACE);
    let before = ui.text();
    assert_eq!(ui.click("Pipelines"), []);
    assert_eq!(ui.click(NOT_IN_THE_MENU), []);
    assert_eq!(ui.text(), before);
}

const NOT_IN_THE_MENU: &str = "PAY-";

#[test]
fn it_opens_without_a_connection() {
    let mut ui = Ui::fresh();
    ui.key(SPACE);
    assert!(is_open(&ui), "{}", ui.text());
    ui.keys("quit");
    assert_eq!(ui.key(ENTER), [Effect::Quit]);
}

#[test]
fn pasted_text_is_searched_and_never_run() {
    let mut ui = open(":board", real_snapshot());
    ui.key(SPACE);
    assert_eq!(ui.app.on_paste("open the\nlog\n"), []);
    assert!(is_open(&ui), "{}", ui.text());
    assert_eq!(chosen(&ui).as_deref(), Some("Open the log"));
}

/// A held key repeats itself.
#[test]
fn more_spaces_are_no_search() {
    let mut ui = open(":board", snapshot());
    ui.key(SPACE);
    let before = ui.text();
    ui.keys("   ");
    assert_eq!(ui.text(), before);
    ui.keys("log");
    assert!(ui.shows(" Search log "), "{}", ui.text());
}

#[test]
fn it_is_gone_with_the_account() {
    let mut ui = open(":board", accounts::of("shop.example"));
    ui.key(SPACE);
    show(&mut ui, accounts::of("other.example"));
    assert!(!is_open(&ui), "{}", ui.text());
}

#[test]
fn it_takes_at_most_three_fifths_of_the_window() {
    for (size, rows) in [((80, 24), 14), ((160, 45), 27)] {
        let mut ui = open(":board", snapshot());
        ui.size = size;
        ui.key(SPACE);
        assert_eq!(usize::from(size.1) - top(&ui), rows);
    }
}

/// The first change waits for an answer, so that a message can come.
fn with_a_change(data: Snapshot) -> Ui {
    let mut ui = open(":board", data);
    assert_eq!(ui.keys("L").len(), 1);
    ui
}

/// A long message grows upwards, and the menu stays above it.
#[test]
fn a_long_message_covers_nothing_of_it() {
    let mut ui = with_a_change(real_snapshot());
    ui.key(SPACE);
    let header = ui.lines()[..2].to_vec();
    ui.app
        .on_message(failed(1, &"Something went wrong. ".repeat(60)));
    let text = ui.text();
    assert!(text.contains("Something went wrong."), "{text}");
    assert_eq!(ui.lines()[..2], header);
    assert!(
        text.contains("Enter Do it") && text.contains(" Search"),
        "{text}"
    );
    assert!(entries(&ui).len() > 1, "{text}");
}

/// Only a few rows are left above it then.
#[test]
fn the_chosen_row_stays_in_view_above_a_long_message() {
    for times in 1..30 {
        let mut ui = with_a_change(long());
        ui.command(":backlog");
        ui.keys("G");
        let row = cursor_row(&ui);
        ui.key(SPACE);
        ui.app
            .on_message(failed(1, &"Something went wrong. ".repeat(times)));
        let above = ui.lines()[2..top(&ui)].join("\n");
        let is_there = above.contains(without_cursor(&row));
        assert!(above.is_empty() || is_there, "{times}\n{}", ui.text());
    }
}

/// Such as those of the hints, and of the key if the command has others.
#[test]
fn it_finds_an_entry_by_all_its_names() {
    for (make, typed, keys) in [
        ((|| of_lena("3")) as fn() -> Ui, "request changes", "x"),
        (|| open(":board", real_snapshot()), "end a sprint", "B"),
    ] {
        let mut ui = make();
        ui.size = HIGH;
        ui.key(SPACE);
        ui.keys(typed);
        let all = entries(&ui);
        assert!(
            all.iter().any(|entry| entry.keys == keys),
            "{typed}: {all:?}"
        );
    }
}

#[test]
fn a_look_at_the_search_changes_no_choice() {
    let mut ui = open(":board", real_snapshot());
    ui.key(SPACE);
    ui.keys("open");
    ui.key(KeyCode::Down);
    ui.key(KeyCode::Down);
    let before = chosen(&ui);
    ui.key(KeyCode::Left);
    assert_eq!(chosen(&ui), before);
}

#[test]
fn it_scrolls_as_far_as_needed() {
    let mut ui = open(":board", real_snapshot());
    ui.key(SPACE);
    let first = entries(&ui);
    let last_possible = {
        let all = listed(open(":board", real_snapshot()));
        all.iter().filter(|entry| entry.why.is_none()).count()
    };
    for _ in 0..last_possible + 19 {
        ui.key(KeyCode::Down);
    }
    assert!(!ui.shows(NOT_NOW), "{}", ui.text());
    for _ in 0..19 {
        ui.key(KeyCode::Up);
    }
    assert!(entries(&ui)[0].why.is_some(), "{}", ui.text());
    assert!(
        ui.shows(NOT_NOW),
        "its heading comes with it\n{}",
        ui.text()
    );

    // A new search begins at the top.
    for word in ["merge", "story", "sprint", "i", "o"] {
        let mut fresh = open(":board", real_snapshot());
        fresh.key(SPACE);
        fresh.keys(word);
        ui.keys(word);
        assert_eq!(ui.text(), fresh.text(), "{word}");
        for _ in word.chars() {
            ui.key(BACKSPACE);
        }
        assert_eq!(entries(&ui), first);
        for _ in 0..last_possible + 20 {
            ui.key(KeyCode::Down);
        }
    }
}

/// Several keys in a row are longer than all of ours.
#[test]
fn a_long_key_leaves_room_for_the_text() {
    let own = [(
        "comment".to_string(),
        vec!["z ctrl+x ctrl+y ctrl+z".to_string()],
    )];
    let keymap = KeyMap::with(&own.into()).expect("valid keys");
    let mut ui = Ui::with(App::new(keymap));
    ui.app.on_message(same_version());
    show(&mut ui, real_snapshot());
    ui.size = HIGH;
    ui.key(SPACE);
    let all = entries(&ui);
    let of_comment = all
        .iter()
        .find(|entry| entry.text == "Comment on the story");
    assert!(of_comment.expect("an entry").keys.ends_with('…'));
    let is_whole = |entry: &Entry| !entry.text.contains('…');
    assert!(all.iter().all(is_whole), "{}", ui.text());
}

/// The rows can change between two looks at the screen.
#[test]
fn a_click_on_a_row_that_is_gone_does_nothing() {
    let mut ui = open(":board", real_snapshot());
    ui.key(SPACE);
    let place = ui.place_of("Comment on the story");
    ui.buffer();
    for letter in "log".chars() {
        ui.blind_key(KeyCode::Char(letter));
    }
    assert_eq!(ui.blind_mouse(LEFT, place, 1000), []);
    assert!(is_open(&ui), "{}", ui.text());
}

#[test]
fn how_it_looks() {
    let mut ui = open(":backlog", snapshot());
    ui.key(SPACE);
    insta::assert_snapshot!("all_actions_small", ui.text());
    ui.keys("co");
    // Each new action changes how many there are.
    let all = format!(" of {}", listed(open(":backlog", snapshot())).len());
    assert!(ui.shows(&all), "{all}\n{}", ui.text());
    insta::assert_snapshot!("all_actions_search", ui.text().replace(&all, " of all"));
    let mut ui = open(":backlog", snapshot());
    ui.size = (160, 45);
    ui.key(SPACE);
    ui.key(KeyCode::Down);
    insta::assert_snapshot!("all_actions_large", ui.text());
}

/// Where, and what the entries with these keys are called there.
type Names = (
    &'static str,
    fn() -> Ui,
    &'static [(&'static str, &'static str)],
);

fn check_names(all: &[Names]) {
    for (name, make, expected) in all {
        let all = listed(make());
        for (keys, text) in *expected {
            let entry = all.iter().find(|entry| entry.keys == *keys);
            let entry = entry.unwrap_or_else(|| panic!("no {keys} in {all:?}"));
            assert_eq!(entry.text, *text, "{name}: {keys}");
            assert_eq!(entry.why, None, "{name}: {keys}");
        }
    }
}

/// Like the hint and the list of a right click at the same place.
#[test]
fn an_entry_says_what_it_does_here() {
    check_names(&[
        (
            "a paused work",
            || work_held(Hold::Paused),
            &[("t", "Take over"), ("S", "Open a shell")],
        ),
        (
            "a work in the user's hands",
            || work_held(Hold::TakenOver),
            &[("t", "Hand back"), ("S", "Open a shell in the work folder")],
        ),
        (
            "the changes of somebody else",
            || of_lena("4"),
            &[("x", "Request changes"), ("a", "Approve the code")],
        ),
        (
            "the first line of its code",
            || {
                let mut ui = of_lena("4");
                ui.keys("jjjj");
                ui
            },
            &[("c", "Write a note on these lines")],
        ),
        ("a review", || of_lena("5"), &[("c", "Comment on #91")]),
        (
            "a remark at a line of code",
            || {
                let mut ui = tab(data(), pr(85), "5");
                let is_there = |ui: &Ui| offers(ui).iter().any(|offer| offer.trim() == "c Answer");
                for _ in 0..40 {
                    if !is_there(&ui) {
                        ui.keys("j");
                    }
                }
                ui
            },
            &[("c", "Answer")],
        ),
        (
            "a shell",
            || Running::open("$ ls", (80, 24)).ui,
            &[
                ("R", "Reset the terminal"),
                ("v", "Select text"),
                ("o", "Open the link"),
                ("x", "Stop the shell"),
                ("Enter", "Type in the terminal"),
            ],
        ),
        (
            "the queue",
            || at(":queue", queue()),
            &[("x", "Drop"), ("a", "Go on")],
        ),
        (
            "a work that is over",
            || {
                let mut ui = at(":queue", queue());
                ui.keys("G");
                ui
            },
            &[("x", "Forget")],
        ),
    ]);
}

#[test]
fn an_entry_says_what_it_does_now() {
    check_names(&[
        (
            "a story that an AI rewrites",
            || {
                let mut ui = at(":backlog", data());
                asked(&ui.command(":improve"));
                ui
            },
            &[(":improve", "Stop improving it")],
        ),
        (
            "a story that is checked",
            || {
                let mut ui = at(":backlog", data());
                asked(&ui.command(":ready"));
                ui
            },
            &[(":ready", "Stop checking it")],
        ),
        (
            "a story",
            || detail(data(), story(142)),
            &[("c", "Comment on the story"), ("R", "Reload the story")],
        ),
        (
            "an agent in the list",
            on_running_agent,
            &[("x", "Stop the agent")],
        ),
        (
            "an agent that has ended",
            || on_agent(SessionState::Ended(How::EngineStopped), true),
            &[("r", "Go on")],
        ),
        ("the log", settled, &[("a", "Settled")]),
        (
            "without notifications",
            || {
                let muted = Snapshot {
                    mute: Mute::On,
                    ..data()
                };
                at(":board", muted)
            },
            &[("Q", "Unmute notifications")],
        ),
        ("no engine", without_engine, &[("r", "Restart the engine")]),
        (
            "a story that an AI made",
            with_a_made_story,
            &[("u", "Take back PAY-201")],
        ),
    ]);
}

/// The hints have little room, so theirs can be shorter.
#[test]
fn no_entry_says_something_else_than_the_hint() {
    everywhere(|name, make| {
        let mut ui = make();
        ui.size = (200, 40);
        let offers = offers(&ui);
        let all = listed(make());
        for offer in &offers {
            let (keys, what) = split(offer);
            let is_meant = ["c", "x", "a", "R", "v", "o", "r"].contains(&keys.trim());
            let entry = all.iter().find(|entry| entry.keys == keys.trim());
            let Some(entry) = entry.filter(|_| is_meant) else {
                continue;
            };
            let text = entry.text.to_lowercase();
            let first = what.split_whitespace().next().expect("a word");
            // On an own pull request, the form is only for a comment.
            let is_own = (what, &*text) == ("Review", "comment on the code");
            // The next step can say why.
            let is_step = (what, &*text) == ("Give your review", "approve the code");
            let is_same = text.contains(&first.to_lowercase()) || is_own || is_step;
            assert!(is_same, "{name}: {offer} {entry:?}");
        }
    });
}

/// Else one `Enter` would start what the user wanted to stop.
#[test]
fn what_was_to_be_stopped_is_not_started_again() {
    let mut ui = at(":backlog", data());
    let (ask, _) = asked(&ui.command(":improve"));
    ui.key(SPACE);
    ui.keys("stop improving");
    assert_eq!(chosen(&ui).as_deref(), Some("Stop improving it"));
    let ended = AiResult {
        made: Vec::new(),
        text: "The AI has no better words.".into(),
        is_ok: true,
        unsaved: Vec::new(),
    };
    answer(&mut ui, ask, StoryAnswer::AiEnded(ended));
    assert!(is_open(&ui), "{}", ui.text());
    assert_eq!(ui.key(ENTER), []);
    assert!(ui.shows(CHANGED), "{}", ui.text());
    assert!(!ui.shows(":improve"), "{}", ui.text());
}

#[test]
fn undo_names_its_change_and_never_undoes_another_one() {
    let undone = |now: Option<ToUi>| {
        let mut ui = a_story_that_can_not_be_undone();
        ui.key(SPACE);
        ui.keys("undo");
        assert_eq!(chosen(&ui).as_deref(), Some("Undo: PAY-1 to Done"));
        if let Some(now) = now {
            ui.app.on_message(now);
        }
        let effects = ui.key(ENTER);
        (effects, ui.bottom())
    };
    let undo_it = |effects: &[Effect]| {
        let actions = effects.iter().filter_map(|effect| match effect {
            Effect::Send(ToEngine::Act { action, .. }) => Some(action.clone()),
            _ => None,
        });
        actions.collect::<Vec<_>>()
    };
    let (effects, _) = undone(None);
    assert_eq!(undo_it(&effects), [undo()]);

    let (effects, bottom) = undone(Some(can_undo(0, "PAY-2 to a sprint")));
    assert_eq!(effects, []);
    assert!(bottom.contains(CHANGED), "{bottom}");

    // The engine refuses to undo the first one then, because it isn't the last any more.
    let other = ToUi::CanUndo(Some(cruisectl::protocol::UndoOffer {
        change: CHANGE + 1,
        request: 0,
        what: "PAY-1 to Done".into(),
    }));
    let (effects, _) = undone(Some(other));
    assert_eq!(undo_it(&effects), [undo()]);
}

#[test]
fn a_story_that_an_ai_made_is_taken_back_by_name() {
    let mut ui = with_a_made_story();
    ui.key(SPACE);
    ui.keys("undo");
    assert_eq!(chosen(&ui).as_deref(), Some("Take back PAY-201"));
    let (_, request) = asked(&ui.key(ENTER));
    let id = Uuid::from_u128(1);
    let confirmed = false;
    assert_eq!(
        request,
        StoryRequest::Ai(AiRequest::TakeBack { id, confirmed })
    );
}

/// The same key begins it and ends it.
#[test]
fn muting_is_never_turned_around_by_another_window() {
    for (is_muted, name) in [
        (false, "Mute notifications"),
        (true, "Unmute notifications"),
    ] {
        let with = |is_muted: bool| Snapshot {
            mute: is_muted.into(),
            ..data()
        };
        for (is_changed, sent) in [(false, 1), (true, 0)] {
            let mut ui = at(":backlog", with(is_muted));
            go_to(&mut ui, "PAY-151");
            ui.key(SPACE);
            ui.keys("notifications");
            assert_eq!(chosen(&ui).as_deref(), Some(name));
            let mut next = with(is_muted != is_changed);
            // It isn't about that story.
            next.stories.retain(|story| story.key.0 != "PAY-151");
            show(&mut ui, next);
            assert_eq!(ui.blind_key(ENTER).len(), sent, "{name} {is_changed}");
        }
    }
}

/// They are about no item, so nothing about them has changed.
#[test]
fn what_is_for_no_item_works_whatever_changes() {
    let gone = || {
        let mut data = data();
        data.stories.retain(|story| story.key.0 != "PAY-151");
        data
    };
    for (typed, is_done) in [
        (
            "open the log",
            (|ui: &Ui| ui.shows("Log")) as fn(&Ui) -> bool,
        ),
        ("show all keys", |ui| ui.shows("Half a page down")),
        ("write a new story", |ui| ui.shows("┌ New story")),
    ] {
        for has_data in [true, false] {
            let mut ui = if has_data {
                let mut ui = at(":backlog", data());
                go_to(&mut ui, "PAY-151");
                ui
            } else {
                {
                    let mut ui = Ui::fresh();
                    ui.app.on_message(same_version());
                    ui
                }
            };
            ui.key(SPACE);
            ui.keys(typed);
            assert!(chosen(&ui).is_some(), "{typed}\n{}", ui.text());
            show(&mut ui, gone());
            ui.key(ENTER);
            assert!(!is_open(&ui), "{typed}\n{}", ui.text());
            assert!(!ui.shows(CHANGED), "{typed}\n{}", ui.text());
            assert!(is_done(&ui), "{typed}\n{}", ui.text());
        }
    }
}

/// A shell is for the work there if the user has it, or else for none.
#[test]
fn a_shell_never_opens_for_another_work() {
    let shell = |held: Hold, then: Hold| {
        let mut ui = work_held(held);
        ui.key(SPACE);
        ui.keys("shell");
        let text = chosen(&ui).expect("a row");
        show(&mut ui, one(|work| work.hold = Some(then)));
        let effects = ui.key(ENTER);
        (text, effects.len(), ui.shows(CHANGED))
    };
    let (there, any) = ("Open a shell in the work folder", "Open a shell");
    let (paused, taken) = (Hold::Paused, Hold::TakenOver);
    assert_eq!(
        shell(taken.clone(), taken.clone()),
        (there.into(), 1, false)
    );
    assert_eq!(
        shell(paused.clone(), paused.clone()),
        (any.into(), 1, false)
    );
    assert_eq!(
        shell(taken.clone(), paused.clone()),
        (there.into(), 0, true)
    );
    assert_eq!(shell(paused, taken), (any.into(), 0, true));
}

/// Both are in the user's hands, so the name of the row is the same.
#[test]
fn a_shell_never_opens_in_the_folder_of_the_next_work() {
    let mut both = one(|work| work.hold = Some(Hold::TakenOver));
    let mut other = works_in(&mut both)[0].clone();
    other.id = id(2);
    other.repo = "shop/web".into();
    let mut next = both.clone();
    works_in(&mut both).push(other.clone());
    *works_in(&mut next) = vec![other];
    let mut ui = open_work(both, red_page());
    ui.key(SPACE);
    ui.keys("shell");
    let there = Some("Open a shell in the work folder");
    assert_eq!(chosen(&ui).as_deref(), there);
    show(&mut ui, next);
    assert_eq!(ui.key(ENTER), []);
    assert!(ui.shows(CHANGED), "{}", ui.text());
}

#[test]
fn a_shell_for_no_work_opens_whatever_changes() {
    let mut ui = at(":backlog", data());
    go_to(&mut ui, "PAY-151");
    ui.key(SPACE);
    ui.keys("open a shell");
    let mut gone = data();
    gone.stories.retain(|story| story.key.0 != "PAY-151");
    show(&mut ui, gone);
    assert_eq!(ui.key(ENTER).len(), 1, "{}", ui.text());
    assert!(!ui.shows(CHANGED), "{}", ui.text());
}

#[test]
fn it_is_up_to_date_once_the_first_data_comes() {
    let mut ui = Ui::fresh();
    ui.app.on_message(same_version());
    ui.key(SPACE);
    ui.keys("comment on the story");
    assert_eq!(chosen(&ui).as_deref(), Some("Comment on the story"));
    show(&mut ui, data());

    let mut later = at(":work", data());
    later.key(SPACE);
    later.keys("comment on the story");
    assert_eq!(ui.text(), later.text());

    // The user has to have a moment to see for what it is now.
    assert_eq!(ui.key_after(100, ENTER), []);
    assert!(is_open(&ui), "{}", ui.text());
    ui.key(ENTER);
    assert!(!is_open(&ui) && !ui.shows(CHANGED), "{}", ui.text());
}

#[test]
fn what_is_chosen_stays_chosen_when_the_data_comes() {
    let mut ui = Ui::fresh();
    ui.app.on_message(same_version());
    ui.key(SPACE);
    ui.keys("story");
    for _ in 0..5 {
        ui.key(KeyCode::Down);
    }
    let before = chosen(&ui);
    assert!(before.is_some(), "{}", ui.text());
    assert_eq!(cursors(&ui).0, None, "the hidden one is in the row");
    show(&mut ui, data());
    assert_eq!(chosen(&ui), before, "{}", ui.text());
    assert_eq!(cursors(&ui).0, None);

    let mut ui = Ui::fresh();
    ui.app.on_message(same_version());
    ui.key(SPACE);
    show(&mut ui, data());
    let mut later = at(":work", data());
    later.key(SPACE);
    assert_eq!(chosen(&ui), chosen(&later));
}

/// Without a connection, no menu stays open. It can be opened again before the engine is there.
#[test]
fn it_notices_that_the_engine_is_there() {
    let mut ui = starting();
    ui.size = HIGH;
    ui.key(SPACE);
    let reason = |ui: &Ui| {
        let all = entries(ui);
        let entry = all.iter().find(|entry| entry.keys == "c");
        entry.expect("an entry").why.clone()
    };
    assert_eq!(reason(&ui).as_deref(), Some("the engine is starting"));
    let title = ui.lines().swap_remove(top(&ui));
    ui.app.on_message(same_version());
    assert_eq!(reason(&ui), None);
    assert_eq!(ui.lines()[top(&ui)], title);
}

/// The words in the docs that stand for what to type there.
#[test]
fn the_examples_of_the_docs_find_something() {
    let docs = include_str!("../../../../docs/keys.md");
    let rest = docs
        .split_once("Type a word, such as ")
        .expect("examples")
        .1;
    let examples = rest.split_once(", and `Enter`").expect("their end").0;
    let examples: Vec<_> = examples.split('`').skip(1).step_by(2).collect();
    assert!(examples.len() > 1, "{examples:?}");
    for example in examples {
        let mut ui = at(":board", data());
        ui.key(SPACE);
        ui.keys(example);
        assert!(chosen(&ui).is_some(), "{example}\n{}", ui.text());
    }
}
