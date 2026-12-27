//! The menu of everything that the user can do, to search in.

use std::fmt::Write;
use std::sync::OnceLock;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEventKind};
use cruisectl::domain::{Actor, Denied, PostStage, Right, Snapshot, StoryRequest};
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::{App, Effect};
use cruisectl::ui::keymap::KeyMap;
use cruisectl::ui::text::width;
use ratatui::Terminal;
use ratatui::backend::{Backend, TestBackend};
use ratatui::layout::Position;

use super::accounts;
use super::clicks::{offers, split};
use super::detail_support::{detail, pr, show, story, tab, two_prs, with};
use super::lists::{cursor_row, go_to, log_entry, open, with_log};
use super::posts_support::{at as click_on, story_with, talk, unsent};
use super::split_kept::with_pane_of;
use super::split_support::Split;
use super::support::*;
use super::terminal_support::{ID as SHELL, Running, with_shell};
use super::works_support::queue;

const SPACE: KeyCode = KeyCode::Char(' ');
/// Room for every entry at once.
const HIGH: (u16, u16) = (80, 230);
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
            .or(line.strip_prefix(" ▌   "))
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
    ui.size = HIGH;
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
    let row = rows.find_map(|line| line.strip_prefix(" ▌   "))?;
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
            let letter = letter.chars().next().expect("a letter");
            let code = KeyCode::Char(letter);
            return vec![KeyEvent::new(code, KeyModifiers::CONTROL)];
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
    data.log[0] = log_entry(3, Actor::Me, "Move to Done", "PAY-133", "Nobody knows");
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
        ui
    }),
    ("something to undo", a_story_that_can_not_be_undone),
    ("no engine", without_engine),
    ("no data", Ui::fresh),
    ("nothing at all", || {
        let data = super::lists::without_data(data());
        at(":board", data)
    }),
];

/// The hidden parts of the window don't matter for what is possible.
fn everywhere(check: impl Fn(&str, &dyn Fn() -> Ui)) {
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
        let mut all: Vec<_> = all.into_iter().map(|entry| entry.text).collect();
        all.sort_unstable();
        all
    };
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
    for place in [1, 4, 6, 7, 8, 10] {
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

/// At most, the key says why. What is called possible has a use: "Use this in :board." and
/// the like say that there is none.
fn check_what_is_possible(places: &[Place]) {
    const REFUSES: [&str; 6] = [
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
            let effects = press(&mut ui, &entry.keys);
            if entry.why.is_some() {
                let is_harmless = effects.iter().all(is_harmless);
                assert!(is_harmless, "{name}: {entry:?} {effects:?}");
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
    check_what_is_possible(&PLACES[..12]);
}

#[test]
fn nothing_called_impossible_changes_anything_elsewhere() {
    check_what_is_possible(&PLACES[12..]);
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
        for offer in &offers {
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
        ],
    );
    let all = [board, works, last_work, selection, undo, pipelines, shells];
    check_reasons(&all);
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
            ("]c", Some("only in the Changes tab")),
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
        &[("e", Some(NOT_THIS))],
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
            ("u", Some("close the terminal first")),
            ("n", Some("search for something first")),
        ],
    );
    let panes: Reasons = (
        "two panes in a small window",
        || {
            let mut ui = Running::open("$ ls", (80, 24)).ui;
            press(&mut ui, "Ctrl+w v");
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
            ("Enter", Some("there is nothing to open")),
        ],
    );
    check_reasons(&[awaited, shell, panes, ended]);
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
    check_reasons(&[fresh, stopped]);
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
    let expected = [not_allowed, not_allowed, no_close, no_start];
    assert_eq!(reasons(denied), expected);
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
        ("stop agent", "Stop an agent or run"),
        ("cancel run", "Stop an agent or run"),
        ("refresh story", "Reload the story"),
        ("tiket", "Edit a story or code"),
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
fn a_stray_enter_runs_nothing() {
    let mut ui = open(":board", real_snapshot());
    ui.key(SPACE);
    assert_eq!(chosen(&ui), None);
    assert_eq!(ui.key(ENTER), []);
    assert!(is_open(&ui), "{}", ui.text());
    // An empty search is none.
    ui.keys("w");
    ui.key(BACKSPACE);
    assert_eq!(chosen(&ui), None, "{}", ui.text());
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
        let above = lines[4..top(&ui)].join("\n");
        assert!(above.contains(row[2..].trim()), "{command}\n{}", ui.text());
        assert!(!above.contains('▌'), "one cursor is enough\n{above}");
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
    let above = ui.lines()[4..top(&ui)].join("\n");
    assert!(above.contains(title.trim()), "{title}\n{}", ui.text());
}

/// There, a sign marks the row.
#[test]
fn a_page_behind_it_has_no_second_cursor() {
    let mut ui = of_lena("4");
    ui.keys("G");
    assert!(ui.shows("▌"), "{}", ui.text());
    ui.key(SPACE);
    assert!(!ui.shows("▌"), "{}", ui.text());
}

/// The programs in the other panes would move with it.
#[test]
fn panes_stay_where_they_are() {
    let mut split = Split::new((120, 40));
    split.open("alpha");
    split.write("alpha", "one\r\ntwo");
    split.window("sJ");
    let before = split.ui.lines();
    let cursor = split.ui.app.chosen_place().expect("a row");
    split.ui.key(SPACE);
    let top = top(&split.ui);
    assert!(usize::from(cursor.y) > top, "{}", before.join("\n"));
    assert_eq!(split.ui.lines()[3..top], before[3..top]);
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
    assert_eq!(open.ui.lines()[3..8], above[3..8]);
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
fn what_does_nothing_yet_is_left_out() {
    let all = listed(open(":board", real_snapshot()));
    for text in ["Change status", "Take over"] {
        assert!(!texts(&all).contains(&text), "{text}");
    }
    for keys in ["m", "t", ":report", ":demo"] {
        assert!(all.iter().all(|entry| entry.keys != keys), "{keys}");
    }
    // It is open already.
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
        let above = ui.lines()[4..top(&ui)].join("\n");
        let is_there = above.contains(row[2..].trim());
        assert!(above.is_empty() || is_there, "{times}\n{}", ui.text());
    }
}

/// Such as those of the hints, and of the key if the command has others.
#[test]
fn it_finds_an_entry_by_all_its_names() {
    for (make, typed, keys) in [
        (of_lena("3"), "request changes", "x"),
        (open(":board", real_snapshot()), "end a sprint", "B"),
    ] {
        let mut ui = make;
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
    for _ in 0..last_possible + 20 {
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
    insta::assert_snapshot!("all_actions_search", ui.text());
    let mut ui = open(":backlog", snapshot());
    ui.size = (160, 45);
    ui.key(SPACE);
    ui.key(KeyCode::Down);
    insta::assert_snapshot!("all_actions_large", ui.text());
}
