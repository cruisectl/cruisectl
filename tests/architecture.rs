//! What the pages for contributors say about the folders, compared with the folders.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const PAGE: &str = include_str!("../docs/architecture.md");
const GUIDE: &str = include_str!("../AGENTS.md");

/// What stands between two backticks and begins like a path.
fn paths_in(page: &str) -> BTreeSet<&str> {
    let quoted = page
        .lines()
        .flat_map(|line| line.split('`').skip(1).step_by(2));
    quoted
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
    let named = [PAGE, GUIDE].map(paths_in);
    assert!(named.iter().all(|paths| paths.len() > 10), "{named:?}");
    let named = named.into_iter().flatten();
    let gone: Vec<_> = named.filter(|path| !root.join(path).exists()).collect();
    assert!(
        gone.is_empty(),
        "docs/architecture.md or AGENTS.md names what isn't there, so correct the page: {gone:?}"
    );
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
