use std::cell::RefCell;
use std::ffi::OsStr;
use std::fs;
use std::io::Cursor;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use reqwest::Url;
use tempfile::TempDir;

use super::desk::Desk;
use super::form::{EMPTY_FORM, form_with};
use super::{known_size, unless_stopped};
use crate::secrets::Secret;
use crate::ui::editor::Edited;
use crate::ui::terminal::Clipboard;

const REPORT: &str = "# Bug report\n\nHead.\n\n## cruisectl\n\n- Version: 1.2.3\n\n## System\n\n\
                      - System: Arch Linux\n- WSL: no\n\n## Terminal\n\n- TERM: xterm\n\n\
                      ## Engine\n\n- Version: 9.9.9\n";
/// With a sign that an address escapes.
const OWN_TOKEN: &str = "own-token/of-jira";
const ASKS_FIRST: &str = "It becomes public only when you submit it there";

/// Somebody in front of a terminal.
struct Person {
    home: TempDir,
    has_browser: bool,
    /// What the editor makes of the text, one after the other.
    edits: RefCell<Vec<Edited>>,
    /// The texts that the editor got.
    edited: RefCell<Vec<String>>,
    opened: RefCell<Vec<String>>,
}

fn new_text(text: &str) -> Edited {
    Edited {
        text: Some(text.into()),
        ..Edited::default()
    }
}

/// A made-up one. No scanner for secrets should find it here.
fn token() -> String {
    format!("ghp_{}", "a1B2".repeat(10))
}

impl Person {
    fn new() -> Self {
        Self {
            home: TempDir::new().expect("temp dir"),
            has_browser: true,
            edits: RefCell::default(),
            edited: RefCell::default(),
            opened: RefCell::default(),
        }
    }

    fn who_writes(texts: &[&str]) -> Self {
        let person = Self::new();
        person
            .edits
            .replace(texts.iter().map(|text| new_text(text)).collect());
        person
    }

    /// Types these lines. Returns all that the terminal has got.
    fn types(&self, lines: &str) -> String {
        self.types_bytes(lines.as_bytes())
    }

    fn types_bytes(&self, lines: &[u8]) -> String {
        let mut output = Vec::new();
        let mut desk = Desk {
            input: &mut Cursor::new(lines),
            output: &mut output,
            home: Some(self.home.path().into()),
            tokens: vec![Secret::new(OWN_TOKEN)],
            // Nobody has typed anything before the question here.
            forget_typed: &|| Ok(()),
            edit: &|text| {
                self.edited.borrow_mut().push(text.into());
                self.edits.borrow_mut().remove(0)
            },
            clipboard: Clipboard::default(),
            open: &|page| {
                self.opened.borrow_mut().push(page.into());
                self.has_browser
            },
        };
        desk.hand_over(REPORT).expect("should write");
        String::from_utf8(output).expect("text")
    }

    fn opened(&self) -> Vec<String> {
        self.opened.borrow().clone()
    }

    fn files(&self) -> usize {
        fs::read_dir(self.home.path()).expect("list").count()
    }
}

/// What the terminal was asked to put into the clipboard.
fn copied(output: &str) -> Vec<String> {
    let parts = output.split("\x1b]52;c;").skip(1);
    let texts = parts.map(|part| part.split_once("\x1b\\").expect("an end").0);
    let texts = texts.map(|text| BASE64_STANDARD.decode(text).expect("base64"));
    texts
        .map(|text| String::from_utf8(text).expect("text"))
        .collect()
}

/// The value of a field in the address.
fn field(page: &str, name: &str) -> Option<String> {
    let page = Url::parse(page).expect("an address");
    let mut fields = page.query_pairs();
    let found = fields.find(|(field, _)| field == name);
    found.map(|(_, value)| value.into_owned())
}

#[test]
fn a_terminal_without_a_size_is_not_shown_with_zero() {
    assert_eq!(known_size(80, 24), Some((80, 24)));
    assert_eq!(known_size(0, 24), None);
    assert_eq!(known_size(80, 0), None);
}

#[test]
fn nothing_leaves_before_a_choice() {
    // Enter alone, a letter that means nothing, the end, and what isn't a clear yes.
    for typed in [
        "",
        "\n",
        "x\n",
        "q\n",
        "o\n",
        "o\n\nq\n",
        "o\nn\nq\n",
        "o\no\nq\n",
        "s\n\nq\n",
        "s\n",
    ] {
        let person = Person::new();
        let output = person.types(typed);

        assert!(output.starts_with(REPORT), "{typed:?}: {output}");
        assert!(output.contains("Nothing was sent."), "{output}");
        assert!(output.contains("/security/advisories/new"), "{output}");
        assert_eq!(person.opened(), [""; 0], "{typed:?}");
        assert_eq!(copied(&output), [""; 0], "{typed:?}");
        assert_eq!(person.files(), 0, "{typed:?}");
    }
}

#[test]
fn the_form_opens_with_the_report_after_a_yes() {
    for yes in ["y", "Yes"] {
        let person = Person::new();
        let output = person.types(&format!("o\n{yes}\nq\n"));

        assert!(output.contains(ASKS_FIRST), "{output}");
        let [page] = &person.opened()[..] else {
            panic!("one page: {:?}", person.opened());
        };
        assert!(page.starts_with(EMPTY_FORM), "{page}");
        assert_eq!(field(page, "more").as_deref(), Some(REPORT));
        assert_eq!(field(page, "version").as_deref(), Some("1.2.3"));
        assert_eq!(field(page, "system").as_deref(), Some("Arch Linux, xterm"));
    }
}

/// A yes counts once.
#[test]
fn each_time_needs_a_yes_of_its_own() {
    let person = Person::new();
    let output = person.types("o\ny\no\n\nq\n");

    assert_eq!(output.matches(ASKS_FIRST).count(), 2, "{output}");
    assert_eq!(person.opened().len(), 1);
}

#[test]
fn that_nothing_was_sent_is_only_said_before_anything_can_be() {
    let output = Person::new().types("o\ny\n\nx\nq\n");

    assert_eq!(output.matches("Nothing was sent").count(), 1, "{output}");
    let choices = output.matches("  q  Quit").count();
    assert_eq!(choices, 3, "they come again: {output}");
}

/// Such as half an umlaut from a terminal that isn't set to UTF-8.
#[test]
fn a_byte_that_is_no_text_is_no_answer_and_loses_nothing() {
    let person = Person::who_writes(&["new\n"]);
    // macOS has no names that aren't text.
    let name: &[u8] = if cfg!(target_os = "macos") {
        b"new.md"
    } else {
        b"\xff.md"
    };
    let typed = [b"e\n\xffc\no\n\xffy\nc\ns\n~/", name, b"\nq\n"].concat();
    let output = person.types_bytes(&typed);

    assert_eq!(copied(&output), ["new\n"], "{output}");
    assert_eq!(person.opened(), [""; 0]);
    let file = person.home.path().join(OsStr::from_bytes(name));
    assert_eq!(fs::read_to_string(file).expect("read"), "new\n");
}

#[test]
fn what_the_user_changed_is_what_leaves() {
    // The version of the engine doesn't stand in for the one that is gone.
    let text = "It broke.\n\n## cruisectl\n\n## System\n\n- System: Mine\n\n\
                ## Engine\n\n- Version: 9.9.9\n";
    let person = Person::who_writes(&[text]);
    let file = person.home.path().join("a.md");

    let output = person.types(&format!("e\nc\ns\n{}\no\ny\nq\n", file.display()));

    assert_eq!(*person.edited.borrow(), [REPORT]);
    assert_eq!(output.matches(text).count(), 1, "it is shown: {output}");
    assert_eq!(copied(&output), [text]);
    assert_eq!(fs::read_to_string(&file).expect("read"), text);
    let page = &person.opened()[0];
    assert_eq!(field(page, "more").as_deref(), Some(text));
    assert_eq!(field(page, "system").as_deref(), Some("Mine"));
    assert_eq!(field(page, "version"), None);
}

#[test]
fn a_token_typed_into_the_report_is_taken_out_and_shown_again() {
    for (typed, left) in [
        (token(), "(hidden)"),
        (OWN_TOKEN.into(), "***"),
        ("own-token%2Fof-jira".into(), "***"),
        ("own-token%2fof-jira".into(), "***"),
        ("/home/alex/shop".into(), "~/shop"),
    ] {
        let person = Person::who_writes(&[&format!("a {typed} b\n")]);
        let file = person.home.path().join("a.md");
        let output = person.types(&format!("e\nc\ns\n{}\no\ny\n", file.display()));

        let safe = format!("a {left} b\n");
        let (_, after) = output.split_once("It's left out now").expect("a note");
        assert!(after.contains(&safe), "{output}");
        assert!(!output.contains(&typed), "{output}");
        assert_eq!(copied(&output), [safe.as_str()]);
        assert_eq!(fs::read_to_string(&file).expect("read"), safe);
        assert_eq!(field(&person.opened()[0], "more"), Some(safe));
    }
}

/// Such as in the header that a copied `curl` shows.
#[test]
fn an_own_token_is_found_in_a_login() {
    for email in ["a@example.com", "al@example.com", "ale@example.com"] {
        let login = BASE64_STANDARD.encode(format!("{email}:{OWN_TOKEN}"));
        let person = Person::who_writes(&[&format!("Basic: {login}\n")]);
        let output = person.types("e\nc\nq\n");

        let copied = &copied(&output)[0];
        assert!(copied.contains("***"), "{copied}");
        assert!(!copied.contains(&login[login.len() - 12..]), "{copied}");
    }
}

/// Its name is often the login.
#[test]
fn a_home_folder_is_taken_out_wherever_its_name_ends() {
    let person = Person::new();
    let own = person.home.path().display().to_string();
    let real = TempDir::new().expect("temp dir");
    fs::remove_dir(person.home.path()).expect("remove");
    symlink(real.path(), person.home.path()).expect("link");
    let real = real.path().display().to_string();
    for (typed, safe) in [
        ("cd /home/alex", "cd ~"),
        ("ls /home/alex, then", "ls ~, then"),
        ("It is in /home/alex.", "It is in ~."),
        ("\"/Users/alex\"", "\"~\""),
        (r"C:\Users\alex", "~"),
        ("/home/alex/shop /home/kim", "~/shop ~"),
        (&format!("cd {own}"), "cd ~"),
        (&format!("{own}/shop"), "~/shop"),
        (&format!("cd {real}/shop"), "cd ~/shop"),
        (&format!("{own}, {own}-2"), &format!("~, {own}-2")),
        (
            "https://example.com/home/alex",
            "https://example.com/home/alex",
        ),
        ("/home/ and /home/...", "/home/ and /home/..."),
    ] {
        person.edits.replace(vec![new_text(typed)]);
        let output = person.types("e\nc\nq\n");
        assert_eq!(copied(&output), [safe], "{typed}");
    }
}

/// The user would see another text than the one that leaves.
#[test]
fn what_a_terminal_would_not_show_is_taken_out() {
    let person = Person::who_writes(&["a\x1b[2Jb\u{202e}c\td\r\n"]);
    let output = person.types("e\nc\nq\n");

    let shown = "a[2Jbc    d\n";
    assert_eq!(copied(&output), [shown]);
    assert!(output.contains(shown), "{output:?}");
    assert!(!output.contains("left out now"), "{output:?}");
}

#[test]
fn an_empty_text_ends_without_doing_anything() {
    let person = Person::who_writes(&[" \n\n"]);
    let output = person.types("e\nc\no\ny\n");

    assert!(output.ends_with("The report is empty, so nothing happens.\n"));
    assert_eq!(copied(&output), [""; 0]);
    assert_eq!(person.opened(), [""; 0]);
}

#[test]
fn an_editor_that_fails_says_so_and_the_user_decides_about_its_text() {
    let failed = |text: Option<&str>| Edited {
        text: text.map(Into::into),
        ..Edited::failed("vi ended with an error, so the text is as before.".into())
    };
    for (text, typed, expected) in [
        (None, "e\nc\nq\n", REPORT),
        (Some("new\n"), "e\n\nc\nq\n", REPORT),
        (Some("new\n"), "e\ny\nc\nq\n", "new\n"),
    ] {
        let person = Person::new();
        person.edits.replace(vec![failed(text)]);
        let output = person.types(typed);

        assert_eq!(copied(&output), [expected], "{output}");
        // With a new text, that sentence would be wrong.
        assert_eq!(output.contains("vi ended"), text.is_none(), "{output}");
    }
}

/// GitHub refuses a long address, and forgets it if the user has to log in first.
#[test]
fn a_long_report_is_copied_and_the_form_opens_empty() {
    let long = "a: b\n".repeat(1_000);
    let person = Person::who_writes(&[&long]);
    let output = person.types("e\no\ny\nq\n");

    assert!(output.contains("too long"), "{output}");
    assert_eq!(copied(&output), [long.as_str()]);
    assert_eq!(person.opened(), [EMPTY_FORM]);

    let person = Person::who_writes(&[&long]);
    let output = person.types("e\no\nn\nq\n");
    assert_eq!(copied(&output), [""; 0], "not without a yes");
    assert_eq!(person.opened(), [""; 0]);
}

/// As GitHub writes it into the address of its login.
#[test]
fn an_address_fits_also_behind_a_login() {
    let inside = |page: &str| {
        let login = Url::parse_with_params("https://github.com/login", [("return_to", page)]);
        login.expect("an address").as_str().len()
    };
    let texts = (0..5_000).map(|n| ": \n".repeat(n));
    let pages = texts.map_while(|text| form_with(&text));
    let longest = pages.last().expect("some fit");

    // The real one was between 7,440 and 7,600 on 2026-12-27.
    assert!((6_900..7_200).contains(&inside(&longest)), "{longest}");
}

#[test]
fn without_a_browser_the_address_is_shown() {
    let mut person = Person::new();
    person.has_browser = false;
    let output = person.types("o\ny\nq\n");

    let (_, after) = output.split_once("No browser").expect("a note");
    // Nobody could copy the long one by hand.
    assert!(after.contains(&format!("{EMPTY_FORM}\n")), "{output}");
}

#[test]
fn a_file_that_is_there_stays() {
    let person = Person::new();
    let file = person.home.path().join("a.md");
    fs::write(&file, "mine").expect("write");
    let new = person.home.path().join("b.md");

    let output = person.types("s\n~/a.md\ns\n~/b.md\nq\n");

    assert!(output.contains("already"), "{output}");
    assert_eq!(fs::read_to_string(&file).expect("read"), "mine");
    assert_eq!(fs::read_to_string(&new).expect("read"), REPORT);
    let mode = fs::metadata(&new).expect("metadata").permissions().mode();
    assert_eq!(mode & 0o777, 0o600, "only the user can read it");
    assert!(output.contains(&new.display().to_string()), "{output}");
}

/// The arrow keys send some. The dialog would name another file than the one that is there.
#[test]
fn a_name_with_signs_that_nobody_sees_is_refused() {
    for name in ["ab\x1b[Dc.md", "a\u{202e}b.md", "a\tb.md"] {
        let person = Person::new();
        let output = person.types(&format!("s\n~/{name}\ns\n~/ä b.md\nq\n"));

        assert!(output.contains("without arrow keys"), "{output:?}");
        assert_eq!(output.matches("Saved in").count(), 1, "{output:?}");
        assert_eq!(person.files(), 1, "{name:?}");
        assert!(person.home.path().join("ä b.md").exists());
    }
}

/// In a shell it is the home folder. Whoever wants to remove a file with that name is
/// about to lose all of theirs.
#[test]
fn the_home_folder_alone_is_no_name() {
    for name in ["~", "~/"] {
        let person = Person::new();
        let output = person.types(&format!("s\n{name}\nq\n"));

        assert!(output.contains("such as ~/report.md"), "{output}");
        assert!(!output.contains("Saved"), "{output}");
    }
    assert!(!Path::new("~").exists());
}

#[test]
fn a_file_that_can_not_be_saved_is_said() {
    let person = Person::new();
    let output = person.types("s\n~/missing/a.md\nq\n");

    assert!(
        output.contains("Could not save it: entity not found"),
        "{output}"
    );
}

/// Whoever stopped it waits for the signal, not for an exit code.
#[test]
fn a_report_that_was_stopped_goes_on_with_nothing() {
    let (goes_on, went_on) = channel();
    thread::spawn(move || goes_on.send(unless_stopped(None)));

    let heard = went_on.recv_timeout(Duration::from_millis(300));

    assert_eq!(heard, Err(RecvTimeoutError::Timeout));
    assert_eq!(unless_stopped(Some(REPORT.into())), REPORT);
}
