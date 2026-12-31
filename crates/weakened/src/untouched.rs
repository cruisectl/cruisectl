//! Whether the tests that were there before are still the same, whatever they check.
//!
//! This is stricter than the findings: they are about weaker tests, and here any other text
//! counts. Without its new tests, the code for tests has to be what it was. A line more in a
//! helper, or a condition around old tests, can change all of them.

use std::collections::HashSet;

use super::code::Compared;
use super::doc_examples::{Example, Level};
use super::names::{is_folder_of_tests, is_of_tests};
use super::other_languages::OtherTests;
use super::reading::{Place, extension, file_name, folders};
use super::rust_attribute::Attribute;
use super::rust_item::{Item, What};
use super::scan::{Scan, Tongue};
use super::sides::{LANGUAGES, Sides, language_of};
use super::snapshots::Snapshots;
use super::{FilePair, Rules, Text};

/// Folders of what tests compare with and work on, and of tests under other names. In small
/// letters.
const FOLDERS: [&str; 13] = [
    "__fixtures__",
    "__mocks__",
    "__snapshots__",
    "cypress",
    "e2e",
    "fixtures",
    "golden",
    "goldens",
    "snapshots",
    "spec",
    "specs",
    "step_definitions",
    "testdata",
];
/// Of Cucumber. Other folders with the name `features` have nothing to do with tests.
const STEPS: &str = "features/steps/";
/// A text about tests is none.
const DOCUMENTS: [&str; 4] = ["adoc", "md", "rst", "txt"];

/// From the first byte to before the last one.
type Range = (usize, usize);

/// The path of the first file in which an old test, or what belongs to the tests, isn't as
/// before. A file that nobody could follow counts too.
pub fn changes_old_tests(files: &[FilePair]) -> Option<&str> {
    let sides = Sides::of_all(files);
    let mut is_changed: Vec<bool> = sides.iter().map(Result::is_err).collect();
    let sides: Vec<_> = sides.into_iter().map(Result::unwrap_or_default).collect();
    let compared = Compared::new(files, &sides);
    for (old, new) in compared.old.iter().zip(&compared.pairs.new_of) {
        let file = &files[old.file];
        let new = new.map(|new| &compared.new[new]);
        let now = new.map(|new| new.text(files[new.file].now.as_ref()));
        // Somewhere else, maybe nobody runs it.
        let is_moved = file.path_before() != file.path;
        is_changed[old.file] |= is_moved || now != Some(old.text(file.was.as_ref()));
    }
    let mut new_tests: Vec<Vec<Range>> = vec![Vec::new(); files.len()];
    for (new, old) in compared.new.iter().zip(&compared.pairs.old_of) {
        if old.is_none() {
            new_tests[new.file].push(new.test.bytes);
        }
    }
    for (i, file) in files.iter().enumerate() {
        let examples = [&sides[i].was, &sides[i].now].map(|side| &side.reading.examples[..]);
        is_changed[i] |= changes_examples(examples) || changes_test_code(file, &new_tests[i]);
    }
    let first = is_changed.iter().position(|is_changed| *is_changed)?;
    Some(&files[first].path)
}

/// Whether an example in the documentation that is built or runs is gone or another one.
fn changes_examples([was, now]: [&[Example]; 2]) -> bool {
    let key = |example: &Example| (example.level, example.code);
    let now: HashSet<_> = now.iter().map(key).collect();
    let mut was = was.iter().filter(|it| it.level > Level::Nothing);
    was.any(|it| !now.contains(&key(it)))
}

/// Whether something in the code for tests is gone, different or new, apart from whole new
/// tests. It can be a helper, or data.
fn changes_test_code(file: &FilePair, new_tests: &[Range]) -> bool {
    let Some(was) = &file.was else {
        return false;
    };
    let path = file.path_before();
    let is_moved = path != file.path;
    let is_all_tests = is_file_of_tests(path);
    let language = language_of(path).map(|at| LANGUAGES[at].tongue());
    if is_all_tests && language.is_none() {
        return is_moved || file.now.as_ref() != Some(was);
    }
    // A file that is gone has no code any more.
    let nothing = Text::Whole(String::new());
    let now = file.now.as_ref().unwrap_or(&nothing);
    let (Text::Whole(was), Text::Whole(now)) = (was, now) else {
        return is_all_tests;
    };
    let code = |text: &str| match language {
        _ if is_all_tests => Some(vec![TestPiece::all(text)]),
        Some(Tongue::Rust) => code_for_tests(text),
        _ => Some(Vec::new()),
    };
    let (Some(old), Some(new)) = (code(was), code(now)) else {
        return true;
    };
    if old.is_empty() {
        // The first tests of a file. Something else could replace what tests of other files
        // use.
        return !new.iter().all(|piece| piece.is_module);
    }
    let is_python = language == Some(Tongue::Python);
    is_moved || lines(was, &old, &[]) != lines(now, &new, &whole(now, new_tests, is_python))
}

/// The new tests, each with the comments right above it.
fn whole(text: &str, tests: &[Range], is_python: bool) -> Vec<Range> {
    let sign = if is_python { "#" } else { "//" };
    let one = |&(from, to): &Range| {
        let mut start = from;
        while let Some(line) = line_before(text, start) {
            if !text[line..start].trim_start().starts_with(sign) {
                break;
            }
            start = line;
        }
        (start, to)
    };
    tests.iter().map(one).collect()
}

/// Where the line above starts, if only spaces are between it and this place.
fn line_before(text: &str, at: usize) -> Option<usize> {
    let above = text[..at]
        .trim_end_matches([' ', '\t'])
        .strip_suffix('\n')?;
    Some(above.rfind('\n').map_or(0, |end| end + 1))
}

/// The lines of these pieces that say something, without what is left out. Both are in the
/// order of the text.
fn lines(text: &str, pieces: &[TestPiece], left_out: &[Range]) -> Vec<String> {
    let mut found = Vec::new();
    let mut left_out = left_out.iter().peekable();
    for piece in pieces {
        let (mut at, end) = piece.range;
        let mut code = String::new();
        while let Some((from, to)) = left_out.next_if(|(from, _)| *from < end) {
            if *from > at {
                code.push_str(&text[at..*from]);
            }
            at = at.max(*to);
        }
        code.push_str(text.get(at..end).unwrap_or_default());
        let lines = code.lines().filter(|line| !line.trim().is_empty());
        found.extend(lines.map(String::from));
    }
    found
}

fn is_file_of_tests(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let is_document = DOCUMENTS.contains(&extension(path));
    let is_known = language_of(path)
        .map(|at| LANGUAGES[at])
        // Every file of Rust can have tests.
        .filter(|language| language.tongue() != Tongue::Rust)
        .is_some_and(|language| language.place(path) != Place::Elsewhere);
    is_known
        || Snapshots.applies(path)
        || OtherTests.applies(path)
        || extension(path) == "golden"
        || lower.contains(STEPS)
        || folders(&lower).any(|folder| FOLDERS.contains(&folder))
        || folders(path).any(is_folder_of_tests)
        || !is_document && is_folder_of_tests(file_name(path))
}

/// Some code that is only built for tests.
struct TestPiece {
    range: Range,
    is_module: bool,
}

impl TestPiece {
    fn all(text: &str) -> Self {
        Self {
            range: (0, text.len()),
            is_module: false,
        }
    }
}

/// What Rust only builds for tests. `None` if nobody can follow.
fn code_for_tests(source: &str) -> Option<Vec<TestPiece>> {
    let scan = Scan::new(source, Tongue::Rust).ok()?;
    let mut found = Vec::new();
    let mut first = None;
    let mut is_for_tests = false;
    let mut i = 0;
    while i < scan.tokens.len() {
        if let Some((attribute, end)) = Attribute::at(&scan, i) {
            let is_inner = attribute.is_inner;
            let is_one = attribute.is_for_tests(&scan);
            // Inside of a module it is rare, so nobody looks for its end.
            if is_inner && is_one {
                return Some(vec![TestPiece::all(source)]);
            }
            if !is_inner {
                first.get_or_insert(i);
                is_for_tests |= is_one;
            }
            i = end;
            continue;
        }
        let from = first.take().unwrap_or(i);
        let is_module = Item::at(&scan, i).what == What::Module;
        let is_named = is_module && is_of_tests(Item::at(&scan, i).name);
        let end = if is_for_tests || is_named {
            let end = end_of(&scan, i);
            let range = (scan.tokens[from].start, scan.tokens[end - 1].end);
            found.push(TestPiece { range, is_module });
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
    // These have no block of their own, only in their value.
    let is_value = matches!(scan.code(word), "const" | "static" | "let" | "type" | "use")
        && Item::at(scan, start).what != What::Function;
    let mut i = start;
    while i < scan.tokens.len() {
        match scan.code(i) {
            ";" => return i + 1,
            "{" => {
                i = scan.skip(i);
                // A value goes on, as in `A<{ 1 }>` or `if a { 1 } else { 2 }`.
                let goes_on = matches!(scan.code(i), ">" | "else" | "." | "?");
                if !is_value && !goes_on {
                    return i;
                }
            }
            // The end of what is around it, such as of a field.
            "}" | ")" | "]" => return i.max(start + 1),
            _ => i = scan.skip(i),
        }
    }
    i
}
