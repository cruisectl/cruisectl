//! What somebody types after `:` who knows Vim.

use crossterm::event::KeyCode;

use cruisectl::domain::FoundFile;
use cruisectl::ui::app::{App, Effect};
use cruisectl::ui::editor::Edited;
use cruisectl::ui::keymap::KeyMap;

use super::report::{facts, showing};
use super::split_support::*;
use super::support::*;

const HOW_TO_QUIT: &str = " Type :qa to quit.";

/// The page of a story, with tabs that no list has.
fn in_a_story() -> Ui {
    let mut ui = Ui::demo();
    ui.command(":board");
    ui.keys("/PAY-142");
    ui.key(ENTER);
    ui.key(ENTER);
    assert!(is_in_a_story(&ui), "{}", ui.text());
    ui
}

fn is_in_a_story(ui: &Ui) -> bool {
    ui.shows("1 Overview")
}

fn two_shells() -> Split {
    Split::columns((160, 40), &["alpha", "bravo"])
}

fn quits(split: &mut Split, command: &str) -> bool {
    let effects = split.ui.command(command);
    let ends = effects.contains(&Effect::Quit);
    split.take(effects);
    split.tick();
    ends
}

#[test]
fn q_closes_the_story_before_it_ends_the_program() {
    for command in [":q", ":quit", ":q!", ":quit!", ":wq", ":x", ":exit"] {
        let mut ui = in_a_story();
        assert_eq!(ui.command(command), [], "{command}");
        assert!(!is_in_a_story(&ui), "{command}\n{}", ui.text());
        assert_eq!(ui.command(command), [Effect::Quit], "{command}");
    }
}

#[test]
fn q_closes_only_what_lies_on_the_open_screen() {
    let mut ui = Ui::demo();
    ui.command(":board");
    ui.keys("/PAY-142");
    ui.key(ENTER);
    ui.key(ENTER);
    ui.command(":work");
    ui.key(ENTER);
    ui.command(":q");
    assert!(!is_in_a_story(&ui), "{}", ui.text());
    // The screen from before isn't on top of this one, so nothing else closes.
    assert_eq!(ui.command(":q"), [Effect::Quit]);
}

#[test]
fn q_closes_the_help_first() {
    for close in [":q", "q"] {
        let mut ui = in_a_story();
        ui.keys("?");
        assert!(ui.shows("Possible here"));
        assert_eq!(ui.keys(close), []);
        ui.key(ENTER);
        assert!(!ui.shows("Possible here"), "{}", ui.text());
        assert!(is_in_a_story(&ui), "{}", ui.text());
    }
}

#[test]
fn q_closes_one_pane_after_the_other() {
    let mut split = two_shells();
    assert!(!quits(&mut split, ":q"));
    assert_eq!(split.titles(), ["alpha"]);
    assert!(!quits(&mut split, ":q"));
    assert_eq!(split.titles(), [""; 0]);
    assert!(split.ui.shows("Filter: alpha"), "{}", split.ui.text());
    assert!(quits(&mut split, ":q"));
}

#[test]
fn q_closes_a_pane_together_with_its_story() {
    let mut split = two_shells();
    split.list_beside('v');
    split.keys("/PAY-151");
    split.key(ENTER);
    split.keys("gs");
    assert!(split.ui.shows("Add rate limit"), "{}", split.ui.text());
    assert!(!quits(&mut split, ":q"));
    assert!(!split.ui.shows("Add rate limit"), "{}", split.ui.text());
    assert_eq!(split.titles(), ["alpha", "bravo"]);
}

#[test]
fn q_closes_a_tab_of_panes_first() {
    let mut split = Split::new((160, 40));
    split.open("alpha");
    split.list_beside('t');
    assert_eq!(split.titles(), [""; 0]);
    assert!(!quits(&mut split, ":q"));
    assert_eq!(split.titles(), ["alpha"]);
}

#[test]
fn qa_always_ends_the_program() {
    for command in [":qa", ":quitall", ":qa!", ":qall", ":wqa", ":xa", ":cq"] {
        assert_eq!(in_a_story().command(command), [Effect::Quit], "{command}");
        assert!(quits(&mut two_shells(), command), "{command}");
    }
    let mut ui = in_a_story();
    ui.keys("?");
    assert_eq!(ui.command(":qa"), [Effect::Quit]);
}

#[test]
fn the_key_q_closes_too_but_never_ends_the_program() {
    let mut ui = in_a_story();
    assert_eq!(ui.keys("q"), []);
    assert!(!is_in_a_story(&ui), "{}", ui.text());
    assert_eq!(ui.bottom().trim(), "");
    assert_eq!(ui.keys("q"), []);
    assert_eq!(ui.bottom(), HOW_TO_QUIT);
    assert_eq!(ui.click("Type :qa to quit"), [Effect::Quit]);

    let mut split = two_shells();
    split.keys("q");
    assert_eq!(split.titles(), ["alpha"]);
}

/// Who looks for this word there wants to leave, whatever is open.
#[test]
fn quit_in_the_menu_ends_the_program() {
    let mut ui = in_a_story();
    ui.keys(" quit");
    assert!(ui.shows("Quit, engine keeps running"), "{}", ui.text());
    assert_eq!(ui.key(ENTER), [Effect::Quit]);
}

#[test]
fn close_never_ends_the_program_either() {
    for command in [":close", ":bd", ":bdelete!"] {
        let mut ui = in_a_story();
        assert_eq!(ui.command(command), []);
        assert!(!is_in_a_story(&ui), "{command}\n{}", ui.text());
        assert_eq!(ui.command(command), []);
        assert_eq!(ui.bottom(), HOW_TO_QUIT, "{command}");
    }
}

#[test]
fn a_number_is_the_line_to_go_to() {
    for open in [":work", ":board", ":backlog"] {
        for (typed, keys) in [
            (":3", "3G"),
            (": 2 ", "2G"),
            (":1", "gg"),
            (":0", "gg"),
            (":$", "G"),
            (":99999999999999999999999", "G"),
        ] {
            let (mut by_line, mut by_keys) = (Ui::demo(), Ui::demo());
            by_line.command(open);
            by_keys.command(open);
            by_line.keys("j");
            by_keys.keys("j");
            assert_eq!(by_line.command(typed), []);
            by_keys.keys(keys);
            assert_eq!(by_line.text(), by_keys.text(), "{open} {typed}");
        }
    }
}

/// Digits are for the tabs there, but not after a colon.
#[test]
fn a_number_is_a_line_in_a_story_too() {
    let (mut by_line, mut by_keys) = (in_a_story(), in_a_story());
    for ui in [&mut by_line, &mut by_keys] {
        ui.size = (60, 14);
        ui.buffer();
    }
    by_line.command(":4");
    by_keys.keys("jjj");
    assert_eq!(by_line.text(), by_keys.text());
}

#[test]
fn w_saves_the_page_of_a_report() {
    for (typed, long) in [
        (":w", ":report save"),
        (":write", ":report save"),
        (":w week.csv", ":report save week.csv"),
    ] {
        let (mut short, mut full) = (showing(facts()), showing(facts()));
        let effects = short.command(typed);
        assert_eq!(effects, full.command(long), "{typed}");
        assert_eq!(short.text(), full.text(), "{typed}");
        assert!(!short.shows("Unknown"), "{}", short.text());
    }
}

#[test]
fn w_says_where_texts_are_kept() {
    let mut ui = in_a_story();
    assert_eq!(ui.command(":w"), []);
    let text = "There is nothing to save here. Drafts of stories and comments are kept.";
    assert_eq!(ui.bottom().trim(), text);
}

#[test]
fn windows_are_split_as_with_the_keys() {
    for (typed, key) in [(":vs", "v"), (":vsplit", "v"), (":sp", "s")] {
        let mut by_word = Split::new((160, 40));
        let mut by_key = Split::new((160, 40));
        by_word.open("alpha");
        by_key.open("alpha");
        by_word.ui.command(typed);
        by_key.window(key);
        by_word.tick();
        assert_eq!(by_word.ui.text(), by_key.ui.text(), "{typed}");
    }
    let mut split = two_shells();
    split.ui.command(":split");
    assert!(split.ui.bottom().contains("Use :sp for panes."));
    let mut ui = Ui::demo();
    ui.command(":vs");
    assert_eq!(ui.bottom(), " Panes are in :agents.");
}

#[test]
fn noh_ends_a_filter() {
    let mut ui = Ui::probes();
    ui.keys("/we");
    ui.key(ENTER);
    assert!(ui.shows("filter=<we>"));
    ui.command(":noh");
    assert!(ui.shows("filter=<>"), "{}", ui.text());
}

/// Whoever types it gets it, or hears what to do instead.
#[test]
fn no_usual_word_of_vim_is_unknown() {
    let words = "w wq x q qa q! qa! wa xa e edit h help vs vsp vsplit sp split new close clo bd \
                 qui cq exit tabc tabclose tabo sv vnew enew resize wincmd nohl + - . +5 -3 5,10 \
                 5d d g/x/d %!sort reg marks saveas b2 bf grep make cd source W Wq WQ Q Qa \
                 bdelete only on ls buffers b bn bp bnext bprevious tabnew tabedit tabn tabp \
                 tabnext tabprevious noh nohlsearch set colorscheme map u undo red redo term \
                 terminal s/a/b %s/a/b/g !ls 12 $ r";
    for word in words.split_whitespace() {
        let mut ui = Ui::demo();
        ui.command(&format!(":{word}"));
        let is_slip = ui.shows("Unknown command") && !ui.shows("Did you mean \":q");
        assert!(!is_slip, "{word}: {}", ui.bottom());
        // The help has the key `{`, but a message names no action like that.
        let text = ui.text();
        let mut after = text.split('{').skip(1);
        let is_name = after.any(|rest| rest.starts_with(|c: char| c.is_ascii_lowercase()));
        assert!(!is_name, "{word}: {}", ui.bottom());
    }
    for typed in [":sp a.md", ":vs a.md", ":split a.md", ":tabnew a.md"] {
        let mut ui = Ui::demo();
        ui.command(typed);
        assert!(ui.shows("No files open here."), "{typed}: {}", ui.bottom());
    }
    let mut ui = Ui::demo();
    ui.command(":set number");
    assert!(ui.bottom().contains(":settings"), "{}", ui.bottom());
    ui.command(":only");
    assert!(ui.bottom().contains("Ctrl+w z"), "{}", ui.bottom());
}

/// `:w` saves on these pages, so nobody may think that this has done it too.
#[test]
fn wq_ends_nothing_before_the_page_is_saved() {
    for open in [
        || showing(facts()),
        || super::slides::showing(super::slides::material()),
    ] {
        for command in [":wq", ":x", ":wqa", ":xa", ":Wq"] {
            let mut ui = open();
            assert_eq!(ui.command(command), [], "{command}");
            let text = "Save with :w, then leave with :q.";
            assert_eq!(ui.bottom().trim(), text, "{command}");
            ui.size = (40, 5);
            ui.buffer();
            assert_eq!(ui.command(command), [], "{command}");
        }
        assert!(open().command(":q").contains(&Effect::Quit));
    }
}

/// With a name behind it, a file is wanted, and there is none.
#[test]
fn wq_with_a_name_closes_nothing() {
    for command in [":wq a.md", ":x a.md", ":wqa a.md", ":xa a.md"] {
        for open in [Ui::demo, in_a_story] {
            let (mut ui, mut by_w) = (open(), open());
            assert_eq!(ui.command(command), [], "{command}");
            by_w.command(":w a.md");
            assert!(ui.shows("There is nothing to save here."), "{}", ui.text());
            assert_eq!(ui.text(), by_w.text(), "{command}");
        }
    }
    let (mut ui, mut by_w) = (showing(facts()), showing(facts()));
    assert_eq!(ui.command(":wq a.csv"), by_w.command(":w a.csv"));
    assert_eq!(ui.text(), by_w.text());
}

#[test]
fn plus_and_minus_move_from_here() {
    let (mut by_word, mut by_keys) = (Ui::demo(), Ui::demo());
    for (typed, keys) in [
        (":+4", "4j"),
        (":-2", "2k"),
        (":+", "j"),
        (":-", "k"),
        (":.", ""),
    ] {
        by_word.command(typed);
        by_keys.keys(keys);
        assert_eq!(by_word.text(), by_keys.text(), "{typed}");
    }
}

/// Behind it, nobody would see what they do.
#[test]
fn words_for_what_lies_behind_the_help_say_so() {
    for command in [":vs", ":sp", ":e", ":u", ":tabn", ":new"] {
        let mut ui = Ui::demo();
        ui.keys("?");
        assert_eq!(ui.command(command), []);
        assert_eq!(ui.bottom().trim(), "Close this first.", "{command}");
    }
}

/// The story of a session takes the place of its view.
#[test]
fn q_leads_from_the_story_of_a_session_to_the_list() {
    let mut split = Split::new((160, 40));
    split.open("alpha");
    split.keys("gs");
    assert!(!quits(&mut split, ":q"));
    assert!(split.ui.shows("Filter: alpha"), "{}", split.ui.text());
    assert!(quits(&mut split, ":q"));
}

fn with_settings() -> Ui {
    settings_with(Ok(()))
}

fn settings_with(check: Result<(), String>) -> Ui {
    let file = Some("/home/alex/.config/cruisectl/default.toml".into());
    let app = App::new(KeyMap::default()).with_settings_file(file, Box::new(move || check.clone()));
    let mut ui = Ui::with(app);
    ui.app.on_message(same_version());
    ui
}

/// The next window wouldn't open with it.
#[test]
fn a_mistake_in_the_settings_is_named_after_the_editor() {
    let why = "There is a mistake in default.toml, line 5: a value is missing.";
    let mut ui = settings_with(Err(why.into()));
    let effects = ui.command(":settings");
    let [Effect::View(file)] = &effects[..] else {
        panic!("{effects:?}");
    };
    ui.app.on_viewed(file, &Edited::default());
    let text = ui.text();
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.contains("line 5: a value is missing."), "{text}");
    assert!(
        words.contains("Open :settings again to repair this"),
        "{text}"
    );
    assert!(!ui.shows("within a minute"), "{}", ui.text());
}

#[test]
fn settings_opens_the_file_and_says_when_it_counts() {
    let mut ui = with_settings();
    let file = FoundFile {
        path: "/home/alex/.config/cruisectl/default.toml".into(),
        line: 1,
        copy: None,
    };
    assert_eq!(ui.command(":settings"), [Effect::View(file.clone())]);

    ui.app.on_viewed(&file, &Edited::default());
    let text = "All changes count once you open cruisectl again, most within a minute.";
    assert_eq!(ui.bottom().trim(), text);

    ui.app
        .on_viewed(&file, &Edited::failed("vim ended with an error.".into()));
    assert!(ui.shows("vim ended with an error."), "{}", ui.text());
    assert!(!ui.shows("within a minute"), "{}", ui.text());
}

/// Where the key says why nothing can be undone, the word does too.
#[test]
fn undo_does_the_same_as_its_key() {
    let (mut by_word, mut by_key) = (Ui::demo(), Ui::demo());
    by_word.command(":undo");
    by_key.keys("u");
    assert_eq!(by_word.text(), by_key.text());
}

#[test]
fn the_demo_says_that_it_has_no_settings() {
    let mut ui = Ui::demo();
    assert_eq!(ui.command(":settings"), []);
    let text = "The demo has no settings. :connect sets up your accounts.";
    assert_eq!(ui.bottom().trim(), text);
}

/// Without room, nobody sees what would close.
#[test]
fn q_ends_the_program_in_a_window_without_room() {
    for command in [":q", ":qa", ":x"] {
        let mut ui = in_a_story();
        ui.size = (40, 5);
        ui.buffer();
        assert_eq!(ui.command(command), [Effect::Quit], "{command}");
    }
}

#[test]
fn the_ends_of_the_line_are_one_key_away() {
    use crossterm::event::KeyCode::{Delete, End, Home};

    let mut ui = Ui::probes();
    ui.keys("/bcd");
    ui.key(Home);
    ui.keys("a");
    ui.key(End);
    ui.keys("e");
    assert!(ui.shows("filter=<abcde>"), "{}", ui.text());
    ui.ctrl('a');
    ui.key(Delete);
    assert!(ui.shows("filter=<bcde>"), "{}", ui.text());
    ui.ctrl('e');
    ui.key(Delete);
    ui.keys("f");
    assert!(ui.shows("filter=<bcdef>"), "{}", ui.text());
}

/// Its own name is one of the matches, and is there already.
#[test]
fn tab_after_a_whole_command_goes_on_to_the_next_one() {
    let mut ui = Ui::demo();
    ui.keys(":q");
    ui.key(KeyCode::Tab);
    assert!(ui.bottom().starts_with(" :qa"), "{}", ui.bottom());
}
