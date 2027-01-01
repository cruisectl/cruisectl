//! What happens in the work folder before an agent starts there: the user sees it first, and
//! also why it failed.

use crossterm::event::KeyCode;
use cruisectl::domain::work::{CLOSED_SOCKETS, OutOfMemory, SeenTests, TestsEnd};
use cruisectl::domain::{AgentAnswer, AgentOffer, CopiedFile, Preparing};
use insta::assert_snapshot;

use super::starting::*;
use super::support::*;

fn file(path: &str, may_be_secret: bool) -> CopiedFile {
    CopiedFile {
        path: path.into(),
        may_be_secret,
    }
}

fn preparing() -> Preparing {
    Preparing {
        setup: Some("npm ci".into()),
        minutes: 15,
        files: vec![file("config/local.toml", false), file(".env.test", true)],
        tries_app: false,
    }
}

fn with_setup(prepare: Preparing) -> AgentOffer {
    let mut offer = offer(STORY);
    offer.repos[0].prepare = prepare;
    offer
}

pub fn failed(how: TestsEnd, blocked: &[&str], output: &str) -> AgentAnswer {
    AgentAnswer::NotPrepared {
        run: Box::new(SeenTests {
            command: Some("npm ci".into()),
            is_setup: true,
            how,
            output: output.into(),
            failed_at: None,
            blocked: blocked.iter().map(ToString::to_string).collect(),
            is_memory_open: false,
            at: now(),
        }),
        lost: None,
        notes: vec!["The branch was on GitHub already.".into()],
    }
}

fn long() -> String {
    let lines = (1..=40).map(|line| format!("npm says {line}"));
    lines.collect::<Vec<_>>().join("\n")
}

/// In one line, without the frame.
fn words(ui: &Ui) -> String {
    let text = ui.text().replace(['│', '\n'], " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sent() -> (Ui, u64) {
    let mut ui = with_form(with_setup(preparing()));
    ui.size = (80, 24);
    let (ask, _) = starts(&ui.ctrl('s'));
    (ui, ask)
}

#[test]
fn the_form_names_the_setup_and_each_copied_file() {
    let mut ui = with_form(with_setup(preparing()));
    ui.size = (80, 24);
    assert_snapshot!(ui.text());
    let (_, start) = starts(&ui.ctrl('s'));
    assert_eq!(start.prepare, preparing());
    let text = words(&ui);
    assert!(text.contains("The setup can take up to 15 min."), "{text}");
}

#[test]
fn only_what_the_settings_name_is_on_the_form() {
    let harmless = Preparing {
        setup: None,
        files: vec![file("config/local.toml", false)],
        ..preparing()
    };
    let mut ui = with_form(with_setup(harmless));
    let text = words(&ui);
    assert!(!text.contains("your setup runs"), "{text}");
    assert!(text.contains("copies of these files of yours: config/local.toml"));
    assert!(!text.contains("hold secrets"), "{text}");
    starts(&ui.ctrl('s'));
    assert!(ui.shows("A new work folder can take"), "{}", ui.text());

    let text = words(&form());
    assert!(!text.contains("files of yours"), "{text}");
}

#[test]
fn a_text_of_the_settings_can_not_change_the_screen() {
    let strange = Preparing {
        setup: Some("npm\u{1b}[2J ci".into()),
        minutes: 1,
        files: vec![file("a\u{202e}b.env", true)],
        ..preparing()
    };
    let ui = with_form(with_setup(strange));
    let text = ui.text();
    assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text}");
    // They have a name, or it would look like another command.
    assert!(ui.shows("npm<U+001B>[2J ci"), "{text}");
    assert!(ui.shows("a<U+202E>b.env"), "{text}");
}

/// In one line, the end of this would look like a comment.
#[test]
fn each_line_of_the_setup_has_its_own_row() {
    let long = "x".repeat(100);
    let mut ui = with_form(with_setup(Preparing {
        setup: Some(format!(
            "cd web\n  npm  ci\n\n# then the database\nmake {long}\n"
        )),
        files: Vec::new(),
        ..preparing()
    }));
    ui.size = (100, 40);
    let rows = ui.lines();
    let at = rows.iter().position(|row| row.contains("cd web"));
    let at = at.unwrap_or_else(|| panic!("{}", ui.text()));
    let rows = &rows[at..at + 5];
    let begin = rows[0].find("cd web").expect("the first line");
    let row = |at: usize| rows[at][begin..].trim_end_matches([' ', '│']);
    assert_eq!(row(1), "  npm  ci");
    assert_eq!(row(2), "# then the database");
    assert!(row(3).starts_with("make xxx"), "{}", ui.text());
    // The rest of a line is no line of its own.
    assert!(row(4).starts_with("  xxx"), "{}", ui.text());
}

#[test]
fn a_failed_setup_with_several_lines_does_not_look_like_one() {
    let (mut ui, ask) = sent();
    let AgentAnswer::NotPrepared {
        mut run,
        lost,
        notes,
    } = failed(TestsEnd::Code(1), &[], "x")
    else {
        panic!();
    };
    run.command = Some("cd web\n# then\nmake\n".into());
    answer(&mut ui, ask, AgentAnswer::NotPrepared { run, lost, notes });
    let text = words(&ui);
    assert!(
        text.contains("The setup \"cd web <U+000A> # then <U+000A> make\" failed"),
        "{text}"
    );
}

#[test]
fn a_socket_that_may_have_been_missing_has_a_sentence_of_its_own() {
    let (mut ui, ask) = sent();
    let hosts = ["one is out", "two is out", "three is out"].map(|x| format!("example.{x}"));
    let mut blocked: Vec<&str> = hosts.iter().map(String::as_str).collect();
    blocked.push(CLOSED_SOCKETS);
    answer(&mut ui, ask, failed(TestsEnd::Code(1), &blocked, "x"));
    let text = words(&ui);
    assert!(
        text.contains(
            "It could not reach everything: example.one is out, example.two is out, \
             example.three is out. If it needs a server, add it to \"package_servers\" in your \
             settings. If it was about a Unix socket: the sandbox has none here, see \"Unix \
             sockets\" in the docs of cruisectl."
        ),
        "{text}"
    );

    let (mut ui, ask) = sent();
    answer(
        &mut ui,
        ask,
        failed(TestsEnd::Code(1), &[CLOSED_SOCKETS], "x"),
    );
    let text = words(&ui);
    assert!(
        text.contains("so no agent has started. If it was about a Unix socket:"),
        "{text}"
    );
}

/// Nothing else says it, so it is there as a whole in a small window too.
#[test]
fn lost_changes_come_first_in_a_small_window() {
    let (mut ui, ask) = sent();
    let blocked = ["one is out", "two is out", "three is out"].map(|x| format!("example.{x}"));
    let blocked = blocked.each_ref().map(String::as_str);
    let AgentAnswer::NotPrepared { run, notes, .. } = failed(TestsEnd::Code(1), &blocked, &long())
    else {
        panic!();
    };
    let lost = "Since the setup ran, all changes in src/total.rs, src/cart/discounts.rs, \
                src/cart/mod.rs, 4 more are gone. Write them again in \
                /home/robin/.local/share/cruisectl/work/shop-billing-api/feat-PAY-155-cache if you \
                need them, and use a command that leaves such files as they are, such as npm ci.";
    let sent = AgentAnswer::NotPrepared {
        run,
        lost: Some(lost.into()),
        notes,
    };
    answer(&mut ui, ask, sent);
    let text = words(&ui);
    // A long path is broken, so without spaces.
    let all = |text: &str| text.replace(' ', "");
    assert!(all(&text).contains(&all(lost)), "{}", ui.text());
    assert!(
        text.contains("The setup \"npm ci\" failed"),
        "{}",
        ui.text()
    );
}

#[test]
fn a_form_that_was_closed_still_says_what_is_gone() {
    let (mut ui, ask) = sent();
    ui.size = (160, 24);
    ui.key(ESC);
    let AgentAnswer::NotPrepared { run, notes, .. } = failed(TestsEnd::Code(1), &[], "x") else {
        panic!();
    };
    let lost = Some("All changes in a.rs are gone.".into());
    answer(&mut ui, ask, AgentAnswer::NotPrepared { run, lost, notes });
    let text = words(&ui);
    assert!(
        text.contains("All changes in a.rs are gone. No agent has started for PAY-155"),
        "{text}"
    );
}

#[test]
fn nobody_agrees_to_files_that_they_can_not_see() {
    let many = (1..=60).map(|at| file(&format!("config/number-{at}.toml"), false));
    let many = Preparing {
        files: many.collect(),
        ..preparing()
    };
    let mut ui = with_form(with_setup(many));
    ui.size = (80, 24);
    assert!(ui.shows("Make the window larger"), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), []);
    ui.size = (160, 45);
    assert!(
        words(&ui).contains("config/number-60.toml"),
        "{}",
        ui.text()
    );
    starts(&ui.ctrl('s'));
}

#[test]
fn the_output_and_the_next_step_are_shown() {
    let (mut ui, ask) = sent();
    let blocked = ["example.com isn't on the list of allowed hosts"];

    answer(&mut ui, ask, failed(TestsEnd::Code(1), &blocked, &long()));

    assert_snapshot!(ui.text());
    ui.key(KeyCode::Home);
    let is_first = |row: &String| row.trim() == "npm says 1";
    assert!(ui.lines().iter().any(is_first), "{}", ui.text());
    assert!(!ui.shows("npm says 40"), "{}", ui.text());
    // The task is there again for the next start.
    ui.click("shop/billing-api");
    assert!(!ui.shows("npm says"), "{}", ui.text());
    assert!(ui.shows(FOLDED), "{}", ui.text());
}

#[test]
fn the_reason_says_which_setting_helps() {
    let many = ["a is out", "b is out", "c is out", "d is out", "e is out"];
    for (how, blocked, expected) in [
        (
            TestsEnd::TimeUp,
            &[][..],
            "The setup \"npm ci\" took too long, so no agent has started. If it needs longer, raise \
             \"setup_minutes\" in your settings. The branch was on GitHub already.",
        ),
        (
            TestsEnd::Code(127),
            &[],
            "failed with exit code 127, so no agent has started. A program was missing. If it is in \
             your home folder, add its folder to \"tools\" in your settings. The",
        ),
        (
            TestsEnd::Signal,
            &many,
            "was ended from outside, so no agent has started. It could not reach everything: a is \
             out, b is out, c is out, 2 more. If it needs a server, add it to \"package_servers\" in \
             your settings. The",
        ),
        (
            TestsEnd::OutOfMemory(OutOfMemory::Shared),
            &[],
            "ran out of memory, so no agent has started. Too much ran at the same time on this \
             computer. Try again when less is running. The",
        ),
        (
            TestsEnd::Code(2),
            &[],
            "failed with exit code 2, so no agent has started. The branch",
        ),
    ] {
        let (mut ui, ask) = sent();
        ui.size = (160, 45);
        answer(&mut ui, ask, failed(how, blocked, "x"));
        let text = words(&ui);
        assert!(text.contains(expected), "{expected}\n{}", ui.text());
    }
}

#[test]
fn a_setup_that_wrote_nothing_leaves_the_task_there() {
    let (mut ui, ask) = sent();
    answer(&mut ui, ask, failed(TestsEnd::Code(1), &[], " \n"));
    assert!(words(&ui).contains("It wrote nothing."), "{}", ui.text());
    assert!(ui.shows(FOLDED), "{}", ui.text());
}

/// It goes on without the form.
#[test]
fn a_form_that_was_closed_says_that_the_setup_failed() {
    let (mut ui, ask) = sent();
    ui.size = (160, 24);
    ui.key(ESC);
    assert!(ui.shows("The agent still starts."), "{}", ui.text());
    answer(&mut ui, ask, failed(TestsEnd::Code(1), &[], &long()));
    let text = words(&ui);
    assert!(
        text.contains("No agent has started for PAY-155, because the setup failed. Start it again"),
        "{text}"
    );
    assert!(!text.contains("npm says"), "{text}");
}

#[test]
fn the_user_hears_that_the_setup_changed() {
    let (mut ui, ask) = sent();
    let other = Preparing {
        setup: Some("npm install".into()),
        ..preparing()
    };
    answer(
        &mut ui,
        ask,
        AgentAnswer::Changed(Box::new(with_setup(other))),
    );
    let text = words(&ui);
    assert!(
        text.contains("because the setup or a copied file changed"),
        "{text}"
    );
    assert!(text.contains("npm install"), "{text}");
}

#[test]
fn the_user_hears_that_the_settings_open_something_by_now() {
    let (mut ui, ask) = sent();
    let mut now = with_setup(preparing());
    now.repos[0].opened = Some("Others in your network may reach it.".into());
    answer(&mut ui, ask, AgentAnswer::Changed(Box::new(now)));
    let text = words(&ui);
    assert!(
        text.contains("because what your settings open changed"),
        "{text}"
    );
    assert!(
        text.contains("Others in your network may reach it."),
        "{text}"
    );
}
