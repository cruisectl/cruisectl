//! Prints what helps to find a problem. It works even if little else does.

mod desk;
mod form;

use std::io::{self, IsTerminal, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use rustix::termios::tcgetwinsize;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::flag::register_conditional_default;
use signal_hook::iterator::Signals;
use signal_hook::low_level::emulate_default_handler;

use crate::cli::Service;
use crate::engine::blocking::within;
use crate::paths::{Paths, Profile};
use crate::problem::{Sources, Started, hide_crashes, report};
use crate::secrets::from_env;
use crate::ui::browser::Browser;
use crate::ui::editor::{Edited, Editor, What};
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
    end_with_this(sources.started.clone(), is_done.clone());
    let report = report(&sources);
    // Somebody has to be there to see it and to answer.
    let may_end = Arc::new(AtomicBool::new(true));
    if io::stdin().is_terminal() && io::stdout().is_terminal() {
        is_done.store(wait_for_editors(&may_end), Ordering::SeqCst);
        hand_over(&sources, &report, &may_end)
    } else {
        print(&report, &mut io::stdout(), &mut io::stderr())
    }
}

fn hand_over(sources: &Sources, report: &str, may_end: &AtomicBool) -> Result<(), String> {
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
        edit: &|text| {
            editor.as_ref().map_or_else(
                || Edited::failed("There is no home folder for the file of an editor.".into()),
                |editor| {
                    may_end.store(false, Ordering::SeqCst);
                    let edited = editor.edit(What::Text(text));
                    may_end.store(true, Ordering::SeqCst);
                    edited
                },
            )
        },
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
fn end_with_this(started: Started, is_done: Arc<AtomicBool>) {
    let Ok(mut signals) = Signals::new([SIGINT, SIGTERM, SIGHUP]) else {
        return;
    };
    let _ = thread::Builder::new().spawn(move || {
        for signal in signals.forever() {
            if signal == SIGINT && is_done.load(Ordering::SeqCst) {
                continue;
            }
            started.end_all();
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

fn sources(profile: &Profile) -> Sources {
    Sources {
        profile: profile.clone(),
        paths: Paths::for_profile(profile),
        home: std::env::home_dir(),
        variables: Arc::new(|name| {
            let value = std::env::var_os(name)?;
            Some(value.to_string_lossy().into_owned())
        }),
        system: vec!["/etc/os-release".into(), "/usr/lib/os-release".into()],
        kernel: "/proc/sys/kernel/osrelease".into(),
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
