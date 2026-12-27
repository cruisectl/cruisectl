//! Prints what helps to find a problem. It works even if little else does.

use std::io::{self, Write};
use std::sync::Arc;
use std::thread;

use rustix::termios::tcgetwinsize;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use signal_hook::low_level::emulate_default_handler;

use crate::paths::{Paths, Profile};
use crate::problem::{Sources, Started, hide_crashes, report};

const NOTES: &str = "
Nothing was sent. Look through the report, then paste it into a new issue:
https://github.com/cruisectl/cruisectl/issues/new/choose
Everybody can read issues. If it's about security, use the private form instead:
https://github.com/cruisectl/cruisectl/security/advisories/new
";

/// From now on, whoever stops this program stops those that it has started as well.
pub(super) fn run(profile: &Profile) -> Result<(), String> {
    hide_crashes();
    let sources = sources(profile);
    end_with_this(sources.started.clone());
    print(&sources, &mut io::stdout(), &mut io::stderr())
}

/// If the system has no thread or no signal for this, the report is worth more.
fn end_with_this(started: Started) {
    let Ok(mut signals) = Signals::new([SIGINT, SIGTERM, SIGHUP]) else {
        return;
    };
    let _ = thread::Builder::new().spawn(move || {
        for signal in signals.forever() {
            started.end_all();
            let _ = emulate_default_handler(signal);
        }
    });
}

/// The report goes to `output` alone, so that it can be saved as a file.
fn print(sources: &Sources, output: &mut dyn Write, notes: &mut dyn Write) -> Result<(), String> {
    let written = output.write_all(report(sources).as_bytes());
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
mod tests {
    use super::*;

    #[test]
    fn a_terminal_without_a_size_is_not_shown_with_zero() {
        assert_eq!(known_size(80, 24), Some((80, 24)));
        assert_eq!(known_size(0, 24), None);
        assert_eq!(known_size(80, 0), None);
    }
}
