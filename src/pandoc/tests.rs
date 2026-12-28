use std::fs;

use tempfile::TempDir;

use super::*;

/// A made-up Pandoc, which does what this script says.
pub(crate) struct Fake {
    folder: TempDir,
}

impl Fake {
    pub fn new(script: &str) -> Self {
        let folder = TempDir::new().expect("a folder");
        // Written by another program: a test beside this one can start a program while we
        // write, and as long as that has our file open, nobody can run it.
        let written = Command::new("/bin/sh")
            .args([
                "-c",
                "printf '%s' \"$1\" > \"$2\" && chmod 755 \"$2\"",
                "sh",
            ])
            .arg(format!("#!/bin/sh\n{script}\n"))
            .arg(folder.path().join("pandoc"))
            .status();
        assert!(written.expect("a shell").success());
        Self { folder }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).expect("a file of the program")
    }

    /// `$HOME` is the folder of the program, so that it can leave notes there.
    pub fn pandoc(&self) -> Pandoc {
        let folder = self.folder.path().as_os_str().to_owned();
        let mut path = folder.clone();
        path.push(":/usr/bin:/bin");
        Pandoc::of_system(move |name| match name {
            "PATH" => Some(path.clone()),
            "HOME" => Some(folder.clone()),
            "XDG_DATA_HOME" => None,
            _ => Some("secret".into()),
        })
    }

    fn make(&self) -> Result<PandocFile, PandocError> {
        self.pandoc().powerpoint("# Sprint 42\n".into(), None)
    }
}

/// How the archive begins, as `printf` writes it.
pub(crate) const MADE: &str = r"printf 'PK\003\004slides'";

#[track_caller]
fn why(result: Result<PandocFile, PandocError>) -> String {
    result.expect_err("no file").to_string()
}

#[test]
fn it_gets_the_slides_and_gives_the_file() {
    let fake = Fake::new(&format!(
        "cat > \"$HOME/slides\"\necho \"$@\" > \"$HOME/arguments\"\n{MADE}"
    ));
    let made = fake.make().expect("a file");
    assert_eq!(made.bytes, b"PK\x03\x04slides");
    assert_eq!(made.missing_layouts, [""; 0]);
    assert_eq!(fake.read("slides"), "# Sprint 42\n");
    let expected = "--from=markdown-raw_html-raw_attribute --to=pptx --output=-\n";
    assert_eq!(fake.read("arguments"), expected);
}

/// The slides come from Jira, and Pandoc could load other files from where it runs.
#[test]
fn pandoc_gets_no_token() {
    let fake = Fake::new(&format!("env > \"$HOME/env\"\npwd > \"$HOME/pwd\"\n{MADE}"));
    fake.make().expect("a file");
    let variables = fake.read("env");
    let names = variables.lines().filter_map(|line| line.split_once('='));
    let mut names: Vec<_> = names.map(|(name, _)| name).collect();
    // The shell adds these to its own.
    names.retain(|name| !["PWD", "OLDPWD", "SHLVL", "_"].contains(name));
    names.sort_unstable();
    assert_eq!(names, ["HOME", "LC_ALL", "PATH"]);
    // It can't read the name of a picture such as "Übersicht.png" without that.
    assert!(variables.contains("LC_ALL=C.UTF-8\n"), "{variables}");
    assert_eq!(fake.read("pwd"), "/\n");
}

#[test]
fn without_pandoc_there_is_a_reason_of_its_own() {
    let empty = TempDir::new().expect("a folder");
    let path = empty.path().as_os_str().to_owned();
    let pandoc = Pandoc::of_system(move |name| (name == "PATH").then(|| path.clone()));
    let made = pandoc.powerpoint("# A\n".into(), None);
    assert_eq!(made, Err(PandocError::NotInstalled));
    let nowhere = Pandoc::of_system(|_| None).powerpoint("# A\n".into(), None);
    assert_eq!(nowhere, Err(PandocError::NotInstalled));
}

/// Whoever starts cruisectl in a strange folder must not run a program from there.
#[test]
fn a_relative_folder_in_the_path_does_not_count() {
    let fake = Fake::new(MADE);
    let here = std::env::current_dir().expect("a folder");
    let up = "../".repeat(here.components().count());
    let folder = fake.folder.path().strip_prefix("/").expect("a whole path");
    let relative = Path::new(&up).join(folder);
    assert!(relative.join(COMMAND).is_file());
    let pandoc = Pandoc::of_system(|name| (name == "PATH").then(|| relative.clone().into()));
    assert_eq!(pandoc.program(), None);
}

#[test]
fn a_file_that_nobody_can_run_does_not_count() {
    let fake = Fake::new(MADE);
    let folder = fake.folder.path();
    let pandoc = Pandoc::of_system(|name| (name == "PATH").then(|| folder.into()));
    assert_eq!(pandoc.program(), Some(fake.path(COMMAND)));
    fs::set_permissions(fake.path(COMMAND), fs::Permissions::from_mode(0o644)).expect("closed");
    assert_eq!(pandoc.program(), None);
}

#[test]
fn a_failed_run_says_its_first_reason() {
    let fake = Fake::new("echo 'pandoc: the \u{202e}disk is full' >&2\necho more >&2\nexit 1");
    assert_eq!(
        why(fake.make()),
        "Pandoc could not make the file: the disk is full"
    );
    let silent = Fake::new("exit 3");
    assert_eq!(
        why(silent.make()),
        "Pandoc could not make the file: it doesn't say why."
    );
    let long = Fake::new(&format!("echo '{}' >&2; exit 1", "a".repeat(500)));
    assert!(why(long.make()).chars().count() < 250);
}

/// Some versions warn before they fail.
#[test]
fn a_warning_is_not_the_reason() {
    let fake = Fake::new("echo '[WARNING] Something else' >&2\necho 'pandoc: no' >&2\nexit 1");
    assert_eq!(why(fake.make()), "Pandoc could not make the file: no");
}

#[test]
fn what_is_no_presentation_is_not_taken_for_one() {
    for script in ["true", "echo hello"] {
        let made = Fake::new(script).make();
        assert_eq!(
            why(made),
            "Pandoc ended without a presentation.",
            "{script}"
        );
    }
}

/// It would keep the user waiting for ever, also if only a child of it goes on.
#[test]
fn a_silent_pandoc_is_ended() {
    let scripts = [
        "echo $$ > \"$HOME/id\"; exec sleep 100",
        "sleep 100 & echo $! > \"$HOME/id\"; wait",
        "exec >&-; echo $$ > \"$HOME/id\"; exec sleep 100",
    ];
    for script in scripts {
        let fake = Fake::new(script);
        let pandoc = Pandoc {
            patience: Duration::from_secs(1),
            ..fake.pandoc()
        };
        let start = Instant::now();
        let made = pandoc.powerpoint("# A\n".into(), None);
        assert_eq!(why(made), "Pandoc took too long, so cruisectl stopped it.");
        assert!(start.elapsed() < Duration::from_secs(20));
        let id = fake.read("id");
        let status = format!("/proc/{}/stat", id.trim());
        let is_gone = || {
            let text = fs::read_to_string(&status).unwrap_or_default();
            text.is_empty() || text.contains(") Z ")
        };
        while !is_gone() {
            assert!(start.elapsed() < Duration::from_secs(20), "{script}");
            thread::sleep(NEXT_LOOK);
        }
    }
}

/// More than fits into a pipe, in all three directions.
#[test]
fn long_slides_and_long_warnings_hold_up_nobody() {
    let fake = Fake::new(&format!(
        "head -c 300000 /dev/zero | tr '\\0' 'w' >&2\n{MADE}\nhead -c 300000 /dev/zero\ncat > /dev/null"
    ));
    let slides = "- a line\n".repeat(50_000);
    let made = fake.pandoc().powerpoint(slides, None).expect("a file");
    assert_eq!(made.bytes.len(), 300_010);
}

#[test]
fn only_the_start_of_long_warnings_is_kept() {
    let said = vec![b'w'; MOST_SAID + 5000];
    assert_eq!(start_of(&said[..]).len(), MOST_SAID);
}

/// A program that it started can still hold the pipe for warnings.
#[test]
fn a_file_that_is_there_waits_for_nobody() {
    let fake = Fake::new(&format!("sleep 30 > /dev/null &\n{MADE}"));
    let start = Instant::now();
    assert_eq!(fake.make().expect("a file").bytes, b"PK\x03\x04slides");
    assert!(start.elapsed() < Duration::from_secs(20));
}

/// It can also have read enough before the end.
#[test]
fn whoever_reads_nothing_still_gives_a_file() {
    let slides = "- a line\n".repeat(50_000);
    let made = Fake::new(MADE).pandoc().powerpoint(slides, None);
    assert_eq!(made.expect("a file").bytes, b"PK\x03\x04slides");
}

#[test]
fn a_template_gives_the_look() {
    let fake = Fake::new(&format!("echo \"$@\" > \"$HOME/arguments\"\n{MADE}"));
    let template = fake.path("our look.potx");
    fs::write(&template, "PK\u{3}\u{4}...").expect("write");
    let made = fake.pandoc().powerpoint("# A\n".into(), Some(&template));
    made.expect("a file");
    let arguments = fake.read("arguments");
    let expected = format!(" --reference-doc={}\n", template.display());
    assert!(arguments.ends_with(&expected), "{arguments}");
}

#[test]
fn a_template_that_isnt_there_is_named() {
    let fake = Fake::new(&format!("touch \"$HOME/ran\"\n{MADE}"));
    let make = |name: &str| {
        let made = fake
            .pandoc()
            .powerpoint("# A\n".into(), Some(&fake.path(name)));
        why(made)
    };
    let shown = |name: &str| fake.path(name).display().to_string();

    let missing = format!(
        "Your template {} isn't there. Correct \"demo_template\" in your settings and start again.",
        shown("no.pptx")
    );
    assert_eq!(make("no.pptx"), missing);

    fs::write(fake.path("text.pptx"), "hello").expect("write");
    let other = format!(
        "Your template {} is no PowerPoint file. Correct \"demo_template\" in your settings and start again.",
        shown("text.pptx")
    );
    assert_eq!(make("text.pptx"), other);
    fs::create_dir(fake.path("folder")).expect("a folder");
    assert!(make("folder").contains("is no PowerPoint file"));
    assert!(!fake.path("ran").exists());
}

/// It can begin like one and still be damaged, and Pandoc doesn't speak of it then.
#[test]
fn a_failed_run_names_the_template() {
    let fake = Fake::new("echo 'pandoc: runGet at position 0' >&2; exit 1");
    let template = fake.path("look.pptx");
    fs::write(&template, ARCHIVE).expect("write");
    let made = fake.pandoc().powerpoint("# A\n".into(), Some(&template));
    let expected = format!(
        "Pandoc could not make the file with your template {}: runGet at position 0",
        template.display()
    );
    assert_eq!(why(made), expected);
}

/// Templates in other languages have other names, and then the look is wrong without a word.
#[test]
fn layouts_that_the_template_lacks_are_named() {
    let warning = |name: &str| {
        format!(
            "echo '[WARNING] Powerpoint template warning: Couldn'\"'\"'t find layout named \"{name}\" in provided reference doc. Falling back to the default included with pandoc.' >&2\n"
        )
    };
    let warnings: String = ["Section Header", "Two Content", "Comparison", "Two Content"]
        .map(warning)
        .concat();
    let fake = Fake::new(&format!("{warnings}{MADE}"));
    let made = fake.make().expect("a file");
    assert_eq!(made.missing_layouts, ["Two Content"]);
}
