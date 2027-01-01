//! The programs that cruisectl starts, and the logins it could find.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::runtime::Builder;
use tokio::sync::oneshot;
use tokio::time::{Instant, timeout, timeout_at};

use super::{Part, Sources, Started, Words};
use crate::agent::{agent_programs, has_login};
use crate::ai::{Environment, Program, Version, version_question};
use crate::pandoc::PandocVersion;
use crate::paths::find_bwrap;
use crate::pty::watch_exit;
use crate::secrets::{from_env, variable};
use crate::service::Service;

pub(super) const TITLE: &str = "Programs and logins";
/// For all of them together, since they run at the same time.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long a killed program may take to disappear.
const LAST_WAIT: Duration = Duration::from_secs(1);
/// A program that writes without an end stops at this.
const MOST_OUTPUT: u64 = 64 * 1024;
/// What every user of cruisectl may need, beside the AI programs.
const TOOLS: [&str; 4] = ["git", "gh", "bwrap", PANDOC];
const PANDOC: &str = "pandoc";

pub(super) fn part(sources: &Sources) -> Part {
    part_within(PATIENCE, sources)
}

fn part_within(patience: Duration, sources: &Sources) -> Part {
    let mut part = Part::new(TITLE);
    let path = (sources.variables)("PATH").unwrap_or_default();
    let environment = Environment::of_this_process();
    let names = || TOOLS.into_iter().chain(Program::ALL.map(Program::command));
    let commands = names().map(|name| {
        let program = match name {
            // Only there does cruisectl look for it.
            "bwrap" => find_bwrap(),
            name => find(&path, name),
        };
        program.map(|program| (name, question(&program, name, &environment)))
    });
    let commands = commands.collect();
    match Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => {
            let answers = runtime.block_on(ask_all(
                Instant::now() + patience,
                &sources.started,
                commands,
            ));
            for (name, answer) in names().zip(answers) {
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
    for program in agent_programs() {
        let login = match &sources.paths {
            Ok(paths) => has_login(&paths.data_dir, program)
                .map_or_else(|error| Words::unread(error.kind()), Words::yes_or_no),
            Err(_) => "couldn't be read: there is no home folder".into(),
        };
        let name = program.command();
        let line = Words::of(&[&"Login of ", &name, &" for agents: ", &login]);
        part.lines.push(line);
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

async fn ask_all(
    end: Instant,
    started: &Started,
    commands: Vec<Option<(&'static str, Command)>>,
) -> Vec<Words> {
    let asked = commands.into_iter().map(|command| {
        let started = started.clone();
        tokio::spawn(async move {
            match command {
                Some((name, command)) => ask(end, &started, name, command).await,
                None => "not found".into(),
            }
        })
    });
    let asked: Vec<_> = asked.collect();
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

/// The question which version it is, without what the program doesn't need to know.
fn question(program: &Path, name: &str, environment: &Environment) -> Command {
    let mut command = Command::new(program);
    if let Some(program) = Program::named(name) {
        let (arguments, variables) = version_question(program, environment);
        command.args(arguments).env_clear().envs(variables);
    } else {
        command.arg("--version").env("GH_NO_UPDATE_NOTIFIER", "1");
        for service in [Service::Jira, Service::Github] {
            command.env_remove(variable(service));
        }
    }
    command
}

async fn ask(end: Instant, started: &Started, name: &str, mut command: Command) -> Words {
    command.current_dir("/").kill_on_drop(true);
    command.stdin(Stdio::null()).stderr(Stdio::null());
    command.stdout(Stdio::piped());
    let (mut child, group) = match started.start(&mut command) {
        Ok(started) => started,
        Err(error) => return Words::of(&[&"there, but it didn't start: ", &error.kind()]),
    };
    let (sender, exited) = oneshot::channel();
    // Without this, it is ended at once, but only after it has closed its output.
    let _ = watch_exit(group, move || {
        let _ = sender.send(());
    });
    let mut text = Vec::new();
    let mut is_late = false;
    if let Some(output) = child.stdout.take() {
        let mut output = output.take(MOST_OUTPUT);
        let read = timeout_at(end, output.read_to_end(&mut text));
        // What came before counts: a child of it can keep the output open.
        is_late = read.await.is_err();
    }
    let _ = timeout_at(end, exited).await;
    started.end(group);
    let _ = timeout(LAST_WAIT, child.wait()).await;
    let text = String::from_utf8_lossy(&text);
    let version = if name == PANDOC {
        // It has two to four numbers.
        PandocVersion::read(&text).map(|version| Words::of(&[&version]))
    } else {
        Version::find_exact(&text).map(|version| Words::of(&[&version]))
    };
    match version {
        Some(version) => version,
        None if is_late => "there, but it didn't answer in time".into(),
        None => "there, but it didn't tell its version".into(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Instant;

    use rustix::process::{Pid, test_kill_process};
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
        program(&folder, "pandoc", "echo pandoc 2.17.1.1; echo secret");
        program(&folder, "claude", "echo secret");
        program(&folder, "copilot", "echo $1 1.0.0 $PWD >&2");
        program(&folder, "opencode", "[ \"$PWD\" = / ] && echo 1.2.3");
        fs::write(folder.path().join("gh"), "not a program").expect("write");

        let lines = lines(LONG, &folder, &[]);

        assert_eq!(
            lines[..2],
            ["git: 2.43.0".to_string(), "gh: not found".to_string()]
        );
        assert!(lines[2].starts_with("bwrap: "), "{lines:?}");
        assert_eq!(
            lines[3..9],
            [
                "pandoc: 2.17.1.1".to_string(),
                "claude: there, but it didn't tell its version".to_string(),
                "copilot: there, but it didn't tell its version".to_string(),
                "opencode: 1.2.3".to_string(),
                "codex: not found".to_string(),
                "agy: not found".to_string(),
            ]
        );
    }

    /// Such as from a script around it that says which proxy it uses.
    #[test]
    fn an_address_is_no_version() {
        let folder = TempDir::new().expect("temp dir");
        program(
            &folder,
            "git",
            "echo 'proxy 10.20.30.40:80'; echo 'git version 2.4.1.'",
        );
        program(&folder, "gh", "echo 'gh 2.4.2 by 10.20.30.40'");
        program(&folder, "claude", "echo 10.20.30.40");

        let lines = lines(LONG, &folder, &[]);

        assert_eq!(lines[0], "git: 2.4.1");
        assert_eq!(lines[1], "gh: 2.4.2");
        assert_eq!(lines[4], "claude: there, but it didn't tell its version");
    }

    /// As everywhere else, so that none looks for an update or writes a log.
    #[test]
    fn programs_of_agents_get_what_keeps_them_quiet() {
        let folder = TempDir::new().expect("temp dir");
        for name in ["gh", "claude", "copilot", "opencode", "codex", "agy"] {
            let file = folder.path().join(format!("{name}.saw"));
            let script = format!("(echo \"$@\"; /usr/bin/env) >'{}'", file.display());
            program(&folder, name, &script);
        }

        lines(LONG, &folder, &[]);

        let saw = |name: &str, what: &[&str]| {
            let file = folder.path().join(format!("{name}.saw"));
            let text = fs::read_to_string(file).expect("it should have run");
            for what in what {
                assert!(text.contains(what), "{name}, {what}: {text}");
            }
            // Cargo sets this for tests, and nobody has said that they may see it.
            let sees_all = text.contains("CARGO_PKG_NAME=");
            assert_eq!(sees_all, name == "gh", "{name}: {text}");
        };
        saw("gh", &["GH_NO_UPDATE_NOTIFIER=1"]);
        saw(
            "claude",
            &["--safe-mode", " --version\n", "DISABLE_AUTOUPDATER=1"],
        );
        let options = ["--no-auto-update", "--log-level=none", " --version\n"];
        saw("copilot", &options);
        saw(
            "opencode",
            &["--version\n", "OPENCODE_DISABLE_AUTOUPDATE=1"],
        );
        saw("codex", &["--version\n", "RUST_LOG=off"]);
        saw("agy", &["--version\n", "AGY_CLI_DISABLE_AUTO_UPDATE=true"]);
    }

    #[test]
    fn a_program_can_finish_what_it_does_after_its_answer() {
        let folder = TempDir::new().expect("temp dir");
        let done = folder.path().join("done");
        let script = "echo 1.2.3; exec >/dev/null; sleep 0.3; echo >";
        program(&folder, "git", &format!("{script}'{}'", done.display()));

        assert_eq!(lines(LONG, &folder, &[])[0], "git: 1.2.3");
        assert!(done.exists());
    }

    #[test]
    fn a_child_that_a_program_leaves_behind_is_ended() {
        let folder = TempDir::new().expect("temp dir");
        let pid = folder.path().join("pid");
        let script = "echo 1.2.3; sleep 1000 >/dev/null & echo $! >";
        program(&folder, "git", &format!("{script}'{}'", pid.display()));

        assert_eq!(lines(LONG, &folder, &[])[0], "git: 1.2.3");
        wait_until_gone(&pid);
    }

    /// It would depend on the folder that the user is in.
    #[test]
    fn a_folder_that_is_not_a_whole_path_is_left_out() {
        let folder = "crates/services/src/ai/tests";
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
        assert_eq!(lines[4], "claude: 1.2.3");
        assert_eq!(lines[5], "copilot: there, but it didn't answer in time");
        assert_eq!(lines[6], "opencode: there, but it didn't tell its version");
        wait_until_gone(&pid);
    }

    /// Looks for the process whose number is in this file.
    fn wait_until_gone(file: &Path) {
        let pid = fs::read_to_string(file).expect("it should have started");
        let child = Pid::from_raw(pid.trim().parse().expect("a number")).expect("a pid");
        let end = Instant::now() + LONG;
        while test_kill_process(child).is_ok() {
            assert!(Instant::now() < end, "it should be gone");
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
            lines[9..],
            [
                "CRUISECTL_JIRA_TOKEN: set",
                "CRUISECTL_GITHUB_TOKEN: not set",
                "Keyring: not asked",
                "Login of claude for agents: yes",
                "Login of copilot for agents: no",
                "Login of opencode for agents: couldn't be read: not a directory",
                "Login of codex for agents: no",
                "Login of agy for agents: no",
            ]
        );
    }
}
