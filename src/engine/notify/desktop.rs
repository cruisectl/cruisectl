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

const PROGRAM: &str = "notify-send";
/// What it needs to find the desktop. The rest of the environment can have secrets.
const VARIABLES: [&str; 6] = [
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
        Self {
            program: PROGRAM.into(),
            env: VARIABLES.into_iter().filter_map(set).collect(),
            patience: PATIENCE,
            has_failed: AtomicBool::new(false),
        }
    }

    /// One after the other, until nobody sends any more.
    pub async fn show_all(&self, mut messages: Receiver<String>) {
        while let Some(text) = messages.recv().await {
            self.show(&text).await;
        }
    }

    /// Without the program or a desktop, nothing happens.
    async fn show(&self, text: &str) {
        let result = self.send(text).await;
        let had_failed = self.has_failed.swap(result.is_err(), Ordering::Relaxed);
        if let Err(error) = result
            && !had_failed
        {
            tracing::warn!("could not show a message on the desktop: {error}");
        }
    }

    async fn send(&self, text: &str) -> io::Result<()> {
        let mut command = Command::new(&self.program);
        command
            .args(["--app-name=cruisectl", "--", text])
            .env_clear()
            .envs(self.env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let status = timeout(self.patience, command.status()).await;
        let status = status.map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
        if status.success() {
            return Ok(());
        }
        Err(io::Error::other(format!("{PROGRAM} ended with {status}")))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::time::Instant;

    use super::*;

    fn desktop(program: PathBuf) -> Desktop {
        let variable = |name: &str| match name {
            "DISPLAY" => Some(":7".into()),
            "PATH" => std::env::var_os("PATH"),
            "HOME" => None,
            other => Some(format!("the {other}").into()),
        };
        Desktop {
            program,
            ..Desktop::of_system(variable)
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
            .send("--help; $(touch x) <b>PAY-1</b>")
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
        assert!(missing.send("PAY-1").await.is_err());
        missing.show("PAY-1").await;

        let dir = tempfile::tempdir().expect("temp dir");
        let failing = desktop(script(dir.path(), "exit 1"));
        assert!(failing.send("PAY-1").await.is_err());

        let hanging = Desktop {
            patience: Duration::from_millis(100),
            ..desktop(script(dir.path(), "exec sleep 60"))
        };
        let start = Instant::now();
        let error = hanging.send("PAY-1").await.expect_err("no end");
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(30));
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

        hanging.send("PAY-1").await.expect_err("no end");

        let process = Path::new("/proc").join(read(dir.path(), "pid").trim());
        let gone = async {
            while process.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let is_gone = timeout(Duration::from_secs(20), gone).await;
        is_gone.expect("it still runs");
    }
}
