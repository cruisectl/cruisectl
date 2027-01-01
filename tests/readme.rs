//! What the README and the pages in `docs` promise about keys, commands and settings.

use std::fs;
use std::path::PathBuf;

use cruisectl::config::{Config, DEFAULT_BRANCH, TokenFrom};
use cruisectl::domain::StoryKey;
use cruisectl::story_draft::{Sources, Template, TemplateFile};
use cruisectl::ui::command;
use cruisectl::ui::key::display;
use cruisectl::ui::keymap::KeyMap;
use cruisectl::ui::pane::way_out::WayOut;

const README: &str = include_str!("../README.md");
const INSTALL: &str = include_str!("../docs/install.md");
const SETUP: &str = include_str!("../docs/setup.md");
const KEYS: &str = include_str!("../docs/keys.md");
const FIRST_AGENT: &str = include_str!("../docs/first-agent.md");
const NOTIFICATIONS: &str = include_str!("../docs/notifications.md");
const TRY_THE_APP: &str = include_str!("../docs/try-the-app.md");
const REPOS: &str = include_str!("../docs/repos.md");
const SETTINGS: &str = include_str!("../docs/settings.md");
const STORIES: &str = include_str!("../docs/stories.md");
const TERMINALS: &str = include_str!("../docs/terminals.md");

/// The cells of the table with this heading, without the heading itself.
fn table(page: &'static str, heading: &str) -> Vec<(&'static str, &'static str)> {
    let rows = page.lines().skip_while(|line| *line != heading).skip(2);
    let rows = rows.take_while(|line| line.starts_with('|'));
    let cells = |line: &'static str| {
        let mut cells = line.trim_matches('|').split(" | ").map(str::trim);
        (cells.next().expect("keys"), cells.next().expect("meaning"))
    };
    rows.map(cells).collect()
}

#[test]
fn the_keys_are_the_default_keys() {
    compare(&table(KEYS, "| Key | What it does |"));
}

#[test]
fn all_keys_for_panes_are_there() {
    let rows = table(TERMINALS, "| Key | What it does with panes |");
    compare(&rows);
    let keymap = KeyMap::default();
    let actions = keymap.bindings().iter().map(|binding| &binding.action);
    let panes = actions.filter(|action| action.group == "Panes").count();
    assert_eq!(rows.len(), panes);
}

fn compare(rows: &[(&str, &str)]) {
    let keymap = KeyMap::default();
    assert!(rows.len() > 10, "{rows:?}");

    for (keys, what) in rows {
        let mut bindings = keymap.bindings().iter();
        let binding = bindings.find(|binding| binding.action.description == *what);
        let binding = binding.unwrap_or_else(|| panic!("no action is called \"{what}\""));
        let real: Vec<_> = binding
            .keys
            .iter()
            .map(|k| format!("`{}`", display(k)))
            .collect();
        assert_eq!(*keys, real.join(" or "), "{what}");
    }
}

#[test]
fn the_commands_exist() {
    let rows = table(KEYS, "| Command | What it does |");
    assert!(rows.len() > 5, "{rows:?}");

    for typed in rows.iter().flat_map(|(commands, _)| commands.split(" or ")) {
        let cmd = command::parse(typed.trim_matches('`'));
        assert!(cmd.is_ok(), "{typed}");
    }
}

/// The first settings below a heading.
fn example(page: &str, heading: &str) -> String {
    let lines = page.lines().skip_while(|line| *line != heading);
    let block = lines.skip_while(|line| *line != "```toml").skip(1);
    let block = block.take_while(|line| !line.starts_with("```"));
    block.flat_map(|line| [line, "\n"]).collect()
}

#[test]
fn the_example_for_own_keys_works() {
    let config = Config::parse(&example(KEYS, "## Your own keys"), None).expect("valid settings");
    assert!(config.keys.len() > 1, "{:?}", config.keys);
    KeyMap::with(&config.keys).expect("valid keys");

    let list = "crates/window/src/ui/actions.rs";
    assert!(KEYS.contains(&format!("](../{list})")));
    let actions = fs::read_to_string(list).expect("the linked file");
    for name in config.keys.keys() {
        assert!(actions.contains(&format!("\"{name}\"")), "{name}");
    }
}

#[test]
fn the_example_for_the_way_out_works() {
    let config = Config::parse(&example(TERMINALS, "# Terminals"), None).expect("valid settings");
    let way_out = config.leave_terminal.expect("a key");
    assert_eq!(WayOut::parse(&way_out).map(WayOut::shown), Ok("F9".into()));
}

#[test]
fn the_example_for_the_network_works() {
    let home = tempfile::tempdir().expect("temp dir");
    fs::create_dir_all(home.path().join("work/web")).expect("create");
    let text = example(REPOS, "## What agents and tests can reach");
    let config = Config::parse(&text, Some(home.path())).expect("valid settings");
    let network = &config.repos[0].network;
    assert!(!network.hosts.is_empty() && network.local_port.is_some());
}

#[test]
fn the_example_for_jira_works() {
    let config = Config::parse(&example(SETUP, "## Connect Jira"), None).expect("valid settings");
    assert_eq!(config.jira.expect("an account").board, Some(42));
}

#[test]
fn the_example_for_github_works() {
    let home = tempfile::tempdir().expect("temp dir");
    fs::create_dir_all(home.path().join("work/pay")).expect("create");
    let text = example(SETUP, "## Connect GitHub");
    let config = Config::parse(&text, Some(home.path())).expect("valid settings");
    assert_eq!(config.github.user.as_deref(), Some("alex"));
    assert_eq!(config.github.token, TokenFrom::Own);
    assert_eq!(config.github.ai_reviewers, ["review-helper"]);
    assert_eq!(config.repos[0].github.as_deref(), Some("shop/pay"));
    assert_eq!(config.repos[0].quick_environments, ["staging"]);
}

/// The block of a page that has this line.
fn block_with(page: &str, line: &str) -> String {
    let mut blocks = page.split("```").skip(1).step_by(2);
    let block = blocks.find(|block| block.lines().any(|x| x.starts_with(line)));
    let block = block.unwrap_or_else(|| panic!("no block has \"{line}\""));
    let (_, text) = block.split_once('\n').expect("a language or nothing");
    text.into()
}

#[test]
fn the_example_for_templates_works() {
    let home = tempfile::tempdir().expect("temp dir");
    let docs = home.path().join("work/web/docs");
    fs::create_dir_all(&docs).expect("create");
    let head = block_with(STORIES, "title:");
    fs::write(docs.join("story.md"), format!("{head}## Story\n")).expect("write");

    let text = example(STORIES, "## New stories");
    let config = Config::parse(&text, Some(home.path())).expect("valid settings");
    let file = TemplateFile::find(&config, "PAY", "Story").expect("a file");
    let bug = TemplateFile::find(&config, "PAY", "Bug").expect("a file");
    let sources = Sources {
        has_wide_labels: false,
        file: Some(&file),
        jira: None,
    };
    let (template, problems) = Template::load("Story", &sources);

    assert_eq!(problems, []);
    assert_eq!(template.title_prefix, "[Web] ");
    assert_eq!(template.labels, ["web", "frontend"]);
    assert_eq!(template.epic, Some(StoryKey("PAY-7".into())));
    assert_eq!(template.text, "## Story\n");
    assert_eq!(bug.path, home.path().join("templates/bug.md"));
}

#[test]
fn the_example_of_all_settings_works() {
    let home = tempfile::tempdir().expect("temp dir");
    fs::create_dir_all(home.path().join("work/web")).expect("create");
    let config =
        Config::parse(&example(SETTINGS, "# Settings"), Some(home.path())).expect("valid settings");
    assert_eq!(config.repos[0].agents[0].name, "claude");
    assert_eq!(config.of_loop.dollars, 10);

    let text = example(FIRST_AGENT, "## 3. Say how the repo is tested");
    let config = Config::parse(&text, Some(home.path())).expect("valid settings");
    assert_eq!(config.repos[0].test.as_deref(), Some("npm test"));

    let branch = format!("| `branch` | The names of new branches | `\"{DEFAULT_BRANCH}\"` |");
    assert!(SETTINGS.contains(&branch));
}

/// The names in the lists of settings that a check knows.
fn known_settings(code: &str) -> Vec<String> {
    let calls = code.split("self.unknown_fields(").skip(1);
    let calls = calls.filter_map(|rest| rest.split(");").next());
    let list = code.split("const FIELDS: ").skip(1);
    let lists = calls.chain(list.filter_map(|rest| rest.split("];").next()));
    let names = lists.flat_map(|list| list.split('"').skip(1).step_by(2));
    names.map(str::to_string).collect()
}

#[test]
fn the_page_of_settings_has_every_setting() {
    let mut files = vec![PathBuf::from("crates/base/src/config/check.rs")];
    let checks = fs::read_dir("crates/base/src/config/check").expect("the checks");
    files.extend(checks.map(|file| file.expect("a file").path()));
    let mut names = Vec::new();
    for file in files {
        names.extend(known_settings(&fs::read_to_string(file).expect("a check")));
    }
    assert!(names.len() > 50, "{names:?}");

    // Nothing reads these two yet.
    names.retain(|name| !["tidy", "tidy_topics"].contains(&name.as_str()));
    for name in names {
        let is_there = [format!("`{name}`"), format!("[{name}]")];
        assert!(is_there.iter().any(|x| SETTINGS.contains(x)), "{name}");
    }
}

#[test]
fn the_examples_for_agents_work() {
    let home = tempfile::tempdir().expect("temp dir");
    fs::create_dir_all(home.path().join("work/web")).expect("create");
    let repo = |page: &str, heading: &str| {
        let config = Config::parse(&example(page, heading), Some(home.path()));
        config.expect("valid settings").repos.remove(0)
    };

    let app = repo(TRY_THE_APP, "## Set it up");
    let prepared = repo(REPOS, "## Prepare a repo");

    let ready = app.app.expect("a command").ready.expect("an address");
    assert_eq!(ready.port, None, "the port of the story");
    assert_eq!(prepared.prepare.setup.as_deref(), Some("npm ci"));
    assert!(!prepared.network.hosts.is_empty());
}

#[test]
fn the_example_for_notifications_works() {
    let text = example(NOTIFICATIONS, "## Choose what you want");
    let config = Config::parse(&text, None).expect("valid settings");
    assert!(config.notifications.needs_me && !config.notifications.comments);
}

#[test]
fn the_example_for_issues_works() {
    let text = example(SETUP, "## Issues on GitHub instead of Jira");
    let config = Config::parse(&text, None).expect("valid settings");
    let issues = config.issues.expect("the stories are issues");
    assert_eq!(issues.repos, ["shop/pay", "shop/web"]);
    assert_eq!(issues.project.as_deref(), Some("shop/7"));
}

#[test]
fn the_installation_uses_the_tested_versions() {
    assert!(INSTALL.contains("cargo install --locked --git https://github.com/"));
    assert!(!INSTALL.contains("cargo install --git"));
}

#[test]
fn everybody_names_the_same_command_to_install() {
    let script = include_str!("../scripts/install.sh");
    let command = "curl -fsSL https://github.com/cruisectl/cruisectl/releases/latest/download/install.sh | sh\n";
    for text in [README, INSTALL, script] {
        assert!(text.contains(command), "{}", &text[..40]);
    }
}

/// The pages in `docs`.
fn pages() -> Vec<PathBuf> {
    let files = fs::read_dir("docs").expect("the pages");
    let files = files.map(|file| file.expect("a file").path());
    let pages: Vec<_> = files
        .filter(|file| file.extension().is_some_and(|end| end == "md"))
        .collect();
    assert!(pages.len() > 10, "{pages:?}");
    pages
}

#[test]
fn the_list_of_pages_has_every_page() {
    let list = fs::read_to_string("docs/README.md").expect("the list");
    for page in pages() {
        let name = page.file_name().expect("a name").to_string_lossy();
        // The guide is only there for old links to it.
        let is_left_out = ["README.md", "guide.md"].contains(&name.as_ref());
        assert!(
            is_left_out || list.contains(&format!("]({name})")),
            "{name}"
        );
    }
}

/// Such notes are out of date soon, and nobody remembers to remove them.
#[test]
fn the_pages_have_no_notes_that_go_out_of_date() {
    let mut pages = pages();
    pages.extend(["README.md", "CONTRIBUTING.md", "SECURITY.md"].map(PathBuf::from));
    let notes = [
        "this is new",
        "part is new",
        "so far, cruisectl",
        "only been t",
        "only tried",
        "been tried on",
        "n't been tried",
        "work yet",
        "works today",
        "no release yet",
    ];
    for page in pages {
        let text = fs::read_to_string(&page).expect("a page");
        let page = page.display();
        for (number, line) in (1..).zip(text.lines()) {
            let line = line.to_lowercase();
            for note in notes {
                assert!(
                    !line.contains(note),
                    "{page}, line {number}, has \"{note}\", which is soon out of date. \
                     See \"Documentation\" in CONTRIBUTING.md."
                );
            }
        }
    }
}

/// The lines of a page with their numbers, without code.
fn text_lines(page: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut is_code = false;
    (1..).zip(page.lines()).filter(move |(_, line)| {
        let is_fence = line.trim_start().starts_with("```");
        is_code ^= is_fence;
        !is_code && !is_fence
    })
}

/// Nobody finds the usual way in a wall of text.
#[test]
fn no_paragraph_is_too_long() {
    for page in pages() {
        let text = fs::read_to_string(&page).expect("a page");
        let mut lines = text_lines(&text).filter(|(_, line)| !line.starts_with('|'));
        let long = lines.find(|(_, line)| line.split_whitespace().count() > 100);
        if let Some((number, _)) = long {
            panic!(
                "{}, line {number}, has more than 100 words. Make it shorter or a list. \
                 See \"Documentation\" in CONTRIBUTING.md.",
                page.display()
            );
        }
    }
}

/// The end of a link to a heading, as GitHub makes it.
fn anchor(heading: &str) -> String {
    let name = heading.trim_start_matches('#').trim().to_lowercase();
    let kept = name
        .chars()
        .filter(|x| x.is_alphanumeric() || " -_".contains(*x));
    kept.map(|x| if x == ' ' { '-' } else { x }).collect()
}

#[test]
fn links_to_headings_lead_to_one() {
    let mut all = pages();
    let others = [
        "README.md",
        "CHANGELOG.md",
        "CONTRIBUTING.md",
        "SECURITY.md",
    ];
    all.extend(others.map(PathBuf::from));
    for page in all {
        let text = fs::read_to_string(&page).expect("a page");
        for (number, line) in text_lines(&text) {
            for link in line.split("](").skip(1) {
                let link = link.split(')').next().expect("a link");
                let Some((file, end)) = link.split_once('#') else {
                    continue;
                };
                if file.starts_with("http") {
                    continue;
                }
                let target = match file {
                    "" => page.clone(),
                    file => page.with_file_name(file),
                };
                let target = fs::read_to_string(&target).expect("the linked page");
                let mut headings = text_lines(&target).filter(|(_, line)| line.starts_with('#'));
                let is_there = headings.any(|(_, heading)| anchor(heading) == end);
                assert!(is_there, "{}, line {number}: {link}", page.display());
            }
        }
    }
}
