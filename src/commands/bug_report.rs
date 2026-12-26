//! Prints what helps to find a problem. It works even if little else does.

use std::io::{self, Write};
use std::sync::Arc;

use rustix::termios::tcgetwinsize;

use crate::paths::{Paths, Profile};
use crate::problem::{Sources, report};

const NOTES: &str = "
Nothing was sent. Look through the report, then paste it into a new issue:
https://github.com/cruisectl/cruisectl/issues/new/choose
Everybody can read issues. If it's about security, use the private form instead:
https://github.com/cruisectl/cruisectl/security/advisories/new
";

/// The report goes to `output` alone, so that it can be saved as a file.
pub(super) fn print(
    sources: &Sources,
    output: &mut dyn Write,
    notes: &mut dyn Write,
) -> Result<(), String> {
    let written = output.write_all(report(sources).as_bytes());
    let written = written.and_then(|()| output.flush());
    written.map_err(|error| format!("Could not write the report: {}.", error.kind()))?;
    // Whoever has closed this doesn't want to read it.
    let _ = notes.write_all(NOTES.as_bytes());
    Ok(())
}

pub(super) fn sources(profile: &Profile) -> Sources {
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
    }
}

/// Of the first of these that is a terminal, since the output often goes to a file.
fn size() -> Option<(u16, u16)> {
    let size = tcgetwinsize(io::stdout())
        .or_else(|_| tcgetwinsize(io::stderr()))
        .or_else(|_| tcgetwinsize(io::stdin()));
    // A terminal that doesn't know it says 0.
    let size = size.ok().filter(|size| size.ws_col > 0 && size.ws_row > 0);
    size.map(|size| (size.ws_col, size.ws_row))
}
