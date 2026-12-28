//! Which folder uses which, compared with the table in docs/architecture.md.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const PAGE: &str = include_str!("../docs/architecture.md");

/// Steps in the wrong direction that are still there, each in one file. The page explains
/// them. Take one out once it is gone, and don't add any.
const STILL_THERE: [(&str, &str); 5] = [
    ("src/ai/codex.rs", "agent"),
    ("src/ai/codex_company.rs", "agent"),
    ("src/config/setup/talk.rs", "secrets"),
    ("src/secrets/jira.rs", "config"),
    ("src/ui/client.rs", "engine"),
];

struct Layer<'a> {
    name: &'a str,
    folders: BTreeSet<&'a str>,
    may_use: &'a str,
}

fn layers(page: &str) -> Vec<Layer<'_>> {
    let (_, table) = page
        .split_once("| Layer | Folders | May use |\n|---|---|---|\n")
        .expect("the table of the layers");
    let rows = table.lines().take_while(|line| line.starts_with('|'));
    rows.map(|row| {
        let cells: Vec<_> = row.split('|').map(str::trim).collect();
        let [_, name, folders, may_use, _] = cells[..] else {
            panic!("a row with three cells: {row}");
        };
        let folders = folders.split(", ").map(|path| folder(path, row)).collect();
        Layer {
            name,
            folders,
            may_use,
        }
    })
    .collect()
}

/// `ports` for `src/ports` and for `src/ports.rs`, in backticks.
fn folder<'a>(path: &'a str, row: &str) -> &'a str {
    let path = path.strip_prefix("`src/").and_then(|x| x.strip_suffix('`'));
    let path = path.unwrap_or_else(|| panic!("neither a folder nor a layer below: {row}"));
    path.strip_suffix(".rs").unwrap_or(path)
}

/// What each folder may use. A layer can only name those below it, so no two layers can
/// need each other. Only a row that says so lets its own folders do that.
fn allowed(page: &str) -> BTreeMap<&str, BTreeSet<&str>> {
    let layers = layers(page);
    let mut allowed = BTreeMap::new();
    for (at, layer) in layers.iter().enumerate() {
        let below = &layers[at + 1..];
        let all_below = || below.iter().flat_map(|layer| layer.folders.iter().copied());
        let mut may_use = BTreeSet::new();
        for word in layer.may_use.split(", ") {
            if word == "Everything below" {
                may_use.extend(all_below());
            } else if word == "Each other" {
                may_use.extend(&layer.folders);
            } else if let Some(named) = below.iter().find(|layer| layer.name == word) {
                may_use.extend(&named.folders);
            } else {
                let named = folder(word, layer.name);
                let is_below = all_below().any(|folder| folder == named);
                assert!(is_below, "{}: {word} isn't below it", layer.name);
                may_use.insert(named);
            }
        }
        for folder in &layer.folders {
            let before = allowed.insert(*folder, may_use.clone());
            assert!(before.is_none(), "src/{folder} is in two layers");
        }
    }
    allowed
}

/// The code without comments and without what is only for tests.
fn without_tests(code: &str) -> String {
    let mut kept = String::new();
    let mut lines = code.lines();
    while let Some(line) = lines.next() {
        let start = line.trim_start();
        if start.starts_with("//") {
            continue;
        }
        let only_for_tests = ["#[cfg(test)]", "#[cfg(all(test,"];
        if !only_for_tests.iter().any(|only| start.starts_with(only)) {
            kept.push_str(line);
            kept.push('\n');
            continue;
        }
        let is_before = |line: &&str| line.trim_start().starts_with(['#', '/']);
        let mut item = lines.by_ref().skip_while(is_before);
        let first = item.next().expect("something that is only for tests");
        if !first.ends_with([';', ',', '}']) {
            // rustfmt puts its end below its beginning.
            let end = format!("{}}}", &line[..line.len() - start.len()]);
            let end = item.find(|line| line.starts_with(&end));
            assert!(end.is_some(), "no end of what is only for tests: {first}");
        }
    }
    kept
}

/// The modules that have files of their own.
fn modules(code: &str) -> impl Iterator<Item = &str> {
    let ends = code.lines().filter_map(|line| line.strip_suffix(';'));
    ends.filter_map(|line| match line.split_once("mod ") {
        Some((before, name)) if before.is_empty() || before.starts_with("pub") => Some(name),
        _ => None,
    })
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn first_word(text: &str) -> &str {
    let end = text.find(|c| !is_word(c));
    &text[..end.unwrap_or(text.len())]
}

/// The parts of the program that the code names, wherever in a line.
fn used(code: &str) -> BTreeSet<&str> {
    let mut used = BTreeSet::new();
    for (at, start) in code.match_indices("crate::") {
        if code[..at].ends_with(is_word) {
            continue;
        }
        let path = &code[at + start.len()..];
        let Some(group) = path.strip_prefix('{') else {
            used.insert(first_word(path));
            continue;
        };
        let mut depth = 0;
        let mut is_first = true;
        for (at, c) in group.char_indices() {
            match c {
                '}' if depth == 0 => break,
                '{' => depth += 1,
                '}' => depth -= 1,
                ',' if depth == 0 => is_first = true,
                c if is_first && is_word(c) => {
                    used.insert(first_word(&group[at..]));
                    is_first = false;
                }
                _ => {}
            }
        }
    }
    used
}

/// Adds the parts that a file and all its modules use.
fn add_uses(file: &Path, inside: &Path, uses: &mut BTreeSet<(String, String)>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = fs::read_to_string(root.join(file)).expect("the code");
    let code = without_tests(&code);
    let its = used(&code).into_iter();
    uses.extend(its.map(|part| (file.display().to_string(), part.to_string())));
    for module in modules(&code) {
        let inside = inside.join(module);
        let files = [inside.with_extension("rs"), inside.join("mod.rs")];
        let next = files.iter().find(|file| root.join(file).is_file());
        let next = next.unwrap_or_else(|| panic!("{} has no file {module}", file.display()));
        add_uses(next, &inside, uses);
    }
}

/// Each file of the program without its tests, and which parts it uses.
fn uses() -> BTreeSet<(String, String)> {
    let mut uses = BTreeSet::new();
    add_uses(Path::new("src/lib.rs"), Path::new("src"), &mut uses);
    uses
}

/// The part of the program that a file such as `src/ui/link.rs` belongs to.
fn part_of(file: &str) -> &str {
    let path = file.strip_prefix("src/").expect("a file of the source");
    let part = path.split('/').next().expect("a part");
    part.strip_suffix(".rs").unwrap_or(part)
}

#[test]
fn a_folder_only_uses_what_the_page_allows() {
    let allowed = allowed(PAGE);
    let mut wrong = Vec::new();
    for (file, used) in uses() {
        let part = part_of(&file);
        let may_use = allowed.get(part);
        let may_use = may_use.unwrap_or_else(|| {
            panic!("add src/{part} to the table of the layers in docs/architecture.md")
        });
        let is_known = STILL_THERE.contains(&(file.as_str(), used.as_str()));
        if used != part && !may_use.contains(used.as_str()) && !is_known {
            wrong.push(format!("{file} must not use src/{used}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "docs/architecture.md says which layer may use which. Move what both need below them:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn a_step_in_the_wrong_direction_that_is_gone_stays_gone() {
    let uses = uses();
    let gone = STILL_THERE.map(|(file, used)| (file.to_string(), used.to_string()));
    let gone: Vec<_> = gone.iter().filter(|step| !uses.contains(step)).collect();
    assert!(gone.is_empty(), "take them out of STILL_THERE: {gone:?}");
}

#[test]
fn a_part_is_found_wherever_it_is_named() {
    let cases: [(&str, &[&str]); 7] = [
        ("use crate::ports::Jira;", &["ports"]),
        ("pub(crate) use crate::clean;", &["clean"]),
        (
            "    let x = crate::engine::x(crate::git::y());",
            &["engine", "git"],
        ),
        (
            "use crate::{pty, terminal::{self, Row}, ui};",
            &["pty", "terminal", "ui"],
        ),
        (
            "use crate::{\n    jira::{a::{b, c}, d},\n    store,\n};",
            &["jira", "store"],
        ),
        ("$crate::http::get()", &["http"]),
        ("use other_crate::engine; use super::engine;", &[]),
    ];
    for (code, expected) in cases {
        let used = used(code);
        assert!(used.iter().eq(expected), "{code}: {used:?}");
    }
}

#[test]
fn what_is_only_for_tests_does_not_count() {
    let code = "\
use crate::clean;
// Not crate::ui.
#[cfg(test)]
use crate::ports::{
    Jira,
};
#[cfg(test)]
#[path = \"other_tests.rs\"]
mod other;
#[cfg(test)]
pub(crate) mod fake;
impl A {
    #[cfg(test)]
    fn a(&self) {
        if crate::ui::b() {
        }
    }
    fn c() -> crate::git::D {}
}
#[cfg(all(test, unix))]
mod tests {
    use crate::engine;
}
mod shown;
pub(crate) mod seen;
use crate::store;
";
    let kept = without_tests(code);
    assert!(modules(&kept).eq(["shown", "seen"]), "{kept}");
    assert!(used(&kept).iter().eq(&["clean", "git", "store"]), "{kept}");
}

/// Reads a table with these two rows.
fn allow(above: &str, below: &str) {
    let head = "| Layer | Folders | May use |\n|---|---|---|";
    allowed(&format!("{head}\n{above}\n{below}\n"));
}

#[test]
#[should_panic(expected = "Tools: `src/ui` isn't below it")]
fn a_layer_can_not_use_one_above_it() {
    allow(
        "| UI | `src/ui` | Tools |",
        "| Tools | `src/git` | `src/ui` |",
    );
}

#[test]
#[should_panic(expected = "src/git is in two layers")]
fn a_folder_is_in_one_layer() {
    allow(
        "| UI | `src/ui`, `src/git` | Tools |",
        "| Tools | `src/git` | Each other |",
    );
}

/// Everything behind it would be left out without a word.
#[test]
#[should_panic(expected = "no end of what is only for tests: mod tests {")]
fn code_for_tests_has_an_end() {
    without_tests("#[cfg(test)]\nmod tests {\n    }\nuse crate::ui;\n");
}
