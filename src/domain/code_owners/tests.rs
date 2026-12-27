use super::*;

/// Who owns this path with this file.
fn owners(file: &str, path: &str) -> Vec<String> {
    let owners = CodeOwners::read(file);
    owners.of(path).iter().map(ToString::to_string).collect()
}

fn owns(pattern: &str, path: &str) -> bool {
    !owners(&format!("{pattern} @lena"), path).is_empty()
}

#[test]
fn a_pattern_matches_like_on_github() {
    let all: [(&str, &[&str], &[&str]); 14] = [
        ("*", &["a", "a/b/c.rs", ".github/x"], &[]),
        ("*.js", &["a.js", "src/deep/a.js"], &["a.jsx", "a.js.map"]),
        (
            "/build/logs/",
            &["build/logs/a", "build/logs/b/c"],
            &["x/build/logs/a", "build/logs"],
        ),
        (
            "docs/*",
            &["docs/start.md"],
            &["docs/build/trouble.md", "docs", "x/docs/start.md"],
        ),
        ("apps/", &["apps/a", "x/apps/a/b"], &["apps", "myapps/a"]),
        ("/docs/", &["docs/a", "docs/b/c"], &["x/docs/a"]),
        (
            "/apps/github",
            &["apps/github", "apps/github/a/b"],
            &["apps/github2", "x/apps/github"],
        ),
        (
            "**/logs",
            &["logs/a", "build/logs/a", "deep/build/logs/b/c"],
            &["catalogs/a"],
        ),
        (
            "src/**/test.rs",
            &["src/test.rs", "src/a/b/test.rs"],
            &["test.rs", "x/src/test.rs"],
        ),
        ("src/**", &["src/a", "src/a/b"], &["src", "x/src/a"]),
        (
            "src/pay*",
            &["src/pay.rs", "src/payment/a"],
            &["src/a/pay.rs"],
        ),
        ("a?c", &["abc", "x/aüc"], &["ac", "a/c", "abbc"]),
        ("/a\\ b.md", &["a b.md"], &["a", "b.md"]),
        ("Makefile", &["Makefile", "x/Makefile"], &["makefile"]),
    ];
    for (pattern, its, others) in all {
        for path in its {
            assert!(owns(pattern, path), "{pattern} owns {path}");
        }
        for path in others {
            assert!(!owns(pattern, path), "{pattern} doesn't own {path}");
        }
    }
}

#[test]
fn the_last_pattern_that_matches_counts() {
    let file = "
# Everybody else
*       @shop/all
*.rs    @lena @shop/rust   # inline
/src/pay/ pay@example.com
/src/pay/open
";
    assert_eq!(owners(file, "README.md"), ["@shop/all"]);
    assert_eq!(owners(file, "src/main.rs"), ["@lena", "@shop/rust"]);
    assert_eq!(owners(file, "src/pay/main.rs"), ["pay@example.com"]);
    // Without a name behind it, nobody owns it.
    assert_eq!(owners(file, "src/pay/open/a.rs"), [""; 0]);
}

/// GitHub skips a line that it can't read, so the one before it counts.
#[test]
fn a_line_that_github_does_not_read_is_skipped() {
    let file = "* @lena\n*.rs nobody\n*.js @\n";
    assert_eq!(owners(file, "a.rs"), ["@lena"]);
    assert_eq!(owners(file, "a.js"), ["@lena"]);
    assert!(!CodeOwners::read(file).is_unclear());

    for line in ["!a.rs @alex", "[ab].rs @alex", "\\#a @alex"] {
        let file = format!("* @lena\n{line}\n");
        let owners = CodeOwners::read(&file);
        assert!(owners.is_unclear(), "{line}");
        assert_eq!(owners.of("a.rs"), ["@lena"]);
    }
}

/// A pattern of stars must not try every way to share out a long name.
#[test]
fn many_stars_take_no_time() {
    let pattern = format!("{}b", "*a".repeat(200));
    let path = "a".repeat(4000);
    let deep = format!("{}x", "**/a/".repeat(200));
    let folders = "a/".repeat(2000);
    let start = std::time::Instant::now();
    assert!(!owns(&pattern, &path));
    assert!(!owns(&deep, &folders));
    assert!(start.elapsed().as_secs() < 5);
}

#[test]
fn everybody_who_owns_a_file_is_named_once() {
    let file = CodeOwners::read("* @lena\n*.rs @shop/rust @LENA @alex\n");
    let all = file.of_all(["a.md", "b.rs", "c.rs"].into_iter(), Some("alex"));
    assert_eq!(all, Some(vec!["@lena".to_owned(), "@shop/rust".into()]));
}

/// Better to say that nobody knows than to keep the user waiting.
#[test]
fn too_much_to_compare_is_no_answer() {
    let file = "a.rs @lena\n".repeat(60_000);
    let paths: Vec<String> = (0..3000).map(|nth| format!("src/{nth}.rs")).collect();
    let all = CodeOwners::read(&file).of_all(paths.iter().map(String::as_str), None);
    assert_eq!(all, None);
}
