//! The program that shows a message on the desktop.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::process::Command;
use tokio::sync::mpsc::Receiver;
use tokio::time::timeout;

use super::Message;

/// How a system shows a message.
#[derive(Clone, Copy, Debug)]
struct Way {
    program: &'static str,
    /// What comes before the text.
    options: &'static [&'static str],
    /// Or some desktops make a sound of their own on top of ours.
    silent: Option<&'static str>,
}

const LINUX: Way = Way {
    program: "notify-send",
    options: &["--app-name=cruisectl"],
    silent: Some("--hint=boolean:suppress-sound:true"),
};
/// The text is no part of the script, or else it could run something. This makes no sound.
const MACOS: Way = Way {
    program: "osascript",
    options: &[
        "-e",
        "on run argv",
        "-e",
        "display notification (item 1 of argv) with title \"cruisectl\"",
        "-e",
        "end run",
    ],
    silent: None,
};
/// What it needs to find the desktop. The rest of the environment can have secrets.
pub(super) const VARIABLES: [&str; 6] = [
    "DBUS_SESSION_BUS_ADDRESS",
    "XDG_RUNTIME_DIR",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "HOME",
    "PATH",
];
/// A desktop that hangs must not hold up the next message for longer.
const PATIENCE: Duration = Duration::from_secs(5);

pub struct Desktop {
    way: Way,
    program: PathBuf,
    env: Vec<(&'static str, OsString)>,
    patience: Duration,
    /// Whether the last message didn't get there. One line in the log is enough.
    has_failed: AtomicBool,
}

impl Desktop {
    /// The one that the engine was started on. `variable` looks up a variable of the
    /// environment.
    pub fn of_system(variable: impl Fn(&str) -> Option<OsString>) -> Self {
        let set = |name| Some((name, variable(name)?));
        let way = if cfg!(target_os = "macos") {
            MACOS
        } else {
            LINUX
        };
        Self {
            way,
            program: way.program.into(),
            env: VARIABLES.into_iter().filter_map(set).collect(),
            patience: PATIENCE,
            has_failed: AtomicBool::new(false),
        }
    }

    /// One after the other, until nobody sends any more.
    pub async fn show_all(&self, mut messages: Receiver<Message>) {
        while let Some(message) = messages.recv().await {
            self.show(&message).await;
        }
    }

    /// Without the program or a desktop, nothing happens.
    async fn show(&self, message: &Message) {
        let result = self.send(message).await;
        let had_failed = self.has_failed.swap(result.is_err(), Ordering::Relaxed);
        if let Err(error) = result
            && !had_failed
        {
            tracing::warn!("could not show a message on the desktop: {error}");
        }
    }

    async fn send(&self, message: &Message) -> io::Result<()> {
        let text = &message.text;
        if message.has_our_sounds
            && let Some(silent) = self.way.silent
        {
            let result = self.send_with(Some(silent), text).await;
            // An older program doesn't know this and shows nothing then.
            if result.is_ok() || is_too_late(&result) {
                return result;
            }
        }
        self.send_with(None, text).await
    }

    async fn send_with(&self, more: Option<&str>, text: &str) -> io::Result<()> {
        let mut command = Command::new(&self.program);
        command
            .args(self.way.options)
            .args(more)
            .args(["--", text])
            .stdin(Stdio::null());
        run(command, &self.env, self.patience).await
    }
}

/// Runs it with nothing else of the environment, and ends it if it takes too long.
pub(super) async fn run(
    mut command: Command,
    env: &[(&'static str, OsString)],
    patience: Duration,
) -> io::Result<()> {
    command
        .env_clear()
        .envs(env.iter().map(|(name, value)| (name, value)))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let status = timeout(patience, command.status()).await;
    let status = status.map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?;
    let program = command.as_std().get_program().display();
    let status = status.map_err(|error| {
        let text = format!("{program} didn't start: {error}");
        io::Error::new(error.kind(), text)
    })?;
    if status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!("{program} ended with {status}")))
}

fn is_too_late(result: &io::Result<()>) -> bool {
    let error = result.as_ref().err();
    error.is_some_and(|error| error.kind() == io::ErrorKind::TimedOut)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::time::Instant;

    use rustix::process::Pid;

    use super::*;
    use crate::family::Process;

    fn desktop(program: PathBuf) -> Desktop {
        let variable = |name: &str| match name {
            "DISPLAY" => Some(":7".into()),
            "PATH" => std::env::var_os("PATH"),
            "HOME" => None,
            other => Some(format!("the {other}").into()),
        };
        Desktop {
            way: LINUX,
            program,
            ..Desktop::of_system(variable)
        }
    }

    /// The text comes from Jira and GitHub.
    #[tokio::test]
    async fn on_macos_the_text_is_no_part_of_the_script() {
        let dir = tempfile::tempdir().expect("temp dir");
        let body = format!("printf '%s\\n' \"$@\" > '{}/args'", dir.path().display());
        let desktop = Desktop {
            way: MACOS,
            ..desktop(script(dir.path(), &body))
        };
        let message = Message {
            has_our_sounds: true,
            ..silent("\" & (do shell script \"touch x\")")
        };

        desktop.send(&message).await.expect("sent");

        let expected = [MACOS.options, &["--", &message.text, ""]].concat();
        assert_eq!(read(dir.path(), "args"), expected.join("\n"));
    }

    /// With a script that gives the text back, so that no test shows a message.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_program_of_macos_takes_the_text_as_it_is() {
        for text in ["--help", "-e", "\" & 1", "PAY-1: für 日本 👍"] {
            let mut command = std::process::Command::new(MACOS.program);
            let script = ["-e", "on run argv", "-e", "item 1 of argv", "-e", "end run"];
            let output = command.args(script).args(["--", text]).env_clear().output();
            let output = output.expect("should run").stdout;
            assert_eq!(String::from_utf8_lossy(&output), format!("{text}\n"));
        }
    }

    fn silent(text: &str) -> Message {
        Message {
            text: text.into(),
            has_our_sounds: false,
        }
    }

    fn script(folder: &Path, text: &str) -> PathBuf {
        let file = folder.join("program");
        fs::write(&file, format!("#!/bin/sh\n{text}\n")).expect("write");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("chmod");
        file
    }

    fn read(folder: &Path, name: &str) -> String {
        fs::read_to_string(folder.join(name)).expect("a file")
    }

    #[tokio::test]
    async fn the_program_gets_the_text_as_it_is_and_little_else() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = dir.path().display();
        let body = format!("printf '%s\\n' \"$@\" > '{folder}/args'; env > '{folder}/env'");
        let desktop = desktop(script(dir.path(), &body));

        desktop
            .send(&silent("--help; $(touch x) <b>PAY-1</b>"))
            .await
            .expect("sent");

        let expected = "--app-name=cruisectl\n--\n--help; $(touch x) <b>PAY-1</b>\n";
        assert_eq!(read(dir.path(), "args"), expected);
        let env = read(dir.path(), "env");
        let names = env.lines().filter_map(|line| line.split_once('='));
        // The shell adds some of its own.
        let names = names.map(|(name, _)| name);
        let mut names: Vec<_> = names
            .filter(|x| !["PWD", "SHLVL", "_"].contains(x))
            .collect();
        names.sort_unstable();
        let known = [
            "DBUS_SESSION_BUS_ADDRESS",
            "DISPLAY",
            "PATH",
            "WAYLAND_DISPLAY",
        ];
        assert_eq!(names, [&known[..], &["XDG_RUNTIME_DIR"]].concat());
    }

    #[tokio::test]
    async fn a_program_that_is_missing_fails_or_hangs_holds_up_nothing() {
        let missing = desktop("/no/such/program".into());
        assert!(missing.send(&silent("PAY-1")).await.is_err());
        missing.show(&silent("PAY-1")).await;

        let dir = tempfile::tempdir().expect("temp dir");
        let failing = desktop(script(dir.path(), "exit 1"));
        assert!(failing.send(&silent("PAY-1")).await.is_err());

        let hanging = Desktop {
            patience: Duration::from_millis(100),
            ..desktop(script(dir.path(), "exec sleep 60"))
        };
        let start = Instant::now();
        let error = hanging.send(&silent("PAY-1")).await.expect_err("no end");
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(30));
    }

    #[tokio::test]
    async fn the_desktop_makes_no_sound_of_its_own_beside_ours() {
        let message = Message {
            has_our_sounds: true,
            ..silent("PAY-1")
        };
        let hint = "--app-name=cruisectl --hint=boolean:suppress-sound:true -- PAY-1\n";
        // The second one is too old to know it, and the third one hangs.
        let old = format!("{hint}--app-name=cruisectl -- PAY-1\n");
        for (does, expected, is_shown) in [
            ("exit 0", hint, true),
            ("[ $# = 3 ]", old.as_str(), true),
            ("exec sleep 60", hint, false),
        ] {
            let dir = tempfile::tempdir().expect("temp dir");
            let args = dir.path().join("args");
            let body = format!("echo \"$@\" >> '{}'; {does}", args.display());
            let desktop = Desktop {
                patience: Duration::from_secs(2),
                ..desktop(script(dir.path(), &body))
            };

            let result = desktop.send(&message).await;

            assert_eq!(result.is_ok(), is_shown, "{does}");
            assert_eq!(read(dir.path(), "args"), expected, "{does}");
        }
    }

    #[tokio::test]
    async fn a_program_that_hangs_is_ended() {
        let dir = tempfile::tempdir().expect("temp dir");
        let pid = dir.path().join("pid");
        let body = format!("echo $$ > '{}'; exec sleep 60", pid.display());
        let hanging = Desktop {
            patience: Duration::from_secs(1),
            ..desktop(script(dir.path(), &body))
        };

        hanging.send(&silent("PAY-1")).await.expect_err("no end");

        let process = read(dir.path(), "pid").trim().parse().expect("a number");
        let process = Pid::from_raw(process).expect("an id");
        let gone = async {
            while Process::of(process).is_some() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let is_gone = timeout(Duration::from_secs(20), gone).await;
        is_gone.expect("it still runs");
    }
}
