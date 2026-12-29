//! The whole setup with its questions on the screen, compared with the lines of text.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::buffer::Cell;
use ratatui::layout::Position;
use ratatui::{Frame, Terminal};
use rustix::fs::{CWD, Mode, mkfifoat};

use super::steps::make_repo;
use super::*;
use crate::config::setup::Talk;
use crate::secrets::SecretStore;
use crate::ui::guide::{Guide, GuideWindow};
use crate::ui::theme::Theme;

pub(super) const ENTER: &str = "\r";
pub(super) const ESC: &str = "\x1b";
pub(super) const DOWN: &str = "\t";
pub(super) const UP: &str = "\x0b";
pub(super) const BACK: &str = "\x08";
/// Ctrl+C at a question.
pub(super) const STOP_THERE: &str = "\x04";
/// These two are pressed while the setup is at work.
pub(super) const STOP: &str = "\x03";
pub(super) const LEAVE: &str = "\x18";
/// From the question where the stories are, whose first answer is Jira.
pub(super) const LOGIN: [&str; 7] = [
    ENTER,
    "example.atlassian.net",
    ENTER,
    "alex@example.com",
    ENTER,
    "typed-token",
    ENTER,
];

/// So large that nothing is cut or wrapped.
const LARGE: (u16, u16) = (250, 60);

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
        let is_meanwhile = |key: &char| [STOP, LEAVE].concat().contains(*key);
        if limit.is_zero() && !self.keys.front().is_some_and(is_meanwhile) {
            return Ok(None);
        }
        let Some(key) = self.keys.pop_front() else {
            let frames = self.frames.borrow();
            panic!("waits for ever:\n{}", frames.last().expect("a frame"));
        };
        let code = match key {
            '\r' => KeyCode::Enter,
            '\x1b' | '\x18' => KeyCode::Esc,
            '\x03' | '\x04' => {
                let stop = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
                return Ok(Some(Event::Key(stop)));
            }
            '\t' => KeyCode::Down,
            '\x0b' => KeyCode::Up,
            '\x08' => KeyCode::Backspace,
            c => KeyCode::Char(c),
        };
        Ok(Some(Event::Key(KeyEvent::from(code))))
    }
}

pub(super) struct Shown {
    pub outcome: Outcome,
    pub frames: Vec<String>,
}

impl Shown {
    /// The last frame with this text.
    pub fn frame(&self, text: &str) -> &str {
        let found = self.frames.iter().rfind(|frame| frame.contains(text));
        found.unwrap_or_else(|| panic!("never {text:?}: {:#?}", self.frames))
    }

    pub fn has(&self, text: &str) -> bool {
        self.outcome.output.contains(text) || self.frames.iter().any(|frame| frame.contains(text))
    }
}

pub(super) fn on_screen(
    world: &World,
    keys: &[&str],
    work: impl FnOnce(&mut Context) -> Result<(), String>,
) -> Shown {
    on_screen_of(LARGE, world, keys, work)
}

/// The same in a window with so many columns and rows.
pub(super) fn on_screen_of(
    (columns, rows): (u16, u16),
    world: &World,
    keys: &[&str],
    work: impl FnOnce(&mut Context) -> Result<(), String>,
) -> Shown {
    let frames = Rc::<RefCell<Vec<String>>>::default();
    let (all, keys) = (frames.clone(), keys.concat());
    let mut guide = Guide::new(move || {
        let screen = Screen {
            terminal: Terminal::new(TestBackend::new(columns, rows)).expect("a terminal"),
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
pub(super) fn new_user() -> World {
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
    let lines = "1\nexample.atlassian.net\nalex@example.com\npay\n2\n~/work\nAPI\nPAY, OPS\n";
    let lines = world.run(&["setup"], lines);
    assert_eq!(lines.result, Ok(()), "{}", lines.output);

    let other = new_user();
    let rest = [
        "pay", ENTER, DOWN, ENTER, " ", DOWN, " ", ENTER, "API", ENTER, "PAY, OPS", ENTER,
        // The login of gh, and no look at the board.
        ENTER, ESC,
    ];
    let shown = on_screen(&other, &[&LOGIN[..], &rest].concat(), set_up);

    assert_eq!(shown.outcome.result, Ok(()));
    let settings = other.settings();
    let without = settings.replacen("\n[github]\nlogin = \"gh\"\n", "", 1);
    assert_ne!(settings, without, "{settings}");
    assert_eq!(without, world.settings());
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
            // The screen asks for the agents instead.
            let is_about_agents =
                said == "No agent may see their code yet. List agents for a repo to allow them.";
            if is_question || is_about_agents || said.is_empty() {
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
        "pay", ENTER, ENTER, DOWN, " ", ENTER, "PAY", ENTER, ENTER, ESC,
    ];

    let shown = on_screen(&world, &[&LOGIN[..], &rest].concat(), set_up);

    let first = shown.frame("Your Jira site");
    assert!(first.contains("First start"), "{first}");
    assert!(first.contains("step 1 of 6"), "{first}");
    let last = shown.frame("Asking GitHub...");
    for part in [
        "✓ Jira        connected as Alex",
        "✓ Board       PAY, Payments",
        "✓ Repos       1 repo added",
        "● GitHub",
    ] {
        assert!(last.contains(part), "{part}:\n{last}");
    }
    assert!(shown.frame("Which repos").contains("shop/api"));
    for part in [
        "~/work/pay is saved.",
        "GitHub is connected as alex, with the login of gh.",
    ] {
        assert!(shown.has(part), "{part}: {}", shown.outcome.output);
    }
    // Nobody saw this one, so it stands in the terminal afterwards.
    let github = shown.frame("How should cruisectl log in to GitHub?");
    assert!(
        !github.contains("No agent may"),
        "agents come later: {github}"
    );
    let end = "Jira is connected. To see your board, run: cruisectl\n";
    assert!(
        shown.outcome.output.ends_with(end),
        "{}",
        shown.outcome.output
    );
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
        ("Your Jira site", "❯ example.atlassian.net\n"),
        ("Your Jira email", "❯ alex@example.com\n"),
        ("Jira API token", "❯ •••••••••••\n"),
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
    let git = world.temp.path().join("elsewhere/notes/.git");
    std::fs::create_dir_all(&git).expect("create");
    let config = "[remote \"origin\"]\n\turl = git@github.com:alex/notes.git\n";
    std::fs::write(git.join("config"), config).expect("write");
    let to_other = [DOWN, DOWN, DOWN, ENTER];
    let keys = [
        &[ESC, DOWN, " "][..],
        &to_other,
        &["~/elsewher", ENTER],
        // It stays there to be corrected.
        &["e", ENTER],
        // That adds one more row.
        &["\t\t\t\t", ENTER, "~/work", ENTER],
        &[ENTER, "PAY", ENTER, ENTER, ENTER],
    ]
    .concat();

    let shown = on_screen(&world, &keys, set_up);

    assert_eq!(shown.outcome.result, Ok(()));
    let wrong = shown.frame("That is not a folder. Try another one.");
    assert!(wrong.contains("Another folder  ~/elsewher"), "{wrong}");
    assert!(shown.has("No other GitHub repos found there."));
    let last = shown.frame("Which repos");
    assert!(last.contains("[ ] ~/work/api "), "{last}");
    assert!(last.contains("[x] ~/work/pay "), "{last}");
    assert!(last.contains("[x] ~/elsewhere/notes "), "{last}");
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
        ENTER,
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
        ESC,
    ];

    let shown = on_screen(&world, &keys, set_up);

    assert_eq!(shown.outcome.result, Ok(()));
    assert!(world.settings().starts_with(JIRA), "{}", world.settings());
    let sites = shown
        .frames
        .iter()
        .filter(|frame| frame.contains("Your Jira site"));
    let mut again = sites.filter(|frame| frame.contains("This isn't a site in Jira Cloud."));
    assert!(!again.next().expect("asked again").contains("typed"));
    let mut frames = shown.frames.iter();
    let again = frames.find(|frame| frame.contains("Please type your email"));
    assert!(!again.expect("asked again").contains("typed"));
    let folder = shown.frame("Folder to search");
    assert!(folder.contains("✓ Board       PAY, Payments"), "{folder}");
    assert!(shown.frame("Folder to search").contains("❯ ~/wor\n"));
}

#[test]
fn the_steps_say_what_was_left_out() {
    let world = World::new();
    let shown = on_screen(&world, &[ESC, ESC], set_up);
    let frame = shown.frame("Folder to search");
    for part in ["– Jira        skipped", "– Board       needs Jira"] {
        assert!(frame.contains(part), "{part}:\n{frame}");
    }

    let mut world = known();
    world.store = Arc::new(MemoryStore::broken());
    let shown = on_screen(&world, &[&LOGIN[..], &[ESC, ESC]].concat(), set_up);
    let frame = shown.frame("Key of your Jira project");
    let reached = "! Jira        connected as Alex, but the token isn't saved";
    assert!(frame.contains(reached), "{frame}");

    let world = with_a_repo();
    let shown = on_screen(&world, &[ESC, ENTER, ESC], set_up);
    let frame = shown.frame("Asking GitHub...");
    assert!(frame.contains("– Repos       none added"), "{frame}");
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
    let keys = [DOWN, ENTER, "~/work", ENTER, ESC, ENTER, ESC];

    let shown = on_screen(&world, &keys, set_up);

    assert!(shown.has("No other GitHub repos found there."));
    assert!(shown.has("~/work/api"));
    assert!(!shown.has("[x] ~/work/pay"));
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
        let rows: Vec<_> = first.lines().skip(3).take(6).collect();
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
    let shown = on_screen(&world, &[&LOGIN[..], &[STOP_THERE]].concat(), set_up);
    let error = failure(shown.outcome);
    let saved = "Setup was cancelled. Your Jira account is saved, but not your board.";
    assert!(error.starts_with(saved), "{error}");
}

/// A folder on a disk that doesn't answer.
pub(super) fn hang(world: &World, folder: &str) {
    let git = world.temp.path().join(folder).join("repo/.git");
    std::fs::create_dir_all(&git).expect("create");
    // Nobody ever writes into it, so whoever opens it waits.
    mkfifoat(CWD, git.join("config"), Mode::RUSR | Mode::WUSR).expect("a pipe");
}

#[test]
fn a_search_that_hangs_can_be_stopped() {
    let world = with_a_repo();
    hang(&world, "slow");
    let shown = on_screen(&world, &[DOWN, ENTER, "~/slow", ENTER, STOP], set_up);
    let waiting = shown.frame("Looking for repos...");
    assert!(waiting.contains("Ctrl+c Stop"), "{waiting}");
    let error = failure(shown.outcome);
    let saved = "Setup was cancelled. Your Jira account, your board and 1 repo are saved.";
    assert!(error.starts_with(saved), "{error}");
}

#[test]
fn a_search_that_hangs_can_be_left() {
    let world = with_a_repo();
    std::fs::remove_dir_all(world.temp.path().join("work/api")).expect("remove");
    hang(&world, "slow");
    let shown = on_screen(&world, &["~/slow", ENTER, LEAVE, ENTER, ESC], set_up);
    assert_eq!(shown.outcome.result, Ok(()));
    assert!(shown.has("You can add [[repos]] to the file later."));
    let waiting = shown.frame("Looking for repos...");
    assert!(waiting.contains("Skip this step"), "{waiting}");

    // The list is still there.
    let world = new_user();
    hang(&world, "slow");
    let keys = [
        ESC, " ", DOWN, " ", DOWN, ENTER, "~/slow", ENTER, LEAVE, ESC, UP, ENTER, ENTER, ENTER,
        ENTER,
    ];
    let shown = on_screen(&world, &keys, set_up);
    assert_eq!(shown.outcome.result, Ok(()));
    let waiting = shown.frame("Looking for repos...");
    assert!(waiting.contains("Back to the list"), "{waiting}");
    assert_eq!(world.settings().matches("[[repos]]").count(), 2);
}

/// Such as one that waits for its password in a window that nobody sees.
struct StuckKeyring;

impl SecretStore for StuckKeyring {
    fn get(&self, _: Service) -> Result<Option<Secret>, SecretError> {
        loop {
            std::thread::park();
        }
    }

    fn set(&self, _: Service, _: &Secret) -> Result<(), SecretError> {
        Err(SecretError::Unreachable)
    }

    fn delete(&self, _: Service) -> Result<bool, SecretError> {
        Err(SecretError::Unreachable)
    }
}

#[test]
fn a_keyring_that_hangs_can_be_stopped() {
    let mut world = new_user();
    world.keyring = Some(Arc::new(StuckKeyring));
    let began = std::time::Instant::now();
    let keys = [&LOGIN[..5], &[STOP]].concat();
    let shown = on_screen(&world, &keys, set_up);
    assert!(shown.has("Asking your keyring..."));
    assert!(failure(shown.outcome).starts_with("Setup was cancelled."));
    assert!(began.elapsed() < Duration::from_secs(8));
}

/// The UI doesn't open then.
#[test]
fn a_stop_after_the_last_answer_counts() {
    let world = new_user();
    let shown = on_screen(&world, &[DOWN, DOWN, DOWN, ENTER, STOP], |context| {
        offer(context, &Config::default())
    });
    assert_eq!(failure(shown.outcome), "Setup was cancelled.");
}

/// Whoever pastes the token twice puts it into the next field.
#[test]
fn what_could_be_a_token_does_not_stay_in_a_field() {
    let token = "made-up_token=of-a-test";
    // The second one could be a key, and only Jira knows that it isn't.
    let world = known();
    offer_boards(&world, &[]);
    offer_boards(&world, &["Payments"]);
    make_repo(&world, "api");
    make_repo(&world, "pay");
    // Where nobody looks for them by themselves.
    let home = world.temp.path();
    std::fs::rename(home.join("work"), home.join("mine")).expect("rename");
    let keys = [
        &LOGIN[..],
        &[token, ENTER, "MADEUPTOKENOFATEST", ENTER],
        // What stays would stand before the next text.
        &["no-key", ENTER, "pay", ENTER],
        &[token, ENTER, "~/mine", ENTER, DOWN, DOWN, ENTER],
        &[token, ENTER, DOWN, DOWN, ENTER, "~/mine", ENTER, ESC, ESC],
    ]
    .concat();
    let shown = on_screen(&world, &keys, set_up);

    assert_eq!(shown.outcome.result, Ok(()));
    let after = |text: &str| {
        let frame = shown.frames.iter().find(|frame| frame.contains(text));
        frame
            .unwrap_or_else(|| panic!("never {text}"))
            .to_uppercase()
    };
    for text in [
        "Please type the key of a project, such as PAY.",
        "That is not a folder. Try another one.",
    ] {
        assert!(!after(text).contains("MADE-UP"), "{}", after(text));
    }
    let list = shown
        .frames
        .iter()
        .find(|frame| frame.contains("That is not a folder.") && frame.contains("Which repos"));
    assert!(!list.expect("asked again").contains("made-up"));
    assert!(!after("has no board").contains("❯ MADEUP"));
    // Nor does it get to Jira as the name of a project.
    let asked = world.jira.paths().concat().to_uppercase();
    assert!(!asked.contains("MADE-UP"), "{asked}");
}
