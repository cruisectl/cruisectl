//! What the page about data and access promises, compared with the code.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use cruisectl::config::Config;

const PAGE: &str = include_str!("../docs/data-and-access.md");
const SETUP: &str = include_str!("../docs/setup.md");

/// Hosts in the code to which nothing of the user is sent.
const NOT_CONTACTED: [(&str, &str); 14] = [
    ("anthropic.com", SIGNATURE),
    ("api.business.githubcopilot.com", NO_COPILOT),
    ("api.enterprise.githubcopilot.com", NO_COPILOT),
    ("api.githubcopilot.com", NO_COPILOT),
    ("api.individual.githubcopilot.com", NO_COPILOT),
    ("claude.ai", SIGNATURE),
    ("claude.com", SIGNATURE),
    ("cli.github.com", "a link"),
    ("id.atlassian.com", "a link"),
    ("ollama.com", "a link"),
    ("openai.com", SIGNATURE),
    ("registry.npmjs.org", "an example in a message"),
    ("ssh.github.com", "addresses of repos"),
    ("users.noreply.github.com", SIGNATURE),
];
const SIGNATURE: &str = "known by it, a line with which an agent program signs is left out";
const NO_COPILOT: &str = "agents with Copilot don't start yet";

/// Hosts that only `OpenCode` itself contacts, for its list of models. The code names none of them.
const ASKED_BY_OPEN_CODE: [&str; 2] = ["models.dev", "models.opencode.ai"];

#[test]
fn every_host_in_the_code_is_on_the_page() {
    let named = hosts_in(PAGE);
    let known = |host: &String| NOT_CONTACTED.iter().any(|(other, _)| other == host);
    let mut missing = hosts_in_code();
    missing.retain(|host| !named.contains(host) && !known(host));
    assert!(
        missing.is_empty(),
        "say on the page what is sent to {missing:?}"
    );
}

#[test]
fn every_host_on_the_page_is_in_the_code() {
    let code = hosts_in_code();
    let named = quoted(PAGE).into_iter().flat_map(hosts_in);
    let known = |host: &String| ASKED_BY_OPEN_CODE.contains(&host.as_str());
    let gone: Vec<_> = named
        .filter(|host| !code.contains(host) && !known(host))
        .collect();
    assert!(gone.is_empty(), "{gone:?}");
}

#[test]
fn no_exception_is_left_over() {
    let code = hosts_in_code();
    for (host, why) in NOT_CONTACTED {
        assert!(code.contains(host), "{host} ({why})");
    }
    let named = hosts_in(PAGE);
    for host in ASKED_BY_OPEN_CODE {
        assert!(named.contains(host), "the page doesn't name {host}");
        assert!(!code.contains(host), "the code names {host}");
    }
}

#[test]
fn everything_that_the_code_puts_into_the_data_folder_is_on_the_page() {
    let named = stored();
    let mut found = BTreeSet::new();
    let all = code();
    for code in &all {
        for after in code.split("data_dir").skip(1) {
            let after = after.trim_start_matches("()").trim_start();
            let Some(name) = after.strip_prefix(".join(") else {
                continue;
            };
            let name = name.split([')', ',']).next().expect("a first part").trim();
            let names = first_folders(name, code, &all);
            assert!(
                !names.is_empty(),
                "can't tell what data_dir.join({name}) is"
            );
            found.extend(names);
        }
    }
    assert!(found.len() > 15, "{found:?}");
    let missing: Vec<_> = found.iter().filter(|name| !named.contains(*name)).collect();
    assert!(missing.is_empty(), "say on the page what is in {missing:?}");
}

#[test]
fn everything_in_the_data_folder_on_the_page_is_in_the_code() {
    let code = code();
    let is_there = |name: &String| {
        let (whole, first) = (format!("\"{name}\""), format!("\"{name}/"));
        code.iter()
            .any(|code| code.contains(&whole) || code.contains(&first))
    };
    let names = stored();
    let gone: Vec<_> = names.iter().filter(|name| !is_there(name)).collect();
    assert!(gone.is_empty(), "{gone:?}");
}

/// With fewer scopes, cruisectl can show the board but can't change it.
#[test]
fn the_setup_names_a_scope_for_every_kind_of_change_in_jira() {
    let code = code();
    for (path, scope) in [
        ("/rest/api/3/issue", "write:jira-work"),
        ("/rest/agile/1.0/issue/rank", "write:issue:jira-software"),
        (
            "/rest/agile/1.0/backlog/issue",
            "write:board-scope:jira-software",
        ),
        ("/rest/agile/1.0/sprint", "write:sprint:jira-software"),
    ] {
        assert!(code.iter().any(|code| code.contains(path)), "{path}");
        assert!(SETUP.contains(&format!("`{scope}`")), "{scope}");
    }
}

#[test]
fn with_the_example_for_local_models_no_other_program_gets_anything() {
    let home = tempfile::tempdir().expect("temp dir");
    fs::create_dir_all(home.path().join("work/web")).expect("create");
    let example = PAGE.split("```toml\n").nth(1).expect("an example");
    let example = example.split("```").next().expect("a first part");
    let mut config = Config::parse(example, Some(home.path())).expect("valid settings");
    let is_local = |model: &Option<String>| {
        let model = model.as_ref();
        model.is_some_and(|model| model.starts_with("ollama/"))
    };

    for project in ["PAY", "OTHER"] {
        let allowed = config
            .ai
            .allowed(project, &["claude", "copilot", "opencode"]);
        assert!(!allowed.is_empty(), "{project}");
        assert!(allowed.iter().all(|entry| is_local(&entry.model)));
    }
    let agents = &config.repos[0].agents;
    assert!(!agents.is_empty());
    assert!(agents.iter().all(|agent| is_local(&agent.model)));

    // Without the projects of the repo, only `programs` would limit its issues.
    config.ai.programs = None;
    let allowed = config.ai.allowed("PAY", &["claude", "copilot", "codex"]);
    assert_eq!(allowed, []);
}

#[test]
fn the_page_has_the_words_with_which_the_form_says_who_gets_the_code() {
    let (_, part) = PAGE
        .split_once("## Only models on your computer")
        .expect("the part about models on this computer");
    let part = part.split_once("\n## ").map_or(part, |(part, _)| part);
    let form = include_str!("../crates/window/src/ui/screens/start_agent/local.rs");
    let words = |name: &str| {
        let (_, words) = form
            .split_once(&format!("const {name}: &str = \""))
            .expect("the words of the form");
        words.split_once("\";").expect("their end").0
    };
    let nobody = words("NOBODY_ELSE");
    assert!(part.contains(&format!("\"{nobody}\"")), "{nobody}");
    let service = format!("\"{} OpenAI.\"", words("A_SERVICE"));
    assert!(part.contains(&service), "{service}");
}

#[test]
fn others_link_to_the_page() {
    for (file, link) in [
        ("README.md", "](docs/data-and-access.md)"),
        ("SECURITY.md", "](docs/data-and-access.md)"),
        ("docs/setup.md", "](data-and-access.md"),
        (
            "docs/reference.md",
            "](data-and-access.md#how-to-delete-everything)",
        ),
    ] {
        assert!(read(Path::new(file)).contains(link), "{file}");
    }
}

#[test]
fn links_between_the_pages_lead_somewhere() {
    let mut files = files_below(Path::new("docs"));
    files.extend(["README.md", "SECURITY.md", "CONTRIBUTING.md"].map(PathBuf::from));
    files.retain(|file| file.extension().is_some_and(|end| end == "md"));
    let mut links = 0;
    for file in files {
        for link in read(&file).split("](").skip(1) {
            let link = link.split(')').next().expect("a first part");
            if link.contains("://") {
                continue;
            }
            links += 1;
            let (to, heading) = link.split_once('#').unwrap_or((link, ""));
            let folder = file.parent().expect("a folder");
            let to = if to.is_empty() {
                file.clone()
            } else {
                folder.join(to)
            };
            assert!(to.exists(), "{link} in {}", file.display());
            let is_there = heading.is_empty() || headings(&read(&to)).contains(heading);
            assert!(is_there, "{link} in {}", file.display());
        }
    }
    assert!(links > 20, "{links}");
}

/// The names of the headings in links, as GitHub makes them.
fn headings(page: &str) -> BTreeSet<String> {
    let headings = page.lines().filter(|line| line.starts_with('#'));
    let name = |line: &str| {
        let text = line.trim_start_matches('#').trim().to_lowercase();
        let kept = text
            .chars()
            .filter(|c| c.is_alphanumeric() || " -".contains(*c));
        kept.map(|c| if c == ' ' { '-' } else { c }).collect()
    };
    headings.map(name).collect()
}

/// The entries of the data folder that the page describes.
fn stored() -> BTreeSet<String> {
    let list = PAGE
        .lines()
        .skip_while(|line| !line.starts_with("The data folder"));
    let list = list.take_while(|line| !line.starts_with('#'));
    let names = list.filter_map(|line| Some(line.strip_prefix("- ")?.split_once(':')?.0));
    let names: BTreeSet<_> = names.flat_map(quoted).map(String::from).collect();
    assert!(names.len() > 15, "{names:?}");
    names
}

/// What stands between backticks.
fn quoted(text: &str) -> Vec<&str> {
    let lines = text.lines();
    lines
        .flat_map(|line| line.split('`').skip(1).step_by(2))
        .collect()
}

/// The first folder of a path in the code. A constant can be from another file. If several
/// files have one with this name, it may be any of them.
fn first_folders(name: &str, code: &str, all: &[String]) -> Vec<String> {
    let first = |text: &str| Some(text.split('"').nth(1)?.split('/').next()?.to_string());
    if name.starts_with('"') {
        return first(name).into_iter().collect();
    }
    let name = name.rsplit("::").next().expect("a last part");
    let start = format!("const {name}: &str =");
    let value = |code: &str| first(code.split(&start).nth(1)?);
    match value(code) {
        Some(here) => vec![here],
        None => all.iter().filter_map(|code| value(code)).collect(),
    }
}

fn hosts_in_code() -> BTreeSet<String> {
    let code = code();
    let texts = code.iter().flat_map(|code| texts(code));
    let hosts = texts.flat_map(hosts_in);
    hosts.filter(|host| !host.contains("example")).collect()
}

/// What stands between quotes in code, else `self.ai` would look like a host.
fn texts(code: &str) -> Vec<&str> {
    let mut texts = Vec::new();
    let mut start = None;
    let mut before = ' ';
    for (at, c) in code.char_indices() {
        let is_quote = c == '"' && before != '\\' && before != '\'';
        match start {
            None if is_quote => start = Some(at + 1),
            Some(from) if is_quote => {
                texts.push(&code[from..at]);
                start = None;
            }
            _ => {}
        }
        before = if before == '\\' { ' ' } else { c };
    }
    texts
}

/// Words that look like a host, and whatever stands in an address.
fn hosts_in(text: &str) -> BTreeSet<String> {
    const ENDINGS: [&str; 6] = [".ai", ".com", ".dev", ".io", ".net", ".org"];
    let is_part = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-._@".contains(c);
    let words = text
        .split(|c| !is_part(c))
        .map(|word| word.trim_matches('.'));
    let words = words.filter(|word| ENDINGS.iter().any(|end| word.ends_with(end)));
    let words = words.filter(|word| !word.contains(['@', '_']));
    let in_addresses = text.split("://").skip(1).filter_map(|rest| {
        let host = rest.split(|c| !is_part(c)).next()?.trim_end_matches('.');
        (host.contains('.') && host.contains(|c: char| c.is_ascii_lowercase())).then_some(host)
    });
    words.chain(in_addresses).map(String::from).collect()
}

/// The code of the program, without comments and tests.
fn code() -> Vec<String> {
    let files = ["src", "crates"].into_iter();
    let files = files.flat_map(|folder| files_below(Path::new(folder)));
    let files = files.filter(|file| {
        let mut parts = file.iter().filter_map(|part| part.to_str());
        let is_test = |part: &str| {
            let name = part.trim_end_matches(".rs");
            ["tests", "fake", "demo", "samples"].contains(&name) || name.ends_with("_tests")
        };
        file.extension().is_some_and(|end| end == "rs") && !parts.any(is_test)
    });
    let code = |file: PathBuf| {
        let text = read(&file);
        let text = text.split("#[cfg(test)]\nmod tests {").next();
        let lines = text.expect("a first part").lines();
        let lines = lines.filter(|line| !line.trim_start().starts_with("//"));
        lines.flat_map(|line| [line, "\n"]).collect()
    };
    files.map(code).collect()
}

fn files_below(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).expect("should list");
    let paths = entries.map(|entry| entry.expect("entry").path());
    let below = |path: PathBuf| {
        if path.is_dir() {
            files_below(&path)
        } else {
            vec![path]
        }
    };
    paths.flat_map(below).collect()
}

fn read(file: &Path) -> String {
    fs::read_to_string(file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
}
