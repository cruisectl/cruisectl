//! Prints what helps to find a problem. It works even if little else does.

mod desk;
mod form;

use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use rustix::termios::{
    OptionalActions, QueueSelector, tcflush, tcgetattr, tcgetwinsize, tcsetattr,
};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::flag::register_conditional_default;
use signal_hook::iterator::Signals;
use signal_hook::low_level::emulate_default_handler;

use crate::blocking::within;
use crate::paths::{Paths, Profile};
use crate::problem::{Sources, Started, hide_crashes, report};
use crate::secrets::from_env;
use crate::service::Service;
use crate::ui::browser::Browser;
use crate::ui::editor::{Edited, Editor};
use crate::ui::terminal::{self, Clipboard};
use desk::Desk;

const NOTES: &str = "
Nothing was sent. Look through the report, then paste it into a new issue:
https://github.com/cruisectl/cruisectl/issues/new/choose
Everybody can read issues. If it's about security, use the private form instead:
https://github.com/cruisectl/cruisectl/security/advisories/new
";

/// An opener that fails does so at once. Others can run as long as the browser.
const OPENING: Duration = Duration::from_secs(5);

/// From now on, whoever stops this program stops those that it has started as well.
pub(super) fn run(profile: &Profile) -> Result<(), String> {
    hide_crashes();
    let sources = sources(profile);
    let is_done = Arc::new(AtomicBool::new(false));
    let editing = Editing::default();
    end_with_this(sources.started.clone(), is_done.clone(), editing.clone());
    let report = unless_stopped(report(&sources));
    // Somebody has to be there to see it and to answer.
    if io::stdin().is_terminal() && io::stdout().is_terminal() {
        is_done.store(wait_for_editors(&editing.may_end), Ordering::SeqCst);
        hand_over(&sources, &report, &editing)
    } else {
        print(&report, &mut io::stdout(), &mut io::stderr())
    }
}

/// Without a report, a signal has ended its programs and ends this one in a moment. Until
/// then nothing may go on here, or it could end first, as if all were well.
fn unless_stopped(report: Option<String>) -> String {
    report.unwrap_or_else(|| {
        loop {
            thread::park();
        }
    })
}

/// What a signal has to know about the editor of the user.
#[derive(Clone)]
struct Editing {
    /// Whether Ctrl-C ends this program.
    may_end: Arc<AtomicBool>,
    /// The file with their text, for as long as an editor has it.
    file: Arc<Mutex<Option<PathBuf>>>,
}

impl Default for Editing {
    fn default() -> Self {
        Self {
            may_end: Arc::new(AtomicBool::new(true)),
            file: Arc::default(),
        }
    }
}

impl Editing {
    fn file(&self) -> MutexGuard<'_, Option<PathBuf>> {
        self.file.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Once the editor has ended. One that crashed can have left its copies. A signal waits
    /// for this, or it would end the program in between.
    fn forget_file(&self) {
        let mut file = self.file();
        // One that is still there was kept for the user, who was told so.
        if let Some(file) = file.take().filter(|file| !file.exists()) {
            remove_with_copies(&file);
        }
    }
}

/// Also what an editor puts beside the file, such as `.name.swp`. The name of the file is
/// used only once, so nothing else has it.
fn remove_with_copies(file: &Path) {
    let Some((folder, name)) = file.parent().zip(file.file_name()) else {
        return;
    };
    let name = name.to_string_lossy();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().contains(&*name) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn hand_over(sources: &Sources, report: &str, editing: &Editing) -> Result<(), String> {
    let variable = |name: &str| std::env::var_os(name);
    let editor = sources.paths.as_ref().ok();
    let editor = editor.map(|paths| Editor::of_user(paths, variable));
    let browser = Browser::of_system(variable);
    let tokens = [Service::Jira, Service::Github];
    let tokens = tokens.map(|service| from_env(service, &*sources.variables));
    let mut desk = Desk {
        input: &mut io::stdin().lock(),
        output: &mut io::stdout(),
        home: sources.home.clone(),
        tokens: tokens.into_iter().flatten().collect(),
        forget_typed: &|| Ok(tcflush(io::stdin(), QueueSelector::IFlush)?),
        edit: &|text| {
            editor.as_ref().map_or_else(
                || Edited::failed("There is no home folder for the file of an editor.".into()),
                |editor| {
                    // One that crashes can leave a terminal in which Enter ends no line.
                    let usual = tcgetattr(io::stdin());
                    editing.may_end.store(false, Ordering::SeqCst);
                    let edited = editor.edit_text(text, |file| *editing.file() = Some(file.into()));
                    editing.forget_file();
                    if let Ok(usual) = usual {
                        let _ = tcsetattr(io::stdin(), OptionalActions::Now, &usual);
                    }
                    editing.may_end.store(true, Ordering::SeqCst);
                    edited
                },
            )
        },
        clipboard: Clipboard::of_system(terminal::variable),
        open: &|page| {
            let (browser, page) = (browser.clone(), page.to_string());
            !matches!(within(OPENING, move || browser.open(&page)), Ok(Err(_)))
        },
    };
    let done = desk.hand_over(report);
    done.map_err(|error| format!("Could not go on: {}.", error.kind()))
}

/// From now on, Ctrl-C ends this program only while `may_end` is set, and else only the
/// editor: that is how a user ends one that waits for its window, and the file with
/// their text would be left behind. This is decided when the signal comes. A thread
/// could hear of it when the editor has ended already.
fn wait_for_editors(may_end: &Arc<AtomicBool>) -> bool {
    register_conditional_default(SIGINT, may_end.clone()).is_ok()
}

/// If the system has no thread or no signal for this, the report is worth more.
/// Once `is_done`, no program is left, and somebody else takes care of Ctrl-C.
fn end_with_this(started: Started, is_done: Arc<AtomicBool>, editing: Editing) {
    let Ok(mut signals) = Signals::new([SIGINT, SIGTERM, SIGHUP]) else {
        return;
    };
    let _ = thread::Builder::new().spawn(move || {
        for signal in signals.forever() {
            if signal == SIGINT && is_done.load(Ordering::SeqCst) {
                continue;
            }
            started.end_all();
            if let Some(file) = editing.file().take() {
                remove_with_copies(&file);
            }
            let _ = emulate_default_handler(signal);
        }
    });
}

/// The report goes to `output` alone, so that it can be saved as a file.
fn print(report: &str, output: &mut dyn Write, notes: &mut dyn Write) -> Result<(), String> {
    let written = output.write_all(report.as_bytes());
    let written = written.and_then(|()| output.flush());
    written.map_err(|error| format!("Could not write the report: {}.", error.kind()))?;
    // Whoever has closed this doesn't want to read it.
    let _ = notes.write_all(NOTES.as_bytes());
    Ok(())
}

const SYSTEM: [&str; 2] = if cfg!(target_os = "macos") {
    [
        "/System/Library/CoreServices/SystemVersion.plist",
        "/System/Library/CoreServices/ServerVersion.plist",
    ]
} else {
    ["/etc/os-release", "/usr/lib/os-release"]
};

fn sources(profile: &Profile) -> Sources {
    Sources {
        profile: profile.clone(),
        paths: Paths::for_profile(profile),
        home: std::env::home_dir(),
        variables: Arc::new(|name| {
            let value = std::env::var_os(name)?;
            Some(value.to_string_lossy().into_owned())
        }),
        system: SYSTEM.map(PathBuf::from).to_vec(),
        kernel: cfg!(target_os = "linux").then(|| "/proc/sys/kernel/osrelease".into()),
        size: size(),
        started: Started::default(),
    }
}

/// Of the first of these that is a terminal, since the output often goes to a file.
fn size() -> Option<(u16, u16)> {
    let size = tcgetwinsize(io::stdout())
        .or_else(|_| tcgetwinsize(io::stderr()))
        .or_else(|_| tcgetwinsize(io::stdin()));
    let size = size.ok()?;
    known_size(size.ws_col, size.ws_row)
}

/// A terminal that doesn't know it says 0.
fn known_size(columns: u16, rows: u16) -> Option<(u16, u16)> {
    (columns > 0 && rows > 0).then_some((columns, rows))
}

#[cfg(test)]
mod tests;
