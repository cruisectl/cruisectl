//! Whether a change is small and tidies up.

use crate::domain::tidy_up::{
    AfterTidyUp, MOST_FILES, MOST_LINES, NoTidyUp, RefusedTidyUp, TidyChange, judge,
};
use crate::domain::weakened::{FilePair, Text, WantedTexts, weakened_from};

fn whole(text: &str) -> Text {
    Text::Whole(text.into())
}

fn file(path: &str, was: Option<Text>, now: Option<Text>) -> FilePair {
    FilePair {
        path: path.into(),
        old_path: None,
        was,
        now,
    }
}

fn changed(path: &str, was: &str, now: &str) -> FilePair {
    file(path, Some(whole(was)), Some(whole(now)))
}

fn new(path: &str, now: &str) -> FilePair {
    file(path, None, Some(whole(now)))
}

fn judged(files: &[FilePair]) -> TidyChange {
    // The user's command for the tests names a script.
    let used = WantedTexts::new(Vec::new(), &[], "scripts/check.sh");
    let used = used.done().expect("nothing to read");
    judge(files, &weakened_from(files, &used))
}

fn refused(why: NoTidyUp, path: &str) -> TidyChange {
    let path = path.into();
    TidyChange::Refused(RefusedTidyUp { why, path })
}

fn lines(count: u32) -> String {
    (0..count).map(|i| format!("let a{i} = {i};\n")).collect()
}

#[test]
fn nothing_worth_it_makes_no_pull_request() {
    let same = changed("src/pay.rs", "fn pay() {}\n", "fn pay() {}\n");
    for files in [vec![], vec![same]] {
        let change = judged(&files);
        assert_eq!(change, TidyChange::Nothing);
        assert_eq!(change.next(false), AfterTidyUp::End);
        assert_eq!(change.next(true), AfterTidyUp::End);
    }
}

#[test]
fn a_small_change_goes_on() {
    let change = judged(&[changed("src/pay.rs", "fn a() {}\n", "fn b() {}\n")]);
    assert_eq!(change, TidyChange::Small);
    assert_eq!(change.next(false), AfterTidyUp::GoOn);
    assert_eq!(change.next(true), AfterTidyUp::GoOn);
}

#[test]
fn lines_that_come_and_go_both_count() {
    let half = MOST_LINES / 2;
    let was = lines(half);
    let now = was.replace("let", "const");
    let files = [changed("src/pay.rs", &was, &now)];
    assert_eq!(judged(&files), TidyChange::Small);
    let more = [changed("src/pay.rs", &was, &format!("{now}x\n"))];
    assert_eq!(judged(&more), TidyChange::TooLarge);
    let two = [&files[..], &[new("src/x.rs", "x\n")]].concat();
    assert_eq!(judged(&two), TidyChange::TooLarge);
}

#[test]
fn too_many_files_are_too_large() {
    let mut files: Vec<_> = (0..MOST_FILES)
        .map(|i| new(&format!("src/a{i}.rs"), "x\n"))
        .collect();
    assert_eq!(judged(&files), TidyChange::Small);
    files.push(new("src/b.rs", "x\n"));
    assert_eq!(judged(&files), TidyChange::TooLarge);
}

/// A file that only moves is one of them, and one that is the same is none.
#[test]
fn only_files_that_change_count() {
    let mut files: Vec<_> = (0..MOST_FILES)
        .map(|i| new(&format!("src/a{i}.rs"), "x\n"))
        .collect();
    files.push(changed("src/same.rs", "x\n", "x\n"));
    assert_eq!(judged(&files), TidyChange::Small);
    files.push(FilePair {
        old_path: Some("src/old.rs".into()),
        ..changed("src/moved.rs", "x\n", "x\n")
    });
    assert_eq!(judged(&files), TidyChange::TooLarge);
}

#[test]
fn generated_files_do_not_count() {
    let head = "// @generated\n";
    let many = format!("{head}{}", lines(MOST_LINES + 1));
    let mut files: Vec<_> = (0..=MOST_FILES)
        .map(|i| changed(&format!("src/api{i}.rs"), head, &many))
        .collect();
    files.push(new("src/pay.rs", "x\n"));
    assert_eq!(judged(&files), TidyChange::Small);
    // An agent can write that line too.
    let new = [new("src/api.rs", &many)];
    assert_eq!(judged(&new), TidyChange::TooLarge);
}

#[test]
fn an_agent_is_asked_for_less_only_once() {
    let change = TidyChange::TooLarge;
    assert_eq!(change.next(false), AfterTidyUp::AskForLess);
    assert_eq!(change.next(true), AfterTidyUp::Drop);
}

#[test]
fn what_is_no_tidying_up_is_dropped_at_once() {
    let change = refused(NoTidyUp::Test, "tests/pay.rs");
    assert_eq!(change.next(false), AfterTidyUp::Drop);
    assert_eq!(change.next(true), AfterTidyUp::Drop);
}

const TESTED: &str = "fn pay() {}\n
#[cfg(test)]
mod tests {
    fn sum() -> u32 { 2 }

    #[test]
    fn pays() {
        let sum = sum();
        assert_eq!(sum, 2);
    }
}
";

#[test]
fn a_changed_test_is_no_tidy_up() {
    let path = "src/pay.rs";
    let change = |from: &str, to: &str| {
        assert!(TESTED.contains(from), "{from}");
        judged(&[changed(path, TESTED, &TESTED.replace(from, to))])
    };
    let test = refused(NoTidyUp::Test, path);
    assert_eq!(change("(sum, 2)", "(sum, 3)"), test);
    // More in an old test can end it early.
    assert_eq!(
        change("        let sum", "        go();\n        let sum"),
        test
    );
    // What a test uses is a part of it.
    assert_eq!(change("{ 2 }", "{ 3 }"), test);
    assert_eq!(
        change("    #[test]\n", "    #[test]\n    #[cfg(unix)]\n"),
        { refused(NoTidyUp::WeakerCheck, path) }
    );
    assert_eq!(
        change("fn pay() {}", "fn pay() { go() }"),
        TidyChange::Small
    );
}

#[test]
fn a_new_test_may_come_along() {
    let more = "    #[test]\n    fn pays_twice() {\n        assert_eq!(sum() * 2, 4);\n    }\n}\n";
    let now = TESTED.trim_end().trim_end_matches('}').to_string() + "\n" + more;
    let files = [
        changed("src/pay.rs", TESTED, &now),
        changed("src/pay/tests.rs", TESTED, &now),
        new("tests/new.rs", "#[test]\nfn a() { assert!(b()); }\n"),
        new("spec/new_spec.rb", "it 'pays' do\nend\n"),
    ];
    assert_eq!(judged(&files), TidyChange::Small);
}

/// It takes nothing away, so its note is for the review.
#[test]
fn a_new_test_can_have_a_condition() {
    let more = "    #[cfg(unix)]\n    #[test]\n    fn pays_twice() { assert!(pay()); }\n}\n";
    let now = TESTED.trim_end().trim_end_matches('}').to_string() + more;
    let files = [changed("src/pay.rs", TESTED, &now)];
    assert_eq!(judged(&files), TidyChange::Small);
}

#[test]
fn test_code_of_rust_is_found_in_every_form() {
    let after = "\nfn pay() { a() }\n";
    for (was, now) in [
        (
            "#[cfg(test)]\nfn sum() -> u32 { 2 }",
            "#[cfg(test)]\nfn sum() -> u32 { 3 }",
        ),
        (
            "#[cfg(test)]\nconst A: u32 = 2;",
            "#[cfg(test)]\nconst A: u32 = 3;",
        ),
        (
            "#[cfg(test)]\nuse a::{b, c};",
            "#[cfg(test)]\nuse a::{b, d};",
        ),
        (
            "#[cfg(test)]\npub(crate) use a::{b, c};",
            "#[cfg(test)]\npub(crate) use a::{b, d};",
        ),
        (
            "#[cfg(test)]\nimpl A { fn a() { 2 } }",
            "#[cfg(test)]\nimpl A { fn a() { 3 } }",
        ),
        (
            "#[cfg(all(test, unix))]\n#[doc(hidden)]\nfn a() { 2 }",
            "#[cfg(all(test, unix))]\n#[doc(hidden)]\nfn a() { 3 }",
        ),
        ("mod tests { fn a() { 2 } }", "mod tests { fn a() { 3 } }"),
        ("#![cfg(test)]\nfn a() { 2 }", "#![cfg(test)]\nfn a() { 3 }"),
    ] {
        let text = |start: &str| format!("{start}{after}");
        let change = judged(&[changed("src/pay.rs", &text(was), &text(now))]);
        assert_eq!(change, refused(NoTidyUp::Test, "src/pay.rs"), "{now}");
    }
    // Only what belongs to the tests.
    let was = format!("#[cfg(test)]\nconst A: u32 = 2;{after}");
    let change = judged(&[changed("src/pay.rs", &was, &was.replace("a()", "b()"))]);
    assert_eq!(change, TidyChange::Small);
}

#[test]
fn files_of_tests_are_known_by_their_paths() {
    let (was, now) = ("a\nb\n", "a\nc\n");
    for path in [
        "tests/common/mod.rs",
        "src/pay/tests.rs",
        "src/pay_test.go",
        "web/pay.spec.ts",
        "web/__tests__/pay.js",
        "app/test_pay.py",
        "lib/pay_spec.rb",
        "lib/pay.feature",
        "tests/data/pay.json",
        "tests/README.md",
        "pay/testdata/pay.golden",
        "src/snapshots/pay.snap",
        "web/__snapshots__/pay.txt",
        "src/__fixtures__/pay.json",
        "Fixtures/pay.json",
        "E2E/pay.ts",
        "golden/pay.txt",
        "src/pay.golden",
        "features/steps/pay.rb",
        "src/testing.rs",
        "src/testutil.go",
        "src/test/java/pay/Money.java",
    ] {
        let change = judged(&[changed(path, was, now)]);
        assert_eq!(change, refused(NoTidyUp::Test, path), "{path}");
        // Somewhere else, maybe nobody runs or finds it.
        let moved = FilePair {
            old_path: Some(path.into()),
            ..changed("docs/pay.txt", was, was)
        };
        let change = judged(&[moved]);
        assert_eq!(change, refused(NoTidyUp::Test, "docs/pay.txt"), "{path}");
        let moved = FilePair {
            old_path: Some(path.into()),
            ..changed("src/new.txt", was, now)
        };
        assert_eq!(
            judged(&[moved]),
            refused(NoTidyUp::Test, "src/new.txt"),
            "{path}"
        );
    }
    for path in [
        "src/latest.rs",
        "docs/testing.md",
        "docs/tests.md",
        "src/contest/a.rs",
        "web/features/pay/form.rs",
    ] {
        let change = judged(&[changed(path, was, now)]);
        assert_eq!(change, TidyChange::Small, "{path}");
    }
}

/// Nobody can tell whether more lines there still ask for the same.
#[test]
fn files_of_tests_that_no_rules_read_stay_as_they_are() {
    for path in ["spec/pay_spec.rb", "tests/data/pay.json", "a/pay.snap"] {
        let change = judged(&[changed(path, "a\n", "a\nb\n")]);
        assert_eq!(change, refused(NoTidyUp::Test, path), "{path}");
        let gone = judged(&[file(path, Some(whole("a\n")), None)]);
        assert_eq!(gone, refused(NoTidyUp::Test, path), "{path}");
        assert_eq!(judged(&[new(path, "a\n")]), TidyChange::Small, "{path}");
    }
}

#[test]
fn a_deleted_or_weaker_test_is_no_tidy_up() {
    let path = "tests/pay.rs";
    let was = "#[test]\nfn pays() { assert!(a()); }\n";
    let gone = judged(&[file(path, Some(whole(was)), None)]);
    assert_eq!(gone, refused(NoTidyUp::WeakerCheck, path));
    // In a generated file it is only a note.
    let head = "// @generated\nfn pay() {}\n";
    let allowed = head.replace("fn", "#[allow(dead_code)]\nfn");
    let change = judged(&[changed("src/api.rs", head, &allowed)]);
    assert_eq!(change, refused(NoTidyUp::WeakerCheck, "src/api.rs"));
    // Its name doesn't say that it has tests, and the mark is outside of them.
    let was = "class TestPay:\n    def test_pays(self):\n        assert pay() == 1\n";
    let slow = format!("@pytest.mark.slow\n{was}");
    let change = judged(&[changed("src/pay.py", was, &slow)]);
    assert_eq!(change, refused(NoTidyUp::Test, "src/pay.py"));
    let allowed = "#[allow(dead_code)]\nfn pay() {}\n";
    let change = judged(&[changed("src/pay.rs", "fn pay() {}\n", allowed)]);
    assert_eq!(change, refused(NoTidyUp::WeakerCheck, "src/pay.rs"));
}

#[test]
fn a_dependency_is_no_tidy_up() {
    for path in [
        "Cargo.toml",
        "crates/pay/Cargo.toml",
        "Cargo.lock",
        "web/package.json",
        "web/yarn.lock",
        "web/package-lock.json",
        "web/pnpm-lock.yaml",
        "go.mod",
        "go.sum",
        "requirements.txt",
        "requirements-dev.txt",
        "requirements/dev.txt",
        "requirements.in",
        "dev-requirements.txt",
        "gems.rb",
        "build.sbt",
        "project/plugins.sbt",
        "flake.nix",
        "ios/Pods/pay/pay.m",
        "Gemfile",
        "gradle/libs.versions.toml",
        "gradle.lockfile",
        "pay/Pay.csproj",
        "pay.gemspec",
        "vendor/pay/pay.go",
        "web/node_modules/pay/index.js",
    ] {
        for file in [
            changed(path, "a\n", "b\n"),
            new(path, "a\n"),
            file(path, Some(whole("a\n")), None),
            FilePair {
                old_path: Some(path.into()),
                ..changed("src/new.txt", "a\n", "a\n")
            },
        ] {
            let expected = refused(NoTidyUp::Dependency, &file.path);
            assert_eq!(judged(&[file]), expected, "{path}");
        }
    }
    // A file can also become one.
    let moved = FilePair {
        old_path: Some("a.txt".into()),
        ..changed("Cargo.toml", "a\n", "a\n")
    };
    let expected = refused(NoTidyUp::Dependency, "Cargo.toml");
    assert_eq!(judged(&[moved]), expected);
    for path in ["docs/requirements/pay.md", "docs/vendors.md", "src/lock.rs"] {
        let change = judged(&[changed(path, "a\n", "b\n")]);
        assert_eq!(change, TidyChange::Small, "{path}");
    }
}

#[test]
fn settings_of_checks_are_no_tidy_up() {
    for path in [
        ".github/workflows/ci.yml",
        "clippy.toml",
        "justfile",
        "AGENTS.md",
        "web/tsconfig.json",
    ] {
        let change = judged(&[changed(path, "a\n", "# only a comment\na\n")]);
        assert_eq!(change, refused(NoTidyUp::Settings, path), "{path}");
        let moved = FilePair {
            old_path: Some(path.into()),
            ..changed("src/new.txt", "a\n", "a\n")
        };
        assert_eq!(
            judged(&[moved]),
            refused(NoTidyUp::Settings, "src/new.txt"),
            "{path}"
        );
    }
}

/// Only the caller knows that a check uses this file.
#[test]
fn a_file_that_the_checks_use_is_no_tidy_up() {
    let script = "scripts/check.sh";
    let change = judged(&[changed(script, "a\n", "b\n")]);
    assert_eq!(change, refused(NoTidyUp::Settings, script));
    let link = |to: &str| Some(Text::Link(to.into()));
    let change = judged(&[file("docs/a", link("b"), link("c"))]);
    assert_eq!(change, refused(NoTidyUp::Settings, "docs/a"));
}

#[test]
fn what_nobody_can_read_is_no_tidy_up() {
    let path = "docs/pay.png";
    let picture = |hash: &str| Some(Text::NotText(hash.into()));
    let large = |hash: &str| Some(Text::TooLarge(hash.into()));
    for file in [
        file(path, picture("a"), picture("b")),
        file(path, None, picture("b")),
        file(path, picture("a"), None),
        file(path, large("a"), Some(whole("a\n"))),
        file(path, Some(whole("a\n")), large("a")),
    ] {
        let change = judged(std::slice::from_ref(&file));
        assert_eq!(change, refused(NoTidyUp::Unreadable, path), "{file:?}");
    }
}

/// To ask for less would not help.
#[test]
fn what_is_no_tidying_up_counts_before_the_size() {
    let files = [
        new("src/pay.rs", &lines(MOST_LINES + 1)),
        changed("tests/pay.json", "a\n", "b\n"),
    ];
    assert_eq!(judged(&files), refused(NoTidyUp::Test, "tests/pay.json"));
}
