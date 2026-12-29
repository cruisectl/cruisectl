use super::StoryKey;

fn key(text: &str) -> StoryKey {
    StoryKey(text.into())
}

#[test]
fn the_project_of_an_issue_is_its_repo() {
    let cases = [
        ("PAY-12", Some("PAY")),
        ("shop/pay#12", Some("shop/pay")),
        ("shop/my-pay#12", Some("shop/my-pay")),
        ("my-shop/pay#12", Some("my-shop/pay")),
        ("12", None),
    ];
    for (text, project) in cases {
        assert_eq!(key(text).project(), project, "{text}");
    }
}

#[test]
fn a_story_has_its_page_on_its_own_site() {
    let page = |text: &str, site: &str| key(text).page_on(site);
    let cases = [
        ("PAY-1", "shop.example", "https://shop.example/browse/PAY-1"),
        (
            "shop/my-pay.js#12",
            "github.com",
            "https://github.com/shop/my-pay.js/issues/12",
        ),
        (
            "shop/pay#12",
            "example.ghe.com",
            "https://example.ghe.com/shop/pay/issues/12",
        ),
    ];
    for (text, site, expected) in cases {
        assert_eq!(page(text, site).as_deref(), Some(expected), "{text}");
    }

    // A key of the other service was saved for another board.
    for (text, site) in [
        ("shop/pay#12", "shop.example"),
        ("shop/pay#12", "github.com.example"),
        ("PAY-1", "github.com"),
        ("PAY-1", "example.ghe.com"),
    ] {
        assert_eq!(page(text, site), None, "{text} on {site}");
    }
}

#[test]
fn a_page_is_only_made_of_a_plain_key() {
    for text in ["", "../admin", "PAY-1?x=1", "PAY 1", "PAY-1#a", "PÄY-1"] {
        assert_eq!(key(text).page_on("shop.example"), None, "{text}");
    }
    for text in [
        "shop/..#12",
        "../pay#12",
        "shop/pay#12?x=1",
        "shop/p\u{e4}y#12",
    ] {
        assert_eq!(key(text).page_on("github.com"), None, "{text}");
    }
}

#[test]
fn an_issue_of_the_same_repo_needs_only_its_number() {
    for (story, repo, expected) in [
        ("shop/pay#12", "Shop/Pay", "#12"),
        ("shop/pay#12", "shop/web", "shop/pay#12"),
        ("PAY-12", "shop/pay", "PAY-12"),
    ] {
        assert_eq!(key(story).named_in(repo), expected);
    }
}

#[test]
fn only_a_repo_with_a_number_is_an_issue() {
    assert_eq!(
        key("shop/my-pay.js#12").issue(),
        Some(("shop/my-pay.js", 12))
    );

    let others = [
        "PAY-12",
        "#12",
        "pay#12",
        "shop/pay",
        "shop/pay#",
        "shop/pay#x",
        "shop/pay#+12",
        "shop/pay#12#13",
        "shop/pay#99999999999",
        "shop/pay/x#12",
        "shop/..#12",
        "shop/p y#12",
    ];
    for text in others {
        assert_eq!(key(text).issue(), None, "{text}");
    }
}
