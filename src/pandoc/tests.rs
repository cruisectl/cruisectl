use std::fs;

use tempfile::TempDir;

use super::archive::tests::{archive, presentation};
use super::*;

/// A made-up Pandoc, which does what this script says.
pub(crate) struct Fake {
    folder: TempDir,
}

impl Fake {
    pub fn new(script: &str) -> Self {
        Self::of_version("echo pandoc 3.1.3", script)
    }

    /// `version` is what it does if it is asked for that. It has a presentation with one
    /// slide in its folder.
    pub fn of_version(version: &str, script: &str) -> Self {
        let script = format!("[ \"$1\" = --version ] && {{ {version}; exit; }}\n{script}");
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
        let fake = Self { folder };
        fs::write(fake.path("made"), one_slide()).expect("write");
        fake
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

/// What gives the presentation of a [`Fake`].
pub(crate) const MADE: &str = "cat \"$HOME/made\"";

/// The presentation of a [`Fake`].
pub(crate) fn one_slide() -> Vec<u8> {
    presentation(1, 1)
}

#[track_caller]
fn why(result: Result<PandocFile, PandocError>) -> String {
    result.expect_err("no file").to_string()
}

#[test]
fn it_gets_the_slides_and_gives_the_file() {
    let fake = Fake::new(&format!(
        "cat > \"$HOME/slides\"\necho \"$@\" > \"$HOME/arguments\"\n{MADE}"
    ));
    let pandoc = fake.pandoc();
    let made = pandoc.powerpoint("# Sprint 42\n".into(), None);
    let made = made.expect("a file");
    assert_eq!(made.bytes, one_slide());
    assert_eq!(made.missing_layouts, [""; 0]);
    // Its number can belong to another program now, which nobody may end.
    assert_eq!(pandoc.runs.lock().groups, []);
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
    // A folder with this name can stand before it.
    let before = TempDir::new().expect("a folder");
    fs::create_dir(before.path().join(COMMAND)).expect("a folder");
    let both = std::env::join_paths([before.path(), folder]).expect("a path");
    let behind = Pandoc::of_system(|name| (name == "PATH").then(|| both.clone()));
    assert_eq!(behind.program(), Some(fake.path(COMMAND)));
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
    let late = Fake::new("printf '\\n\\npandoc: no\\n' >&2; exit 1");
    assert_eq!(why(late.make()), "Pandoc could not make the file: no");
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
            patience: Duration::from_secs(2),
            ..fake.pandoc()
        };
        let start = Instant::now();
        let made = pandoc.powerpoint("# A\n".into(), None);
        assert_eq!(why(made), "Pandoc took too long, so cruisectl stopped it.");
        assert_eq!(pandoc.runs.lock().groups, []);
        assert!(start.elapsed() < Duration::from_secs(20));
        assert_gone(&fake, start);
    }
}

/// The program whose number is in `id` ends soon.
#[track_caller]
fn assert_gone(fake: &Fake, start: Instant) {
    let id = fake.read("id");
    let status = format!("/proc/{}/stat", id.trim());
    let is_gone = || {
        let text = fs::read_to_string(&status).unwrap_or_default();
        text.is_empty() || text.contains(") Z ")
    };
    while !is_gone() {
        assert!(start.elapsed() < Duration::from_secs(20));
        thread::sleep(NEXT_LOOK);
    }
}

/// More than fits into a pipe, in all three directions.
#[test]
fn long_slides_and_long_warnings_hold_up_nobody() {
    let fake = Fake::new(&format!(
        "head -c 300000 /dev/zero | tr '\\0' 'w' >&2\n{MADE}\ncat > /dev/null"
    ));
    let picture = vec![7; 300_000];
    let parts: [(&str, &[u8]); 3] = [
        (
            "ppt/presentation.xml",
            b"<p:sldId id=\"256\" r:id=\"rId2\"/>",
        ),
        ("ppt/slides/slide1.xml", b"<p:sld/>"),
        ("ppt/media/image1.png", &picture),
    ];
    let whole = archive(&parts, false);
    fs::write(fake.path("made"), &whole).expect("write");
    let slides = "- a line\n".repeat(50_000);
    let made = fake.pandoc().powerpoint(slides, None).expect("a file");
    assert!(made.bytes == whole);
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
    assert_eq!(fake.make().expect("a file").bytes, one_slide());
    assert!(start.elapsed() < Duration::from_secs(20));
}

/// It can also have read enough before the end.
#[test]
fn whoever_reads_nothing_still_gives_a_file() {
    let slides = "- a line\n".repeat(50_000);
    let made = Fake::new(MADE).pandoc().powerpoint(slides, None);
    assert_eq!(made.expect("a file").bytes, one_slide());
}

#[test]
fn a_template_gives_the_look() {
    let fake = Fake::new(&format!("echo \"$@\" > \"$HOME/arguments\"\n{MADE}"));
    let template = fake.path("our look.potx");
    fs::write(&template, one_slide()).expect("write");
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
        "Your template {} has to be a .pptx or .potx file without a password. Correct \"demo_template\" in your settings and start again.",
        shown("text.pptx")
    );
    assert_eq!(make("text.pptx"), other);
    fs::create_dir(fake.path("folder")).expect("a folder");
    let word = archive(&[("word/document.xml", b"<w:document/>")], true);
    fs::write(fake.path("letter.docx"), word).expect("write");
    // How an old one begins, and one with a password.
    fs::write(fake.path("old.ppt"), b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1").expect("write");
    for name in ["folder", "letter.docx", "old.ppt"] {
        assert!(
            make(name).contains("has to be a .pptx or .potx file"),
            "{name}"
        );
    }
    assert!(!fake.path("ran").exists());
}

/// It can begin like one and still be damaged, and Pandoc doesn't speak of it then.
#[test]
fn a_failed_run_names_the_template() {
    let fake = Fake::new("echo 'pandoc: runGet at position 0' >&2; exit 1");
    let template = fake.path("look.pptx");
    fs::write(&template, archive::START).expect("write");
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

/// Whoever opens such a file sees nothing, and the one from before would be gone.
#[test]
fn an_empty_presentation_is_never_given() {
    let make = |version: &str, template: bool| {
        let fake = Fake::of_version(&format!("echo pandoc {version}"), MADE);
        fs::write(fake.path("made"), presentation(3, 0)).expect("write");
        let path = fake.path("look.pptx");
        fs::write(&path, presentation(0, 0)).expect("write");
        let made = fake
            .pandoc()
            .powerpoint("# A\n".into(), template.then_some(&*path));
        why(made).replace(&path.display().to_string(), "look.pptx")
    };
    assert_eq!(
        make("3.8.2.1", true),
        "Pandoc made an empty presentation, so it wasn't saved. Add a slide to your template look.pptx, or install Pandoc 3.8.3 or newer."
    );
    // Pandoc also takes this file by itself.
    assert_eq!(
        make("2.17.1.1", false),
        "Pandoc made an empty presentation, so it wasn't saved. Add a slide to reference.pptx in Pandoc's folder for your files, or install Pandoc 3.8.3 or newer."
    );
    // There, neither of the two would help.
    for version in ["3.8.3", "3.10"] {
        let expected = "Pandoc ended without a presentation.";
        assert_eq!(make(version, true), expected, "{version}");
    }
}

#[test]
fn a_pandoc_that_is_too_old_is_named_and_never_started_for_slides() {
    let make = |version: &str| {
        let fake = Fake::of_version(version, &format!("touch \"$HOME/ran\"\n{MADE}"));
        let made = fake.make();
        assert_eq!(fake.path("ran").exists(), made.is_ok(), "{version}");
        made
    };
    for version in ["1.19.2.4", "2.9.2.1", "2.16.2"] {
        let error = make(&format!("echo pandoc {version}")).expect_err("too old");
        assert!(error.is_about_program());
        let expected = format!("PowerPoint needs Pandoc 2.17 or newer, and yours is {version}");
        assert_eq!(error.to_string(), expected);
    }
    for version in [
        "2.17",
        "2.17.1.1",
        "3.1.3",
        "3.9",
        "10.0",
        "3.6-nightly-2024-12-01",
    ] {
        assert!(make(&format!("echo pandoc {version}")).is_ok(), "{version}");
    }
    for version in [
        "true",
        "echo hello 3.9",
        "echo pandoc new",
        "echo pandoc 3",
        "echo pandoc 3.x",
        "echo pandoc 10.20.30.40.50",
    ] {
        let error = make(version).expect_err("no version");
        assert!(error.is_about_program());
        let expected = "PowerPoint needs Pandoc 2.17 or newer, and yours doesn't tell its version";
        assert_eq!(error.to_string(), expected, "{version}");
    }
}

/// It leads a group of its own, so the end of the terminal doesn't reach it.
#[test]
fn a_pandoc_that_still_runs_ends_with_cruisectl() {
    for part in ["version", "slides"] {
        let hang = "sleep 100 & echo $! > \"$HOME/id.new\"; mv \"$HOME/id.new\" \"$HOME/id\"; wait";
        let fake = match part {
            "version" => Fake::of_version(hang, MADE),
            _ => Fake::new(hang),
        };
        let pandoc = fake.pandoc();
        let copy = pandoc.clone();
        let run = thread::spawn(move || copy.powerpoint("# A\n".into(), None));
        let start = Instant::now();
        while !fake.path("id").exists() {
            assert!(start.elapsed() < Duration::from_secs(20), "{part}");
            thread::sleep(NEXT_LOOK);
        }
        pandoc.end();
        run.join().expect("no crash").expect_err("no file");
        assert!(start.elapsed() < Duration::from_secs(30), "{part}");
        assert_gone(&fake, start);

        fs::remove_file(fake.path("id")).expect("remove");
        pandoc.powerpoint("# A\n".into(), None).expect_err("over");
        assert!(!fake.path("id").exists(), "{part}");
    }
}
