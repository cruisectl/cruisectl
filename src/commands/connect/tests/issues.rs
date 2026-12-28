//! The setup when the stories are issues of GitHub.

use super::steps::make_repo;
use super::*;
use crate::github::fake as github;

const ISSUES: &str = "[issues]\nrepos = [\"shop/pay\"]\n";
const NO_JIRA: &str = "Your settings take the stories from [issues], not from Jira. To connect \
    Jira instead, remove that table and run: cruisectl setup";
const CONNECTED: &str = "Asking GitHub...\nGitHub is connected as alex, with the login of gh.\n";
const NEXT: &str = "To see your issues, run: cruisectl\n";

/// Settings with these lines below `[issues]`, and a login of `gh`. GitHub has the issues of
/// `shop/pay` and `shop/web`, but not the rest.
fn on_github(settings: &str) -> World {
    let mut world = with_settings(settings);
    world.gh = Some("typed-token");
    world.interactive = false;
    world.github.fake.edit(|data| {
        let known = std::mem::take(data);
        *data = known
            .answers("Issues", |asked| {
                let name = asked["name"].as_str().expect("a name");
                let is_on = name == "pay";
                if !["pay", "web"].contains(&name) {
                    let nothing = json!({"repository": null});
                    return github::Reply::graph(&nothing, &[("NOT_FOUND", "repository")]);
                }
                let issues = json!({
                    "pageInfo": {"hasNextPage": false, "endCursor": null},
                    "nodes": [],
                });
                let repo = json!({
                    "nameWithOwner": format!("shop/{name}"),
                    "hasIssuesEnabled": is_on,
                    "planningStatuses": {"nodes": []},
                    "issues": issues,
                });
                github::Reply::graph(&json!({"repository": repo}), &[])
            })
            .answers("ProjectFields", |asked| {
                let is_there = asked["number"] == 7;
                let project = is_there.then(|| json!({"fields": {"nodes": []}}));
                let owner = json!({"planningStatuses": {"nodes": []}, "projectV2": project});
                github::Reply::graph(&json!({"repositoryOwner": owner}), &[])
            });
    });
    world
}

/// Together they are a mistake, so an account of Jira couldn't be saved.
#[test]
fn nobody_with_issues_of_github_is_asked_for_jira() {
    let world = with_settings(ISSUES);

    let started = offered(&world, "");
    assert_eq!((started.result, &*started.output), (Ok(()), ""));

    let setup = world.run(&["setup", "--profile", "work"], "\n");
    assert_eq!((setup.result, setup.hidden_reads), (Ok(()), 0));
    let start = format!("{NO_JIRA} --profile work\nFolder to search");
    assert!(setup.output.starts_with(&start), "{}", setup.output);
    let next = "GitHub is not connected yet. ";
    assert!(setup.output.contains(next), "{}", setup.output);
    assert!(!setup.output.contains("Jira is"), "{}", setup.output);

    let login = world.run(&["login", "jira", "--profile", "work"], "");
    assert_eq!(login.hidden_reads, 0);
    assert_eq!(failure(login), format!("{NO_JIRA} --profile work"));
    assert_eq!(world.settings(), ISSUES);
}

#[test]
fn a_setup_with_issues_needs_no_terminal() {
    let world = on_github(&format!("{ISSUES}project = \"shop/7\"\n"));

    let setup = world.run(&["setup"], "");

    assert_eq!(setup.result, Ok(()));
    assert_eq!(setup.output, format!("{NO_JIRA}\n{CONNECTED}{NEXT}"));
}

/// Otherwise somebody would look for the mistake on an empty board.
#[test]
fn setup_names_the_repos_and_the_project_that_can_not_be_read() {
    let settings = "[issues]\nrepos = [\"shop/pay\", \"shop/web\", \"shop/pya\"]\n\
        project = \"shop/8\"\n";

    let setup = on_github(settings).run(&["setup"], "");

    assert_eq!(setup.result, Ok(()));
    let problems = "The issues of shop/web can't be read: Issues are switched off. Switch them \
        on in the settings of the repo on GitHub.\n\
        The issues of shop/pya can't be read: Not found, or your login may not see it.\n\
        The Project shop/8 can't be read: Not found, or your login may not see it.\n";
    let expected = format!("{NO_JIRA}\n{CONNECTED}{problems}{NEXT}");
    assert_eq!(setup.output, expected);
}

#[test]
fn a_repo_that_can_not_be_read_is_named_once() {
    let world = on_github("[issues]\nrepos = [\"Shop/Pya\"]\n");
    let folder = world.temp.path().join("pya");
    std::fs::create_dir_all(&folder).expect("create");
    let repo = format!(
        "\n[[repos]]\npath = \"{}\"\ngithub = \"shop/pya\"\n",
        folder.display()
    );
    world.write(&format!("{}{repo}", world.settings()));

    let setup = world.run(&["setup"], "");

    let problem = "shop/pya can't be read: Not found, or your login may not see it.\n";
    assert_eq!(
        setup.output,
        format!("{NO_JIRA}\n{CONNECTED}{problem}{NEXT}")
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
