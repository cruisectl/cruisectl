use serde_json::{Value, json};

use super::*;

fn key(key: &str) -> StoryKey {
    StoryKey(key.into())
}

fn found(text: &str) -> Vec<String> {
    let found = in_text(text, "shop/pay", "github.com").into_iter();
    found.map(|key| key.0).collect()
}

fn closed(total: usize, nodes: &Value) -> Part<ClosedIssue> {
    serde_json::from_value(json!({"totalCount": total, "nodes": nodes})).expect("a list")
}

fn issue(repo: &str, number: u32) -> Value {
    json!({"number": number, "repository": {"nameWithOwner": repo}})
}

fn named(branch: &str, title: &str, body: &str, closed: Option<&Part<ClosedIssue>>) -> PrIssues {
    let texts = PrTexts {
        repo: "shop/pay",
        page: "https://github.com/shop/pay/pull/5",
        branch,
        title,
        body,
    };
    issues(&texts, closed)
}

#[test]
fn an_issue_is_found_in_each_form_that_github_links() {
    for (text, expected) in [
        ("#12", "shop/pay#12"),
        ("Round totals (#12)", "shop/pay#12"),
        ("closes:#12.", "shop/pay#12"),
        ("See GH-12", "shop/pay#12"),
        ("gh-12: totals", "shop/pay#12"),
        ("shop/web#12", "shop/web#12"),
        ("[my-shop/Web.js_2#12]", "my-shop/Web.js_2#12"),
        ("shop/pay#12: Round totals", "shop/pay#12"),
        ("https://github.com/shop/web/issues/12", "shop/web#12"),
        ("(https://www.github.com/shop/web/issues/12)", "shop/web#12"),
        (
            "https://GitHub.com/shop/web/issues/12#issuecomment-5",
            "shop/web#12",
        ),
        ("https://github.com/shop/web/issues/12?x=1", "shop/web#12"),
        ("Fixes #12. And more", "shop/pay#12"),
    ] {
        assert_eq!(found(text), [expected], "{text}");
    }
}

#[test]
fn whatever_only_looks_like_an_issue_is_none() {
    for text in [
        "",
        "#",
        "# 12",
        "#0",
        "#012",
        "#12a",
        "#a12",
        "#99999999999",
        "#9999999999",
        "Release #1.2",
        "gh-1.2",
        "##12",
        "&#39;",
        "x#12",
        "é#12",
        "éshop/pay#12",
        "shop/#12",
        "/#12",
        "shop/pay/web#12",
        "github.com/shop/pay#12",
        "high-12",
        "x-gh-12",
        "https://github.com/shop/pay/pull/12",
        "https://github.com/shop/pay/issues",
        "https://github.com/shop/pay/issues/new",
        "https://github.com/issues/12",
        "https://gitlab.com/shop/pay/issues/12",
        "https://notgithub.com/shop/pay/issues/12",
        "https://github.com.evil.test/shop/pay/issues/12",
        "https://shop.ghe.com/shop/pay/issues/12",
        "https://other.test/github.com/shop/pay/issues/12",
        "shop/pay/issues/12",
    ] {
        assert_eq!(found(text), [] as [&str; 0], "{text}");
    }
}

/// Whoever decides who may read a text asks for each issue that it can mean.
#[test]
fn every_issue_counts_on_each_host_and_however_many_there_are() {
    for (text, expected) in [
        ("#12", "shop/pay#12"),
        ("see shop/web#12", "shop/web#12"),
        ("https://github.com/shop/web/issues/12", "shop/web#12"),
        ("https://Acme.ghe.com/shop/web/issues/12.", "shop/web#12"),
        (
            "[It](https://acme.ghe.com/shop/web/issues/12#issuecomment-5)",
            "shop/web#12",
        ),
        (
            "https://git.acme.test:8443/shop/web/issues/12",
            "shop/web#12",
        ),
        ("see acme.ghe.com/shop/web/issues/12", "shop/web#12"),
        ("see shop/web/issues/12", "shop/web#12"),
        ("shop/web/issues/12", "shop/web#12"),
        ("see (Shop/Web/Issues/12)", "Shop/Web#12"),
    ] {
        let found = every_issue_in(text, "shop/pay");
        assert_eq!(found, [key(expected)], "{text}");
    }
    for text in [
        "/issues/12",
        "web/issues/12",
        "a b/issues/12",
        "/web/issues/1",
    ] {
        assert_eq!(every_issue_in(text, "shop/pay"), [], "{text}");
    }

    let many: String = (1..=5000).map(|number| format!("#{number} ")).collect();
    let found = every_issue_in(&format!("{many} shop/web#7"), "shop/pay");
    assert_eq!(found.len(), 5001);
    assert_eq!(found.last(), Some(&key("shop/web#7")));
}

#[test]
fn issues_come_in_the_order_of_the_text() {
    let text = "https://github.com/shop/web/issues/3 before GH-2, #1 and shop/web#4";
    let expected = ["shop/web#3", "shop/pay#2", "shop/pay#1", "shop/web#4"];
    assert_eq!(found(text), expected);
}

#[test]
fn what_github_closes_comes_before_all_that_the_texts_say() {
    let closed = closed(1, &json!([issue("shop/web", 7)]));
    let body = "Closes shop/web#7, like #7, #4 and #3";
    let found = named("issue-1/2-tax", "Tax (#3)", body, Some(&closed));
    let expected = [
        ("shop/web#7", Link::Closes),
        ("shop/pay#2", Link::Number),
        ("shop/pay#1", Link::Branch),
        ("shop/pay#3", Link::Title),
        ("shop/pay#7", Link::Guess),
        ("shop/pay#4", Link::Guess),
    ];
    assert_eq!(found.named, expected.map(|(name, link)| (key(name), link)));
    assert!(found.knows_closed);
}

/// Its branch and its title say best what it is about.
#[test]
fn of_several_that_it_closes_the_one_that_it_names_first_counts() {
    let closed = closed(
        3,
        &json!([
            issue("Shop/Pay", 1),
            issue("Shop/Pay", 2),
            issue("Shop/Pay", 3)
        ]),
    );
    let first = |branch, title, body| {
        let found = named(branch, title, body, Some(&closed)).named.remove(0);
        assert_eq!(found.1, Link::Closes);
        found.0.0
    };
    assert_eq!(first("feat/tax", "Tax", ""), "Shop/Pay#1");
    assert_eq!(
        first("feat/3-tax", "Tax", "Closes #1, closes #2"),
        "Shop/Pay#3"
    );
    assert_eq!(first("feat/3-tax", "Tax (#2)", ""), "Shop/Pay#3");
    assert_eq!(first("feat/tax", "Tax (#2)", "Closes #3"), "Shop/Pay#2");
    assert_eq!(
        first("feat/tax", "Tax", "Closes #2, closes #1"),
        "Shop/Pay#2"
    );
}

/// Templates have examples there, which GitHub doesn't show.
#[test]
fn what_is_hidden_in_the_text_names_nothing() {
    let body = "<!-- For example: Closes #12 -->\nLike #3 <!-- #4";
    let found = named("feat/tax", "Tax", body, None).named;
    assert_eq!(found, [(key("shop/pay#3"), Link::Guess)]);
}

#[test]
fn an_answer_that_lacks_something_is_not_whole() {
    let knows =
        |closed: Option<&Part<ClosedIssue>>| named("feat/tax", "Tax", "", closed).knows_closed;
    assert!(!knows(None));
    assert!(!knows(Some(&closed(1, &json!([null])))));
    assert!(!knows(Some(&closed(21, &json!([issue("shop/pay", 1)])))));
    assert!(knows(Some(&closed(0, &json!([])))));
}

#[test]
fn a_text_that_is_made_to_be_a_burden_ends_soon() {
    let many: String = (1..=5000).map(|number| format!("#{number} ")).collect();
    let closed = closed(1, &json!([issue("shop/pay", 9999)]));
    let found = named("feat/tax", "Tax", &many, Some(&closed)).named;
    assert_eq!(found.len(), MOST_NAMED);
    assert_eq!(found[0], (key("shop/pay#9999"), Link::Closes));

    let text = "a/".repeat(100_000) + &"#1".repeat(100_000) + &"/issues/1".repeat(100_000);
    assert!(in_text(&text, "shop/pay", "github.com").len() <= MOST_NAMED);
    // Nothing is left out here, and it still takes no time.
    assert_eq!(every_issue_in(&text, "shop/pay").len(), 1);
}

#[test]
fn a_name_from_github_can_hide_nothing() {
    let closed = closed(1, &json!([issue("shop/p\u{1b}[31may", 1)]));
    let found = named("feat/tax", "Tax", "", Some(&closed)).named;
    assert_eq!(found, [(key("shop/p[31may#1"), Link::Closes)]);
}

/// Somebody who names branches after numbers can still write about another issue.
#[test]
fn a_number_is_sure_once_the_title_names_it_too() {
    let named = |title| named("feat/12-totals", title, "", None).named;
    let (it, other) = (key("shop/pay#12"), key("shop/pay#7"));
    assert_eq!(named("Totals (#12)"), [(it.clone(), Link::Title)]);
    let both = [(it.clone(), Link::Number), (other.clone(), Link::Title)];
    assert_eq!(named("Fix what #7 broke"), both);
    let both = [(it, Link::Title), (other, Link::Title)];
    assert_eq!(named("Fix what #7 broke in #12"), both);
}

/// Bots copy the notes of other repos, which are full of such links.
#[test]
fn a_link_in_the_text_counts_as_what_its_address_says() {
    let found = |body| {
        let found = named("feat/tax", "Tax", body, None).named.into_iter();
        found.map(|(key, _)| key.0).collect::<Vec<_>>()
    };
    let nothing: [&str; 0] = [];
    for (body, expected) in [
        (
            "([#42](https://github.com/up/stream/issues/42)), #3",
            vec!["up/stream#42", "shop/pay#3"],
        ),
        (
            "Fixes [the **#1** totals](https://github.com/shop/pay/issues/12#issuecomment-5)",
            vec!["shop/pay#12"],
        ),
        (
            "<https://github.com/shop/pay/issues/12>",
            vec!["shop/pay#12"],
        ),
        (
            "a <a href=\"https://github.com/shop/pay/issues/12\">#42</a>, #3",
            vec!["shop/pay#12", "shop/pay#3"],
        ),
        (
            "<ul>\n<li><A class='x'\nhref='https://github.com/up/stream/issues/42'>#42</A> \
             tax</li>\n<li>#3</li>\n</ul>\n\n#4",
            vec!["up/stream#42", "shop/pay#3", "shop/pay#4"],
        ),
        ("**#3** and _shop/web#4_", vec!["shop/pay#3", "shop/web#4"]),
        ("- [ ] #3\n- [x] #4", vec!["shop/pay#3", "shop/pay#4"]),
        (
            "| a | b |\n|---|---|\n| #3 | #4 |",
            vec!["shop/pay#3", "shop/pay#4"],
        ),
        ("one\n#3", vec!["shop/pay#3"]),
        ("<a name=\"x\">\n\n#3", vec!["shop/pay#3"]),
    ] {
        assert_eq!(found(body), expected, "{body}");
    }
    for body in [
        "[#42](https://redirect.github.com/up/stream/issues/42)",
        "[#42](https://github.com/up/stream/pull/42)",
        "[#42][one]\n\n[one]: https://example.com/?x=#42",
        "<a href=https://redirect.github.com/up/stream/issues/42>#42</a>",
        "![#42](https://example.com/x.png)",
        "<img alt=\"#42\" src=\"x\">",
        "[![#42](https://example.com/x.png)](https://example.com)",
        "`#12` and ``gh-12``",
        "```css\ncolor: #333;\n```",
        "    #12",
        "<pre>#12 <code>#13</code> #14</pre> <code>#15</code>",
        "one <code>#15</code>",
    ] {
        assert_eq!(found(body), nothing, "{body}");
    }
}

#[test]
fn code_in_a_title_names_nothing() {
    let found = |title| {
        let found = named("feat/tax", title, "", None).named.into_iter();
        found.map(|(key, _)| key.0).collect::<Vec<_>>()
    };
    assert_eq!(found("Color `#12` for #3 `#4`"), ["shop/pay#3"]);
    assert_eq!(found("Totals ` #3"), ["shop/pay#3"]);
}

#[test]
fn an_address_counts_only_on_the_host_of_the_pull_request() {
    let found = |page, body| {
        let texts = PrTexts {
            repo: "shop/pay",
            page,
            branch: "feat/tax",
            title: "Tax",
            body,
        };
        issues(&texts, None).named.len()
    };
    let company = "https://shop.ghe.com/shop/pay/issues/12";
    let public = "https://github.com/shop/pay/issues/12";
    assert_eq!(found("https://shop.ghe.com/shop/pay/pull/5", company), 1);
    assert_eq!(found("https://shop.ghe.com/shop/pay/pull/5", public), 0);
    assert_eq!(found("https://github.com/shop/pay/pull/5", company), 0);
    assert_eq!(found("", public), 0);
}
