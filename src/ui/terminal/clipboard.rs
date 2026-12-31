//! Puts a text into the clipboard of the user.

use std::io::{self, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::{kind, write};
use crate::blocking::within;

/// A program that hangs must not freeze the window for longer.
const PATIENCE: Duration = Duration::from_secs(1);

/// The ways to the clipboard. The terminal is always asked, which also works over SSH, but
/// Apple's one ignores that without a word.
#[derive(Clone, Debug, Default)]
pub struct Clipboard {
    /// Reads the text from its input.
    program: Option<String>,
}

impl Clipboard {
    /// `variable` gives the value of a variable of the environment.
    pub fn of_system(variable: impl Fn(&str) -> Option<String>) -> Self {
        // At the other end of SSH, it would be the clipboard of that computer.
        let is_here = cfg!(target_os = "macos") && !kind::is_over_ssh(&variable);
        // Without it, the system would still find the real one, also from a test.
        let has_path = variable("PATH").is_some();
        Self {
            program: (is_here && has_path).then(|| "pbcopy".into()),
        }
    }

    /// `out` leads to the terminal.
    pub fn copy(&self, out: &mut impl Write, text: &str) -> io::Result<()> {
        if let Some(program) = self.program.clone() {
            let text = text.to_string();
            // If it doesn't work, there is still the terminal.
            let _ = within(PATIENCE, move || hand_over(&program, &text));
        }
        write::copy(out, text)
    }
}

fn hand_over(program: &str, text: &str) -> io::Result<()> {
    let mut child = Command::new(program)
        // Without it, `pbcopy` takes the text for one in an old encoding.
        .env("LC_ALL", "en_US.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let written = child
        .stdin
        .take()
        .map(|mut input| input.write_all(text.as_bytes()));
    child.wait()?;
    written.unwrap_or(Ok(()))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn the_program_of_the_system_and_the_terminal_both_get_the_text() {
        let folder = tempfile::tempdir().expect("a folder");
        let (program, got) = (folder.path().join("copies"), folder.path().join("got"));
        // Another program writes it: else a test that starts one right then could keep it
        // open, and nobody could run it.
        let script = format!(
            "#!/bin/sh\ncat >'{0}'; echo \"$LC_ALL\" >>'{0}'\n",
            got.display()
        );
        let done = Command::new("/bin/sh")
            .args(["-c", "printf %s \"$2\" >\"$1\" && chmod 700 \"$1\"", "sh"])
            .arg(&program)
            .arg(script)
            .status();
        assert!(done.expect("should run").success());
        let clipboard = Clipboard {
            program: Some(program.display().to_string()),
        };

        let mut out = Vec::new();
        clipboard.copy(&mut out, "für ∆\n").expect("write");

        let got = fs::read_to_string(got).expect("it should have run");
        assert_eq!(got, "für ∆\nen_US.UTF-8\n");
        assert!(out.starts_with(b"\x1b]52;c;"));
    }

    #[test]
    fn a_missing_program_leaves_the_terminal() {
        let clipboard = Clipboard {
            program: Some("/none/of/these".into()),
        };
        let mut out = Vec::new();
        clipboard.copy(&mut out, "a").expect("write");
        assert!(out.starts_with(b"\x1b]52;c;"));
    }

    #[test]
    fn over_ssh_only_the_terminal_leads_to_the_user() {
        let here = |name: &str| (name == "PATH").then(|| "/usr/bin".to_string());
        let program = Clipboard::of_system(here).program;
        assert_eq!(program.is_some(), cfg!(target_os = "macos"));
        let over_ssh =
            |name: &str| here(name).or_else(|| (name == "SSH_TTY").then(|| "tty".into()));
        assert_eq!(Clipboard::of_system(over_ssh).program, None);
    }
}
