//! The programs that cruisectl starts, and the logins it could find.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process_group};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::runtime::Builder;
use tokio::time::{Instant, timeout, timeout_at};

use super::{Part, Sources, Words};
use crate::agent::has_login;
use crate::ai::{Program, Version};
use crate::cli::Service;
use crate::pty::find_bwrap;
use crate::secrets::{from_env, variable};

pub(super) const TITLE: &str = "Programs and logins";
/// For all of them together, since they run at the same time.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long a killed program may take to disappear.
const LAST_WAIT: Duration = Duration::from_secs(1);
/// A program that writes without an end stops at this.
const MOST_OUTPUT: u64 = 64 * 1024;
const NAMES: [&str; 6] = ["git", "gh", "bwrap", "claude", "copilot", "opencode"];
/// Those that can work by themselves, which use a login of their own.
const LOGINS: [(&str, Program); 2] = [
    ("Login of claude for agents", Program::Claude),
    ("Login of opencode for agents", Program::OpenCode),
];

pub(super) fn part(sources: &Sources) -> Part {
    part_within(PATIENCE, sources)
}

fn part_within(patience: Duration, sources: &Sources) -> Part {
    let mut part = Part::new(TITLE);
    let path = (sources.variables)("PATH").unwrap_or_default();
    let programs = NAMES.map(|name| match name {
        // Only there does cruisectl look for it.
        "bwrap" => find_bwrap(),
        name => find(&path, name),
    });
    match Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => {
            let answers = runtime.block_on(ask_all(Instant::now() + patience, programs));
            for (name, answer) in NAMES.into_iter().zip(answers) {
                part.say(name, answer);
            }
        }
        Err(error) => part.lines.push(Words::unread(error.kind())),
    }
    for service in [Service::Jira, Service::Github] {
        let is_set = from_env(service, &*sources.variables).is_some();
        part.say(variable(service), if is_set { "set" } else { "not set" });
    }
    // One that is locked would ask the user or hang, and may be the very problem.
    part.say("Keyring", "not asked");
    for (title, program) in LOGINS {
        let login = match &sources.paths {
            Ok(paths) => has_login(&paths.data_dir, program)
                .map_or_else(|error| Words::unread(error.kind()), Words::yes_or_no),
            Err(_) => "couldn't be read: there is no home folder".into(),
        };
        part.say(title, login);
    }
    part
}

/// The first one with this name that can be run. Parts of `PATH` that aren't whole
/// would depend on the folder that the user is in.
fn find(path: &str, name: &str) -> Option<PathBuf> {
    let folders = std::env::split_paths(path).filter(|folder| folder.is_absolute());
    let mut files = folders.map(|folder| folder.join(name));
    files.find(|file| {
        let about = file.metadata();
        about.is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
    })
}

async fn ask_all<const N: usize>(end: Instant, programs: [Option<PathBuf>; N]) -> Vec<Words> {
    let asked = programs.map(|program| {
        tokio::spawn(async move {
            match program {
                Some(program) => ask(end, &program).await,
                None => "not found".into(),
            }
        })
    });
    let mut answers = Vec::new();
    for answer in asked {
        answers.push(
            answer
                .await
                .unwrap_or_else(|_| "something went wrong".into()),
        );
    }
    answers
}

async fn ask(end: Instant, program: &Path) -> Words {
    let mut command = Command::new(program);
    // It leads a group, so that it can be ended with its children.
    command.arg("--version").current_dir("/").process_group(0);
    command.stdin(Stdio::null()).stderr(Stdio::null());
    command.stdout(Stdio::piped()).kill_on_drop(true);
    for service in [Service::Jira, Service::Github] {
        command.env_remove(variable(service));
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => return Words::of(&[&"there, but it didn't start: ", &error.kind()]),
    };
    let mut text = Vec::new();
    let mut is_late = false;
    if let Some(output) = child.stdout.take() {
        let mut output = output.take(MOST_OUTPUT);
        let read = timeout_at(end, output.read_to_end(&mut text));
        // What came before counts: a child of it can keep the output open.
        is_late = read.await.is_err();
    }
    if is_late || timeout_at(end, child.wait()).await.is_err() {
        // Nobody has waited for it, so the number still is its own.
        let id = child.id().and_then(|id| i32::try_from(id).ok());
        if let Some(group) = id.and_then(Pid::from_raw) {
            let _ = kill_process_group(group, Signal::KILL);
        }
        let _ = timeout(LAST_WAIT, child.wait()).await;
    }
    match Version::find(&String::from_utf8_lossy(&text)) {
        Some(version) => Words::of(&[&version]),
        None if is_late => "there, but it didn't answer in time".into(),
        None => "there, but it didn't tell its version".into(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Instant;

    use rustix::process::test_kill_process;
    use tempfile::TempDir;

    use super::super::tests::{program, sources_with};
    use super::*;

    const LONG: Duration = Duration::from_secs(30);

    fn lines(patience: Duration, folder: &TempDir, more: &[(&str, &str)]) -> Vec<String> {
        // One that isn't a whole path would depend on where the user is.
        let path = format!(".:{}", folder.path().display());
        let mut variables = vec![("PATH", path.as_str())];
        variables.extend(more);
        let part = part_within(patience, &sources_with(&variables));
        part.lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn programs_are_shown_with_their_versions() {
        let folder = TempDir::new().expect("temp dir");
        program(&folder, "git", "echo git secret version 2.43.0 secret");
        program(&folder, "claude", "echo secret");
        program(&folder, "copilot", "echo $1 1.0.0 $PWD >&2");
        program(
            &folder,
            "opencode",
            "[ \"$1 $PWD\" = '--version /' ] && echo 1.2.3",
        );
        fs::write(folder.path().join("gh"), "not a program").expect("write");

        let lines = lines(LONG, &folder, &[]);

        assert_eq!(
            lines[..2],
            ["git: 2.43.0".to_string(), "gh: not found".to_string()]
        );
        assert!(lines[2].starts_with("bwrap: "), "{lines:?}");
        assert_eq!(
            lines[3..6],
            [
                "claude: there, but it didn't tell its version".to_string(),
                "copilot: there, but it didn't tell its version".to_string(),
                "opencode: 1.2.3".to_string(),
            ]
        );
    }

    /// It would depend on the folder that the user is in.
    #[test]
    fn a_folder_that_is_not_a_whole_path_is_left_out() {
        let folder = "src/ai/tests";
        let whole = std::env::current_dir().expect("a folder").join(folder);
        let path = format!("{folder}:{}", whole.display());

        assert_eq!(find(&path, "fake.sh"), Some(whole.join("fake.sh")));
        assert_eq!(find(folder, "fake.sh"), None);
    }

    /// The numbers count, not that a child of it goes on.
    #[test]
    fn a_program_that_hangs_holds_up_nothing() {
        let folder = TempDir::new().expect("temp dir");
        program(&folder, "git", "sleep 1000");
        program(&folder, "claude", "echo 1.2.3; sleep 1000 & exit");
        program(&folder, "opencode", "exec yes secret");
        let pid = folder.path().join("pid");
        let script = format!("sleep 1000 & echo $! >'{}'; wait", pid.display());
        program(&folder, "copilot", &script);
        let start = Instant::now();

        let lines = lines(Duration::from_secs(1), &folder, &[]);

        assert!(start.elapsed() < Duration::from_secs(20));
        assert_eq!(lines[0], "git: there, but it didn't answer in time");
        assert_eq!(lines[3], "claude: 1.2.3");
        assert_eq!(lines[4], "copilot: there, but it didn't answer in time");
        assert_eq!(lines[5], "opencode: there, but it didn't tell its version");
        let pid = fs::read_to_string(pid).expect("it should have started");
        let child = Pid::from_raw(pid.trim().parse().expect("a number")).expect("a pid");
        let end = Instant::now() + LONG;
        while test_kill_process(child).is_ok() {
            assert!(Instant::now() < end, "it should be gone with its children");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn logins_are_only_there_or_not() {
        let folder = TempDir::new().expect("temp dir");
        let mut sources = sources_with(&[("CRUISECTL_JIRA_TOKEN", "secret")]);
        let paths = super::super::tests::paths(folder.path());
        let login = paths.data_dir.join("agent-homes/claude/login");
        fs::create_dir_all(&login).expect("create");
        fs::write(login.join(".credentials.json"), "secret").expect("write");
        let broken = paths.data_dir.join("agent-homes/opencode");
        fs::write(broken, "a file in the way").expect("write");
        sources.paths = Ok(paths);

        let part = part_within(LONG, &sources);

        let lines: Vec<_> = part.lines.iter().map(ToString::to_string).collect();
        assert_eq!(
            lines[6..],
            [
                "CRUISECTL_JIRA_TOKEN: set",
                "CRUISECTL_GITHUB_TOKEN: not set",
                "Keyring: not asked",
                "Login of claude for agents: yes",
                "Login of opencode for agents: couldn't be read: not a directory",
            ]
        );
    }
}
