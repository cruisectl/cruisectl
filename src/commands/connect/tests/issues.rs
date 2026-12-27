//! The setup when the stories are issues of GitHub.

use super::steps::make_repo;
use super::*;
use crate::config::issues::NOT_YET;

const ISSUES: &str = "[issues]\nrepos = [\"shop/pay\"]\n";
const NO_JIRA: &str = "Your settings take the stories from [issues], not from Jira. To connect \
    Jira instead, remove that table and run: cruisectl setup";

const NOT_CHECKED: &str = "Setup doesn't check yet whether GitHub has what [issues] names, so \
    look at the spelling yourself.";

/// Together they are a mistake, so an account of Jira couldn't be saved.
#[test]
fn nobody_with_issues_of_github_is_asked_for_jira() {
    let world = with_settings(ISSUES);

    let started = offered(&world, "");
    assert_eq!((started.result, &*started.output), (Ok(()), ""));

    let setup = world.run(&["setup", "--profile", "work"], "\n");
    assert_eq!((setup.result, setup.hidden_reads), (Ok(()), 0));
    let start = format!("{NOT_YET}\n{NOT_CHECKED}\n{NO_JIRA} --profile work\nFolder to search");
    assert!(setup.output.starts_with(&start), "{}", setup.output);
    assert!(
        !setup.output.contains("isn't connected"),
        "{}",
        setup.output
    );

    let login = world.run(&["login", "jira", "--profile", "work"], "");
    assert_eq!(login.hidden_reads, 0);
    assert_eq!(failure(login), format!("{NO_JIRA} --profile work"));
    assert_eq!(world.settings(), ISSUES);
}

#[test]
fn a_setup_with_issues_needs_no_terminal() {
    let mut world = with_settings(ISSUES);
    world.interactive = false;

    let setup = world.run(&["setup"], "");

    assert_eq!(setup.result, Ok(()));
    assert_eq!(
        setup.output,
        format!("{NOT_YET}\n{NOT_CHECKED}\n{NO_JIRA}\n")
    );
}

#[test]
fn repos_beside_the_issues_need_no_projects_of_jira() {
    let mut world = with_settings(ISSUES);
    world.gh = Some("typed-token");
    make_repo(&world, "pay");

    let setup = world.run(&["setup"], "~/work\n\n");

    assert_eq!(setup.result, Ok(()), "{}", setup.output);
    assert!(!setup.output.contains("Jira projects"), "{}", setup.output);
    assert!(
        setup.output.contains("~/work/pay is saved."),
        "{}",
        setup.output
    );
    assert!(
        setup.output.contains("GitHub is connected"),
        "{}",
        setup.output
    );
    assert!(world.settings().starts_with(ISSUES));
}

#[test]
fn a_cancelled_setup_does_not_speak_of_jira() {
    let repo = "\n[[repos]]\npath = \"~/work/web\"\n";
    let other = "\n[[repos]]\npath = \"~/work/api\"\n";
    let cases = [
        (ISSUES.to_string(), "name no folder of a repo yet"),
        (format!("{ISSUES}{repo}"), "name the folder of 1 repo"),
        (
            format!("{ISSUES}{repo}{other}"),
            "name the folders of 2 repos",
        ),
    ];
    for (settings, saved) in cases {
        let world = with_settings(&settings);
        for name in ["web", "api"] {
            make_repo(&world, name);
        }

        let setup = world.run(&["setup"], "");

        let next = "To go on, run: cruisectl setup";
        let expected = format!("Setup was cancelled. Your settings {saved}. {next}");
        assert_eq!(failure(setup), expected);
    }
}

/// Another window or an editor can write them between the question and the answer.
#[test]
fn issues_that_appear_meanwhile_stop_the_questions_for_jira() {
    let world = with_settings(ISSUES);

    let old = Config::default();
    let offered = world.with(String::new(), "\n", |context| offer(context, &old));
    assert_eq!(offered.result, Ok(()));
    assert_eq!(
        offered.output.trim_end(),
        "Jira isn't connected yet. Connect it now? [Y/n]"
    );

    let jira = JiraConfig {
        site: "example.atlassian.net".into(),
        email: "alex@example.com".into(),
        board: None,
    };
    let saved = world.with(String::new(), "", |context| save_settings(context, &jira));
    assert_eq!(failure(saved), NO_JIRA);
    assert_eq!(world.settings(), ISSUES);
}
