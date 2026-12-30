//! Which tests of a run a reviewer has to see first, since the list of all can be too long.
//!
//! It only decides about the order. So one that could be of these files as well comes before
//! those that surely aren't.

use std::collections::{HashMap, HashSet};

use crate::domain::proof::Written;
use crate::domain::weakened::{FilePair, Text, can_have_tests};

/// Around the title of a test. Kotlin has the last one around a name.
const QUOTES: [char; 3] = ['"', '\'', '`'];

/// The files and the tests to look for.
#[derive(Default)]
pub(super) struct FirstTests {
    /// What the story has changed.
    pub changed: Vec<FilePair>,
    /// The files of the planned checks. Without a text, nobody could read it.
    pub planned: Vec<(String, Option<Text>)>,
    /// The tests that the last review named as proofs.
    pub named: Vec<String>,
}

/// Where a test belongs. The first ones come first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Named,
    InFile,
    /// The files have all of its words, as if its name had been put together there.
    MaybeInFile,
    Other,
}

impl FirstTests {
    /// Those of one rank stay in the order of the run.
    pub(super) fn sorted<'a>(&self, mut tests: Vec<&'a Written>) -> Vec<&'a Written> {
        let named: HashSet<&str> = self.named.iter().flat_map(|name| names_in(name)).collect();
        let found = self.found(&tests);
        // A run names the same few files again and again.
        let mut ours: HashMap<&str, bool> = HashMap::new();
        tests.sort_by_cached_key(|test| {
            let own = test.own_name();
            if named.contains(own) || named.contains(test.short()) {
                return Rank::Named;
            }
            let is_ours = test
                .file()
                .map(|file| *ours.entry(file).or_insert_with(|| self.has(file)));
            let is_there = |word| found.contains(word);
            match is_ours {
                Some(true) => Rank::InFile,
                None if is_there(own) => Rank::InFile,
                _ if words(own).next().is_some() && words(own).all(is_there) => Rank::MaybeInFile,
                _ => Rank::Other,
            }
        });
        tests
    }

    /// The files, with what they say.
    fn files(&self) -> impl Iterator<Item = (&str, Option<&Text>)> {
        let changed = self
            .changed
            .iter()
            .filter(|file| can_have_tests(&file.path));
        let changed = changed.map(|file| (&*file.path, file.now.as_ref()));
        let planned = self.planned.iter();
        changed.chain(planned.map(|(path, text)| (&**path, text.as_ref())))
    }

    /// Whether it is one of these files. A run starts the path at a folder of its own.
    fn has(&self, file: &str) -> bool {
        self.files().any(|(path, _)| {
            let outer = path.strip_suffix(file);
            outer.is_some_and(|outer| outer.is_empty() || outer.ends_with('/'))
        })
    }

    /// The names of these tests, and the words of them, that stand in the files. All that the
    /// files say can be far more.
    fn found<'a>(&'a self, tests: &[&'a Written]) -> HashSet<&'a str> {
        let own = tests.iter().map(|test| test.own_name());
        let wanted: HashSet<&str> = own.flat_map(|own| words(own).chain([own])).collect();
        let texts = self.files().filter_map(|(_, text)| match text {
            Some(Text::Whole(text)) => Some(&**text),
            _ => None,
        });
        let pieces = texts.flat_map(|text| words(text).chain(quoted(text)));
        pieces.filter(|piece| wanted.contains(piece)).collect()
    }
}

/// A reviewer can name a test with the modules, classes or groups around it.
fn names_in(named: &str) -> impl Iterator<Item = &str> {
    let last = |around| named.rsplit_once(around).map(|(_, own)| own);
    [Some(named), last("::"), last(" > "), last(".")]
        .into_iter()
        .flatten()
}

/// Without numbers: they often come from a table or a count.
fn words(text: &str) -> impl Iterator<Item = &str> {
    let words = text.split(|c: char| !(c.is_alphanumeric() || c == '_'));
    words.filter(|word| word.contains(|c: char| !c.is_ascii_digit()))
}

/// What stands between two quotes of a line, and also what is beside them.
fn quoted(text: &str) -> impl Iterator<Item = &str> {
    let lines = text.lines();
    lines.flat_map(|line| QUOTES.into_iter().flat_map(|quote| line.split(quote)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tests_in;

    fn changed(path: &str, text: &str) -> FilePair {
        FilePair {
            old_path: None,
            path: path.into(),
            was: None,
            now: Some(Text::Whole(text.into())),
        }
    }

    /// The names in their order, as a run writes these lines.
    fn sorted(first: &FirstTests, lines: &[&str]) -> Vec<String> {
        // Until then, the last test of unittest can still fail.
        let end = "Ran 2 tests in 0.003s";
        let ran = tests_in(lines.iter().copied().chain([end]));
        assert_eq!(ran.tests.len(), lines.len(), "{lines:?}");
        let tests = first.sorted(ran.tests.iter().collect());
        tests.iter().map(|test| test.short().to_string()).collect()
    }

    #[test]
    fn tests_of_changed_files_come_first_as_each_runner_writes_them() {
        for (path, text, other, ours) in [
            (
                "src/money.rs",
                "#[test]\nfn pays_late() {}",
                "test shop::pays ... ok",
                "test shop::money::pays_late ... ok",
            ),
            (
                "src/money.rs",
                "#[test]\n#[should_panic]\nfn pays_late() {}",
                "test shop::pays - should panic ... ok",
                "test shop::money::pays_late - should panic ... ok",
            ),
            (
                "src/money.rs",
                "/// ```\n/// pays(1);\n/// ```\npub fn pays(yen: u32) {}",
                "test src/shop.rs - shop::adds (line 3) ... ok",
                "test src/money.rs - money::pays (line 1) ... ok",
            ),
            (
                "tests/test_money.py",
                "def test_adds(a, b): pass",
                "tests/test_shop.py::test_adds PASSED",
                "tests/test_money.py::test_adds[1.5-2] PASSED",
            ),
            (
                "shop/tests/test_money.py",
                "def test_adds(a, b): pass",
                "tests/test_shop.py::test_adds PASSED",
                "tests/test_money.py::TestMoney::test_adds PASSED",
            ),
            (
                "tests/my_test_card.py",
                "def test_pays(): pass",
                "test_card.py::test_adds PASSED",
                "my_test_card.py::test_pays PASSED",
            ),
            (
                "tests/test_money.py",
                "def test_adds(self): pass",
                "test_pays (tests.test_shop.TestShop.test_pays) ... ok",
                "test_adds (tests.test_money.TestMoney.test_adds) ... ok",
            ),
            (
                "money_test.go",
                "func TestMoney(t *testing.T) { t.Run(\"takes visa\", pay) }",
                "--- PASS: TestShop/takes_visa (0.00s)",
                "--- PASS: TestMoney/takes_visa (0.00s)",
            ),
            (
                "src/money.test.ts",
                "it('adds two of them', () => {}); // of a shop",
                "✓ adds of them",
                "✓ adds two of them",
            ),
            (
                "src/money.test.ts",
                "for (const [n] of table) it(names(n), check)",
                "✓ src/shop.test.ts > adds 2",
                "✓ src/money.test.ts > sums > adds 1",
            ),
            (
                "src/money.test.ts",
                "it(`adds ${n} of them`, check)",
                "✓ pays them",
                "✓ adds 3 of them",
            ),
            (
                "src/test/java/MoneyTest.java",
                "@Test void adds() {}",
                "ShopTest > pays() PASSED",
                "MoneyTest > adds() PASSED",
            ),
        ] {
            let first = FirstTests {
                changed: vec![changed(path, text)],
                ..FirstTests::default()
            };
            let all = sorted(&first, &[other, ours]);
            assert!(
                ours.contains(&all[0]) && !other.contains(&all[0]),
                "{all:?}"
            );
            let none = sorted(&FirstTests::default(), &[other, ours]);
            assert_eq!(none, [&*all[1], &*all[0]], "as in the run");
        }
    }

    /// A name of a long file is likely to have only words of it.
    #[test]
    fn a_name_that_stands_there_comes_before_one_with_its_words() {
        let text = "it('adds a card', () => {}); it('takes the money', () => {})";
        let first = FirstTests {
            changed: vec![changed("src/money.test.ts", text)],
            ..FirstTests::default()
        };
        let run = ["✓ pays", "✓ adds the money", "✓ takes the money"];

        let all = sorted(&first, &run);

        assert_eq!(all, ["takes the money", "adds the money", "pays"]);
    }

    #[test]
    fn a_file_that_nobody_could_read_is_known_by_its_path() {
        let pair = FilePair {
            now: Some(Text::TooLarge("its hash".into())),
            ..changed("tests/test_money.py", "")
        };
        let first = FirstTests {
            changed: vec![pair],
            planned: vec![("tests/test_card.py".into(), None)],
            ..FirstTests::default()
        };
        let run = [
            "tests/test_shop.py::test_pays PASSED",
            "tests/test_card.py::test_pays PASSED",
            "tests/test_money.py::test_pays PASSED",
        ];

        let all = sorted(&first, &run);

        assert_eq!(all[2], "tests/test_shop.py::test_pays");
    }

    /// A text about tests, or a list of names, says nothing about where they are.
    #[test]
    fn files_that_have_no_tests_are_not_read() {
        let first = FirstTests {
            changed: vec![changed("docs/tests.md", "Run `pays` first.")],
            ..FirstTests::default()
        };
        let run = ["test adds ... ok", "test pays ... ok"];
        assert_eq!(sorted(&first, &run), ["adds", "pays"]);
    }

    #[test]
    fn tests_that_a_review_has_named_come_before_all() {
        for (named, ours) in [
            ("pays_late", "test shop::pays_late ... ok"),
            ("shop::pays_late", "PASS [   0.005s] app shop::pays_late"),
            (
                "TestShop.test_pays",
                "a/test_shop.py::TestShop::test_pays PASSED",
            ),
            ("sums > pays 1.5 yen", "✓ a.test.ts > sums > pays 1.5 yen"),
            ("ShopTest > pays()", "ShopTest > pays() PASSED"),
        ] {
            let first = FirstTests {
                changed: vec![changed("src/money.rs", "fn adds() {}")],
                named: vec![named.into()],
                ..FirstTests::default()
            };
            let all = sorted(&first, &["test other ... ok", "test adds ... ok", ours]);
            assert!(ours.contains(&all[0]), "{all:?}");
            assert_eq!(all[1..], ["adds", "other"]);
        }
    }
}
