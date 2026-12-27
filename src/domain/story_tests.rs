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
