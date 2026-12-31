//! Which tests of a run a reviewer has to see first, since the list of all can be too long.
//!
//! It only decides about the order. So one that could be of these files as well comes before
//! those that surely aren't.

use std::collections::{HashMap, HashSet};

use crate::domain::proof::{Form, Written, is_go_test};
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
    /// The files have all of its words, as if its name had been put together there, or only a
    /// part of it.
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
            let own = test.own_names();
            let is_named = own.iter().any(|name| named.contains(name));
            if is_named || named.contains(test.short()) {
                return Rank::Named;
            }
            let is_ours = test
                .file()
                .map(|file| *ours.entry(file).or_insert_with(|| self.has(file)));
            let is_word = |word: &str| found.words.contains(word);
            let is_title = |name: &str| found.titles.contains(name);
            // A part of a test in Go often has a usual name, such as `empty`, and tests of other
            // files have it too.
            let is_go = test.form == Form::Go;
            let is_there = |name: &&str| {
                if is_go {
                    is_go_test(name) && is_word(name)
                } else {
                    is_title(name) || is_word(name)
                }
            };
            let may_be_there = |name: &&str| {
                if is_go {
                    is_title(name)
                } else {
                    words(name).next().is_some() && words(name).all(is_word)
                }
            };
            match is_ours {
                Some(true) => Rank::InFile,
                None if own.iter().any(is_there) => Rank::InFile,
                _ if own.iter().any(may_be_there) => Rank::MaybeInFile,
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

    /// What the files have of the names of these tests. All that they say can be far more.
    fn found<'a>(&self, tests: &[&'a Written]) -> Found<'a> {
        let own = tests.iter().flat_map(|test| test.own_names());
        let wanted: HashSet<&str> = own.flat_map(|own| words(own).chain([own])).collect();
        let texts = self.files().filter_map(|(_, text)| match text {
            Some(Text::Whole(text)) => Some(&**text),
            _ => None,
        });
        let mut found = Found::default();
        for text in texts {
            let words = words(text).filter_map(|word| wanted.get(word));
            found.words.extend(words);
            let titles = quoted(text).filter_map(|title| {
                // Go writes a title without spaces.
                let of_go = || wanted.get(&*title.replace(' ', "_"));
                wanted.get(title).or_else(of_go)
            });
            found.titles.extend(titles);
        }
        found
    }
}

/// The parts of names that stand in the files.
#[derive(Default)]
struct Found<'a> {
    words: HashSet<&'a str>,
    /// Those that stand between quotes.
    titles: HashSet<&'a str>,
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

    /// Without the file, they stay as the run has them.
    fn assert_ours_is_first(file: &FilePair, other: &str, ours: &str) {
        let first = FirstTests {
            changed: vec![file.clone()],
            ..FirstTests::default()
        };
        let all = sorted(&first, &[other, ours]);
        assert!(
            ours.contains(&all[0]) && !other.contains(&all[0]),
            "{all:?}"
        );
        let none = sorted(&FirstTests::default(), &[other, ours]);
        assert_eq!(none, [&*all[1], &*all[0]]);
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
            assert_ours_is_first(&changed(path, text), other, ours);
        }
    }

    #[test]
    fn a_part_of_a_name_in_a_changed_file_is_enough() {
        for (path, text, other, ours) in [
            (
                "money_suite_test.go",
                "func (s *PaySuite) TestVisa() {}",
                "--- PASS: TestShopSuite/TestCard (0.00s)",
                "--- PASS: TestPaySuite/TestVisa (0.00s)",
            ),
            (
                "helper_test.go",
                "func all(t *testing.T) { t.Run(\"takes visa\", pay) }",
                "--- PASS: TestMoney/takes_cash (0.00s)",
                "--- PASS: TestMoney/takes_visa#01 (0.00s)",
            ),
            (
                "src/money.test.ts",
                "it('rejects amounts > 1000', () => {}); // 5 > 1000",
                "✓ rejects cards > 1000",
                "✓ sums > rejects amounts > 1000",
            ),
            (
                "src/money.test.ts",
                "it(`rejects ${n} yen > 1000`, check)",
                "✓ rejects 5 cards > 1000",
                "✓ rejects 5 yen > 1000",
            ),
            (
                "src/money.test.ts",
                "for (const [n] of table) it(names(n), check)",
                "✓ |web| src/shop.test.ts > adds > 1",
                "✓ |web| src/money.test.ts > adds > 1",
            ),
        ] {
            assert_ours_is_first(&changed(path, text), other, ours);
        }
    }

    /// Many tests have a part with a usual word, so it only counts as a title, and less than the
    /// name of the test.
    #[test]
    fn a_word_of_the_code_is_no_part_of_a_test_in_go() {
        let text = "func TestVisa(t *testing.T) { t.Run(\"no card\", empty) }";
        let first = FirstTests {
            changed: vec![changed("visa_test.go", text)],
            ..FirstTests::default()
        };
        let run = [
            "--- PASS: TestShop/empty (0.00s)",
            "--- PASS: TestShop/no_card (0.00s)",
            "--- PASS: TestVisa/other (0.00s)",
        ];

        let all = sorted(&first, &run);

        assert_eq!(
            all,
            ["TestVisa/other", "TestShop/no_card", "TestShop/empty"]
        );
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
            ("TestVisa", "--- PASS: TestShop/TestVisa (0.00s)"),
            ("pays > 5", "✓ sums > pays > 5"),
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
