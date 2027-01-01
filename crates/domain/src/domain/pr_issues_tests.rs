use super::*;

const PAY: &str = "shop/pay";

fn found(branch: &str) -> Vec<(String, Link)> {
    let found = issues_in_branch(branch, PAY).into_iter();
    found.map(|(key, link)| (key.0, link)).collect()
}

fn is(key: &str, link: Link) -> Vec<(String, Link)> {
    vec![(key.into(), link)]
}

#[test]
fn a_number_at_the_start_of_the_last_part_is_a_guess() {
    for branch in [
        "12",
        "12-round-totals",
        "feat/12-round",
        "a/b/12_x",
        "lena:12-x",
    ] {
        assert_eq!(found(branch), is("shop/pay#12", Link::Number), "{branch}");
    }
    for branch in [
        "feat/round-12",
        "feat/12a",
        "feat/12é",
        "release/12.3",
        "release/12.x",
        "feat/012-x",
        "feat/0",
        "12/round-totals",
        "feat/12345678901",
        "feat/9999999999",
        "v12",
        "",
    ] {
        assert_eq!(found(branch), [], "{branch}");
    }
}

#[test]
fn a_number_after_a_word_for_issues_is_no_guess() {
    for branch in [
        "issue-12",
        "fix/issue-12-round",
        "fix-Issue-12",
        "GH-12",
        "lena/gh-12_x",
    ] {
        assert_eq!(found(branch), is("shop/pay#12", Link::Branch), "{branch}");
    }
    for branch in [
        "tissue-12",
        "high-12",
        "issue-12a",
        "issue-x-12",
        "reissue-gh-",
        "issue-0",
        "fix/issue-12.3",
        "fix/shop.web_12.3",
    ] {
        assert_eq!(found(branch), [], "{branch}");
    }
}

/// Our own names begin with the number and go on with the title, which can name others.
#[test]
fn the_number_at_the_start_comes_before_all_others() {
    let expected = [
        is("shop/pay#12", Link::Number),
        is("shop/pay#7", Link::Number),
    ];
    assert_eq!(
        found("feat/12-fix-regression-of-issue-7"),
        expected.concat()
    );
    let expected = [
        is("shop/pay#12", Link::Number),
        is("shop/pay#7", Link::Branch),
    ];
    assert_eq!(found("issue-7/12-totals"), expected.concat());
    let expected = [
        is("shop/web#12", Link::Branch),
        is("shop/pay#7", Link::Number),
    ];
    assert_eq!(found("feat/shop.web_12-like-issue-7"), expected.concat());
}

#[test]
fn the_word_that_comes_first_counts_first() {
    for branch in ["gh-12-like-issue-7", "issue-12-like-gh-7"] {
        let expected = [
            is("shop/pay#12", Link::Branch),
            is("shop/pay#7", Link::Number),
        ];
        assert_eq!(found(branch), expected.concat(), "{branch}");
    }
}

/// The settings can put the key anywhere, so the other number can be the one that is meant.
#[test]
fn a_word_within_a_name_with_another_number_is_a_guess() {
    for branch in [
        "fix-12-fix-regression-of-issue-7",
        "alex/12/fix-regression-of-issue-7",
        "12/issue-7-totals",
        "alex/12/issue-7-totals",
        "fix/fix-regression-of-issue-7-12",
    ] {
        assert_eq!(found(branch), is("shop/pay#7", Link::Number), "{branch}");
    }
    for branch in ["fix-issue-7", "fix/issue-7-part-2", "fix/v2-of-issue-7"] {
        assert_eq!(found(branch), is("shop/pay#7", Link::Branch), "{branch}");
    }
}

#[test]
fn a_number_that_the_branch_says_twice_is_no_guess() {
    for branch in [
        "feat/12-close-issue-12",
        "fix-issue-12-see-gh-12",
        "12/issue-12-part-2",
    ] {
        let first = found(branch).remove(0);
        assert_eq!(first, ("shop/pay#12".into(), Link::Branch), "{branch}");
    }
}

/// Every name that [`StoryKey::in_branch`] makes leads back to its story.
#[test]
fn the_branch_of_a_story_names_it() {
    let keys = [
        "shop/pay#12",
        "Shop/Pay#12",
        "one/pay#12",
        "shop/my.pay#12",
        "shop/my-pay#12",
        "shop/my_pay#12",
        "shop/pay-#12",
        "shop/pay_#12",
        "shop/pay.#12",
        "shop/pay_1#2",
        "shop/a..b#12",
        "shop/a._.b#12",
        "shop/a.__.b#12",
        "shop/.b#12",
        "shop/_.b#12",
        "shop/_#12",
        "shop/7#12",
    ];
    for key in keys {
        let key = StoryKey(key.into());
        let is_of_repo = key.project().is_some_and(|x| x.eq_ignore_ascii_case(PAY));
        let link = if is_of_repo {
            Link::Number
        } else {
            Link::Branch
        };
        for end in ["", "-tax", "-tax-2027", "-2-rates", "_tax_7", "_7"] {
            for start in ["", "feat/", "lena:feat/"] {
                let branch = format!("{start}{}{end}", key.in_branch(PAY));
                let found = issues_in_branch(&branch, PAY);
                let mut found = found.iter();
                let is_it = |(known, why): &(StoryKey, Link)| {
                    known.0.eq_ignore_ascii_case(&key.0) && *why == link
                };
                assert!(found.any(is_it), "{key} in {branch}");
            }
        }
    }
}

/// Otherwise a longer name with the same start would lead to another story.
#[test]
fn the_last_number_of_another_repo_comes_first() {
    let expected = [
        is("shop/web_12#3", Link::Branch),
        is("shop/web#12", Link::Branch),
    ];
    assert_eq!(found("feat/shop.web_12_3-tax"), expected.concat());
}

#[test]
fn what_is_no_repo_names_no_issue() {
    for branch in [
        "feat/web_12",
        "feat/.web_12",
        "feat/sh op.web_12",
        "shop.web_12/x",
    ] {
        assert_eq!(found(branch), [], "{branch}");
    }
}

#[test]
fn many_numbers_in_a_branch_end_soon() {
    let branch = format!("a.b{}", "_1".repeat(100_000));
    assert!(found(&branch).len() <= 20);
}

#[test]
fn a_story_is_named_in_its_branch() {
    for (story, branch, is_named) in [
        ("PAY-151", "PAY-151-rate-limit", true),
        ("PAY-151", "feat/pay-151", true),
        ("PAY-15", "PAY-151-rate-limit", false),
        ("PAY-151", "PREPAY-151", false),
        ("shop/pay#12", "12-round-totals", true),
        ("shop/pay#12", "PAY-12-round", false),
    ] {
        let story = StoryKey(story.into());
        assert_eq!(story.is_named_in(branch, PAY), is_named, "{story} {branch}");
    }
}
