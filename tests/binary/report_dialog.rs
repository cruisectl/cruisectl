//! What the user can do with the report about a problem in a terminal.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use cruisectl::cli::VERSION;
use reqwest::Url;
use rustix::process::Signal;

use super::bug_report::assert_line;
use super::home::{Home, until};
use super::ui::Ui;

const QUESTION: &str = "Letter and Enter:";
/// Until a test says that the script can go on.
const WAIT: &str = "until [ -e \"$HOME/go\" ]; do sleep 0.01; done";

/// A computer with programs of its own.
struct Desk {
    home: Home,
    programs: PathBuf,
}

impl Desk {
    fn new() -> Self {
        let home = Home::new();
        let programs = home.path().join("programs");
        fs::create_dir(&programs).expect("create");
        Self { home, programs }
    }

    /// Where a script finds and leaves its marks.
    fn mark(&self, name: &str) -> PathBuf {
        self.home.path().join(name)
    }

    /// Another program writes it: else a test that starts one right then could keep it
    /// open, and nobody could run it.
    fn program(&self, name: &str, script: &str) -> &Self {
        let done = Command::new("/bin/sh")
            .args([
                "-c",
                "printf '#!/bin/sh\\n%s\\n' \"$2\" >\"$1\" && chmod 700 \"$1\"",
                "sh",
            ])
            .arg(self.programs.join(name))
            .arg(script)
            .status();
        assert!(done.expect("should run").success());
        self
    }

    /// With a browser that writes the address into the file `page`, at once as a whole.
    fn browser(&self) -> &Self {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        self.program(
            opener,
            "printf %s \"$1\" >\"$HOME/page.new\" && mv \"$HOME/page.new\" \"$HOME/page\"",
        )
    }

    fn open(&self) -> Ui {
        let mut env = self.home.env();
        // Else it would be the clipboard of whoever runs the tests.
        self.program("pbcopy", "cat >\"$HOME/copied\"");
        env.push(("DISPLAY", ":0".into()));
        env.push(("VISUAL", self.programs.join("editor").display().to_string()));
        env.push(("PATH", format!("{}:/usr/bin:/bin", self.programs.display())));
        Ui::start(self.home.program(), &["bug-report"], &env, 100, 200)
    }
}

/// What is typed before the question is there doesn't count.
fn wait_for_question_after(ui: &Ui, text: &str) {
    ui.wait_until(&format!("question after {text:?}"), |screen| {
        let after = screen.split_once(text);
        after.is_some_and(|(_, after)| after.contains(QUESTION))
    });
}

/// The fields have the names of the form, or GitHub would leave them out without a word.
#[test]
fn in_a_terminal_the_form_on_github_opens_with_the_report() {
    let desk = Desk::new();
    let page = desk.mark("page");
    let mut ui = desk.browser().open();
    ui.wait_for(&["# Bug report", "- there is no log yet", QUESTION]);

    ui.press("o\r");
    ui.wait_for(&["only when you submit it there"]);
    assert!(!page.exists(), "nothing leaves before a yes");
    ui.press("y\r");
    wait_for_question_after(&ui, "Your browser should show the form now");
    ui.press("q\r");
    assert_eq!(ui.ended(), 0);

    let page = Url::parse(&fs::read_to_string(page).expect("a page")).expect("an address");
    let fields: BTreeMap<_, _> = page.query_pairs().into_owned().collect();
    assert!(fields["more"].starts_with("# Bug report\n"), "{fields:?}");
    assert!(fields["more"].ends_with("- there is no log yet\n"));
    assert_eq!(fields["version"], VERSION);
    assert!(fields["system"].ends_with("xterm-256color"), "{fields:?}");
    let form = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/ISSUE_TEMPLATE");
    let form = fs::read_to_string(form.join(&fields["template"])).expect("the form");
    for name in fields.keys().filter(|name| *name != "template") {
        assert_line(&form, &format!("    id: {name}"));
    }
}

#[test]
fn a_browser_that_does_not_open_is_said() {
    let home = Home::new();
    let mut env = home.env();
    env.push(("DISPLAY", ":0".into()));
    // There is no program at all.
    env.push(("PATH", home.path().join("none").display().to_string()));
    let mut ui = Ui::start(home.program(), &["bug-report"], &env, 100, 200);
    ui.wait_for(&[QUESTION]);

    ui.press("o\r");
    ui.wait_for(&["only when you submit it there"]);
    ui.press("y\r");
    wait_for_question_after(&ui, "No browser could be opened");
    ui.press("q\r");
    assert_eq!(ui.ended(), 0);
}

/// Else a question would end up in the file, and the program would wait for an answer to
/// something that nobody has seen.
#[test]
fn nothing_is_asked_unless_somebody_sees_it_and_can_answer() {
    let home = Home::new();
    let script = "\"$0\" bug-report >\"$HOME/report.md\" && echo Saved. && \
                  \"$0\" bug-report </dev/null && echo Shown.";
    let program = home.program().display().to_string();
    let shell = Path::new("/bin/sh");
    let mut ui = Ui::start(shell, &["-c", script, &program], &home.env(), 100, 200);

    assert_eq!(ui.ended(), 0);
    ui.wait_for(&["Saved.", "- there is no log yet", "Shown."]);
    assert!(!ui.shows(QUESTION), "{}", ui.text());
    let report = fs::read_to_string(home.path().join("report.md")).expect("read");
    assert!(report.starts_with("# Bug report\n"), "{report}");
    assert!(report.ends_with("- there is no log yet\n"), "{report}");
}

/// As with an editor that has a window of its own, while the terminal waits for it.
#[test]
fn ctrl_c_ends_a_waiting_editor_and_not_the_report() {
    let desk = Desk::new();
    // A shell can lose the signal while it starts a program beside itself.
    let script = "echo Waits.; exec sleep 1000";
    let mut ui = desk.program("editor", script).open();
    ui.wait_for(&[QUESTION]);

    ui.press("e\r");
    ui.wait_for(&["Waits."]);
    ui.press("\x03");
    ui.wait_for(&["editor ended with an error"]);
    assert!(
        !desk.home.stored().contains("# Bug report"),
        "no file is left"
    );

    // Afterwards it ends the program as always.
    ui.press("\x03");
    assert_ne!(ui.ended(), 0);
    until("the editor is gone", || desk.home.running().is_empty());
}

/// Whoever types this hasn't seen the report yet.
#[test]
fn an_answer_that_was_typed_while_the_report_is_made_does_not_count() {
    let desk = Desk::new();
    let mut ui = desk.browser().program("git", WAIT).open();
    ui.press("o\ry\r");
    ui.wait_for(&["o\ny"]);
    fs::write(desk.mark("go"), "").expect("write");
    ui.wait_for(&[QUESTION]);
    ui.press("q\r");
    assert_eq!(ui.ended(), 0);
    assert!(!desk.mark("page").exists());
}

/// Such as beside an editor with a window of its own, so before the changed text is there.
#[test]
fn an_answer_that_was_typed_during_the_editor_does_not_count() {
    let desk = Desk::new();
    let script = format!("echo Changed. >\"$1\"; echo Waits.; {WAIT}");
    let mut ui = desk.browser().program("editor", &script).open();
    ui.wait_for(&[QUESTION]);
    ui.press("e\r");
    ui.wait_for(&["Waits."]);
    ui.press("o\ry\r");
    ui.wait_for(&["o\ny"]);
    fs::write(desk.mark("go"), "").expect("write");
    ui.wait_until("the changed text", |screen| {
        let (_, after) = screen.split_once("The report is now:").unwrap_or_default();
        after.contains("Changed.") && after.contains(QUESTION)
    });
    ui.press("q\r");
    assert_eq!(ui.ended(), 0);
    assert!(!desk.mark("page").exists());
}

/// Nobody would look for the file later, and nothing was taken out of it yet.
#[test]
fn a_text_does_not_stay_in_the_editors_file_when_the_program_has_to_end() {
    // Some editors have a second file beside it.
    let script = "echo zqx >\"$1\"; echo zqx >\"${1%/*}/.${1##*/}.swp\"; echo Waits.; sleep 1000";
    for closes in [false, true] {
        let desk = Desk::new();
        let mut ui = desk.program("editor", script).open();
        ui.wait_for(&[QUESTION]);
        ui.press("e\r");
        ui.wait_for(&["Waits."]);
        assert!(desk.home.stored().contains("zqx"));

        if closes {
            ui.close_window();
        } else {
            ui.signal(Signal::TERM);
        }

        assert_ne!(ui.ended(), 0);
        assert!(!desk.home.stored().contains("zqx"), "{closes}");
    }
}

/// Else Enter would end no line, and Ctrl-C would be a sign like any other.
#[test]
fn the_terminal_works_after_an_editor_that_crashed() {
    let desk = Desk::new();
    let script = "echo zqx >\"${1%/*}/.${1##*/}.swp\"; stty raw -echo; kill -9 $$";
    let mut ui = desk.program("editor", script).open();
    ui.wait_for(&[QUESTION]);

    ui.press("e\r");
    wait_for_question_after(&ui, "editor ended with an error");
    assert!(!desk.home.stored().contains("zqx"), "its copy is gone");
    ui.press("q\r");
    assert_eq!(ui.ended(), 0);
}

/// Apple's terminal ignores what the others take.
#[test]
#[cfg(target_os = "macos")]
fn on_macos_the_system_gets_a_copy_too() {
    let desk = Desk::new();
    let mut ui = desk.open();
    ui.wait_for(&[QUESTION]);

    ui.press("c\r");
    wait_for_question_after(&ui, "Copied.");

    let copied = fs::read_to_string(desk.mark("copied")).expect("copied");
    assert!(copied.starts_with("# Bug report\n"), "{copied}");
    ui.press("q\r");
    assert_eq!(ui.ended(), 0);
}
