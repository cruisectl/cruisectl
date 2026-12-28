use serde_json::{from_value, json, to_value};

use super::{BoardId, JiraAccount, StoryService, github_project};
use crate::domain::samples::{account, account_on_github};

#[test]
fn an_account_of_jira_is_saved_as_before() {
    let saved = json!({
        "site": "example.atlassian.net",
        "email": "alex@example.com",
        "board": 7,
    });
    assert_eq!(to_value(account()).expect("JSON"), saved);
    assert_eq!(
        from_value::<JiraAccount>(saved).expect("an account"),
        account()
    );
}

#[test]
fn an_account_on_github_is_saved_with_its_project() {
    let accounts = [
        account_on_github(),
        JiraAccount {
            board: BoardId::of_issues(None),
            ..account_on_github()
        },
    ];
    for account in accounts {
        let saved = to_value(&account).expect("JSON");
        assert_eq!(from_value::<JiraAccount>(saved).expect("one"), account);
    }
}

#[test]
fn a_board_of_issues_is_the_same_only_with_the_same_project() {
    let known = BoardId::of_issues(Some("shop/7"));
    assert_eq!(known, BoardId::of_issues(Some("Shop/7")));

    for other in [
        BoardId::of_issues(Some("shop/8")),
        BoardId::of_issues(None),
        BoardId::Jira(7),
    ] {
        assert_ne!(known, other);
    }
}

/// Its owner and number go into questions to GitHub, and into the name of the board.
#[test]
fn a_project_has_an_owner_and_a_number() {
    assert_eq!(github_project("shop/7"), Some(("shop", 7)));
    assert_eq!(github_project("my-shop/120"), Some(("my-shop", 120)));
    for text in [
        "",
        "7",
        "/7",
        "shop",
        "shop/",
        "shop/0",
        "shop/07",
        "shop/+7",
        "shop/-7",
        "shop/x",
        "shop/7/8",
        "sh op/7",
        "shop/99999999999",
        "shop/7 ",
    ] {
        assert_eq!(github_project(text), None, "{text}");
    }
}

#[test]
fn a_text_names_the_service_that_has_the_stories() {
    let text = "Jira's answer got lost. Look for it in Jira.";
    let of_jira = StoryService::of(Some(&account()));
    assert_eq!(of_jira.name(), "Jira");
    assert_eq!(of_jira.says(text), text);
    assert_eq!(StoryService::of(None), of_jira);

    let of_github = StoryService::of(Some(&account_on_github()));
    assert_eq!(of_github.name(), "GitHub");
    let expected = "GitHub's answer got lost. Look for it on GitHub.";
    assert_eq!(of_github.says(text), expected);
    assert_eq!(of_github.says("In Jira now:"), "On GitHub now:");
}
