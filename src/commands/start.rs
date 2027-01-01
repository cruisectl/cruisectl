//! Opens the UI.

use std::io::Write;
use std::path::{Path, PathBuf};

use super::background::WAITING;
use super::connect::{Offered, offer};
use super::typing::leave_signals_to_ui;
use super::{Context, Next};
use crate::cli::VERSION;
use crate::config::{Config, ConfigProblem, explain};
use crate::files::is_missing;
use crate::ui::app::{App, Effect, FirstSetup, Leaving, SettingsCheck};
use crate::ui::editor::Editor;
use crate::ui::inbox::{Receiver, Sender, channel};
use crate::ui::keeper::{self, Keeper};
use crate::ui::keymap::{KeyMap, KeyProblem};
use crate::ui::link::Link;
use crate::ui::pane::way_out::WayOut;
use crate::ui::terminal;

const NEEDS_TERMINAL: &str = "cruisectl needs a terminal, so run it without a pipe or redirect.";
/// What tells a terminal to empty the line of the cursor.
const ERASE_LINE: &str = "\x1b[2K";

/// Shows the UI until the user quits. Starts the engine if none runs, but only
/// after everything else is known to be fine.
pub(super) fn start(context: &mut Context, demo: bool) -> Result<Next, String> {
    let mut settings = if demo {
        Settings::default()
    } else {
        read_settings(&context.paths.config_file, context.home, &context.flags)?
    };
    if !(context.interactive && context.has_screen) {
        return Err(NEEDS_TERMINAL.to_string());
    }
    if !demo {
        settings = match ask_first(context, settings)? {
            Some(settings) => settings,
            None => return Ok(Next::Demo),
        };
    }
    let is_first = !demo && is_first_window(context.follows_first_setup, &context.paths.database);
    terminal::end_on_panic(context.paths, VERSION);
    let (sender, inputs) = channel();
    let link = open_link(context, demo, sender.clone())?;
    let folders = settings.config.repos.iter().map(|repo| repo.path.clone());
    let folders = folders.collect();
    let (way_out, wrong) = way_out(
        settings.config.leave_terminal.as_deref(),
        terminal::is_in_zellij(),
    );
    let first_setup = first_setup(is_first, &settings.config);
    let warnings = settings.config.warnings.into_iter().chain(wrong).collect();
    let panes = keeper::file_in(&context.paths.data_dir);
    let kept = keeper::read(&panes);
    let keeper = Keeper::start(panes, sender.clone());
    let check = check_of(context);
    let app = App::new(settings.keymap)
        .for_demo(demo)
        .with_flags(&context.flags)
        .with_site(settings.site)
        .with_mouse(settings.config.mouse)
        .with_settings_file((!demo).then(|| context.paths.config_file.clone()), check)
        .with_folders(folders, home())
        .with_folder(std::env::current_dir().unwrap_or_else(|_| home()))
        .with_demo_template(settings.config.demo_template)
        .with_way_out(way_out)
        .with_warnings(warnings)
        .with_kept_panes(kept.as_deref())
        .with_first_setup(first_setup);
    leave_signals_to_ui();
    let editor = Editor::of_user(context.paths, |name| std::env::var_os(name));
    let on_effect = |effect| match effect {
        Effect::KeepPanes(text) => keeper.keep(text),
        effect => link.on_effect(effect),
    };
    let result = terminal::run(app, sender, &inputs, &editor, on_effect);
    close(keeper, context.output);
    link.close();
    let leaving = result
        .map_err(|error| format!("Could not use this terminal: {}. Try again.", error.kind()))?;
    Ok(after(leaving, inputs))
}

/// Whether nobody has seen stories in this profile yet, as far as that is known. Whoever
/// stopped the first setup halfway has a board, but no engine has run yet. Ask before it starts.
fn is_first_window(follows_first_setup: bool, database: &Path) -> bool {
    follows_first_setup || is_missing(database)
}

/// What the UI has to know for its tip. Without a board or issues there is nothing to do yet.
fn first_setup(is_first: bool, config: &Config) -> Option<FirstSetup> {
    let has_agents = config.repos.iter().any(|repo| !repo.agents.is_empty());
    let has_board = config
        .jira
        .as_ref()
        .is_some_and(|jira| jira.board.is_some());
    let has_stories = has_board || config.issues.is_some();
    (is_first && has_stories).then_some(FirstSetup { has_agents })
}

/// What comes once the UI has closed.
fn after(leaving: Leaving, inputs: Receiver) -> Next {
    // Nobody else hears of a signal that came while the terminal was given back.
    let is_told_to_end = terminal::tell_to_end(inputs.close());
    match leaving {
        Leaving::ForSetup if !is_told_to_end => Next::SetUp,
        Leaving::ForSetup | Leaving::ForGood => Next::End,
    }
}

/// Offers what the settings lack. Returns those that the UI starts with, or `None` if the
/// user wants to see the demo.
pub(super) fn ask_first(
    context: &mut Context,
    settings: Settings,
) -> Result<Option<Settings>, String> {
    let offered = offer(context, &settings.config);
    // The UI needs the terminal now.
    let ended = context.end_talk();
    match offered.and_then(|offered| ended.map(|()| offered))? {
        Offered::Nothing => Ok(Some(settings)),
        Offered::Demo => Ok(None),
        Offered::Asked => {
            let file = &context.paths.config_file;
            read_settings(file, context.home, &context.flags).map(Some)
        }
    }
}

/// The key that leads out of a terminal, and what is wrong with the setting.
fn way_out(setting: Option<&str>, in_zellij: bool) -> (WayOut, Option<String>) {
    match setting.map(WayOut::parse) {
        None => (WayOut::usual(in_zellij), None),
        Some(Ok(way_out)) => (way_out, None),
        Some(Err(problem)) => {
            let usual = WayOut::usual(in_zellij);
            let shown = usual.shown();
            let warning = format!("leave_terminal: {problem} {shown} leads out until then.");
            (usual, Some(warning))
        }
    }
}

/// For shells without a repo.
fn home() -> PathBuf {
    std::env::home_dir()
        .filter(|home| home.is_absolute())
        .unwrap_or_else(|| "/".into())
}

/// Lets the last arrangement of panes reach the disk. If it doesn't, the user
/// hears of it, but nothing else has failed.
fn close(keeper: Keeper, output: &mut dyn Write) {
    let mut said = false;
    let kept = keeper.close(|| {
        said = true;
        terminal::end_on_ctrl_c();
        say(output, "Saving your panes and tabs...");
    });
    if said {
        say(output, &format!("\r{ERASE_LINE}"));
    }
    if let Err(why) = kept {
        let text = "Next time, you may see older ones.";
        say(
            output,
            &format!("Could not save your panes and tabs: {why}. {text}\n"),
        );
    }
}

/// It only informs, so a failure does not matter.
fn say(output: &mut dyn Write, text: &str) {
    let _ = write!(output, "{text}").and_then(|()| output.flush());
}

/// Says so if it takes long, and takes that back in the end.
fn open_link(context: &mut Context, demo: bool, inputs: Sender) -> Result<Link, String> {
    let output = &mut context.output;
    let mut said = false;
    let link = Link::open(context.paths, demo, inputs, || {
        said = true;
        say(output, WAITING);
    });
    if said {
        say(output, &format!("\r{ERASE_LINE}"));
    }
    link.map_err(|error| error.to_string())
}

/// What the UI needs of the settings.
#[derive(Default)]
pub(super) struct Settings {
    keymap: KeyMap,
    /// The host name of Jira.
    pub site: Option<String>,
    pub config: Config,
}

/// For the user's own changes while the window is open.
fn check_of(context: &Context) -> SettingsCheck {
    let file = context.paths.config_file.clone();
    let home = context.home.map(Path::to_path_buf);
    let flags = context.flags.clone();
    Box::new(move || read_settings(&file, home.as_deref(), &flags).map(|_| ()))
}

/// Checks all the settings, also those that the UI doesn't need. Without a file,
/// everything is as usual.
fn read_settings(file: &Path, home: Option<&Path>, flags: &str) -> Result<Settings, String> {
    if is_missing(file) {
        return Ok(Settings::default());
    }
    let config = Config::load_at(file, home).map_err(|problems| explain(file, &problems, flags))?;
    let keymap = KeyMap::with(&config.keys).map_err(|problems| {
        let locate = |problem: KeyProblem| ConfigProblem {
            line: config.key_lines.get(&problem.action).copied().unwrap_or(0),
            message: problem.message,
        };
        let mut problems: Vec<_> = problems.into_iter().map(locate).collect();
        problems.sort_by_key(|problem| problem.line);
        explain(file, &problems, flags)
    })?;
    Ok(Settings {
        keymap,
        site: config.jira.as_ref().map(|jira| jira.site.clone()),
        config,
    })
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::Duration;

    use super::*;
    use crate::ui::terminal::Input;

    #[test]
    fn the_way_out_can_be_set_and_a_wrong_one_changes_nothing() {
        assert_eq!(way_out(None, false), (WayOut::default(), None));
        let (chosen, problem) = way_out(Some("f12"), false);
        assert_eq!((chosen.shown().as_str(), problem), ("F12", None));

        let (chosen, problem) = way_out(Some("q"), false);
        assert_eq!(chosen, WayOut::default());
        let problem = problem.expect("a warning");
        assert!(problem.starts_with("leave_terminal: \"q\" is needed for typing."));
        assert!(
            problem.ends_with("Ctrl+q leads out until then."),
            "{problem}"
        );

        // It would be a part of what the user pastes.
        let (chosen, problem) = way_out(Some("ctrl+j"), false);
        assert_eq!(chosen, WayOut::default());
        assert!(problem.expect("a warning").contains("the same as"));
    }

    #[test]
    fn inside_of_zellij_a_key_from_the_settings_goes_first() {
        let (usual, problem) = way_out(None, true);
        assert_eq!((usual.shown().as_str(), problem), ("F12", None));

        assert_eq!(
            way_out(Some("ctrl+g"), true),
            way_out(Some("ctrl+g"), false)
        );
        // Also the one that Zellij takes: the user may have changed that there.
        let (chosen, _) = way_out(Some("ctrl+q"), true);
        assert_eq!(chosen.shown(), "Ctrl+q");

        let (chosen, problem) = way_out(Some("q"), true);
        assert_eq!(chosen, usual);
        let problem = problem.expect("a warning");
        assert!(problem.ends_with("F12 leads out until then."), "{problem}");
    }

    /// Nobody reads the signals any more while the UI closes.
    #[test]
    fn whoever_is_told_to_end_while_the_ui_closes_opens_no_setup() {
        for (leaving, is_told, next) in [
            (Leaving::ForSetup, false, Next::SetUp),
            (Leaving::ForSetup, true, Next::End),
            (Leaving::ForGood, false, Next::End),
            (Leaving::ForGood, true, Next::End),
        ] {
            let (sender, inputs) = channel();
            sender.send(Input::LateEngine).expect("still open");
            if is_told {
                sender.send(Input::Ended).expect("still open");
            }
            assert_eq!(after(leaving, inputs), next, "{leaving:?} {is_told}");
            assert!(
                sender.send(Input::Ended).is_err(),
                "it has to end by itself"
            );
        }
    }

    #[test]
    fn panes_that_could_not_be_saved_are_told_after_the_end() {
        let folder = tempfile::tempdir().expect("temp dir");
        let end = |file: PathBuf| {
            let (sender, _inputs) = channel();
            let keeper = Keeper::start(file, sender);
            keeper.keep("{}".into());
            let mut output = Vec::new();
            close(keeper, &mut output);
            String::from_utf8(output).expect("text")
        };

        let told = end(folder.path().join("missing").join("panes.json"));
        let expected = "Could not save your panes and tabs: entity not found. \
                        Next time, you may see older ones.\n";
        assert!(told.ends_with(expected), "{told}");

        let told = end(folder.path().join("panes.json"));
        assert!(!told.contains("Could not"), "{told}");
    }

    #[test]
    fn a_slow_end_says_what_it_waits_for() {
        let (sender, _inputs) = channel();
        let write = |_: &str| {
            thread::sleep(Duration::from_millis(1100));
            Ok(())
        };
        let keeper = Keeper::with(write, sender);
        keeper.keep("{}".into());
        let mut output = Vec::new();

        close(keeper, &mut output);

        let expected = format!("Saving your panes and tabs...\r{ERASE_LINE}");
        assert_eq!(String::from_utf8(output).expect("text"), expected);
        assert!(terminal::ends_on_ctrl_c(), "nobody has to wait");
    }

    #[test]
    fn the_ui_hears_of_the_first_setup_and_its_agents() {
        let folder = tempfile::tempdir().expect("temp dir");
        for (agents, has_agents) in [("", false), ("\"claude\"", true)] {
            let path = folder.path().display();
            let repo = format!("[[repos]]\npath = \"{path}\"\nagents = [{agents}]\n");
            let jira = "[jira]\nsite = \"a.atlassian.net\"\nemail = \"a@example.com\"\n";
            for (source, has_stories) in [
                (format!("{jira}board = 7\n"), true),
                ("[issues]\nrepos = [\"shop/pay\"]\n".into(), true),
                (jira.into(), false),
                (String::new(), false),
            ] {
                let config = Config::parse(&format!("{source}{repo}"), None);
                let config = config.expect("valid settings");
                let setup = has_stories.then_some(FirstSetup { has_agents });
                assert_eq!(first_setup(true, &config), setup, "{source}");
                assert_eq!(first_setup(false, &config), None);
            }
        }
    }

    /// Such as after a setup that ended with the board, or without opening the work.
    #[test]
    fn a_window_is_the_first_until_an_engine_has_run() {
        let folder = tempfile::tempdir().expect("temp dir");
        let database = folder.path().join("cruisectl.db");
        assert!(is_first_window(false, &database));
        std::fs::write(&database, "").expect("write");
        assert!(!is_first_window(false, &database));
        // The setup can bring the first stories later.
        assert!(is_first_window(true, &database));
    }

    #[test]
    fn the_ui_gets_the_site_of_jira_from_the_settings() {
        let folder = tempfile::tempdir().expect("temp dir");
        let file = folder.path().join("config.toml");
        let text = "[jira]\nsite = \"example.atlassian.net\"\nemail = \"me@shop.example\"\n";
        std::fs::write(&file, text).expect("write");

        let settings = read_settings(&file, None, "").expect("valid settings");

        assert_eq!(settings.site.as_deref(), Some("example.atlassian.net"));
    }
}
