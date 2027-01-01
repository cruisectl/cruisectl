//! The setup when the stories are issues of GitHub.

use super::super::set_up;
use super::on_screen::{ENTER, ESC, LEAVE, on_screen};
use super::steps::make_repo;
use super::*;
use crate::github::fake::{self as github, GitHubReply};

const ISSUES: &str = "[issues]\nrepos = [\"shop/pay\"]\n";
const NO_JIRA: &str = "Your settings take the stories from [issues], not from Jira. To connect \
    Jira instead, remove that table and run: cruisectl setup";
const CONNECTED: &str = "Asking GitHub...\nGitHub is connected as alex, with the login of gh.\n";
const NEXT: &str = "To see your issues, run: cruisectl\n";

/// Settings with these lines below `[issues]`, and a login of `gh`.
fn on_github(settings: &str) -> World {
    let mut world = with_settings(settings);
    world.gh = Some("typed-token");
    world.interactive = false;
    with_issues(&world);
    world
}

/// GitHub has the issues of `shop/pay` and `shop/web`, but not the rest. Those of `shop/web`
/// are switched off.
pub(super) fn with_issues(world: &World) {
    world.github.fake.edit(|data| {
        let known = std::mem::take(data);
        *data = known
            .answers("Issues", |asked| {
                let name = asked["name"].as_str().expect("a name");
                if !["pay", "web"].contains(&name) {
                    let nothing = json!({"repository": null});
                    return github::Reply::graph(&nothing, &[("NOT_FOUND", "repository")]);
                }
                issues_of(name, name == "pay")
            })
            .answers("ProjectFields", |asked| project_of(asked["number"] == 7));
    });
}

/// An owner with this Project, or without it.
pub(super) fn project_of(is_there: bool) -> github::Reply {
    let project = is_there.then(|| json!({"id": "PVT_7", "fields": {"nodes": []}}));
    let owner = json!({"planningStatuses": {"nodes": []}, "projectV2": project});
    github::Reply::graph(&json!({"repositoryOwner": owner}), &[])
}

/// A repo without any issue, or with issues that are switched off.
pub(super) fn issues_of(name: &str, is_on: bool) -> github::Reply {
    let issues = json!({"pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": []});
    let repo = json!({
        "nameWithOwner": format!("shop/{name}"),
        "hasIssuesEnabled": is_on,
        "planningStatuses": {"nodes": []},
        "issues": issues,
    });
    github::Reply::graph(&json!({"repository": repo}), &[])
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

const NO_AGENT: &str = "No agent was allowed. To choose again, run: cruisectl setup\n";

/// The settings of `on_github` with the folder of `shop/api`, which GitHub doesn't show.
fn with_code(issues: &str) -> World {
    let mut world = on_github(issues);
    world.interactive = true;
    world.programs = vec!["claude"];
    make_repo(&world, "api");
    let repo = "\n[[repos]]\npath = \"~/work/api\"\nagents = []\n\n[github]\nlogin = \"gh\"\n";
    world.write(&format!("{issues}{repo}"));
    world
}

#[test]
fn the_step_of_github_counts_the_issues_that_can_not_be_read() {
    for (issues, end) in [
        (ISSUES, "1 repo"),
        ("[issues]\nrepos = [\"shop/Api\"]\n", "1 repo"),
        (
            "[issues]\nrepos = [\"shop/web\"]\nproject = \"shop/7\"\n",
            "2 repos",
        ),
        (
            "[issues]\nrepos = [\"shop/pay\"]\nproject = \"shop/8\"\n",
            "1 repo and the Project",
        ),
    ] {
        let world = with_code(issues);

        let shown = on_screen(&world, &[ESC, ESC, ESC], |context| {
            set_up(context).map(drop)
        });

        assert_eq!(shown.outcome.result, Ok(()));
        let frame = shown.frame("Which repos may Claude Code work on?");
        let end = format!("! GitHub      connected as alex, but {end} can't be read\n");
        assert!(frame.contains(&end), "{end}{frame}");
        assert!(shown.has(NO_AGENT.trim()));
        let output = &shown.outcome.output;
        assert!(output.ends_with(NEXT), "{output}");
    }
}

/// Without GitHub, there would be no issues to see.
#[test]
fn a_setup_that_did_not_ask_github_does_not_send_the_user_to_the_issues() {
    let not_connected = (None, [ESC, ESC, ESC]);
    let not_waited_for = (Some("typed-token; sleep 5"), [ESC, LEAVE, ESC]);
    for (gh, keys) in [not_connected, not_waited_for] {
        let mut world = with_code(ISSUES);
        world.gh = gh;

        let shown = on_screen(&world, &keys, |context| set_up(context).map(drop));

        assert_eq!(shown.outcome.result, Ok(()));
        let is_unchecked = shown.has("GitHub isn't checked yet.");
        assert_eq!(is_unchecked, gh.is_some());
        assert!(!shown.has(NEXT.trim()), "{}", shown.outcome.output);
    }
}

/// The issues come with the login of gh already. A new repo may not take that away.
#[test]
fn a_new_repo_beside_the_issues_keeps_the_login_that_shows_them() {
    let mut world = on_github(ISSUES);
    world.interactive = true;
    make_repo(&world, "pay");

    let keys = [" ", ENTER, ESC, ESC, ESC];
    let shown = on_screen(&world, &keys, |context| set_up(context).map(drop));

    assert_eq!(shown.outcome.result, Ok(()));
    let settings = world.settings();
    assert!(settings.contains("path = \"~/work/pay\""), "{settings}");
    assert!(!settings.contains("login"), "{settings}");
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
    let offered = world.with(String::new(), "2\n", |context| offer(context, &old));
    assert_eq!(offered.result, Ok(()));
    let end = "Number of your first step: ";
    assert!(offered.output.ends_with(end), "{}", offered.output);

    let jira = JiraConfig {
        site: "example.atlassian.net".into(),
        email: "alex@example.com".into(),
        board: None,
    };
    let saved = world.with(String::new(), "", |context| save_settings(context, &jira));
    assert_eq!(failure(saved), NO_JIRA);
    assert_eq!(world.settings(), ISSUES);
}
