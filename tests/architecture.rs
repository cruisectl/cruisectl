//! What the pages for contributors say about the folders, compared with the folders.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const PAGE: &str = include_str!("../docs/architecture.md");
const GUIDE: &str = include_str!("../AGENTS.md");
const WAY_IN: &str = include_str!("../CONTRIBUTING.md");

fn quoted_in(page: &str) -> impl Iterator<Item = &str> {
    page.lines()
        .flat_map(|line| line.split('`').skip(1).step_by(2))
}

/// What stands between two backticks and begins like a path.
fn paths_in(page: &str) -> BTreeSet<&str> {
    quoted_in(page)
        .filter(|text| {
            ["src/", "crates/", "tests/", "docs/"]
                .iter()
                .any(|top| text.starts_with(top))
        })
        .collect()
}

#[test]
fn everything_that_the_pages_name_is_there() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let named = [PAGE, GUIDE, WAY_IN].map(paths_in);
    assert!(named.iter().all(|paths| paths.len() > 10), "{named:?}");
    let named = named.into_iter().flatten();
    let gone: Vec<_> = named.filter(|path| !root.join(path).exists()).collect();
    assert!(
        gone.is_empty(),
        "docs/architecture.md, AGENTS.md or CONTRIBUTING.md names what isn't there, so correct the page: {gone:?}"
    );
}

/// The commands in the blocks of a page, and those between two backticks.
fn commands_in<'a>(page: &'a str, program: &str) -> Vec<&'a str> {
    let start = format!("{program} ");
    let all = page.lines().chain(quoted_in(page));
    all.filter_map(|text| text.trim_start().strip_prefix(start.as_str()))
        .collect()
}

#[test]
fn the_recipes_of_the_way_in_are_there() {
    let recipes = include_str!("../justfile");
    let named = commands_in(WAY_IN, "just");
    assert!(named.len() > 3, "{named:?}");
    for command in named {
        let name = command.split(' ').next().expect("a recipe");
        let is_there = recipes
            .lines()
            .any(|line| line.split([':', ' ']).next() == Some(name) && line.contains(':'));
        assert!(is_there, "CONTRIBUTING.md names `just {command}`");
    }
}

/// If no test has the name, Cargo runs none and is content.
#[test]
fn the_first_test_of_the_way_in_is_there() {
    let sections = WAY_IN.split("\n## ");
    let mut first = sections.filter(|section| section.starts_with("Your first test\n"));
    let section = first.next().expect("the section");
    let commands = commands_in(section, "cargo test");
    let [command] = commands[..] else {
        panic!("one test to begin with: {commands:?}");
    };
    let name = command.split(' ').next_back().expect("a name");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = paths_in(section)
        .into_iter()
        .find_map(|path| fs::read_to_string(root.join(path)).ok())
        .expect("the file with the test");
    let test = code
        .split("#[test]\n")
        .find(|test| test.starts_with(&format!("fn {name}() {{")));
    let test = test.unwrap_or_else(|| panic!("CONTRIBUTING.md names the test {name}"));
    assert!(test.contains("Some(2)"), "CONTRIBUTING.md changes it there");
}

#[test]
fn every_part_of_the_code_is_in_the_table() {
    let rows = GUIDE.lines().filter(|line| line.starts_with("| `src/"));
    let known: BTreeSet<_> = rows.flat_map(paths_in).map(module).collect();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let parts = fs::read_dir(source).expect("the source");
    let parts = parts.map(|part| part.expect("a part").file_name());
    let parts = parts.map(|name| name.display().to_string());
    // An editor keeps files of its own there, which begin with a dot.
    let parts = parts.filter(|name| !name.starts_with('.'));
    let parts = parts.map(|name| module(&name).to_string());
    let missing: BTreeSet<_> = parts
        .filter(|part| !["lib", "main"].contains(&part.as_str()))
        .filter(|part| !known.contains(format!("src/{part}").as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "add to the table in AGENTS.md what these parts of src are for: {missing:?}"
    );
}

/// A module can have a file, a folder or both.
fn module(path: &str) -> &str {
    path.strip_suffix(".rs").unwrap_or(path)
}
