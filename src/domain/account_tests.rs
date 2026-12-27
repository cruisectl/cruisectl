use serde_json::{from_value, json, to_value};

use super::{BoardId, JiraAccount};
use crate::domain::samples::{account, account_on_github};

fn board(repos: &[&str], project: Option<&str>) -> BoardId {
    let repos: Vec<String> = repos.iter().map(ToString::to_string).collect();
    BoardId::of_issues(&repos, project)
}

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
fn an_account_on_github_is_saved_with_its_repos_and_its_project() {
    let accounts = [
        account_on_github(),
        JiraAccount {
            board: board(&["shop/pay", "shop/web"], None),
            ..account_on_github()
        },
    ];
    for account in accounts {
        let saved = to_value(&account).expect("JSON");
        assert_eq!(from_value::<JiraAccount>(saved).expect("one"), account);
    }
}

#[test]
fn a_board_of_issues_is_the_same_only_with_the_same_repos_and_project() {
    let known = board(&["shop/pay", "shop/web"], Some("shop/7"));
    let same = board(&["Shop/Web", "shop/pay", "shop/PAY"], Some("Shop/7"));
    assert_eq!(known, same);

    for other in [
        board(&["shop/pay"], Some("shop/7")),
        board(&["shop/pay", "shop/web"], Some("shop/8")),
        board(&["shop/pay", "shop/web"], None),
        BoardId::Jira(7),
    ] {
        assert_ne!(known, other);
    }
}
