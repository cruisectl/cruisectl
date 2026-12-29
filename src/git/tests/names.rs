use std::collections::HashSet;
use std::process::Command;

use super::world::World;
use crate::config::DEFAULT_BRANCH;
use crate::domain::{OwnTaskKind, StoryKey, issues_in_branch};
use crate::git::{GitError, NameError, Taken, branch_name, check_branch};
use crate::github::mentions;

const REPO: &str = "shop/pay";

fn name(title: &str) -> String {
    named(DEFAULT_BRANCH, title).expect("should name")
}

fn named(pattern: &str, title: &str) -> Result<String, NameError> {
    branch_name(
        REPO,
        pattern,
        &StoryKey("PAY-142".to_string()),
        title,
        "Story",
    )
}

#[test]
fn a_title_becomes_words_with_hyphens() {
    let cases = [
        ("Round totals", "feat/PAY-142-round-totals"),
        ("  Round -- totals!  ", "feat/PAY-142-round-totals"),
        ("Don't round 2.5 up", "feat/PAY-142-dont-round-2-5-up"),
        (
            "Größe ändern: Übersicht für",
            "feat/PAY-142-groesse-aendern-uebersicht-fuer",
        ),
        ("U\u{308}bersicht", "feat/PAY-142-uebersicht"),
        ("Café à la carte", "feat/PAY-142-cafe-a-la-carte"),
        ("合計", "feat/PAY-142"),
        ("", "feat/PAY-142"),
    ];

    for (title, expected) in cases {
        assert_eq!(name(title), expected);
    }
}

#[test]
fn a_title_adds_no_options_folders_or_steps_up() {
    let titles = [
        "--force",
        "../../etc/passwd",
        "a/b/c",
        "x.lock",
        "@{-1}",
        "main:main",
        "+refs/heads/main",
        "a\0b\nc",
        "{key}{title}",
        "$(touch marker)",
        "\u{202e}abc",
    ];

    for title in titles {
        let name = name(title);
        let rest = name.strip_prefix("feat/PAY-142").expect("start");
        let is_plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        assert!(rest.chars().all(is_plain), "{name}");
        assert!(!rest.contains("--"), "{name}");
    }
}

#[test]
fn a_long_title_is_cut_at_a_word() {
    let title = "round the totals of every single invoice ".repeat(1000);
    let long = name(&title);
    assert!(long.len() <= 100, "{long}");
    assert!(long.len() > 80, "{long}");
    let words: Vec<&str> = title.split(' ').collect();
    let last = long.rsplit('-').next().expect("word");
    assert!(words.contains(&last), "{long}");

    assert_eq!(name(&"x".repeat(5000)).len(), 100);
}

#[test]
fn the_pattern_decides_the_form() {
    let cases = [
        ("{type}/{key:lower}-{title}", "feat/pay-142-round-totals"),
        ("alex/{title}/{key}", "alex/round-totals/PAY-142"),
        ("{key}", "PAY-142"),
    ];
    for (pattern, expected) in cases {
        assert_eq!(named(pattern, "Round totals").as_deref(), Ok(expected));
    }
    assert_eq!(
        named("alex/{title}/{key}", "").as_deref(),
        Ok("alex/PAY-142")
    );
}

#[test]
fn a_bad_pattern_is_named() {
    for pattern in ["{typ}/{key}", "{key", "{key:upper}"] {
        let error = named(pattern, "x").expect_err("bad");
        assert!(matches!(error, NameError::Pattern(_)), "{error}");
    }
    for pattern in [
        "-{key}",
        "a..{key}",
        "/{key}",
        "{key}/",
        "a b/{key}",
        "ä/{key}",
        "x/-{key}",
        "",
    ] {
        let error = named(pattern, "x").expect_err("bad");
        assert!(matches!(error, NameError::Invalid(_)), "{pattern}: {error}");
    }
    let error = named(&format!("{}/{{key}}", "x".repeat(100)), "y").expect_err("long");
    assert!(matches!(error, NameError::TooLong(_)), "{error}");
}

#[test]
fn the_type_comes_from_the_issue_type() {
    let cases = [
        ("Bug", "fix/PAY-142"),
        ("Task", "feat/PAY-142"),
        ("Chore", "chore/PAY-142"),
    ];
    for (issue_type, expected) in cases {
        let key = StoryKey("PAY-142".to_string());
        let name = branch_name(REPO, "{type}/{key}", &key, "x", issue_type);
        assert_eq!(name.as_deref(), Ok(expected));
    }
}

fn of(key: &str, pattern: &str, title: &str) -> String {
    let name = branch_name(REPO, pattern, &StoryKey(key.into()), title, "Bug");
    name.unwrap_or_else(|error| panic!("{key}: {error}"))
}

#[test]
fn an_issue_is_named_by_its_number_and_that_of_another_repo_also_by_the_repo() {
    let cases = [
        ("shop/pay#12", "fix/12-tax"),
        ("Shop/Pay#12", "fix/12-tax"),
        ("shop/Web.js#12", "fix/shop.Web.js_12-tax"),
        ("other/pay#12", "fix/other.pay_12-tax"),
        ("shop/.github#12", "fix/shop._.github_12-tax"),
        ("shop/a..b#12", "fix/shop.a._.b_12-tax"),
        ("shop/web.#12", "fix/shop.web._12-tax"),
    ];
    for (key, expected) in cases {
        assert_eq!(of(key, DEFAULT_BRANCH, "Tax"), expected);
        // Nobody would find it again if the key were another one then.
        let without = expected.trim_end_matches("-tax");
        assert_eq!(of(key, DEFAULT_BRANCH, ""), without);
    }
    assert_eq!(of("shop/Web#12", "{key:lower}", ""), "shop.web_12");
}

/// An agent would go on in the files of another story.
#[test]
fn no_two_issues_share_a_branch() {
    let keys = [
        "one/pay#12",
        "two/pay#12",
        "shop/my.pay#12",
        "shop/my-pay#12",
        "shop/my_pay#12",
        "shop/my--pay#12",
        "shop/pay-#12",
        "shop/pay_#12",
        "shop/pay.#12",
        "shop/pay_1#2",
        "shop/a..b#12",
        "shop/a._.b#12",
        "shop/a.__.b#12",
        "shop/a.b#12",
        "shop/.b#12",
        "shop/_.b#12",
        "shop/7#12",
        "shop/web#7",
        "shop/pay#7",
        "shop/pay#12",
    ];
    for title in ["", "12 tax", "7"] {
        let names: HashSet<_> = keys
            .iter()
            .map(|key| of(key, DEFAULT_BRANCH, title))
            .collect();
        assert_eq!(names.len(), keys.len(), "{title:?}: {names:?}");
    }
}

/// Its pull request would belong to that story for everybody who has it on the board.
#[test]
fn the_branch_of_an_issue_names_no_story_of_jira() {
    for key in ["shop/pay#12", "shop/web#12", "my-shop/my-pay#12", "a1/b2#3"] {
        for title in ["", "Tax", "2 rates"] {
            let branch = of(key, DEFAULT_BRANCH, title);
            assert_eq!(mentions(&branch, "", ""), [], "{branch}");
        }
    }
}

/// Other programs link branches with stories too, and may not look at what stands around a
/// key: some take `TIDY-3` out of `tidy-3f2a9c0b`, or `C0B-2` out of `3f2a9c0b-2-sums`.
#[test]
fn the_branch_of_an_own_task_names_no_story_for_any_program() {
    let ids = [0, 0x3f2a_9c01 << 96, 0x1234_5678 << 96, u128::MAX];
    let titles = [
        ("", ""),
        ("One sum", "one-sum"),
        ("2 sums", "sums"),
        ("Use UTF-8 in 3 files", "use-utf-in-files"),
        ("Fix issue 7", "fix-issue"),
        ("2026", ""),
    ];
    for id in ids.map(uuid::Uuid::from_u128) {
        for kind in [OwnTaskKind::Rule, OwnTaskKind::TidyUp] {
            let key = kind.key(id);
            let named = key.0.replace(':', ".");
            for (title, words) in titles {
                let gap = if words.is_empty() { "" } else { "-" };
                for (pattern, expected) in [
                    (DEFAULT_BRANCH, format!("chore/{named}{gap}{words}")),
                    ("{key:lower}-{title}", format!("{named}{gap}{words}")),
                    ("x/{title}-{key}", format!("x/{words}{gap}{named}")),
                ] {
                    let name = branch_name(REPO, pattern, &key, title, OwnTaskKind::WORK_TYPE);
                    let branch = name.expect("a name");
                    assert_eq!(branch, expected);
                    let mut behind = branch.split('-').skip(1);
                    let is_number = |text: &str| text.starts_with(|c: char| c.is_ascii_digit());
                    assert!(!behind.any(is_number), "{branch}");
                    assert_eq!(mentions(&branch, "", ""), [], "{branch}");
                    assert_eq!(issues_in_branch(&branch, REPO), [], "{branch}");
                }
            }
        }
    }
}

#[test]
fn the_longest_name_of_a_repo_still_leaves_room_for_a_branch() {
    let key = format!("{}/{}#4294967295", "o".repeat(39), "r".repeat(100));
    let branch = of(&key, DEFAULT_BRANCH, "Round the totals");
    assert!(branch.ends_with("_4294967295-round-the-totals"), "{branch}");
}

#[test]
fn a_key_that_is_no_key_is_refused() {
    let keys = [
        "",
        "../x",
        "-x",
        "PAY 1",
        "PAY/1",
        "{title}",
        "shop/pay#x",
        "shop/pay/x#1",
    ];
    for key in keys {
        let error = branch_name(REPO, DEFAULT_BRANCH, &StoryKey(key.to_string()), "x", "Bug");
        assert_eq!(error, Err(NameError::Key(key.to_string())));
    }
}

#[test]
fn the_check_is_as_strict_as_git() {
    let pieces = [
        "a", "/", ".", "-", "..", ".lock", "@", "{", " ", "~", "\\", "*", "é", "HEAD",
    ];
    let mut names: Vec<String> = pieces.iter().map(ToString::to_string).collect();
    for first in pieces {
        for second in pieces {
            names.extend(pieces.map(|third| format!("{first}{second}{third}")));
        }
    }
    let allowed: Vec<String> = names
        .into_iter()
        .filter(|x| check_branch(x).is_ok())
        .collect();
    assert!(allowed.len() > 50, "{allowed:?}");

    for name in allowed {
        let mut git = Command::new("git");
        let git = git.args(["check-ref-format", &format!("refs/heads/{name}")]);
        assert!(git.status().expect("git").success(), "{name}");
    }
}

#[tokio::test]
async fn a_long_branch_gets_a_short_folder() {
    let world = World::new().await;
    let start = format!("feat/{}/{}", "é".repeat(110), "a".repeat(200));
    let (one, two) = (format!("{start}b"), format!("{start}c"));

    let folder = world.create_for(&one).await;
    let other = world.create_for(&two).await;

    let name = folder.path().file_name().expect("name").len();
    assert!(name <= 200, "{name}");
    assert_ne!(folder.path(), other.path());
    let all = world.folders.list().await.expect("list");
    assert_eq!(all, [folder.clone(), other]);
    world.work(&folder, "round.rs");
    world.push(&folder).await.expect("push");
    let trashed = world.remove(&folder).await.expect("remove");
    assert_eq!(trashed.branch, one);
    let trash = world.folders.all_in("trash").await.expect("trash").entries;
    assert_eq!(world.folders.restore(&trash[0]).await, Ok(folder));
    assert!(check_branch(&"x".repeat(241)).is_err());
}

/// Nobody can say which one a folder belongs to then.
#[tokio::test]
async fn two_branches_never_share_a_folder() {
    let world = World::new().await;
    let branch = format!("feat/{}/{}", "a".repeat(120), "b".repeat(120));
    let folder = world.create_for(&branch).await;
    let names = world.path("data/git/names/shop/pay");
    let name = folder.path().file_name().expect("name");
    std::fs::write(names.join(name), "feat/other").expect("write");

    let base = world.commit_of("remote", "main");
    let created = world.folders.create(&branch, &base).await;

    let taken = Taken::Path(folder.path().to_path_buf());
    assert_eq!(created, Err(GitError::Taken(taken)));
    assert_eq!(world.folders.list().await, Ok(vec![]));
}

/// Its title comes after it in the name.
#[test]
fn an_issue_comes_before_another_one_that_its_title_names() {
    for key in [
        "shop/pay#12",
        "Shop/Pay#12",
        "shop/web_2#12",
        "shop/a..b#12",
    ] {
        let key = StoryKey(key.into());
        for title in [
            "Fix regression of issue 7",
            "Issue-7: totals",
            "7 rates, like GH-8",
            "Undo web_7",
        ] {
            let name = branch_name(REPO, DEFAULT_BRANCH, &key, title, "Bug").expect("a name");
            let first = &issues_in_branch(&name, REPO)[0].0;
            assert!(first.0.eq_ignore_ascii_case(&key.0), "{first} in {name}");
        }
    }
}
