use std::fs::{self, File};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::{Command, Stdio};

use tempfile::TempDir;
use uuid::Uuid;

use super::*;
use crate::engine::blocking::tests::hang;
use crate::paths::Folders;

/// Sources of a computer without any files.
pub(super) fn sources_with(variables: &[(&str, &str)]) -> Sources {
    let text = |(name, value): &(&str, &str)| ((*name).to_string(), (*value).to_string());
    let variables: Vec<_> = variables.iter().map(text).collect();
    let find = move |name: &str| {
        let mut all = variables.iter();
        all.find(|(set, _)| set == name)
            .map(|(_, value)| value.clone())
    };
    Sources {
        profile: Profile::default(),
        paths: Err(PathError::NoHome),
        home: None,
        variables: Arc::new(find),
        system: vec!["/missing".into()],
        kernel: "/missing".into(),
        size: None,
        started: Started::default(),
    }
}

fn whole(sources: &Sources) -> String {
    report(sources).expect("nobody stopped it")
}

pub(super) fn paths(home: &Path) -> Paths {
    let folders = Folders {
        config: home.join("config"),
        data: home.join("data"),
        runtime: None,
        temp: home.to_path_buf(),
    };
    Paths::in_folders(&folders, 501, &Profile::default())
}

pub(super) fn write(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().expect("a folder")).expect("create");
    fs::write(file, text).expect("write");
}

/// A script in this folder. Another program writes it: if this one did, a test that
/// starts a program right then could keep it open, and nobody could run it.
pub(super) fn program(folder: &TempDir, name: &str, script: &str) {
    let done = Command::new("/bin/sh")
        .args([
            "-c",
            "printf '#!/bin/sh\\n%s\\n' \"$2\" >\"$1\" && chmod 700 \"$1\"",
            "sh",
        ])
        .arg(folder.path().join(name))
        .arg(script)
        .stdin(Stdio::null())
        .status();
    assert!(done.expect("should run").success());
}

const PARTS: [&str; 9] = [
    "cruisectl",
    "System",
    "Terminal",
    "Programs and logins",
    "Settings",
    "Engine",
    "Data",
    "Last crash of the window",
    "Last errors of the engine",
];

fn titles(report: &str) -> Vec<&str> {
    let lines = report.lines();
    lines.filter_map(|line| line.strip_prefix("## ")).collect()
}

/// The lines below this title.
fn below<'a>(report: &'a str, title: &str) -> &'a str {
    let (_, rest) = report
        .split_once(&format!("## {title}\n\n"))
        .unwrap_or_else(|| panic!("{title}: {report}"));
    rest.split("\n\n## ").next().expect("a part").trim_end()
}

#[test]
fn every_part_that_fails_is_named_and_the_rest_stays() {
    let folder = TempDir::new().expect("temp dir");
    let paths = paths(folder.path());
    fs::create_dir_all(&paths.config_file).expect("create");
    write(&paths.log_dir, "a file in the way");
    write(&paths.database, "damaged");
    fs::create_dir(paths.data_dir.join("last-crash.json")).expect("create");
    let lock = File::create(&paths.lock).expect("create");
    lock.try_lock().expect("free");
    let socket = folder.path().join("s");
    let _listens = UnixListener::bind(&socket).expect("bind");
    let place = format!("{}\n{}\n", Uuid::new_v4(), socket.display());
    fs::write(&paths.lock, place).expect("write");
    let programs = TempDir::new().expect("temp dir");
    program(&programs, "git", "sleep 1000");
    let path = programs.path().display().to_string();
    let mut sources = sources_with(&[("PATH", &path)]);
    sources.paths = Ok(paths);

    let report = whole(&sources);

    assert_eq!(titles(&report), PARTS);
    let cases = [
        ("System", "- System: couldn't be read: entity not found"),
        ("Terminal", "- TERM: not set"),
        (
            "Programs and logins",
            "- git: there, but it didn't answer in time",
        ),
        ("Settings", "- couldn't be read: is a directory"),
        ("Engine", "- running, but it didn't answer in time"),
        ("Data", "- Database: the file isn't a database"),
        (
            "Last crash of the window",
            "- couldn't be read: is a directory",
        ),
        (
            "Last errors of the engine",
            "- couldn't be read: not a directory",
        ),
    ];
    for (title, line) in cases {
        let part = below(&report, title);
        assert!(part.lines().any(|x| x == line), "{line}: {part}");
    }
}

#[test]
fn without_a_home_folder_the_rest_stays() {
    let report = whole(&sources_with(&[("TERM", "xterm")]));

    assert_eq!(titles(&report), PARTS);
    for title in PARTS.into_iter().skip(4) {
        let line = "- couldn't be read: there is no home folder";
        assert_eq!(below(&report, title), line);
    }
    assert!(report.contains("- TERM: xterm\n"), "{report}");
}

/// Such as a part that reads from a disk that is gone.
#[test]
fn a_part_that_hangs_or_crashes_is_named() {
    let folder = TempDir::new().expect("temp dir");
    let mut sources = sources_with(&[]);
    let paths = paths(folder.path());
    fs::create_dir_all(paths.config_file.parent().expect("a folder")).expect("create");
    hang(&paths.config_file);
    sources.paths = Ok(paths);

    let report = report_within(Duration::from_secs(4), &sources).expect("not stopped");

    assert_eq!(titles(&report), PARTS);
    let line = "- couldn't be read: there was no answer in time";
    assert_eq!(below(&report, "Settings"), line);
    assert_eq!(below(&report, "Data"), "- Database: there is none yet");

    let crashes = look("Data", &sources, |_| {
        std::panic::resume_unwind(Box::new("secret"))
    });
    let part = crashes.end(Instant::now() + Duration::from_secs(30));
    let line = "\n## Data\n\n- couldn't be read: something went wrong in cruisectl\n";
    assert_eq!(part.to_string(), line);
}

/// What a program that was ended would have said is missing in it.
#[test]
fn a_report_that_was_stopped_is_none() {
    let sources = sources_with(&[]);
    sources.started.end_all();

    assert_eq!(report(&sources), None);
}

/// Not even one that comes to life after everybody has stopped waiting for it.
#[tokio::test]
async fn once_the_report_is_done_no_program_starts() {
    let sources = sources_with(&[]);

    report_within(Duration::ZERO, &sources);

    let late = sources
        .started
        .start(&mut tokio::process::Command::new("/bin/true"));
    let error = late.expect_err("should be refused");
    assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
}

/// The hook is for the whole process, so it gets one of its own.
#[test]
#[ignore = "started by the next test, in a process of its own"]
#[expect(clippy::panic, reason = "this is what it is about")]
fn report_that_crashes() {
    hide_crashes();
    let part = look("Data", &sources_with(&[]), |_| panic!("secret"));
    print!("{}", part.end(Instant::now() + Duration::from_secs(30)));
}

/// The message could quote anything, and somebody may copy all that the terminal shows.
#[test]
fn a_crash_says_only_where_it_was() {
    let test = "problem::tests::report_that_crashes";
    let output = Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", test, "--ignored", "--nocapture"])
        .output()
        .expect("should run");

    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    let line = "- couldn't be read: something went wrong in cruisectl at src/problem/tests.rs:";
    assert!(said.contains(line), "{said}");
    let all = said + &String::from_utf8_lossy(&output.stderr);
    assert!(!all.contains("secret"), "{all}");
}

#[test]
fn a_profile_with_a_name_is_not_named() {
    let of = |profile| {
        let sources = Sources {
            profile,
            ..sources_with(&[])
        };
        below(&whole(&sources), "cruisectl").to_string()
    };
    let version = VERSION;
    let expected = |name| format!("- Version: {version}\n- Profile: {name}");
    assert_eq!(of(Profile::default()), expected("the usual one"));
    assert_eq!(of(Profile::demo()), expected("the demo"));
    let secret = Profile::parse("secret").expect("a name");
    assert_eq!(of(secret), expected("one with a name"));
}
