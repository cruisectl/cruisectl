use std::fs;
use std::os::unix::fs::symlink;

use tempfile::TempDir;

use super::*;
use crate::config::edit::SetupSaved;

const STRICT: &str = "[loop]\nagents = 1\nhours = 1\ndollars = 2\n";

fn read(folder: &TempDir) -> ReadSettings {
    let file = folder.path().join("work.toml");
    settings_in(file, " --profile work".into())
}

fn assert_gone(result: Result<Config, String>) {
    let why = result.expect_err("they are gone");
    assert!(why.contains("work.toml is gone"), "{why}");
    assert!(
        why.ends_with("run: cruisectl setup --profile work"),
        "{why}"
    );
}

#[test]
fn a_user_without_settings_has_the_usual_ones() {
    let folder = TempDir::new().expect("temp dir");
    assert_eq!(read(&folder)(false), Ok(Config::default()));
}

/// The usual limits are looser than those of the user can be.
#[test]
fn settings_that_were_there_once_are_never_taken_for_none() {
    let folder = TempDir::new().expect("temp dir");
    let file = folder.path().join("work.toml");
    fs::write(&file, STRICT).expect("write");
    let read = read(&folder);
    assert_eq!(read(false).expect("loads").of_loop.agents, 1);

    fs::remove_file(&file).expect("remove");
    assert_gone(read(false));

    fs::write(&file, STRICT).expect("write");
    assert_eq!(read(false).expect("loads").of_loop.agents, 1);
}

/// They were there when the works began.
#[test]
fn with_open_works_missing_settings_are_never_taken_for_none() {
    let folder = TempDir::new().expect("temp dir");
    assert_gone(read(&folder)(true));
}

/// As with a disk that isn't there for now.
#[test]
fn a_link_that_leads_nowhere_is_no_missing_file() {
    let folder = TempDir::new().expect("temp dir");
    let file = folder.path().join("work.toml");
    symlink(folder.path().join("disk/work.toml"), &file).expect("link");
    let why = read(&folder)(false).expect_err("it leads nowhere");
    assert!(why.starts_with("Could not read "), "{why}");
}

#[test]
fn a_yes_to_a_setup_goes_into_the_file_of_the_profile() {
    let folder = TempDir::new().expect("temp dir");
    let file = folder.path().join("work.toml");
    let repo = folder.path().join("pay");
    fs::create_dir(&repo).expect("create");
    fs::write(&file, format!("[[repos]]\npath = {repo:?}\n")).expect("write");
    let new = |instead_of: Option<&str>| NewSetup {
        folder: repo.clone(),
        instead_of: instead_of.map(Into::into),
        command: "npm ci".into(),
    };
    let save = saver_of(file.clone());

    assert_eq!(save(&new(Some("make"))), Ok(SetupSaved::Changed));
    assert_eq!(save(&new(None)), Ok(SetupSaved::Yes));

    let text = fs::read_to_string(&file).expect("read");
    assert!(text.ends_with("setup = \"npm ci\"\n"), "{text}");
    fs::write(&file, "repos = 1").expect("write");
    assert!(save(&new(None)).is_err());
}
