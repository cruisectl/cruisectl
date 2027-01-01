//! Which folder uses which, compared with the table in docs/architecture.md.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

/// Where the files of each crate are. `crates/weakened` uses no other part.
const SOURCES: [&str; 8] = [
    "src",
    "crates/window/src",
    "crates/demo/src",
    "crates/services/src",
    "crates/agents/src",
    "crates/git/src",
    "crates/base/src",
    "crates/domain/src",
];

/// The crates of all but the first. Their parts also have a path that begins with these.
const LOWER_CRATES: [&str; 7] = [
    "cruisectl_window",
    "cruisectl_demo",
    "cruisectl_services",
    "cruisectl_agents",
    "cruisectl_git",
    "cruisectl_base",
    "cruisectl_domain",
];

const PAGE: &str = include_str!("../docs/architecture.md");

/// Steps in the wrong direction that are still there, each in one file. The page explains
/// them. Take one out once it is gone, and don't add any.
const STILL_THERE: [(&str, &str); 4] = [
    ("crates/agents/src/ai/codex.rs", "agent"),
    ("crates/agents/src/ai/codex_company.rs", "agent"),
    ("crates/base/src/config/setup/talk.rs", "secrets"),
    ("crates/base/src/secrets/jira.rs", "config"),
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

/// `ports` for `src/ports` and for `src/ports.rs`, in backticks and in any of the crates.
fn folder<'a>(path: &'a str, row: &str) -> &'a str {
    let path = path.strip_prefix('`').and_then(|x| x.strip_suffix('`'));
    let inside = |source: &&str| path?.strip_prefix(*source)?.strip_prefix('/');
    let path = SOURCES.iter().find_map(inside);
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
            assert!(before.is_none(), "{folder} is in two layers");
        }
    }
    allowed
}

/// The path of a module below the `lib.rs` of its crate, such as `github` and `login`.
type Module = Vec<String>;

/// What a file says about others.
#[derive(Default)]
struct Named {
    /// The parts of the program, wherever they stand.
    parts: BTreeSet<String>,
    /// The modules with files of their own.
    modules: Vec<Module>,
}

impl Named {
    /// Reads code of this module, without what is only for tests.
    fn read(&mut self, code: TokenStream, module: &[String]) {
        let code: Vec<_> = code.into_iter().collect();
        let mut rest = &code[..];
        while let Some((first, behind)) = rest.split_first() {
            rest = behind;
            if let Some((attribute, behind)) = attribute(first, rest) {
                let is_of_file = is_sign(&rest[0], '!');
                rest = behind;
                if is_only_for_tests(attribute.clone()) {
                    if is_of_file {
                        return;
                    }
                    rest = behind_item(behind);
                }
                self.read_attribute(attribute, module);
                continue;
            }
            match (first, behind) {
                (TokenTree::Group(group), _) => self.read(group.stream(), module),
                (TokenTree::Ident(word), [TokenTree::Ident(name), next, behind @ ..])
                    if word == "mod" =>
                {
                    let inner = [module, &[name.to_string()]].concat();
                    match next {
                        TokenTree::Group(group) => self.read(group.stream(), &inner),
                        _ => self.modules.push(inner),
                    }
                    rest = behind;
                }
                (TokenTree::Ident(word), _)
                    if word == "crate" || LOWER_CRATES.iter().any(|lower| word == lower) =>
                {
                    rest = self.follow(behind, &[]);
                }
                (TokenTree::Ident(word), _) if word == "super" => {
                    rest = self.follow(behind, above(module));
                }
                _ => {}
            }
        }
    }

    /// Some name code in a text, as in `#[serde(with = "crate::a")]`.
    fn read_attribute(&mut self, attribute: TokenStream, module: &[String]) {
        for token in attribute {
            match token {
                // What a comment for the documentation becomes.
                TokenTree::Ident(word) if word == "doc" => return,
                TokenTree::Group(group) => self.read_attribute(group.stream(), module),
                TokenTree::Literal(text) => {
                    let code = text.to_string().trim_matches('"').parse();
                    let mut named = Self::default();
                    named.read(code.unwrap_or_default(), module);
                    // A text may have the word `mod` in it, but it can't have a module.
                    self.parts.extend(named.parts);
                }
                _ => {}
            }
        }
    }

    /// Follows a path that has come to this module, up to the next name. Returns what
    /// is behind that.
    fn follow<'a>(&mut self, code: &'a [TokenTree], module: &[String]) -> &'a [TokenTree] {
        match code {
            [a, b, next, rest @ ..] if is_sign(a, ':') && is_sign(b, ':') => {
                self.step(next, rest, module)
            }
            _ => code,
        }
    }

    fn step<'a>(
        &mut self,
        next: &TokenTree,
        rest: &'a [TokenTree],
        module: &[String],
    ) -> &'a [TokenTree] {
        match next {
            TokenTree::Ident(word) if word == "super" => return self.follow(rest, above(module)),
            TokenTree::Group(group) if group.delimiter() == Delimiter::Brace => {
                let group: Vec<_> = group.stream().into_iter().collect();
                for path in group.split(|sign| is_sign(sign, ',')) {
                    if let [next, rest @ ..] = path {
                        self.step(next, rest, module);
                    }
                }
            }
            name if module.is_empty() => {
                self.parts.insert(name.to_string());
            }
            _ => {}
        }
        rest
    }
}

fn above(module: &[String]) -> &[String] {
    module.split_last().map_or(&[], |(_, above)| above)
}

fn is_sign(token: &TokenTree, sign: char) -> bool {
    matches!(token, TokenTree::Punct(found) if found.as_char() == sign)
}

/// What stands in the brackets if an attribute begins here, and what is behind it.
fn attribute<'a>(
    first: &TokenTree,
    behind: &'a [TokenTree],
) -> Option<(TokenStream, &'a [TokenTree])> {
    let behind = match behind {
        [next, behind @ ..] if is_sign(next, '!') => behind,
        _ => behind,
    };
    match behind {
        [TokenTree::Group(group), behind @ ..]
            if is_sign(first, '#') && group.delimiter() == Delimiter::Bracket =>
        {
            Some((group.stream(), behind))
        }
        _ => None,
    }
}

/// `cfg(test)`, or `cfg(all(…))` with `test` in it.
fn is_only_for_tests(attribute: TokenStream) -> bool {
    let attribute: Vec<_> = attribute.into_iter().collect();
    match &attribute[..] {
        [TokenTree::Ident(word), TokenTree::Group(group)] if word == "cfg" => {
            needs_test(group.stream())
        }
        _ => false,
    }
}

fn needs_test(condition: TokenStream) -> bool {
    let condition: Vec<_> = condition.into_iter().collect();
    let mut parts = condition.split(|sign| is_sign(sign, ','));
    parts.any(|part| match part {
        [TokenTree::Ident(word)] => word == "test",
        [TokenTree::Ident(word), TokenTree::Group(group)] => {
            let is_offered_to_tests = word == "any" && is_test_or_testing(group.stream());
            is_offered_to_tests || word == "all" && needs_test(group.stream())
        }
        _ => false,
    })
}

/// The feature `testing` hands sample data to the tests of other crates.
fn is_test_or_testing(condition: TokenStream) -> bool {
    let condition: String = condition
        .into_iter()
        .map(|token| token.to_string())
        .collect();
    condition == r#"test,feature="testing""#
}

/// What is behind the item, the statement or the field that begins here. If its end
/// isn't clear, that is rather too early: then something for tests counts as code, and
/// nothing is left out without a word.
fn behind_item(code: &[TokenTree]) -> &[TokenTree] {
    let next = code.split_first();
    if let Some((_, behind)) = next.and_then(|(first, behind)| attribute(first, behind)) {
        return behind_item(behind);
    }
    let is_visibility = |token: &&TokenTree| match token {
        TokenTree::Ident(word) => word == "pub",
        TokenTree::Group(group) => group.delimiter() == Delimiter::Parenthesis,
        _ => false,
    };
    let words = code.iter().skip_while(is_visibility);
    let words = words.map_while(|token| match token {
        TokenTree::Ident(word) => Some(word.to_string()),
        _ => None,
    });
    let words: Vec<_> = words.take(2).collect();
    let words: Vec<_> = words.iter().map(String::as_str).collect();
    let (block_ends, comma_ends) = match words[..] {
        ["const", "fn" | "unsafe" | "async" | "extern"]
        | [
            "fn" | "impl" | "struct" | "enum" | "trait" | "mod" | "unsafe" | "async" | "extern",
            ..,
        ] => (true, false),
        ["use" | "let" | "const" | "static" | "type", ..] => (false, false),
        _ => (true, true),
    };
    let end = code.iter().position(|token| match token {
        TokenTree::Group(group) => block_ends && group.delimiter() == Delimiter::Brace,
        sign => is_sign(sign, ';') || comma_ends && is_sign(sign, ','),
    });
    end.map_or(&[], |end| &code[end + 1..])
}

fn read(code: &str, module: &[&str]) -> Named {
    let module: Module = module.iter().map(ToString::to_string).collect();
    let code = code
        .parse()
        .unwrap_or_else(|error| panic!("{}: {error}", module.join("/")));
    let mut named = Named::default();
    named.read(code, &module);
    named
}

/// Each file of the program without its tests, with its module and the parts that it uses.
fn files() -> Vec<(String, Module, Named)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    let mut left = Vec::new();
    for source in SOURCES {
        let top = format!("{source}/lib.rs");
        let code = fs::read_to_string(root.join(&top)).expect("the code");
        let named = read(&code, &[]);
        left.extend(named.modules.iter().map(|module| (source, module.clone())));
        files.push((top, Module::new(), named));
    }
    while let Some((source, module)) = left.pop() {
        let path = format!("{source}/{}", module.join("/"));
        let places = [format!("{path}.rs"), format!("{path}/mod.rs")];
        let file = places.iter().find(|file| root.join(file).is_file());
        let file = file.unwrap_or_else(|| panic!("neither {} nor {}", places[0], places[1]));
        let code = fs::read_to_string(root.join(file)).expect("the code");
        let names: Vec<_> = module.iter().map(String::as_str).collect();
        let named = read(&code, &names);
        left.extend(named.modules.iter().map(|module| (source, module.clone())));
        files.push((file.clone(), module, named));
    }
    files
}

/// As the page calls it.
fn path_of(part: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let places = SOURCES.iter().flat_map(|source| {
        let folder = format!("{source}/{part}");
        let file = format!("{folder}.rs");
        [folder, file]
    });
    let mut places = places.filter(|place| root.join(place).exists());
    places.next().unwrap_or_else(|| part.into())
}

#[test]
fn a_folder_only_uses_what_the_page_allows() {
    let allowed = allowed(PAGE);
    let files = files();
    let parts = files.iter().filter(|(_, module, _)| module.len() == 1);
    let missing = parts.filter(|(_, module, _)| !allowed.contains_key(module[0].as_str()));
    let missing: Vec<_> = missing.map(|(_, module, _)| path_of(&module[0])).collect();
    assert!(
        missing.is_empty(),
        "add these to the table of the layers in docs/architecture.md: {missing:?}"
    );

    let mut wrong = Vec::new();
    for (file, module, named) in &files {
        // These put the parts together.
        let Some(part) = module.first() else { continue };
        for used in &named.parts {
            let used = used.as_str();
            let is_known = STILL_THERE.contains(&(file, used));
            if used != part && !allowed[part.as_str()].contains(used) && !is_known {
                wrong.push(format!("{file} must not use {}", path_of(used)));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "docs/architecture.md says which layer may use which. Move what both need below them, \
         or add to the row what is below it anyway:\n{}",
        wrong.join("\n")
    );
}

/// The table knows a part by its name, whatever crate it is in.
#[test]
fn no_two_crates_have_a_part_with_the_same_name() {
    let files = files();
    let parts = files.iter().filter(|(_, module, _)| module.len() == 1);
    let mut places = BTreeMap::new();
    for (file, module, _) in parts {
        let other = places.insert(&module[0], file);
        assert!(other.is_none(), "give one another name: {file}, {other:?}");
    }
}

/// The page says what `crates/base` is for. What only one layer needs belongs beside it.
#[test]
fn a_part_that_all_stand_on_is_needed_in_several_layers() {
    let layers = layers(PAGE);
    let layer_of = |part: &str| layers.iter().find(|layer| layer.folders.contains(part));
    let files = files();
    let parts = files
        .iter()
        .filter(|(file, module, _)| file.starts_with("crates/base/") && module.len() == 1);
    for (file, module, _) in parts {
        let part = module[0].as_str();
        let its_own = layer_of(part).map(|layer| layer.name);
        let users = files
            .iter()
            .filter(|(_, _, named)| named.parts.contains(part));
        let users = users.filter_map(|(_, module, _)| layer_of(module.first()?));
        let mut users: BTreeSet<_> = users.map(|layer| layer.name).collect();
        users.retain(|user| Some(*user) != its_own);
        assert!(
            users.len() > 1,
            "only {users:?} needs {file}, so it belongs into the same crate, not into crates/base"
        );
    }
}

#[test]
fn no_crate_is_left_out() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates");
    for its in fs::read_dir(crates).expect("the crates") {
        let name = its.expect("a crate").file_name().display().to_string();
        let source = format!("crates/{name}/src");
        let is_known = SOURCES.contains(&source.as_str()) || name == "weakened";
        assert!(
            is_known,
            "add {source} to SOURCES, and its name to LOWER_CRATES"
        );
    }
}

#[test]
fn a_step_in_the_wrong_direction_that_is_gone_stays_gone() {
    let files = files();
    let is_there = |step: &(&str, &str)| {
        let mut files = files.iter();
        files.any(|(file, _, named)| file == step.0 && named.parts.contains(step.1))
    };
    let gone: Vec<_> = STILL_THERE.iter().filter(|step| !is_there(step)).collect();
    assert!(gone.is_empty(), "take them out of STILL_THERE: {gone:?}");
}

/// The parts that this code uses if it stands in `src/github/login.rs`.
fn parts_in(code: &str) -> Vec<String> {
    let named = read(code, &["github", "login"]);
    named.parts.into_iter().collect()
}

#[test]
fn a_part_is_found_wherever_it_is_named() {
    let cases: [(&str, &[&str]); 22] = [
        ("use crate::ports::Jira;", &["ports"]),
        ("use cruisectl_domain::domain::Pr;", &["domain"]),
        ("use cruisectl_git::git::Git;", &["git"]),
        ("use cruisectl_window::ui::signs;", &["ui"]),
        (
            "fn a() { ::cruisectl_domain::{clean::b(), columns::c()} }",
            &["clean", "columns"],
        ),
        ("pub(crate) use crate::clean;", &["clean"]),
        (
            "fn a() { crate::engine::x(crate::git::y()) }",
            &["engine", "git"],
        ),
        ("fn a() { crate::\n engine::x() }", &["engine"]),
        (
            "use crate::{pty, terminal::{self, Row}, ui};",
            &["pty", "terminal", "ui"],
        ),
        (
            "use crate::{jira::{a::{b, c}, d}, /* one, */ store};",
            &["jira", "store"],
        ),
        (
            "macro_rules! a { () => { $crate::http::get() } }",
            &["http"],
        ),
        ("quote!(#(crate::jira::a),*)", &["jira"]),
        ("pub(in crate::github) fn a() {}", &["github"]),
        ("#[serde(with = \"crate::jira::x\")] struct A;", &["jira"]),
        (
            "#[expect(dead_code, reason = \"each mod reads its own\")] fn a() {}",
            &[],
        ),
        ("use crate::*;", &["*"]),
        ("use super::super::engine::core;", &["engine"]),
        ("use self::super::super::engine;", &["engine"]),
        (
            "use super::{a, super::{engine, git::B}};",
            &["engine", "git"],
        ),
        ("mod a { use super::super::super::engine; }", &["engine"]),
        ("use super::engine; mod a { use super::super::ui; }", &[]),
        (
            "// crate::ui\n/// crate::ui\nconst A: &str = \"crate::ui\";",
            &[],
        ),
    ];
    for (code, expected) in cases {
        let named = read(code, &["github", "login"]);
        assert!(named.parts.iter().eq(expected), "{code}: {:?}", named.parts);
        assert!(named.modules.is_empty(), "{code}: {:?}", named.modules);
    }
}

#[test]
fn what_is_only_for_tests_does_not_count() {
    for only_for_tests in [
        "use crate::ui::{A, B};",
        "const A: [&str; 1] = [crate::ui::A];",
        "let a = if b { c } else { crate::ui::d() };",
        "type A<B, C> = crate::ui::D<B, C>;",
        "pub(super) mod a { use crate::ui; }",
        "pub mod a;",
        "#[path = \"b.rs\"] mod a;",
        "#[expect(dead_code, reason = \"a, b\")] fn a() { crate::ui::b() }",
        "pub const fn a<B, C>() { crate::ui::b() }",
        "impl<A, B> C<A, B> for D { fn a() { crate::ui::b() } }",
        "struct A<B, C>(crate::ui::D);",
        "/// For tests.\nfn a<B, C>() { crate::ui::b() }",
        "#[must_use]\n#[inline]\nfn a() -> B<C, D> { crate::ui::b() }",
    ] {
        for condition in [
            "test",
            "all(test, unix)",
            "all(\nunix,\ntest\n)",
            "any(test, feature = \"testing\")",
        ] {
            let code = format!("#[cfg({condition})]\n{only_for_tests}\nuse crate::git;");
            assert_eq!(parts_in(&code), ["git"], "{code}");
            assert!(read(&code, &[]).modules.is_empty(), "{code}");
        }
    }
    let inside = "
        struct A { #[cfg(test)] a: crate::ui::B, c: crate::git::D }
        fn a() { #[cfg(test)] let b = [crate::ui::c()]; if d { crate::jira::e() } }
        fn f() { #[cfg(test)] { crate::ui::g() } let h = crate::store::i(); }
        fn b() { match c { #[cfg(test)] D => { crate::ui::e() } F => crate::pty::g() } }";
    assert_eq!(parts_in(inside), ["git", "jira", "pty", "store"]);
    assert_eq!(
        parts_in("#![cfg(test)] use crate::ui; use crate::jira;"),
        [""; 0]
    );
    let behind_a_comment = "//! What it is for.\n#[cfg(test)] mod a;\nuse crate::git;";
    assert_eq!(parts_in(behind_a_comment), ["git"]);
}

#[test]
fn what_is_also_for_the_program_counts() {
    for condition in [
        "not(test)",
        "any(test, unix)",
        "all(unix, not(test))",
        "feature = \"testing\"",
        "any(test, feature = \"other\")",
    ] {
        let code = format!("#[cfg({condition})] use crate::ui;");
        assert_eq!(parts_in(&code), ["ui"], "{code}");
    }
}

#[test]
fn all_modules_are_followed() {
    let code = "mod a; // One.\npub(crate) mod b; mod c { mod d; } #[cfg(unix)] mod e;";
    let modules = read(code, &["ui"]).modules;
    let modules: Vec<_> = modules.iter().map(|module| module.join("/")).collect();
    assert_eq!(modules, ["ui/a", "ui/b", "ui/c/d", "ui/e"]);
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
#[should_panic(expected = "git is in two layers")]
fn a_folder_is_in_one_layer() {
    allow(
        "| UI | `src/ui`, `src/git` | Tools |",
        "| Tools | `src/git` | Each other |",
    );
}
