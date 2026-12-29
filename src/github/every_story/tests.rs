use super::*;

fn found(text: &str) -> Vec<StoryKey> {
    every_story_in(text, &["shop/pay".into()])
}

fn has(text: &str, key: &str) -> bool {
    found(text).contains(&StoryKey(key.into()))
}

#[test]
fn an_issue_is_found_however_it_is_written() {
    for text in [
        "shop/web#12",
        "see shop/web#12a",
        "(shop/web#12.)",
        "shop/web#12.5",
        "Shop/Pay#3, shop/web#12",
        "shop/pay#3/shop/web#12",
        "github.com/shop/web#12",
        "https://github.com/shop/web#12",
        "https://github.com/shop/web.git#12",
        "https://github.com/shop/web/#12",
        "../shop/web#12",
        "修正shop/web#12",
        "shop/web#12番",
        "shop/web＃12",
        "shop/web#\u{200d}12",
        "sh\u{200b}op/web#12",
        "_shop/web#12_",
        "**shop/web**#12",
        "`shop/web`#12",
        "`shop/web#12`",
        "shop/web\\#12",
        "[shop/web](https://github.com/shop/web)#12",
        "shop/web (#12)",
        "shop/web #12",
        "shop/web GH-12",
        "https://github.com/shop/web/issues/12",
        "詳細https://github.com/shop/web/issues/12番",
        "HTTPS://GITHUB.COM/shop/web/ISSUES/12",
        "https://Acme.ghe.com/shop/web/issues/12.",
        "[It](https://acme.ghe.com/shop/web/issues/12#issuecomment-5)",
        "https://git.acme.test:8443/shop/web/issues/12",
        "https://api.github.com/repos/shop/web/issues/12",
        "https://github.com/shop/web/pull/12/files",
        "https://github.com/shop%2Fweb%2fissues/12",
        "https://github.com/search?q=shop%2Fweb%2312",
        "https://github.com/orgs/shop/projects/3?pane=issue&itemId=9&issue=shop%7Cweb%7C12",
        "issue=shop|web|12&x=1",
        "shop/web/issues/12",
    ] {
        assert!(has(text, "shop/web#12"), "{text}");
    }
    assert!(has("my-shop/Web.js_2#12", "my-shop/Web.js_2#12"));
    assert!(has("shop/my\\_web#12", "shop/my_web#12"));
    assert!(has("shop/.github#12", "shop/.github#12"));
    assert!(has("shop/2024#12", "shop/2024#12"));
    assert!(has("a_b/web\u{2011}x#12", "a_b/web-x#12"));
}

/// The owner is the one of the repo to which the text belongs.
#[test]
fn an_issue_without_its_owner_can_be_in_this_repo_or_beside_it() {
    for text in [
        "web#12",
        "_web#12_",
        "**web**#12",
        "web (#12)",
        "#3/web#12",
        "web/issues/12",
    ] {
        assert!(has(text, "shop/web#12"), "{text}");
        assert!(has(text, "shop/pay#12"), "{text}");
    }
    for text in [
        "#12",
        "Fixes#12",
        "修正#12",
        "##12",
        "#3/#12",
        "#3-#12",
        "#3..#12",
        "#3,#12",
        "GH-12",
        "(gh-12)",
        "/issues/12",
        "shop/web #12",
    ] {
        assert!(has(text, "shop/pay#12"), "{text}");
    }
    // Nothing says whose repo it is.
    for text in ["#12", "web#12", "web/issues/12", "shop/..#12"] {
        assert_eq!(every_story_in(text, &[]), [], "{text}");
    }
    assert_eq!(every_story_in("shop/web#12", &[]).len(), 1);
    let several = every_story_in("web#12", &["acme/pay".into(), "shop/pay".into()]);
    let several = several.iter().map(|key| &*key.0).collect::<Vec<_>>();
    let expected = ["acme/pay#12", "shop/pay#12", "acme/web#12", "shop/web#12"];
    assert_eq!(several, expected);
}

#[test]
fn a_whole_name_leaves_no_doubt_about_the_repo() {
    for text in [
        "shop/web#12",
        "see https://github.com/shop/web/issues/12",
        "issue=shop|web|12",
    ] {
        assert_eq!(found(text), [StoryKey("shop/web#12".into())], "{text}");
    }
    assert_eq!(found("shop/web#12 Shop/Web#12").len(), 1);
}

#[test]
fn a_key_of_jira_is_found_however_it_is_written() {
    for text in [
        "OPS-12",
        "ops-12: Retry",
        "修正OPS-12番",
        "_OPS-12_",
        "[OPS-12]",
        "`OPS-12`",
        "OPS-12a",
        "3OPS-12",
        "OPS\u{2011}12",
        "OPS\u{2013}12",
        "OPS\\-12",
        "OP\u{200d}S-12",
        "https://acme.atlassian.net/browse/OPS-12?x=1",
        "feat/OPS-12-retry",
    ] {
        assert!(has(text, "OPS-12"), "{text}");
    }
}

#[test]
fn a_text_without_a_number_names_nothing() {
    for text in [
        "",
        "#",
        "# 12",
        "#0",
        "#012",
        "#a12",
        "#99999999999",
        "shop/web",
        "OPS-",
        "OPS-0",
        "A-1",
        "-1",
        "high-12x",
        "https://github.com/shop/web/issues/new",
        "issue=shop|web",
        "issue=shop|web|x",
    ] {
        let found = found(text).into_iter();
        let issues: Vec<_> = found.filter(|key| key.issue().is_some()).collect();
        assert_eq!(issues, [], "{text}");
    }
    for text in ["OPS-", "OPS-0", "A-1", "-1", "12-3"] {
        assert_eq!(found(text), [], "{text}");
    }
}

/// Nothing is left out, and it still takes no time.
#[test]
fn a_long_text_is_searched_to_its_end() {
    let many: String = (1..=5000).map(|number| format!("#{number} ")).collect();
    let all = found(&format!("{many} shop/web#7"));
    assert_eq!(all.len(), 5001);
    assert!(all.contains(&StoryKey("shop/web#7".into())));

    let times = |text: &str| text.repeat(100_000);
    for (text, count) in [
        (times("a/") + &times("#1") + &times("/issues/1"), 3),
        (times("-") + &times("#1#") + &times("***"), 1),
        (times("a-") + &times("gh-") + &times("issue=|"), 0),
    ] {
        assert!(found(&text).len() <= count);
    }
}
