//! What stays on the computer, as `docs/data-and-access.md` says it.

use std::fs;
use std::path::{Path, PathBuf};

use super::home::Home;

const PAGE: &str = include_str!("../../docs/data-and-access.md");
const JIRA: &str = "[jira]\nsite = \"a.atlassian.net\"\nemail = \"a@example.com\"\nboard = 7\n";

/// The places of macOS, as its page says it.
#[cfg(target_os = "macos")]
fn places(home: &Home, profile: &str) -> Vec<PathBuf> {
    let page = include_str!("../../docs/macos.md");
    let paths = page.lines().filter(|line| line.starts_with('|'));
    let paths = paths.flat_map(|line| line.split('`').skip(1).step_by(2));
    let paths = paths.filter(|path| path.starts_with("~/"));
    let real = |path: &str| {
        let path = path.replace("<profile>", profile);
        home.path().join(path.trim_start_matches("~/"))
    };
    let places: Vec<_> = paths.map(real).collect();
    assert_eq!(places.len(), 2, "{places:?}");
    places
}

/// The places in the table of the page, for this profile.
#[cfg(target_os = "linux")]
fn places(home: &Home, profile: &str) -> Vec<PathBuf> {
    let paths = PAGE.lines().filter(|line| line.starts_with('|'));
    let paths = paths.flat_map(|line| line.split('`').skip(1).step_by(2));
    let paths = paths.filter(|path| path.contains("<profile>"));
    let real = |path: &str| {
        let path = path.replace("<profile>", profile);
        let path = path.replace("$XDG_RUNTIME_DIR", "~/run");
        home.path().join(path.trim_start_matches("~/"))
    };
    let places: Vec<_> = paths.map(real).collect();
    assert_eq!(places.len(), 3, "{places:?}");
    places
}

/// Everything below a folder that isn't a folder itself.
fn files(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).expect("should list");
    let paths = entries.map(|entry| entry.expect("entry").path());
    let below = |path: PathBuf| {
        if path.is_dir() {
            files(&path)
        } else {
            vec![path]
        }
    };
    paths.flat_map(below).collect()
}

#[test]
fn deleting_what_the_page_names_leaves_no_file_behind() {
    let home = Home::new();
    home.write_settings("work", JIRA);
    let ui = home.open(&["--profile", "work"]);
    ui.wait_for(&["No connection to Jira yet."]);
    ui.quit();
    assert!(home.run(&["stop", "--profile", "work"]).status.success());
    let places = places(&home, "work");
    let data = &places[1];
    assert!(data.join("cruisectl.db").exists(), "{data:?}");

    for entry in fs::read_dir(data).expect("should list") {
        let name = entry.expect("entry").file_name();
        let name = name.to_str().expect("a name").to_string();
        assert!(PAGE.contains(&format!("`{name}`")), "{name}");
    }
    for place in places {
        if place.is_dir() {
            fs::remove_dir_all(place).expect("should delete");
        } else if place.exists() {
            fs::remove_file(place).expect("should delete");
        }
    }

    assert_eq!(files(home.path()), Vec::<PathBuf>::new());
}
