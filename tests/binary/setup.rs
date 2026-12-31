//! The questions of the setup, in a real terminal. No token is typed here: it could reach
//! the real keyring.

use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use cruisectl::paths::Profile;
use rustix::fs::{CWD, Mode, mkfifoat};
use rustix::process::Signal;

use super::home::Home;
use super::ui::Ui;

const ESC: &str = "\x1b";
const DOWN: &str = "\x1b[B";
/// The first question of a setup without settings.
const SOURCE: &str = "Where are your stories?";
const NO_REPO: &str = "Add a repo that is on GitHub";
const OTHER_SCREEN: &str = "\x1b[?1049h";

/// The settings of the terminal, its modes and its text.
#[test]
fn the_terminal_is_as_before_afterwards() {
    let home = Home::new();
    let mut ui = home.open(&["setup"]);
    ui.wait_for(&["First start", SOURCE]);
    assert!(ui.has_mouse());
    ui.click("In Jira");
    ui.press("\r");
    ui.wait_for(&["Your Jira site"]);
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
    ui.wait_for(&[SOURCE]);
    ui.press("\x03");
    assert_eq!(ui.ended(), 1);
    ui.assert_normal_terminal();
    ui.wait_for(&["Setup was cancelled. Nothing was written."]);

    for signal in [Signal::INT, Signal::TERM, Signal::HUP] {
        let mut ui = home.open(&["setup"]);
        ui.wait_for(&[SOURCE]);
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
    ui.wait_for(&[SOURCE]);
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
    ui.click("Neither");
    ui.press("\r");
    ui.wait_for(&["My work", "Space Menu"]);
    // Whoever has no Jira hears of the other way, also on the board.
    let both = "Run: cruisectl setup (also for issues on GitHub)";
    ui.wait_for(&[both]);
    ui.command(":board");
    ui.wait_for(&["[Board]", both]);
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

/// From there, one command leads on to the first questions of the setup.
#[test]
fn the_demo_leads_to_the_own_account() {
    let home = Home::new();
    let mut ui = home.open(&["--profile", "try"]);
    ui.wait_for(&["What do you want to do first?"]);
    ui.press("\r");
    ui.wait_for(&["DEMO", "PAY-155"]);
    ui.command(":connect");
    ui.wait_for(&["First start", SOURCE]);
    assert!(ui.has_mouse());
    ui.press("\r");
    ui.wait_for(&["Your Jira site"]);
    // Every key is for the setup now, none for the UI from before.
    ui.press("shop-of-the-example");
    ui.wait_for(&["shop-of-the-example"]);
    ui.press(ESC);
    ui.wait_for(&["Folder to search", "skipped"]);
    ui.press(ESC);

    assert_eq!(ui.ended(), 0);
    ui.assert_normal_terminal();
    ui.wait_for(&["To connect it, run: cruisectl setup --profile try"]);
    assert!(home.run(&["stop", "--demo"]).status.success());
}

/// The same way for whoever has the stories on GitHub, and wants to log in there later.
#[test]
fn the_demo_leads_to_the_own_issues() {
    let home = Home::new();
    let (env, mark) = with_gh(&home);
    let mut ui = Ui::start(home.program(), &["--demo"], &env, 80, 24);
    ui.wait_for(&["DEMO", "PAY-155"]);
    ui.command(":connect");
    ui.wait_for(&[SOURCE]);
    ui.press(DOWN);
    ui.press("\r");
    ui.wait_for(&["[ ] ~/work/pay"]);
    ui.press(ESC);
    ui.wait_for(&["How should cruisectl log in to GitHub?"]);
    ui.press(ESC);
    ui.wait_for(&["Which repos have your stories as issues?"]);
    ui.press("https://github.com/shop/pay\r");
    ui.wait_for(&["Do you use a Project?"]);
    ui.press("\r");

    assert_eq!(ui.ended(), 0);
    ui.assert_normal_terminal();
    ui.wait_for(&["Nobody has checked on GitHub yet"]);
    let file = home.paths(&Profile::default()).config_file;
    let settings = std::fs::read_to_string(file).expect("the settings");
    let expected = "[github]\nlogin = \"own\"\n\n[issues]\nrepos = [\"shop/pay\"]\n";
    assert_eq!(settings, expected);
    assert!(!mark.exists(), "nobody has said yes to gh");
    assert!(home.run(&["stop", "--demo"]).status.success());
}

/// The setup is a new start of the program, which has to clean up like any other.
#[test]
fn a_signal_ends_the_setup_that_the_ui_has_opened() {
    let home = Home::new();
    let mut ui = home.open(&["--demo"]);
    ui.wait_for(&["DEMO", "PAY-155"]);
    ui.command(":connect");
    ui.wait_for(&[SOURCE]);
    ui.signal(Signal::TERM);
    ui.ended();
    ui.assert_normal_terminal();
    assert!(home.run(&["stop", "--demo"]).status.success());
}

/// Giving the terminal back can take a while. Whoever ends the program then wants no setup.
#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "a paused terminal of macOS still takes what is written"
)]
fn a_signal_while_the_ui_closes_opens_no_setup() {
    for signal in [Signal::INT, Signal::TERM, Signal::HUP] {
        let home = Home::new();
        let mut ui = home.open(&["--demo"]);
        ui.wait_for(&["DEMO", "PAY-155"]);
        ui.press(":connect");
        ui.wait_for(&[":connect"]);
        ui.pause_output();
        ui.press("\r");
        // If the UI is too slow to close by then, the test still passes, but proves less.
        thread::sleep(Duration::from_millis(300));
        ui.signal(signal);
        thread::sleep(Duration::from_millis(300));
        ui.resume_output();

        assert_eq!(ui.ended(), 0, "{signal:?}");
        ui.assert_normal_terminal();
        assert!(home.run(&["stop", "--demo"]).status.success());
    }
}

/// Nothing of the first UI is left that could end the program before the second one has
/// cleaned up.
#[test]
fn the_ui_after_the_setup_ends_like_any_other() {
    let home = Home::new().with_token("made-up-one");
    // Names can't be this long, so the engine asks nobody.
    let site = "a".repeat(64);
    let jira =
        format!("[jira]\nsite = \"{site}.atlassian.net\"\nemail = \"a@example.com\"\nboard = 7\n");
    home.write_settings("default", &jira);
    let mut ui = home.open(&[]);
    ui.wait_for(&["My work", "Space Menu"]);
    ui.command(":connect");
    ui.wait_for(&["Folder to search"]);
    ui.press(ESC);
    ui.wait_for(&["Open your work now?"]);
    ui.press("\r");
    ui.wait_for(&["My work", "Space Menu"]);
    ui.signal(Signal::TERM);

    assert_eq!(ui.ended(), 0);
    ui.assert_normal_terminal();
}

/// An update puts another program in the place of the one that runs.
#[test]
fn after_an_update_the_command_of_the_setup_is_named() {
    let home = Home::new();
    let program = home.path().join("cruisectl");
    std::fs::copy(home.program(), &program).expect("copy");
    let home = home.with_program(program.clone());
    let mut ui = home.open(&["--demo"]);
    ui.wait_for(&["DEMO", "PAY-155"]);
    std::fs::remove_file(&program).expect("remove");
    ui.command(":connect");

    assert_eq!(ui.ended(), 1);
    ui.assert_normal_terminal();
    ui.wait_for(&["cruisectl was updated or removed. Run: cruisectl setup"]);
    home.kill_engine();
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
    assert!(engine.trim_end().ends_with(" engine --demo"), "{engine}");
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

/// With a repo on GitHub, and a program called gh that has no login and notes that it was asked.
fn with_gh(home: &Home) -> (Vec<(&'static str, String)>, PathBuf) {
    let git = home.path().join("work/pay/.git");
    std::fs::create_dir_all(&git).expect("create");
    let config = "[remote \"origin\"]\n\turl = git@github.com:shop/pay.git\n";
    std::fs::write(git.join("config"), config).expect("write");
    let (bin, mark) = (home.path().join("bin"), home.path().join("asked"));
    std::fs::create_dir_all(&bin).expect("create");
    let gh = bin.join("gh");
    let script = format!("#!/bin/sh\necho \"$@\" >> {}\nexit 1\n", mark.display());
    std::fs::write(&gh, script).expect("write");
    std::fs::set_permissions(&gh, Permissions::from_mode(0o755)).expect("chmod");
    let mut env = home.env();
    env.push(("PATH", format!("{}:/usr/bin:/bin", bin.display())));
    (env, mark)
}

fn to_the_login_for_github(home: &Home, env: &[(&'static str, String)]) -> Ui {
    let mut ui = Ui::start(home.program(), &["setup"], env, 80, 24);
    ui.wait_for(&[SOURCE]);
    ui.press(ESC);
    ui.wait_for(&["[ ] ~/work/pay"]);
    ui.press(" \r");
    ui.wait_for(&["Jira projects for ~/work/pay"]);
    ui.press("\r");
    ui.wait_for(&["How should cruisectl log in to GitHub?"]);
    ui
}

/// The engine has tried to connect, and the pipelines say why it couldn't.
fn until_the_engine_has_tried(ui: &Ui) {
    ui.wait_until("a try to connect", |screen| {
        let is_out = screen.contains("No connection to GitHub yet.") && !screen.contains(NO_REPO);
        is_out || screen.contains("GitHub: ")
    });
}

/// The engine hears of the new repos while the question about gh is still open.
#[test]
fn a_running_engine_does_not_ask_gh_before_the_yes() {
    let home = Home::new();
    let (env, mark) = with_gh(&home);
    let mut ui = Ui::start(home.program(), &[], &env, 80, 24);
    ui.wait_for(&["What do you want to do first?"]);
    ui.press(ESC);
    ui.wait_for(&["My work", "Space Menu"]);
    ui.command(":pipelines");
    ui.wait_for(&[NO_REPO]);

    let mut setup = to_the_login_for_github(&home, &env);
    until_the_engine_has_tried(&ui);
    assert!(!mark.exists(), "gh was asked while the question is open");
    // The yes for it.
    setup.press("\r");
    setup.wait_for(&["GitHub is not connected yet."]);
    assert!(mark.exists());
    setup.press("\x03");
    assert_eq!(setup.ended(), 1);
    ui.quit();
}

#[test]
fn a_start_after_a_stop_does_not_ask_gh_either() {
    let home = Home::new();
    let (env, mark) = with_gh(&home);
    let mut ui = to_the_login_for_github(&home, &env);
    ui.press("\x03");
    assert_eq!(ui.ended(), 1);

    let mut ui = Ui::start(home.program(), &[], &env, 80, 24);
    ui.wait_for(&["What do you want to do first?"]);
    ui.press(ESC);
    ui.wait_for(&["My work", "Space Menu"]);
    ui.command(":pipelines");
    until_the_engine_has_tried(&ui);
    ui.quit();
    assert!(!mark.exists(), "nobody has said yes");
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
            screen.replace('\n', "").contains("Number of your answer:")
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
    ui.wait_for(&[SOURCE, "o Jira", "> In Jira"]);
    assert!(ui.text().is_ascii(), "{}", ui.text());
    ui.press("\r");
    ui.wait_for(&["Your Jira site", "? Jira", "o Board", "> "]);
    assert!(ui.text().is_ascii(), "{}", ui.text());
    ui.press("\x03");
    assert_eq!(ui.ended(), 1);
    ui.assert_normal_terminal();
}
