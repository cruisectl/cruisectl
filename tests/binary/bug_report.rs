//! The report about a problem: complete, without anything of the user, and without
//! changing a thing.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::SystemTime;

use cruisectl::paths::Profile;
use rustix::process::{Pid, Signal, kill_process};
use uuid::Uuid;

use super::home::{Home, until};
use super::restart::{When, old_engine};
use super::text;

/// Everything that must not be in a report has this in it.
const MARK: &str = "zqx";

/// All files with their size and when they were changed.
fn files(folder: &Path) -> BTreeMap<PathBuf, (u64, SystemTime)> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(folder).expect("should list") {
        let path = entry.expect("entry").path();
        let about = path.symlink_metadata().expect("metadata");
        if about.is_dir() {
            all.extend(files(&path));
        }
        all.insert(path, (about.len(), about.modified().expect("time")));
    }
    all
}

/// Runs the command with only these variables.
fn run(home: &Home, args: &[&str], more: &[(&str, &str)]) -> Output {
    Command::new(home.program())
        .args(args)
        .env_clear()
        .envs(home.env())
        .envs(more.iter().copied())
        .stdin(Stdio::null())
        .output()
        .expect("should run")
}

pub fn assert_line(report: &str, line: &str) {
    assert!(report.lines().any(|x| x == line), "{line}: {report}");
}

/// Settings that are fine, with a mark wherever they can hold a text.
fn marked_settings(home: &Home) -> String {
    let folder = home.path().join("zqx-folder");
    fs::create_dir_all(folder.join(".git")).expect("create");
    format!(
        r#"
[jira]
site = "zqx-site.atlassian.net"
email = "zqx-email@example.com"
board = 7779991
[github]
host = "zqx-host.ghe.com"
user = "zqx-user"
ai_reviewers = ["zqx-reviewer"]
[ai]
programs = ["claude:zqx-model"]
variables = ["ZQX_VARIABLE"]
[keys]
zqx_action = ["zqx"]
[[repos]]
path = "{folder}"
github = "zqx-owner/zqx-repo"
quick_environments = ["zqx-environment"]
jira_projects = ["ZQX"]
agents = ["claude:zqx-model"]
branch = "zqx/{{key}}"
test = "zqx-command"
pr_title = "zqx {{key}} {{title}}"
pr_template = "zqx.md"
review_column = "zqx-column"
most_lines = 17778
package_servers = ["zqx.example.com"]
local_port = 17779
[[repos]]
path = "{folder}-gone"
github = "zqx-owner/zqx-gone"
"#,
        folder = folder.display()
    )
}

/// A log, a database and a draft with marks. Returns the day of the log.
fn write_marked_data(home: &Home) -> String {
    let paths = home.paths(&Profile::parse("zqx-profile").expect("a name"));
    paths.create_dirs().expect("folders");
    let today = jiff::Timestamp::now().strftime("%Y-%m-%d").to_string();
    let log = format!(
        "{today}T09:00:00.000000Z  INFO src/engine/lifecycle.rs:5: engine 0.1.0 (zqx) started\n\
         {today}T10:00:00.000000Z  WARN src/jira/board.rs:17: zqx-message\n    \
         {today}T10:00:00.000000Z ERROR src/zqx.rs:18: zqx-forged\n\
         {today}T10:00:01.000000Z ERROR /home/zqx/work/zqx.rs:19: zqx-other\n\
         {today}T10:00:02.000000Z ERROR /home/zqx/.cargo/registry/src/i/h2-1.0.0/src/a.rs:20: x\n\
         {today}T10:00:03.000000Z  WARN zqx of an older version\n"
    );
    fs::write(paths.log_dir.join(format!("engine-{today}.log")), log).expect("write");
    fs::write(&paths.database, "zqx-database").expect("write");
    let crash = r#"{"at":"2026-12-27T10:00:00Z","version":"0.1.0","place":"zqx zqx.rs:5"}"#;
    fs::write(paths.data_dir.join("last-crash.json"), crash).expect("write");
    fs::create_dir_all(paths.data_dir.join("drafts")).expect("create");
    fs::write(paths.data_dir.join("drafts/zqx.md"), "zqx-draft").expect("write");
    today
}

/// Programs that print marks. Returns their folder.
fn write_marked_programs(home: &Home, saw: &Path) -> String {
    let programs = home.path().join("zqx-programs");
    fs::create_dir(&programs).expect("create");
    // Another program writes them: else a test that starts one right then could keep them
    // open, and nobody could run them.
    let write = r#"cd "$1" && for name in git gh claude copilot opencode; do
        printf '%s\n' '#!/bin/sh' "/usr/bin/env >>'$2'" \
            'echo zqx-output 1.2.3 zqx; echo zqx >&2' >"$name" && chmod 700 "$name" || exit
    done"#;
    let done = Command::new("/bin/sh")
        .args(["-c", write, "sh"])
        .args([&programs, saw])
        .status();
    assert!(done.expect("should run").success());
    programs.display().to_string()
}

#[test]
fn no_secret_gets_into_the_report() {
    let home = Home::new();
    home.write_settings("zqx-profile", &marked_settings(&home));
    let today = write_marked_data(&home);
    let saw = home.path().join("saw");
    let programs = write_marked_programs(&home, &saw);
    let variables = [
        ("CRUISECTL_JIRA_TOKEN", "zqx-jira-token"),
        ("CRUISECTL_GITHUB_TOKEN", "zqx-github-token"),
        ("PATH", &programs),
        ("TERM", "zqx-term"),
        ("TERM_PROGRAM", "zqx-program"),
        ("COLORTERM", "zqx-color"),
        ("LANG", "zqx.UTF-8"),
        ("TMUX", "/tmp/zqx"),
        ("SSH_CONNECTION", "zqx 1 zqx 2"),
        ("HTTPS_PROXY", "http://zqx:zqx@zqx.example.com"),
    ];

    let output = run(
        &home,
        &["bug-report", "--profile", "zqx-profile"],
        &variables,
    );

    let report = text(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let shown = report.clone() + &text(&output.stderr);
    assert!(!shown.to_lowercase().contains(MARK), "{shown}");
    assert!(!shown.contains("777"), "{shown}");
    assert!(
        !shown.contains(&home.path().display().to_string()),
        "{shown}"
    );
    // It has read all of it.
    assert_line(&report, "- Profile: one with a name");
    assert_line(&report, "- TERM: another one");
    assert_line(&report, "- UTF-8: yes");
    assert_line(&report, "- Jira: set up, with a board");
    assert_line(&report, "- Repos: 1");
    assert_line(&report, "- Repos of GitHub without their folder: 1");
    assert_line(&report, "- git: 1.2.3");
    assert_line(&report, "- CRUISECTL_JIRA_TOKEN: set");
    assert_line(&report, "- Database: the file isn't a database");
    for line in [
        "10:00 UTC, warning at src/jira/board.rs:17",
        "10:00 UTC, error at a place outside of cruisectl",
        "10:00 UTC, error at h2-1.0.0/src/a.rs:20",
    ] {
        let line = format!("- {today} {line}, from a version that isn't known");
        assert_line(&report, &line);
    }
    assert_line(&report, "- Lines that couldn't be read: 1");
    assert!(!report.contains(":18"), "{report}");
    // Nor do the programs get what they don't need.
    let saw = fs::read_to_string(saw).expect("they should have run");
    assert!(!saw.contains("-token"), "{saw}");
}

#[test]
fn nothing_is_started_or_changed() {
    let home = Home::new();
    home.write_settings("default", "mouse = false\n");
    let before = files(home.path());

    let output = home.run(&["bug-report"]);

    assert_eq!(output.status.code(), Some(0));
    assert_line(&text(&output.stdout), "- not running");
    assert_eq!(files(home.path()), before);
    assert!(home.running().is_empty());
}

#[test]
fn the_report_is_apart_from_what_to_do_with_it() {
    let output = Home::new().run(&["bug-report"]);

    let (report, notes) = (text(&output.stdout), text(&output.stderr));
    assert!(report.starts_with("# Bug report\n"), "{report}");
    assert!(!report.contains("https://"), "{report}");
    assert_eq!(
        notes,
        "\nNothing was sent. Look through the report, then paste it into a new issue:\n\
         https://github.com/cruisectl/cruisectl/issues/new/choose\n\
         Everybody can read issues. If it's about security, use the private form instead:\n\
         https://github.com/cruisectl/cruisectl/security/advisories/new\n"
    );
}

#[test]
fn it_works_without_a_home_folder() {
    // The system knows the folder of this user anyway, so only a profile that nobody has
    // keeps this away from the real settings and the real engine.
    let profile = Uuid::new_v4().simple().to_string();
    let output = Command::new(env!("CARGO_BIN_EXE_cruisectl"))
        .args(["bug-report", "--profile", &profile])
        .env_clear()
        .env("HOME", "")
        .stdin(Stdio::null())
        .output()
        .expect("should run");

    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert!(text(&output.stdout).contains("## Settings\n"));
}

/// They lead groups of their own, so the terminal doesn't reach them.
#[test]
fn whoever_stops_it_stops_the_programs_too() {
    for signal in [Signal::INT, Signal::TERM, Signal::HUP] {
        let home = Home::new();
        let programs = home.path().join("programs");
        fs::create_dir(&programs).expect("create");
        let write = "printf '%s\\n' '#!/bin/sh' 'sleep 1000' >\"$1\" && chmod 700 \"$1\"";
        let done = Command::new("/bin/sh")
            .args(["-c", write, "sh"])
            .arg(programs.join("git"))
            .status();
        assert!(done.expect("should run").success());
        let path = format!("{}:/usr/bin:/bin", programs.display());
        let mut child = Command::new(home.program())
            .arg("bug-report")
            .env_clear()
            .envs(home.env())
            .env("PATH", path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("should start");
        // The report, the script and what it runs. Others may be there for a moment.
        until("the program hangs", || home.has_running("sleep\x001000\0"));

        let id = Pid::from_child(&child);
        kill_process(id, signal).expect("should get it");

        let status = child.wait().expect("should end");
        assert_eq!(status.signal(), Some(signal.as_raw()));
        until("the program is gone", || {
            !home.has_running("sleep\x001000\0")
        });
    }
}

#[test]
fn it_works_beside_a_running_engine() {
    let home = Home::new();
    let ui = home.open(&["--demo"]);
    ui.wait_for(&["DEMO", "PAY-155"]);
    let engine = home.engine();

    let output = home.run(&["bug-report", "--demo"]);

    let report = text(&output.stdout);
    assert_line(&report, "- Profile: the demo");
    assert_line(&report, "- State: running");
    assert_line(
        &report,
        &format!("- Version: {}", env!("CARGO_PKG_VERSION")),
    );
    let stories = report.lines().find(|line| line.starts_with("- Stories: "));
    assert!(
        stories.is_some_and(|line| line != "- Stories: 0"),
        "{report}"
    );
    assert!(report.contains("- Database: version "), "{report}");
    assert!(!report.contains("PAY"), "{report}");
    // It understands what the engine has really written.
    assert_line(&report, "- none in the last two files of the log");
    // Also which build it is, so an error of it needs no version.
    let folder = home.paths(&Profile::demo()).log_dir;
    let log = fs::read_dir(folder).expect("list").next();
    let log = log.expect("a log").expect("a file").path();
    let mut log = fs::File::options().append(true).open(log).expect("open");
    writeln!(log, "2026-12-01T10:20:00Z ERROR src/a.rs:1: x").expect("write");
    let report = text(&home.run(&["bug-report", "--demo"]).stdout);
    assert_line(&report, "- 2026-12-01 10:20 UTC, error at src/a.rs:1");
    assert_eq!(home.engine(), engine, "it goes on");
    ui.quit();
}

#[test]
fn it_works_with_an_engine_of_another_version() {
    let home = Home::new();
    let engine = old_engine(&home.paths(&Profile::demo()), When::Untold);

    let output = home.run(&["bug-report", "--demo"]);

    let report = text(&output.stdout);
    assert_line(&report, "- State: running");
    assert_line(&report, "- Version: 0.0.9");
    assert!(
        report.contains("- Protocol: 0, but this cruisectl speaks "),
        "{report}"
    );
    assert_line(&report, "- Running sessions: 1");
    engine.join().expect("the client should leave");
}
