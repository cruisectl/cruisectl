use std::path::Path;

use tempfile::TempDir;

use crate::config::{Config, ConfigProblem};

/// A repo entry on lines 1 and 2, followed by `rest` from line 3.
fn parse(rest: &str, home: Option<&Path>) -> Result<Config, Vec<ConfigProblem>> {
    let repo = TempDir::new().expect("temp dir");
    let text = format!("[[repos]]\npath = \"{}\"\n{rest}\n", repo.path().display());
    Config::parse(&text, home)
}

fn problems(rest: &str) -> Vec<(usize, String)> {
    let problems = parse(rest, None).expect_err("should have mistakes");
    problems.into_iter().map(|p| (p.line, p.message)).collect()
}

#[test]
fn templates_are_read_by_work_type() {
    let text = "templates = { Story = \"~/team/story.md\", bug = \"docs/bug.md\", \
                \"User Story\" = \"/srv/story.md\" }";

    let config = parse(text, Some(Path::new("/home/alex"))).expect("loads");

    let templates = &config.repos[0].templates;
    let path = |kind: &str| templates[kind].to_str().expect("text");
    assert_eq!(templates.len(), 3);
    assert_eq!(path("story"), "/home/alex/team/story.md");
    assert_eq!(path("bug"), "docs/bug.md");
    assert_eq!(path("user story"), "/srv/story.md");
}

#[test]
fn a_repo_needs_no_templates() {
    let config = parse("", None).expect("loads");

    assert!(config.repos[0].templates.is_empty());
}

#[test]
fn templates_that_are_no_table_are_a_mistake() {
    let message = "\"templates\" must be a table, like { story = \"docs/story.md\" }.";

    assert_eq!(
        problems("templates = \"docs/story.md\""),
        [(3, message.into())]
    );
}

#[test]
fn a_template_that_is_no_path_is_a_mistake() {
    assert_eq!(
        problems("[repos.templates]\nstory = 1"),
        [(4, "\"story\" must be text in quotes.".into())]
    );
    // Without a home folder, or with the one of another user.
    for path in ["", " ", "~/story.md", "~kim/story.md"] {
        let message = "\"story\" must be a path, like ~/team/story.md or docs/story.md.";
        assert_eq!(
            problems(&format!("[repos.templates]\nstory = \"{path}\"")),
            [(4, message.into())],
            "{path:?}"
        );
    }
}

#[test]
fn the_slides_can_have_a_template() {
    let home = Path::new("/home/alex");
    let read = |text: &str| Config::parse(text, Some(home)).map(|config| config.demo_template);
    assert_eq!(read(""), Ok(None));
    let own = read("demo_template = \"~/team/look.potx\"");
    assert_eq!(own, Ok(Some("/home/alex/team/look.potx".into())));
    let shared = read("demo_template = \"/srv/look.pptx\"");
    assert_eq!(shared, Ok(Some("/srv/look.pptx".into())));

    let problem = |message: &str| {
        Err(vec![ConfigProblem {
            line: 1,
            message: message.into(),
        }])
    };
    // It belongs to no repo, so nobody knows where a part of a path begins.
    for path in ["", " ", "look.pptx", "~kim/look.pptx"] {
        let message = "\"demo_template\" must be a whole path, like ~/team/slides.pptx.";
        let read = read(&format!("demo_template = \"{path}\""));
        assert_eq!(read, problem(message), "{path:?}");
    }
    let number = "\"demo_template\" must be text in quotes.";
    assert_eq!(read("demo_template = 1"), problem(number));
}

#[test]
fn a_work_type_listed_twice_is_a_mistake() {
    assert_eq!(
        problems("[repos.templates]\nBug = \"a.md\"\nbug = \"b.md\""),
        [(
            5,
            "\"bug\" is listed twice. Upper and lower case make no difference.".into()
        )]
    );
}
