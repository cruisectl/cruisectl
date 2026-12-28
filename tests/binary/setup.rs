//! The questions of the setup, in a real terminal. No token is typed here: it could reach
//! the real keyring.

use cruisectl::paths::Profile;
use rustix::fs::{CWD, Mode, mkfifoat};
use rustix::process::Signal;

use super::home::Home;
use super::ui::Ui;

const ESC: &str = "\x1b";
const OTHER_SCREEN: &str = "\x1b[?1049h";

/// The settings of the terminal, its modes and its text.
#[test]
fn the_terminal_is_as_before_afterwards() {
    let home = Home::new();
    let mut ui = home.open(&["setup"]);
    ui.wait_for(&["First start", "Your Jira site"]);
    assert!(ui.has_mouse());
    ui.press("a.exa");
    ui.wait_for(&["a.exa"]);
    ui.press(ESC);
    ui.wait_for(&["Folder to search", "skipped"]);
    ui.click("Skip this step");

    assert_eq!(ui.ended(), 0);
    ui.assert_normal_terminal();
    let end = "Jira isn't connected yet. To connect it, run: cruisectl setup";
    ui.wait_for(&["You can add [[repos]] to the file later.", end]);
    assert!(!ui.shows("Folder to search"), "{}", ui.text());
}

#[test]
fn a_stop_gives_the_terminal_back() {
    let home = Home::new();
    let mut ui = home.open(&["setup"]);
    ui.wait_for(&["Your Jira site"]);
    ui.press("\x03");
    assert_eq!(ui.ended(), 1);
    ui.assert_normal_terminal();
    ui.wait_for(&["Setup was cancelled. Nothing was written."]);

    for signal in [Signal::INT, Signal::TERM, Signal::HUP] {
        let mut ui = home.open(&["setup"]);
        ui.wait_for(&["Your Jira site"]);
        ui.signal(signal);
        assert_ne!(ui.ended(), 0, "{signal:?}");
        ui.assert_normal_terminal();
    }
}

/// Such as a folder of another computer that is off.
#[test]
fn a_folder_that_does_not_answer_can_be_left_behind() {
    let home = Home::new();
    let git = home.path().join("slow/repo/.git");
    std::fs::create_dir_all(&git).expect("create");
    // Nobody ever writes into it, so whoever opens it waits.
    mkfifoat(CWD, git.join("config"), Mode::RUSR | Mode::WUSR).expect("a pipe");
    let mut ui = home.open(&["setup"]);
    ui.wait_for(&["Your Jira site"]);
    ui.press(ESC);
    ui.wait_for(&["Folder to search"]);
    ui.press("~/slow\r");
    ui.wait_for(&["Looking for repos...", "Ctrl+c Stop"]);
    ui.press("\x03");
    assert_eq!(ui.ended(), 1);
    ui.assert_normal_terminal();
    ui.wait_for(&["Setup was cancelled. Jira isn't connected yet."]);
}

/// One after the other, in the same program.
#[test]
fn the_ui_opens_after_the_offer() {
    let home = Home::new();
    let mut ui = home.open(&[]);
    ui.wait_for(&["Jira isn't connected yet.", "What do you want to do first?"]);
    ui.click("No Jira");
    ui.press("\r");
    ui.wait_for(&["My work", "Space Menu"]);
    ui.press(" ");
    ui.wait_for(&["Search"]);
    ui.press(ESC);
    ui.wait_until("the end of the menu", |screen| !screen.contains("Search"));
    ui.quit();

    // It isn't asked again, and a signal still ends the UI in its own way.
    let mut ui = home.open(&[]);
    ui.wait_for(&["My work", "Space Menu"]);
    ui.signal(Signal::TERM);
    ui.ended();
    ui.assert_normal_terminal();
}

/// One key leads there, and nothing is left of it in the own profile.
#[test]
fn the_demo_opens_from_the_first_question() {
    let home = Home::new();
    let mut ui = home.open(&[]);
    ui.wait_for(&["What do you want to do first?"]);
    ui.press("\r");
    ui.wait_for(&["DEMO", "PAY-155"]);
    ui.press(" ");
    ui.wait_for(&["Search"]);
    ui.press(ESC);
    ui.wait_until("the end of the menu", |screen| !screen.contains("Search"));
    ui.quit();
    assert!(home.has_running("--demo"), "its engine goes on as always");
    let paths = home.paths(&Profile::default());
    assert!(!paths.config_file.exists());
    assert!(!paths.database.exists());

    // Whoever comes back is asked again.
    let mut ui = home.open(&[]);
    ui.wait_for(&["What do you want to do first?"]);
    ui.press("\x03");
    assert_eq!(ui.ended(), 1);
    ui.assert_normal_terminal();
    assert!(home.run(&["stop", "--demo"]).status.success());
}

/// The same choice for whoever has no more than lines of text.
#[test]
fn the_demo_opens_from_lines_of_text_too() {
    let home = Home::new();
    let mut env = home.env();
    env.retain(|(name, _)| *name != "TERM");
    env.push(("TERM", "dumb".to_string()));
    let mut ui = Ui::start(home.program(), &["--profile", "work"], &env, 80, 24);
    ui.wait_for(&[
        "1. See a demo with made-up stories",
        "Number of your first step:",
    ]);
    ui.press("1\r");
    ui.wait_for(&["DEMO", "PAY-155"]);
    ui.quit();
    // It is no part of the other profile.
    let engine = home.engine_command();
    assert!(
        engine.contains("--demo") && !engine.contains("work"),
        "{engine}"
    );
    assert!(home.run(&["stop", "--demo"]).status.success());
}

/// They are found without a name of a folder, and the UI knows them at once.
#[test]
fn repos_of_the_first_start_are_there_in_the_ui() {
    let home = Home::new();
    let git = home.path().join("work/pay/.git");
    std::fs::create_dir_all(&git).expect("create");
    let config = "[remote \"origin\"]\n\turl = git@github.com:shop/pay.git\n";
    std::fs::write(git.join("config"), config).expect("write");
    let mut ui = home.open(&[]);
    ui.wait_for(&["What do you want to do first?"]);
    ui.press("\x1b[B\r");
    ui.wait_for(&["Your Jira site"]);
    ui.press(ESC);
    ui.wait_for(&["[ ] ~/work/pay", "shop/pay"]);
    ui.click("[ ] ~/work/pay");
    ui.wait_for(&["[x] ~/work/pay"]);
    ui.press("\r");
    ui.wait_for(&["Jira projects for ~/work/pay"]);
    ui.press("\r");
    // No gh is installed here.
    ui.wait_for(&["GitHub API token"]);
    ui.press(ESC);
    ui.wait_for(&["My work", "Space Menu"]);
    ui.command(":shell");
    ui.wait_for(&["shell in pay"]);
    ui.press("\x11");
    ui.wait_until("the way out", |screen| !screen.contains("TYPING"));
    ui.quit();
    let settings = std::fs::read_to_string(home.paths(&Profile::default()).config_file);
    let settings = settings.expect("saved");
    assert!(settings.contains("login = \"own\""), "{settings}");
}

/// Nobody is locked out.
#[test]
fn a_simple_or_tiny_terminal_gets_lines_of_text() {
    let home = Home::new();
    let env = |term: &str| {
        let mut env = home.env();
        env.retain(|(name, _)| *name != "TERM");
        env.push(("TERM", term.to_string()));
        env
    };
    for (term, columns, rows) in [
        ("dumb", 80, 24),
        ("", 80, 24),
        ("xterm", 30, 24),
        ("xterm", 80, 8),
    ] {
        let mut ui = Ui::start(home.program(), &["setup"], &env(term), columns, rows);
        ui.wait_until("the question", |screen| {
            screen.replace('\n', "").contains("example.atlassian.net:")
        });
        assert!(
            !ui.written().contains(OTHER_SCREEN),
            "{term} {columns}x{rows}"
        );
        ui.press("\x04");
        assert_eq!(ui.ended(), 1);
        ui.assert_normal_terminal();
    }
}

/// Without colors and with the signs that every terminal has.
#[test]
fn the_console_of_linux_can_show_it() {
    let home = Home::new();
    let mut env = home.env();
    env.retain(|(name, _)| *name != "TERM");
    env.extend([("TERM", "linux".to_string()), ("NO_COLOR", "1".to_string())]);
    let mut ui = Ui::start(home.program(), &["setup"], &env, 80, 24);
    ui.wait_for(&["Your Jira site", "? Jira", "o Board", "> "]);
    assert!(ui.text().is_ascii(), "{}", ui.text());
    ui.press("\x03");
    assert_eq!(ui.ended(), 1);
    ui.assert_normal_terminal();
}
