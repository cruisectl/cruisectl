//! Whether the tests that were there before are still the same, whatever they check.
//!
//! This is stricter than the findings: they are about weaker tests, and here any other text
//! counts. New tests are fine, also between the old ones.

use super::code::Compared;
use super::names::{is_folder_of_tests, is_of_tests};
use super::other_tests::OtherTests;
use super::reading::{Place, extension, file_name, folders};
use super::rust_attribute::Attribute;
use super::rust_item::{Item, What};
use super::scan::{Scan, Tongue};
use super::sides::{LANGUAGES, Sides, language_of};
use super::snapshots::Snapshots;
use super::{FilePair, Rules, Text};

/// Folders of what tests compare with and work on, and of tests under other names.
const FOLDERS: [&str; 8] = [
    "__mocks__",
    "__snapshots__",
    "cypress",
    "e2e",
    "fixtures",
    "spec",
    "specs",
    "testdata",
];
/// A text about tests is none.
const DOCUMENTS: [&str; 4] = ["adoc", "md", "rst", "txt"];

/// The path of the first file in which an old test, or what belongs to the tests, isn't as
/// before. A file that nobody could follow counts too.
pub(crate) fn changes_old_tests(files: &[FilePair]) -> Option<&str> {
    let mut is_changed: Vec<bool> = files.iter().map(changes_test_code).collect();
    let mut sides = Vec::new();
    for (side, is_changed) in Sides::of_all(files).into_iter().zip(&mut is_changed) {
        *is_changed |= side.is_err();
        sides.push(side.unwrap_or_default());
    }
    let compared = Compared::new(files, &sides);
    for (old, new) in compared.old.iter().zip(&compared.pairs.new_of) {
        let was = old.text(files[old.file].was.as_ref());
        let new = new.map(|new| &compared.new[new]);
        let now = new.map(|new| new.text(files[new.file].now.as_ref()));
        is_changed[old.file] |= now != Some(was);
    }
    let first = is_changed.iter().position(|is_changed| *is_changed)?;
    Some(&files[first].path)
}

/// Whether something in the code for tests is gone or different. It can be a helper, or
/// data.
fn changes_test_code(file: &FilePair) -> bool {
    let Some(was) = &file.was else {
        return false;
    };
    let path = file.path_before();
    let is_all_tests = is_file_of_tests(path) || is_file_of_tests(&file.path);
    let language = language_of(path).map(|at| LANGUAGES[at].tongue());
    if is_all_tests && language.is_none() {
        return file.now.as_ref() != Some(was);
    }
    let code = |text: &Option<Text>| match text {
        Some(Text::Whole(text)) if is_all_tests => Some(text.clone()),
        Some(Text::Whole(text)) if language == Some(Tongue::Rust) => code_for_tests(text),
        _ => Some(String::new()),
    };
    match (code(&file.was), code(&file.now)) {
        (Some(was), Some(now)) => !has_all_lines(&now, &was),
        _ => true,
    }
}

/// Whether all lines are still there, in their order.
fn has_all_lines(now: &str, was: &str) -> bool {
    let mut now = now.lines();
    let mut was = was.lines().filter(|line| !line.trim().is_empty());
    was.all(|line| now.any(|other| other == line))
}

fn is_file_of_tests(path: &str) -> bool {
    let is_of_folder = |folder: &str| is_folder_of_tests(folder) || FOLDERS.contains(&folder);
    let is_document = DOCUMENTS.contains(&extension(path));
    let is_known = language_of(path)
        .map(|at| LANGUAGES[at])
        // Every file of Rust can have tests.
        .filter(|language| language.tongue() != Tongue::Rust)
        .is_some_and(|language| language.place(path) != Place::Elsewhere);
    is_known
        || Snapshots.applies(path)
        || OtherTests.applies(path)
        || folders(path).any(is_of_folder)
        || !is_document && is_of_tests(file_name(path))
}

/// What Rust only builds for tests, one piece after the other. `None` if nobody can follow.
fn code_for_tests(source: &str) -> Option<String> {
    let scan = Scan::new(source, Tongue::Rust).ok()?;
    let mut found = String::new();
    let mut first = None;
    let mut is_for_tests = false;
    let mut i = 0;
    while i < scan.tokens.len() {
        if let Some((attribute, end)) = Attribute::at(&scan, i) {
            let is_inner = attribute.is_inner;
            let is_one = attribute.is_for_tests(&scan);
            if is_inner && is_one && scan.outer(i).is_none() {
                return Some(source.into());
            }
            if !is_inner {
                first.get_or_insert(i);
                is_for_tests |= is_one;
            }
            i = end;
            continue;
        }
        let from = first.take().unwrap_or(i);
        let item = Item::at(&scan, i);
        let is_module = item.what == What::Module && is_of_tests(item.name);
        let end = if is_for_tests || is_module {
            let end = end_of(&scan, i);
            found.push_str(scan.slice(from, end));
            found.push('\n');
            end
        } else {
            i + 1
        };
        is_for_tests = false;
        i = end;
    }
    Some(found)
}

/// Where an item ends that starts at this token: behind its `;` or its block.
fn end_of(scan: &Scan, start: usize) -> usize {
    let mut word = start;
    if scan.code(word) == "pub" {
        word += 1;
        if scan.code(word) == "(" {
            word = scan.skip(word);
        }
    }
    let is_use = scan.code(word) == "use";
    let mut i = start;
    while i < scan.tokens.len() {
        match scan.code(i) {
            ";" => return i + 1,
            "{" if !is_use => return scan.skip(i),
            // The end of what is around it, such as of a field.
            "}" | ")" | "]" => return i.max(start + 1),
            _ => i = scan.skip(i),
        }
    }
    i
}
