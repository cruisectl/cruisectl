use tempfile::TempDir;

use super::super::tests::{paths, sources_with, write};
use super::*;
use crate::pty::LocalModel;

fn lines(text: &str) -> Vec<String> {
    let folder = TempDir::new().expect("temp dir");
    for repo in ["secret-one/.git", "secret-two/.git", "secret-tools"] {
        fs::create_dir_all(folder.path().join(repo)).expect("create");
    }
    let paths = paths(folder.path());
    write(&paths.config_file, text);
    let mut sources = sources_with(&[]);
    sources.home = Some(folder.path().into());
    let part = part(&sources, &paths);
    part.lines.iter().map(ToString::to_string).collect()
}

#[test]
fn missing_or_unreadable_settings_are_said() {
    let folder = TempDir::new().expect("temp dir");
    let paths = paths(folder.path());
    let said = || part(&sources_with(&[]), &paths).lines[0].to_string();
    assert_eq!(said(), "there are none yet");

    fs::create_dir_all(&paths.config_file).expect("create");
    assert_eq!(said(), "couldn't be read: is a directory");
}

#[test]
fn mistakes_are_shown_only_with_their_lines() {
    let text = "[jira]\nsite = \"secret/\"\nemail = \"secret\"\nsecret = 1\nsecret = 1\n";
    assert_eq!(lines(text), ["1 mistake, on line 5"]);
    let text = "[jira]\nsite = \"secret/\"\nemail = \"secret\"\nsecret = 1\n";
    assert_eq!(lines(text), ["3 mistakes, on lines 2, 3, 4"]);
    let text = "jira = { site = \"secret/\", email = \"secret\" }\n";
    assert_eq!(lines(text), ["2 mistakes, on line 1"]);
}

#[test]
fn many_mistakes_do_not_fill_the_report() {
    let text: String = (0..23).map(|at| format!("secret{at} = 1\n")).collect();
    let said = lines(&text).concat();
    assert!(said.starts_with("23 mistakes, on lines 1, 2, 3,"), "{said}");
    assert!(said.ends_with(", 20, 3 more"), "{said}");
}

#[test]
fn settings_become_numbers_and_words_of_ours() {
    let lines = lines(
        r#"
mouse = false
[jira]
site = "secret.atlassian.net"
email = "secret@example.com"
board = 7771
[github]
user = "secret"
login = "gh"
ai_reviewers = ["secret"]
[loop]
agents = 3
[ai]
programs = ["claude"]
[keys]
help = ["secret"]
[[repos]]
path = "~/secret-one"
github = "secret/secret"
jira_projects = ["SECRET"]
agents = ["claude"]
agent = "claude"
test = "secret"
[[repos]]
path = "~/secret-two"
[[repos]]
path = "~/secret-gone"
github = "secret/gone"
"#,
    );
    let has = |line: &str| assert!(lines.iter().any(|x| x == line), "{line}: {lines:#?}");
    has("Jira: set up, with a board");
    has("GitHub: github.com, with a user, login from gh, 1 more AI that reviews");
    has("Mouse: no");
    has("Own keys: 1, with 1 mistake");
    has("Warnings: 1");
    has("Repos: 2");
    has("Repos of GitHub without their folder: 1");
    has("Other folders that are missing: 0");
    has("AI for texts: claude, 0 variables");
    has("Repo 1: claude, a name on GitHub, a chosen agent, a test, 1 project in Jira");
    has("Repo 2: no agent");
    assert!(
        !lines.concat().to_lowercase().contains("secret"),
        "{lines:?}"
    );
    assert!(!lines.concat().contains("777"), "{lines:?}");
}

#[test]
fn nothing_set_is_said_too() {
    let lines = lines("");
    assert_eq!(lines[0], "Jira: not set up");
    // What is on, and what is off, unless the user says so.
    for line in [
        "Own keys: 0",
        "Notifications: yes",
        "Sounds: no",
        "Quiet hours: no",
        "Agents go on after a usage limit: no",
    ] {
        assert!(lines.contains(&line.to_string()), "{line}: {lines:?}");
    }
}

/// An empty line would look as if something was missing.
#[test]
fn without_repos_for_the_ai_no_line_is_about_them() {
    let lines = lines("");
    let is_there = lines
        .iter()
        .any(|line| line.starts_with("Stories that AI writes"));
    assert!(!is_there, "{lines:?}");
}

#[test]
fn a_choice_of_notifications_is_shown() {
    let of = |text: &str| {
        let lines = lines(text);
        let line = lines.iter().find(|line| line.starts_with("Notifications"));
        line.expect("a line").clone()
    };
    assert_eq!(of("notifications = false"), "Notifications: no");
    let some = "[notifications]\nfinished = false\npipelines = false\n";
    assert_eq!(
        of(some),
        "Notifications: only agents that need the user, agents that failed, reviews, comments"
    );
    let others = "[notifications]\nneeds_me = false\nfailed = false\nreviews = false\n\
        comments = false\n";
    assert_eq!(
        of(others),
        "Notifications: only agents that finished, pipelines"
    );
}

/// Every setting has to be in this one, so that none is forgotten or shown wrong.
/// The numbers differ, since two that are the same could be mixed up.
#[test]
fn every_setting_is_in_the_report() {
    let lines = lines(
        r#"
mouse = false
continue_after_limit = true
leave_terminal = "ctrl+g"
demo_template = "/secret/secret.pptx"
[jira]
site = "secret.atlassian.net"
email = "secret@example.com"
[github]
host = "secret.ghe.com"
login = "own"
[loop]
agents = 11
waiting_prs = 12
minutes = 13
turns = 14
hours = 15
dollars = 16
million_tokens = 17
[ai]
programs = ["copilot", "claude:secret"]
variables = ["SECRET"]
[[repos]]
path = "~/secret-one"
github = "secret/secret"
quick_environments = ["secret"]
jira_projects = ["SECRET", "SECRETS"]
agents = ["claude", "opencode:secret/x"]
agent = "claude"
reviewer = "opencode"
branch = "secret/{key}"
test = "secret"
plan_checks = false
ask_before_push = true
copilot_review = "balanced"
pr_title = "{key} {title}"
pr_template = "secret.md"
public_story = true
review_column = "secret"
most_lines = 77
ai_stories = "draft"
package_servers = ["secret.example.com"]
local_port = 7771
tools = ["~/secret-tools"]
setup = "secret install"
setup_minutes = 7
copy_files = ["secret.env", "secret/two"]
start = "secret serve"
ready = "http://localhost:7772/secret"
try_minutes = 78
tidy = "monthly"
tidy_topics = ["secret", "secrets"]
rules_after = 37
[repos.templates]
bug = "secret.md"
[[repos]]
path = "~/secret-two"
ai_stories = "create"
tidy = "daily"
[[repos]]
path = "~/secret-gone"
ai_stories = "draft"
[notifications]
quiet = "21:43-06:17"
[notifications.sounds]
needs_me = "~/secret.oga"
failed = false
"#,
    );
    assert_eq!(
        lines,
        [
            "Jira: set up, without a board",
            "Issues of GitHub: not set up",
            "GitHub: another host, without a user, own login",
            "AI for texts: copilot, claude with a model, 1 variable",
            "Stories that AI writes: drafts in 2, created at once in 1, not set in 0 of the repos",
            "Limits for agents: 11 at once, 12 waiting pull requests, 13 minutes, 14 turns, \
             15 hours, 16 dollars, 17 million tokens",
            "Mouse: no",
            "Notifications: yes",
            "Sounds: an own one for what needs the user, the usual one for what finished, none for what failed",
            "Quiet hours: yes",
            "Agents go on after a usage limit: yes",
            "Key that leaves a terminal: an own one",
            "Template for the slides of a demo: yes",
            "Own keys: 0",
            "Warnings: 2",
            "Repos: 2",
            "Repos of GitHub without their folder: 0",
            "Other folders that are missing: 1",
            "Repo 1: claude, opencode with a model, a name on GitHub, a chosen agent, \
             a chosen reviewer, own names for branches, a test, a setup, an app to start, no planned checks, asks before a push, \
             own titles, a template for descriptions, stories may be public, \
             a status or column for reviews, a size that is too big, looks for rules by itself, a port, Copilot reviews, tidying up every month, 2 projects in Jira, \
             1 quick environment, 1 template for stories, 1 package server, 1 folder with tools, 2 files to copy, 2 own topics for tidying up",
            "Repo 2: no agent, tidying up every day",
        ]
    );
}

#[test]
fn tidying_up_is_shown_without_its_topics() {
    let of = |rest: &str| {
        let lines = lines(&format!("[[repos]]\npath = \"~/secret-one\"\n{rest}"));
        lines.last().expect("a line").clone()
    };
    let weekly = "Repo 1: no agent, tidying up every week";
    assert_eq!(of("tidy = \"weekly\""), weekly);
    let usual = "tidy_topics = [\"duplicate code\", \"outdated docs\", \"broken rules\"]";
    assert_eq!(of(&format!("tidy = \"weekly\"\n{usual}")), weekly);
    let own = of("tidy = \"weekly\"\ntidy_topics = [\"secret\"]");
    assert_eq!(own, format!("{weekly}, 1 own topic for tidying up"));
    assert_eq!(of("tidy = \"off\""), "Repo 1: no agent");
}

#[test]
fn issues_as_stories_are_only_counted() {
    let of = |text: &str| {
        let lines = lines(text);
        assert_eq!(lines[0], "Jira: not set up");
        assert!(!lines.concat().contains("secret"), "{lines:?}");
        lines[1].clone()
    };
    assert_eq!(of(""), "Issues of GitHub: not set up");
    let one = "[issues]\nrepos = [\"secret/one\"]\n";
    assert_eq!(of(one), "Issues of GitHub: of 1 repo, without a Project");
    let two = "[issues]\nrepos = [\"secret/one\", \"secret/two\"]\nproject = \"secret/7\"\n";
    assert_eq!(of(two), "Issues of GitHub: of 2 repos, with a Project");
}

/// A list of its own would not have the next one.
#[test]
fn every_agent_that_can_be_set_is_named() {
    let named: Vec<_> = AGENTS.iter().map(|name| format!("\"{name}\"")).collect();
    let text = format!(
        "[[repos]]\npath = \"~/secret-one\"\nagents = [{}]\n",
        named.join(", ")
    );
    let expected = format!("Repo 1: {}", AGENTS.join(", "));
    assert!(lines(&text).contains(&expected), "{:?}", lines(&text));
}

/// No setting makes one yet, but the sandbox knows them.
#[test]
fn a_local_model_is_only_there_or_not() {
    let folder = TempDir::new().expect("temp dir");
    fs::create_dir_all(folder.path().join("secret/.git")).expect("create");
    let text = "[[repos]]\npath = \"~/secret\"\n";
    let mut config = Config::parse(text, Some(folder.path())).expect("valid");
    config.repos[0].network.model = Some(LocalModel {
        port: 7771,
        name: "secret".into(),
    });

    let line = about(&config).lines.last().expect("a line").to_string();

    assert_eq!(line, "Repo 1: no agent, a local model");
}
