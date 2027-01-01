//! What `scripts/release-notes.sh` takes out of a changelog.

use std::fs;
use std::process::{Command, Output};

use tempfile::TempDir;

const CHANGELOG: &str = "# Changelog

## Unreleased

### Added

- Later.

## 0.2.0 - 2027-02-01

### Added

- Filter [runs](docs/pipelines.md#filter), see [Git](https://git-scm.com) and [below](#changelog).

### Fixed

- Say `[a](b)` as it is.

## 0.1.0 - 2027-01-10

### Added

- Start.
";

fn notes(changelog: &str, args: &[&str]) -> Output {
    let folder = TempDir::new().expect("temp dir");
    fs::write(folder.path().join("CHANGELOG.md"), changelog).expect("a file");
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/release-notes.sh");
    Command::new("bash")
        .arg(script)
        .args(args)
        .current_dir(&folder)
        .output()
        .expect("should run")
}

fn text(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).expect("text")
}

#[test]
fn the_notes_are_the_part_of_the_version() {
    assert_eq!(
        text(notes(CHANGELOG, &["0.1.0"])),
        "### Added\n\n- Start.\n"
    );
}

/// The page of a release is somewhere else than the changelog.
#[test]
fn links_lead_to_the_files_of_the_version() {
    let found = text(notes(CHANGELOG, &["0.2.0"]));

    let blob = "https://github.com/cruisectl/cruisectl/blob/v0.2.0";
    assert_eq!(
        found,
        format!(
            "### Added

- Filter [runs]({blob}/docs/pipelines.md#filter), see [Git](https://git-scm.com) and [below]({blob}/CHANGELOG.md#changelog).

### Fixed

- Say `[a](b)` as it is.
"
        )
    );
}

#[test]
fn a_version_without_notes_is_refused() {
    for version in ["0.3.0", "0.1", "0.2.", "", "Unreleased"] {
        let output = notes(CHANGELOG, &[version]);
        assert!(!output.status.success(), "{version}: {output:?}");
    }
    let empty = "## 0.1.0 - 2027-01-10\n\n";
    assert!(!notes(empty, &["0.1.0"]).status.success());
}
