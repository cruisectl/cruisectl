//! The whole setup with its questions on the screen, compared with the lines of text.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use crossterm::event::{Event, KeyCode, KeyEvent};
use ratatui::backend::TestBackend;
use ratatui::buffer::Cell;
use ratatui::layout::Position;
use ratatui::{Frame, Terminal};

use super::steps::make_repo;
use super::*;
use crate::config::setup::Talk;
use crate::ui::guide::{Guide, GuideWindow};
use crate::ui::theme::Theme;

const ENTER: &str = "\r";
const ESC: &str = "\x1b";
const DOWN: &str = "\t";
const LOGIN: [&str; 6] = [
    "example.atlassian.net",
    ENTER,
    "alex@example.com",
    ENTER,
    "typed-token",
    ENTER,
];

/// So large that nothing is cut or wrapped.
struct Screen {
    terminal: Terminal<TestBackend>,
    keys: VecDeque<char>,
    frames: Rc<RefCell<Vec<String>>>,
}

impl GuideWindow for Screen {
    fn theme(&self) -> Theme {
        Theme::default()
    }

    fn draw(&mut self, draw: &mut dyn FnMut(&mut Frame) -> Option<Position>) -> io::Result<()> {
        let drawn = self.terminal.draw(|frame| {
            draw(frame);
        });
        let buffer = drawn.expect("should draw").buffer;
        let rows = buffer.content().chunks(buffer.area.width.into());
        let rows = rows.map(|row| row.iter().map(Cell::symbol).collect::<String>());
        let rows: Vec<_> = rows.map(|row| row.trim_end().to_string()).collect();
        self.frames.borrow_mut().push(rows.join("\n"));
        Ok(())
    }

    fn next(&mut self, limit: Duration) -> io::Result<Option<Event>> {
        if limit.is_zero() {
            return Ok(None);
        }
        let Some(key) = self.keys.pop_front() else {
            let frames = self.frames.borrow();
            panic!("waits for ever:\n{}", frames.last().expect("a frame"));
        };
        let code = match key {
            '\r' => KeyCode::Enter,
            '\x1b' => KeyCode::Esc,
            '\t' => KeyCode::Down,
            c => KeyCode::Char(c),
        };
        Ok(Some(Event::Key(KeyEvent::from(code))))
    }
}

struct Shown {
    outcome: Outcome,
    frames: Vec<String>,
}

impl Shown {
    /// The last frame with this text.
    fn frame(&self, text: &str) -> &str {
        let found = self.frames.iter().rfind(|frame| frame.contains(text));
        found.unwrap_or_else(|| panic!("never {text:?}: {:#?}", self.frames))
    }

    fn has(&self, text: &str) -> bool {
        self.outcome.output.contains(text) || self.frames.iter().any(|frame| frame.contains(text))
    }
}

fn on_screen(
    world: &World,
    keys: &[&str],
    work: impl FnOnce(&mut Context) -> Result<(), String>,
) -> Shown {
    let frames = Rc::<RefCell<Vec<String>>>::default();
    let (all, keys) = (frames.clone(), keys.concat());
    let mut guide = Guide::new(move || {
        let screen = Screen {
            terminal: Terminal::new(TestBackend::new(250, 60)).expect("a terminal"),
            keys: keys.chars().collect(),
            frames: all.clone(),
        };
        Ok(Box::new(screen) as Box<dyn GuideWindow>)
    });
    let outcome = world.with_talk(
        Some(&mut guide as &mut dyn Talk),
        String::new(),
        "",
        |context| {
            let result = work(context);
            result.and(context.end_talk())
        },
    );
    let frames = frames.borrow().clone();
    Shown { outcome, frames }
}

/// With two boards and two repos to choose from.
fn new_user() -> World {
    let mut world = known();
    world.gh = Some("typed-token");
    offer_boards(&world, &["Payments", "Web"]);
    make_repo(&world, "api");
    make_repo(&world, "pay");
    world
}

#[test]
fn the_screen_saves_what_the_lines_save_and_says_all_that_they_say() {
    let world = new_user();
    let lines = "example.atlassian.net\nalex@example.com\npay\n2\n~/work\nAPI\nPAY, OPS\n";
    let lines = world.run(&["setup"], lines);
    assert_eq!(lines.result, Ok(()), "{}", lines.output);

    let other = new_user();
    let rest = [
        "pay", ENTER, DOWN, ENTER, "~/work", ENTER, ENTER, "API", ENTER, "PAY, OPS", ENTER,
    ];
    let shown = on_screen(&other, &[&LOGIN[..], &rest].concat(), set_up);

    assert_eq!(shown.outcome.result, Ok(()));
    assert_eq!(other.settings(), world.settings());
    assert_eq!(other.token(Service::Jira), world.token(Service::Jira));
    let folder = world.temp.path().display().to_string();
    let other_folder = other.temp.path().display().to_string();
    let mut compared = 0;
    for line in lines.output.lines() {
        // An answer leaves no line end behind its question, so another text can follow.
        for part in line
            .split_inclusive(": ")
            .collect::<String>()
            .split("(it is not shown): ")
        {
            let part = part.replace(&folder, &other_folder);
            let said = part.rsplit("): ").next().unwrap_or(&part);
            let said = said.rsplit("such as PAY: ").next().unwrap_or(said);
            let is_question = said.starts_with("Your Jira") && said.ends_with(' ')
                || said.starts_with("Number of")
                || said.starts_with("Jira API token")
                || said.ends_with(": ");
            // The numbers of the boards are only for typing.
            let said = said
                .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.')
                .trim();
            if is_question || said.is_empty() {
                continue;
            }
            compared += 1;
            assert!(
                shown.has(said),
                "{said:?} is missing: {:#?}",
                shown.frames.last()
            );
        }
    }
    assert!(compared > 12, "only {compared}: {}", lines.output);
}

#[test]
fn the_steps_say_what_came_out_of_them() {
    let world = new_user();
    let rest = [
        "pay", ENTER, ENTER, "~/work", ENTER, " ", ENTER, "PAY", ENTER,
    ];

    let shown = on_screen(&world, &[&LOGIN[..], &rest].concat(), set_up);

    let first = shown.frame("Your Jira site");
    assert!(first.contains("First start"), "{first}");
    assert!(first.contains("step 1 of 4"), "{first}");
    let last = shown.frame("Asking GitHub...");
    for part in [
        "✓ Jira     connected as Alex",
        "✓ Board    PAY, Payments",
        "✓ Repos    1 repo added",
        "● GitHub",
    ] {
        assert!(last.contains(part), "{part}:\n{last}");
    }
    assert!(shown.frame("Which repos").contains("shop/api"));
    // Nobody saw these, so they stand in the terminal afterwards.
    for part in [
        "~/work/pay is saved.",
        "GitHub is connected as alex, with the login of gh.",
        "Jira is connected. To see your board, run: cruisectl\n",
    ] {
        assert!(
            shown.outcome.output.contains(part),
            "{}",
            shown.outcome.output
        );
    }
    assert!(
        !shown.outcome.output.contains("Logged in"),
        "{}",
        shown.outcome.output
    );
}

#[test]
fn a_failed_login_asks_again_with_the_reason() {
    let world = World::new();
    world.jira.answer_login(rejected());
    world.jira.accept_login();
    let again = [ENTER, ENTER, "typed-token", ENTER, ESC, ESC];

    let shown = on_screen(&world, &[&LOGIN[..], &again].concat(), set_up);

    assert_eq!(shown.outcome.result, Ok(()));
    // Site and email are still there, and the reason stays until the login is tried again.
    for (question, typed) in [
        ("Your Jira site", "▌ example.atlassian.net\n"),
        ("Your Jira email", "▌ alex@example.com\n"),
        ("Jira API token", "▌ •••••••••••\n"),
    ] {
        let frame = shown.frame(question);
        assert!(frame.contains(typed), "{question}:\n{frame}");
        let reason = "Jira didn't accept this login. The token may be wrong or expired.";
        assert!(frame.contains(reason), "{question}:\n{frame}");
    }
    let token = shown
        .frames
        .iter()
        .rfind(|frame| frame.contains("Jira API token"));
    assert!(token.is_some());
    let mut tokens = shown
        .frames
        .iter()
        .filter(|frame| frame.contains("Jira API token"));
    assert!(
        tokens.any(|frame| frame.contains("didn't accept") && !frame.contains('•')),
        "empty again"
    );
}

#[test]
fn the_token_is_nowhere_after_a_setup() {
    for is_known in [true, false] {
        let world = if is_known { new_user() } else { World::new() };
        if !is_known {
            world.jira.answer_login(rejected());
        }
        let keys = if is_known {
            [&LOGIN[..], &[ESC, ESC]].concat()
        } else {
            [
                &LOGIN[..],
                &[ENTER, ENTER, "typed-token", ENTER],
                &[ENTER, ENTER, "typed-token", ENTER],
            ]
            .concat()
        };

        let shown = on_screen(&world, &keys, set_up);

        assert_eq!(shown.outcome.result.is_ok(), is_known);
        let all = format!(
            "{}{:?}{}",
            shown.outcome.output,
            shown.outcome.result,
            shown.frames.concat()
        );
        assert!(all.contains('•'));
        for part in ["typed", "d-token"] {
            assert!(!all.contains(part), "{part}: {all}");
        }
    }
}

#[test]
fn another_folder_is_searched_too() {
    let world = new_user();
    let git = world.temp.path().join("code/notes/.git");
    std::fs::create_dir_all(&git).expect("create");
    let config = "[remote \"origin\"]\n\turl = git@github.com:alex/notes.git\n";
    std::fs::write(git.join("config"), config).expect("write");
    let to_other = [DOWN, DOWN, DOWN, ENTER];
    let keys = [
        &[ESC, "~/work", ENTER, " "][..],
        &to_other,
        &["~/cod", ENTER],
        // It stays there to be corrected.
        &["e", ENTER],
        // That adds one more row.
        &["\t\t\t\t", ENTER, "~/work", ENTER],
        &[ENTER, "PAY", ENTER, ENTER],
    ]
    .concat();

    let shown = on_screen(&world, &keys, set_up);

    assert_eq!(shown.outcome.result, Ok(()));
    let wrong = shown.frame("That is not a folder. Try another one.");
    assert!(wrong.contains("Another folder  ~/cod"), "{wrong}");
    assert!(shown.has("No other GitHub repos found there."));
    let last = shown.frame("Which repos");
    assert!(last.contains("[ ] ~/work/api "), "{last}");
    assert!(last.contains("[x] ~/work/pay "), "{last}");
    assert!(last.contains("[x] ~/code/notes "), "{last}");
    let settings = world.settings();
    assert_eq!(settings.matches("[[repos]]").count(), 2, "{settings}");
    assert!(!settings.contains("work/api"), "{settings}");
}

#[test]
fn wrong_answers_can_be_corrected() {
    let world = known();
    offer_boards(&world, &[]);
    offer_boards(&world, &["Payments"]);
    let keys = [
        // It could be a token, so it doesn't stay.
        "typed-token",
        ENTER,
        "example.atlassian.net",
        ENTER,
        "typed-token",
        ENTER,
        "alex@",
        ENTER,
        "example.com",
        ENTER,
        "typed-token",
        ENTER,
        "pa",
        ENTER,
        "y",
        ENTER,
        "~/wor",
        ENTER,
        ESC,
    ];

    let shown = on_screen(&world, &keys, set_up);

    assert_eq!(shown.outcome.result, Ok(()));
    assert!(world.settings().starts_with(JIRA), "{}", world.settings());
    let sites = shown
        .frames
        .iter()
        .filter(|frame| frame.contains("Your Jira site"));
    let mut again = sites.filter(|frame| frame.contains("Type the address of your site"));
    assert!(!again.next().expect("asked again").contains("typed"));
    let mut frames = shown.frames.iter();
    let again = frames.find(|frame| frame.contains("Please type your email"));
    assert!(!again.expect("asked again").contains("typed"));
    let folder = shown.frame("Folder to search");
    assert!(folder.contains("✓ Board    PAY, Payments"), "{folder}");
    assert!(shown.frame("Folder to search").contains("▌ ~/wor\n"));
}

#[test]
fn the_steps_say_what_was_left_out() {
    let world = World::new();
    let shown = on_screen(&world, &[ESC, ESC], set_up);
    let frame = shown.frame("Folder to search");
    for part in ["– Jira     skipped", "– Board    needs Jira"] {
        assert!(frame.contains(part), "{part}:\n{frame}");
    }

    let mut world = known();
    world.store = Arc::new(MemoryStore::broken());
    let shown = on_screen(&world, &[&LOGIN[..], &[ESC, ESC]].concat(), set_up);
    let frame = shown.frame("Key of your Jira project");
    let reached = "! Jira     connected as Alex, but the token isn't saved";
    assert!(frame.contains(reached), "{frame}");

    let world = with_a_repo();
    let shown = on_screen(&world, &[ESC], set_up);
    let frame = shown.frame("Asking GitHub...");
    assert!(frame.contains("– Repos    none added"), "{frame}");
}

/// Everything is set up, with one of two repos.
fn with_a_repo() -> World {
    let mut world = with_settings("");
    world.gh = Some("typed-token");
    world.save("typed-token");
    make_repo(&world, "api");
    make_repo(&world, "pay");
    let repo = "[[repos]]\npath = \"~/work/pay\"\ngithub = \"shop/pay\"\n";
    world.write(&format!("{JIRA}board = 7\n{repo}"));
    world
}

#[test]
fn a_repo_that_is_there_already_is_not_offered() {
    let world = with_a_repo();
    let keys = ["~/work", ENTER, DOWN, ENTER, "~/work", ENTER, ESC];

    let shown = on_screen(&world, &keys, set_up);

    assert!(shown.has("No other GitHub repos found there."));
    assert!(shown.has("~/work/api"));
    assert!(!shown.has("[x] ~/work/pay"));
}

/// The settings can't hold it, and the user has to hear that.
#[cfg(target_os = "linux")]
#[test]
fn a_repo_with_a_broken_name_is_named_beside_the_others() {
    use std::os::unix::ffi::OsStrExt;

    let world = new_user();
    let work = world.temp.path().join("work");
    let broken = std::ffi::OsStr::from_bytes(b"b\xffd");
    std::fs::rename(work.join("api"), work.join(broken)).expect("rename");
    let keys = [ESC, "~/work", ENTER, ENTER, "PAY", ENTER];

    let shown = on_screen(&world, &keys, set_up);

    assert!(shown.has("isn't valid UTF-8"), "{:?}", shown.frames);
    assert_eq!(world.settings().matches("[[repos]]").count(), 1);
}

#[test]
fn what_is_written_afterwards_is_cleaned() {
    let world = World::new();
    let shown = on_screen(&world, &[], |context| {
        context
            .talk(|talk| talk.say("a\u{1b}[2Jb"))
            .map_err(|error| error.to_string())
    });
    assert_eq!(shown.outcome.output, "a[2Jb\n");
}

/// What the first start offers, before the UI opens.
#[test]
fn an_offer_can_be_taken_refused_or_left() {
    let refused = |world: &World| world.paths().data_dir.join(super::super::NOT_NOW).exists();
    for (key, is_refused) in [("n", true), (ESC, false)] {
        let world = new_user();
        let keys = if key == ESC {
            vec![ESC]
        } else {
            vec![key, ENTER]
        };
        let shown = on_screen(&world, &keys, |context| offer(context, &Config::default()));
        assert_eq!(shown.outcome.result, Ok(()));
        assert_eq!(refused(&world), is_refused);
        assert_eq!(world.settings(), "");
        let frame = shown.frame("Connect it now?");
        for part in [
            "First start",
            "○ Jira",
            "Not now",
            "After a no, this isn't asked again.",
        ] {
            assert!(frame.contains(part), "{part}:\n{frame}");
        }
        assert!(
            !frame.contains("GitHub"),
            "it isn't asked for here:\n{frame}"
        );
    }

    let world = known();
    let keys = [&[ENTER], &LOGIN[..], &["pay", ENTER, ESC]].concat();
    let shown = on_screen(&world, &keys, |context| offer(context, &Config::default()));
    assert_eq!(shown.outcome.result, Ok(()));
    assert_eq!(world.settings(), format!("{JIRA}board = 7\n"));
}

/// Nothing is asked again for what is there.
#[test]
fn only_the_steps_that_are_missing_are_shown() {
    let with_board = format!("{JIRA}board = 7\n");
    for (settings, has_token, steps, missing) in [
        (JIRA, true, ["Board", "Repos", "GitHub"], ""),
        (&*with_board, true, ["Repos", "GitHub", ""], "Board"),
        (&*with_board, false, ["Jira", "Repos", "GitHub"], "Board"),
    ] {
        let world = with_settings(settings);
        if has_token {
            world.save("typed-token");
        }
        let shown = on_screen(&world, &[ESC, ESC], set_up);
        let first = shown.frames.first().expect("a frame");
        assert!(first.contains("cruisectl  Set up"), "{first}");
        let rows: Vec<_> = first.lines().skip(3).take(4).collect();
        let rows = rows.join("\n");
        for step in steps {
            assert!(rows.contains(step), "{step}:\n{first}");
        }
        assert!(missing.is_empty() || !rows.contains(missing), "{first}");
    }
}

/// The error comes after it, in the terminal of before.
#[test]
fn a_stop_says_what_is_saved() {
    let world = new_user();
    let keys = LOGIN.concat();
    let frames = Rc::<RefCell<Vec<String>>>::default();
    let all = frames.clone();
    let mut guide = Guide::new(move || {
        let screen = Stopping(Screen {
            terminal: Terminal::new(TestBackend::new(250, 60)).expect("a terminal"),
            keys: keys.chars().collect(),
            frames: all.clone(),
        });
        Ok(Box::new(screen) as Box<dyn GuideWindow>)
    });
    let outcome = world.with_talk(Some(&mut guide), String::new(), "", set_up);
    let error = failure(outcome);
    let saved = "Setup was cancelled. Your Jira account is saved, but not your board.";
    assert!(error.starts_with(saved), "{error}");
}

/// Presses Ctrl+C after everything else.
struct Stopping(Screen);

impl GuideWindow for Stopping {
    fn theme(&self) -> Theme {
        self.0.theme()
    }

    fn draw(&mut self, draw: &mut dyn FnMut(&mut Frame) -> Option<Position>) -> io::Result<()> {
        self.0.draw(draw)
    }

    fn next(&mut self, limit: Duration) -> io::Result<Option<Event>> {
        if self.0.keys.is_empty() && !limit.is_zero() {
            let stop = KeyEvent::new(KeyCode::Char('c'), crossterm::event::KeyModifiers::CONTROL);
            return Ok(Some(Event::Key(stop)));
        }
        self.0.next(limit)
    }
}
