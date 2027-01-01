//! A panic in any thread gives the terminal back and ends the program.
//!
//! The real program does not panic on request. So the tests here run this test
//! program itself in a terminal, with one of the ignored tests below.

use std::io::stdout;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;
use std::{env, fs, io, thread};

use cruisectl::cli::VERSION;
use cruisectl::paths::{Paths, Profile};
use cruisectl::ui::app::{App, Effect};
use cruisectl::ui::editor::Editor;
use cruisectl::ui::inbox::{Receiver, Sender, channel};
use cruisectl::ui::keymap::KeyMap;
use cruisectl::ui::terminal::{self, Input};

use super::bug_report::assert_line;
use super::home::{Home, PROGRAM, until};
use super::ui::Ui;

/// The home folder of the test, where files tell each side what to do.
pub fn file(name: &str) -> PathBuf {
    PathBuf::from(env::var_os("HOME").expect("a home")).join(name)
}

pub fn run_ui(sender: Sender, inputs: &Receiver, on_effect: impl FnMut(Effect)) -> io::Result<()> {
    let paths = Paths::for_profile(&Profile::demo()).expect("paths");
    fs::create_dir_all(&paths.data_dir).expect("create");
    terminal::end_on_panic(&paths, VERSION);
    let editor = Editor::of_user(&paths, |_| None);
    terminal::run(
        App::new(KeyMap::default()),
        sender,
        inputs,
        &editor,
        on_effect,
    )
    .map(drop)
}

/// `:sync` starts a thread that panics once the file `panic` is there.
#[test]
#[ignore = "needs a terminal and ends the process"]
fn ui_with_a_panic_in_the_background() {
    let (sender, inputs) = channel();
    let _ = run_ui(sender, &inputs, |_| {
        thread::spawn(|| {
            fs::write(file("ready"), "").expect("write");
            until("the test wants a panic", || file("panic").exists());
            panic!("made up");
        });
    });
}

/// `:sync` starts a thread that panics, and closes the UI at the same time.
/// Both want to write, and cannot until each has begun.
#[test]
#[ignore = "needs a terminal and ends the process"]
fn ui_with_a_panic_while_it_closes() {
    /// Enough for a thread to get stuck. The limit of this test: the program
    /// gives a crash report 500 ms and then ends without it, so the test fails
    /// if two of these moments take longer than that. Nothing outside the
    /// program shows that a thread waits for a lock, so it has to guess.
    const MOMENT: Duration = Duration::from_millis(50);
    let (sender, inputs) = channel();
    let quit = sender.clone();
    let _ = run_ui(sender, &inputs, |_| {
        let (quit, (asked, was_asked)) = (quit.clone(), mpsc::channel());
        thread::spawn(move || {
            let output = stdout().lock();
            thread::spawn(|| panic!("made up"));
            thread::sleep(MOMENT);
            quit.send(Input::Ended).expect("send");
            asked.send(()).expect("send");
            thread::sleep(MOMENT);
            drop(output);
        });
        // Otherwise the UI would draw first.
        was_asked.recv().expect("receive");
    });
    // The panic ends the program.
    loop {
        thread::park();
    }
}

/// `:sync` starts a thread that panics. Another one panics as well, once the first
/// crash is kept, and until then nobody can write to the terminal.
#[test]
#[ignore = "needs a terminal and ends the process"]
fn ui_with_a_second_panic() {
    let (sender, inputs) = channel();
    let _ = run_ui(sender, &inputs, |_| {
        let (locked, is_locked) = mpsc::channel();
        thread::spawn(move || {
            let output = stdout().lock();
            locked.send(()).expect("send");
            let paths = Paths::for_profile(&Profile::demo()).expect("paths");
            let kept = paths.data_dir.join("last-crash.json");
            until("the first one is kept", || kept.exists());
            drop(output);
            panic!("made up later");
        });
        is_locked.recv().expect("receive");
        let place = format!("{}:{}", file!(), line!() + 2);
        fs::write(file("first"), place).expect("write");
        thread::spawn(|| panic!("made up"));
        // Otherwise the UI would want to draw.
        loop {
            thread::park();
        }
    });
}

/// Opens this test program with one of the tests above.
fn open(home: &Home, test: &str) -> Ui {
    open_test(home, &format!("crash::{test}"))
}

pub fn open_test(home: &Home, name: &str) -> Ui {
    let ui = home.open(&["--ignored", "--exact", name, "--nocapture"]);
    ui.wait_for(&["Loading..."]);
    ui
}

pub fn home_of_this_program() -> Home {
    Home::new().with_program(env::current_exe().expect("this program"))
}

const NOT_KEPT: &str = "This crash couldn't be saved";

fn assert_crash_report(ui: &Ui) {
    ui.assert_normal_terminal();
    ui.wait_for(&[
        "cruisectl crashed at tests/binary/crash.rs",
        "To report it, run: cruisectl bug-report --demo",
    ]);
    assert!(!ui.shows("Loading..."), "{}", ui.text());
    assert!(!ui.shows("made up"), "{}", ui.text());
    assert!(!ui.shows(NOT_KEPT), "{}", ui.text());
}

#[test]
fn a_panic_in_the_background_ends_the_program() {
    let home = home_of_this_program();
    let mut ui = open(&home, "ui_with_a_panic_in_the_background");
    fs::write(home.path().join("panic"), "").expect("write");

    ui.command(":sync");

    assert_eq!(ui.ended(), 1);
    assert_crash_report(&ui);
}

/// The next one takes the place of the last one.
#[test]
fn the_report_says_where_the_last_crash_was_but_not_its_message() {
    let home = home_of_this_program();
    let file = home
        .paths(&Profile::demo())
        .data_dir
        .join("last-crash.json");
    let mut kept = Vec::new();
    for test in [
        "ui_with_a_panic_in_the_background",
        "ui_with_a_panic_while_it_closes",
    ] {
        let mut ui = open(&home, test);
        fs::write(home.path().join("panic"), "").expect("write");
        ui.command(":sync");
        assert_eq!(ui.ended(), 1);
        kept.push(fs::read_to_string(&file).expect("read"));
    }

    let said = |text: &str, name: &str| {
        let json: serde_json::Value = serde_json::from_str(text).expect("JSON");
        json[name].as_str().expect("a text").to_string()
    };
    let (first, last) = (said(&kept[0], "place"), said(&kept[1], "place"));
    assert_ne!(first, last);
    let report = Command::new(PROGRAM)
        .args(["bug-report", "--demo"])
        .env_clear()
        .envs(home.env())
        .stdin(Stdio::null())
        .output()
        .expect("should run");
    let report = String::from_utf8(report.stdout).expect("text");
    assert!(last.starts_with("tests/binary/crash.rs:"), "{last}");
    assert_line(&report, &format!("- Where: {last}"));
    assert!(!report.contains(&first), "{report}");
    for text in kept.iter().chain([&report]) {
        assert!(!text.contains("made up"), "{text}");
    }
}

/// The first one says more, and one that keeps crashing would never end.
#[test]
fn a_crash_that_follows_from_another_does_not_count() {
    let home = home_of_this_program();
    let mut ui = open(&home, "ui_with_a_second_panic");

    ui.command(":sync");

    assert_eq!(ui.ended(), 1);
    let first = fs::read_to_string(home.path().join("first")).expect("read");
    let folder = home.paths(&Profile::demo()).data_dir;
    let kept = fs::read_to_string(folder.join("last-crash.json")).expect("read");
    assert!(kept.contains(&format!("\"{first}\"")), "{first}: {kept}");
    assert_crash_report(&ui);
    assert!(ui.shows(&format!("crashed at {first}.")), "{}", ui.text());
}

/// The report would say that there was none.
#[test]
fn a_crash_that_can_not_be_kept_says_what_the_report_lacks() {
    let home = home_of_this_program();
    let folder = home.paths(&Profile::demo()).data_dir;
    fs::create_dir_all(folder.join("last-crash.json")).expect("create");
    let mut ui = open(&home, "ui_with_a_panic_in_the_background");
    fs::write(home.path().join("panic"), "").expect("write");

    ui.command(":sync");

    assert_eq!(ui.ended(), 1);
    ui.assert_normal_terminal();
    ui.wait_for(&["cruisectl crashed at tests/binary/crash.rs", NOT_KEPT]);
}

#[test]
fn the_mouse_is_off_after_a_crash() {
    let home = home_of_this_program();
    let mut ui = open(&home, "ui_with_a_panic_in_the_background");
    until("the mouse is on", || ui.has_mouse());
    fs::write(home.path().join("panic"), "").expect("write");

    ui.command(":sync");

    assert_eq!(ui.ended(), 1);
    until("the mouse is off", || !ui.has_mouse());
}

#[test]
fn a_panic_with_paused_output_still_gives_the_keys_back() {
    let home = home_of_this_program();
    let mut ui = open(&home, "ui_with_a_panic_in_the_background");
    ui.command(":sync");
    until("the thread runs", || home.path().join("ready").exists());

    ui.pause_output();
    // The UI wants to draw this and gets stuck. If it is too slow for that, the
    // test still passes, but proves less.
    ui.press(":");
    thread::sleep(Duration::from_millis(300));
    fs::write(home.path().join("panic"), "").expect("write");

    assert_eq!(ui.ended(), 1);
    ui.assert_normal_keys();
    let folder = home.paths(&Profile::demo()).data_dir;
    assert!(folder.join("last-crash.json").exists(), "for the report");
}

#[test]
fn a_panic_while_the_ui_closes_is_still_reported() {
    let home = home_of_this_program();
    let mut ui = open(&home, "ui_with_a_panic_while_it_closes");

    ui.command(":sync");

    assert_eq!(ui.ended(), 1);
    assert_crash_report(&ui);
}
