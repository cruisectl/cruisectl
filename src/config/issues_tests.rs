use super::issues::NOT_YET;
use super::tests::{home, one, parse, problems};
use super::*;

const JIRA: &str = "[jira]\nsite = \"example.atlassian.net\"\nemail = \"alex@example.com\"\n";

fn issues(rest: &str) -> IssuesConfig {
    let config = parse(&format!("[issues]\n{rest}\n")).expect("should load");
    config.issues.expect("issues")
}

#[test]
fn stories_can_be_the_issues_of_some_repos() {
    let some = issues("repos = [\"shop/pay\", \"shop/web\"]");
    assert_eq!(some.repos, ["shop/pay", "shop/web"]);
    assert_eq!(some.project, None);

    let planned = issues("repos = [\"shop/pay\"]\nproject = \"shop/7\"");
    assert_eq!(planned.project.as_deref(), Some("shop/7"));

    let config = parse("").expect("should load");
    assert_eq!((config.issues, config.warnings), (None, Vec::new()));
}

/// Nobody should wait for a board that doesn't come.
#[test]
fn a_warning_says_that_nothing_shows_them_yet() {
    let config = parse("[issues]\nrepos = [\"shop/pay\"]").expect("should load");
    assert_eq!(config.warnings, [NOT_YET]);
}

/// GitHub takes both for the same repo, and its issues would come twice.
#[test]
fn a_repo_counts_once_however_it_is_written() {
    let some = issues("repos = [\"shop/pay\", \"Shop/Pay\", \"shop/web\", \"shop/pay\"]");
    assert_eq!(some.repos, ["shop/pay", "shop/web"]);
}

#[test]
fn issues_need_a_repo() {
    assert_eq!(
        problems("[issues]"),
        one(1, "\"repos\" is missing. Add it.")
    );
    let message = "Write at least one repo, like repos = [\"shop/pay\"].";
    assert_eq!(problems("[issues]\nrepos = []"), one(2, message));

    let message = "\"issues\" must be a table, like [issues].";
    assert_eq!(problems("issues = [\"shop/pay\"]"), one(1, message));
}

#[test]
fn a_repo_with_issues_needs_its_owner() {
    for name in ["pay", "shop/pay/more", "https://github.com/shop/pay", ""] {
        let found = problems(&format!("[issues]\nrepos = [\"{name}\"]"));
        let message = "Write the owner and the name of the repo, like shop/pay.";
        assert_eq!(found, one(2, message), "{name}");
    }
}

#[test]
fn a_project_is_its_owner_and_its_number() {
    let wrong = [
        "7",
        "shop",
        "shop/",
        "shop/plan",
        "shop/0",
        "https://github.com/orgs/shop/projects/7",
    ];
    for name in wrong {
        let text = format!("[issues]\nrepos = [\"shop/pay\"]\nproject = \"{name}\"");
        let message = "Write the owner and the number of the Project, like shop/7. Both are in \
                       its address on GitHub.";
        assert_eq!(problems(&text), one(3, message), "{name}");
    }
}

#[test]
fn a_profile_has_jira_or_issues_and_not_both() {
    let issues = "[issues]\nrepos = [\"shop/pay\"]\n";
    let message = "A profile shows one board, so it has either [jira] or [issues]. Remove one of \
                   them, or move it to the settings of another profile.";
    assert_eq!(problems(&format!("{JIRA}{issues}")), one(4, message));
    assert_eq!(problems(&format!("{issues}{JIRA}")), one(1, message));
}

#[test]
fn a_token_beside_the_issues_names_the_login_of_github() {
    let found = problems("[issues]\nrepos = [\"shop/pay\"]\ntoken = \"s3cret\"");
    let message = "Tokens don't belong in this file. Run: cruisectl login github";
    assert_eq!(found, one(3, message));
}

#[test]
fn a_mistyped_setting_of_the_issues_is_explained() {
    let found = problems("[issues]\nrepos = [\"shop/pay\"]\nprojects = \"shop/7\"");
    let message = "\"projects\" is not a setting. Did you mean \"project\"?";
    assert_eq!(found, one(3, message));
}

#[test]
fn a_repo_is_added_beside_the_issues() {
    let home = home();
    let file = home.path().join("settings.toml");
    let before = "# Mine\n[issues]\nrepos = [\"shop/pay\"]\nproject = \"shop/7\" # the plan\n";
    fs::write(&file, before).expect("write");

    let folder = home.path().join("work/web");
    let added = edit::add_repo(&file, Some(home.path()), &folder, &[]).expect("should work");

    assert_eq!(added, edit::Added::Now);
    let after = fs::read_to_string(&file).expect("read");
    assert!(after.starts_with(before), "{after}");
}
