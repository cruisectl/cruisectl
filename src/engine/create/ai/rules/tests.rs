use std::fs;

use tempfile::TempDir;

use super::*;
use crate::ai::Program::{Claude, OpenCode};
use crate::domain::{Closed, Linked};
use crate::engine::hosting::model_of;
use crate::paths::{Folders, Paths, Profile};
use crate::story_draft::DraftStore;

const PROGRAMS: &str = "[ai]\nprograms = [\"claude\", \"opencode: ollama/qwen3:8b\"]\n";
const LOCAL: &str = "\"opencode: ollama/*\"";

fn desk(dir: &TempDir, repos: &str) -> Desk {
    let file = dir.path().join("settings.toml");
    fs::write(&file, format!("{PROGRAMS}{repos}")).expect("write");
    let folder = |name: &str| dir.path().join(name);
    let folders = Folders {
        config: folder("config"),
        data: folder("data"),
        runtime: None,
        temp: folder("temp"),
    };
    let paths = Paths::in_folders(&folders, 501, &Profile::demo());
    Desk::new(DraftStore::new(&paths), Some(file))
}

/// What the settings say about texts of `shop/pay`, whose folder this is.
async fn rules(dir: &TempDir, repos: &str) -> Rules {
    desk(dir, repos).rules("shop/pay").await.expect("rules")
}

fn programs(rules: &Rules) -> Vec<Program> {
    rules.programs.iter().map(|(program, _)| *program).collect()
}

/// A folder with this in the settings of its Git.
fn folder_with(dir: &TempDir, remotes: &[(&str, &str)]) -> String {
    let folder = dir.path().join("pay");
    fs::create_dir_all(folder.join(".git")).expect("a folder");
    let lines = remotes.iter().map(|(name, repo)| {
        format!("[remote \"{name}\"]\n\turl = https://github.com/{repo}.git\n")
    });
    let config: String = lines.collect();
    fs::write(folder.join(".git/config"), config).expect("write");
    folder.display().to_string()
}

fn repo(path: &str, more: &str, agents: &str) -> String {
    format!("[[repos]]\npath = \"{path}\"\n{more}agents = [{agents}]\n")
}

/// An issue belongs to the repo in its key, so nobody has to name that a second time.
#[tokio::test]
async fn what_a_repo_allows_holds_for_its_issues_too() {
    let dir = TempDir::new().expect("a folder");
    let folder = folder_with(&dir, &[("origin", "shop/pay")]);
    let named = |name: &str| format!("github = \"{name}\"\n");

    for repos in [
        // The folder is missing, and the name is written in another way.
        repo("/nowhere", &named("Shop/Pay"), LOCAL),
        repo(&folder, "", LOCAL),
        repo("/nowhere", &named("shop/pay"), LOCAL)
            + &repo(&folder, "", "\"claude\", \"opencode\""),
    ] {
        let rules = rules(&dir, &repos).await;
        assert_eq!(programs(&rules), [OpenCode], "{repos}");
        let why = "Your settings allow only models on this computer for shop/pay, so nothing \
                   was sent.";
        assert_eq!(rules.stays_here.as_deref(), Some(why), "{repos}");
    }

    for repos in [
        String::new(),
        // Without an agent, a repo says nothing about texts.
        repo("/nowhere", &named("shop/web"), ""),
        repo(&folder, "", "") + &repo("/nowhere", &named("shop/web"), LOCAL),
    ] {
        let rules = rules(&dir, &repos).await;
        assert_eq!(programs(&rules), [Claude, OpenCode], "{repos}");
        assert_eq!(rules.stays_here, None, "{repos}");
    }
}

/// Otherwise the limit of a repo would be gone, and nobody would notice.
#[tokio::test]
async fn if_nobody_knows_the_repo_of_an_issue_the_limits_of_all_repos_count() {
    let dir = TempDir::new().expect("a folder");
    let fork = [("origin", "alex/pay"), ("upstream", "shop/pay")];
    let fork = folder_with(&dir, &fork);
    let old_name = "github = \"shop/old-pay\"\n";
    let claude = repo(
        "/other",
        "github = \"shop/web\"\n",
        "\"claude\", \"opencode\"",
    );
    let why = "Your settings don't say which repo is shop/pay, and one repo allows only models on \
               this computer, so nothing was sent. Add shop/pay under [[repos]], or write \
               github = \"shop/pay\" in its entry.";

    let known = [
        repo("/nowhere", "", LOCAL),
        repo("/nowhere", old_name, LOCAL),
        repo(&fork, "", LOCAL),
    ];
    let expect_local = async |repos: &str| {
        let rules = rules(&dir, repos).await;
        assert_eq!(programs(&rules), [OpenCode], "{repos}");
        assert_eq!(rules.stays_here.as_deref(), Some(why), "{repos}");
        assert_eq!(rules.refusal, None, "{repos}");
    };
    for repos in known {
        expect_local(&repos).await;
        expect_local(&(repos + &claude)).await;
    }
    fs::write(dir.path().join("pay/.git/config"), "[remote").expect("write");
    expect_local(&repo(&fork, "", LOCAL)).await;
    fs::remove_file(dir.path().join("pay/.git/config")).expect("remove");
    expect_local(&repo(&fork, "", LOCAL)).await;

    // A project of Jira is named in the settings, or it has no limit.
    let of_jira = desk(&dir, &repo("/nowhere", "", LOCAL)).rules("PAY").await;
    let of_jira = of_jira.expect("rules");
    assert_eq!(programs(&of_jira), [Claude, OpenCode]);
    assert_eq!(of_jira.stays_here, None);
}

#[tokio::test]
async fn it_is_said_why_no_program_may_read_an_issue_of_an_unknown_repo() {
    let dir = TempDir::new().expect("a folder");
    let named = |name: &str| format!("github = \"shop/{name}\"\n");
    let repos = repo("/web", &named("web"), "\"claude\"") + &repo("/app", &named("app"), LOCAL);
    let why = "Your settings don't say which repo is shop/pay, so its texts may only go to a \
               program that every repo allows, and nothing was sent. Add shop/pay under \
               [[repos]], or write github = \"shop/pay\" in its entry.";

    let texts = rules(&dir, &repos).await;
    assert_eq!(programs(&texts), []);
    assert_eq!(texts.refusal.as_deref(), Some(why));

    let desk = desk(&dir, &repos);
    let of_code = |issues: &str| {
        let named = NamedProjects {
            of_story: vec![(issues.into(), NAMED)],
            mentioned: vec![(issues.into(), NAMED)],
        };
        desk.rules_for_code("shop/web", named)
    };
    let code = of_code("shop/pay").await.expect("rules");
    assert_eq!(programs(&code), []);
    assert_eq!(code.refusal.as_deref(), Some(why));
    let code = of_code("shop/web").await.expect("rules");
    assert_eq!(programs(&code), [Claude]);

    // Then the repos have nothing to do with it.
    fs::write(
        dir.path().join("settings.toml"),
        format!("[ai]\nprograms = []\n{repos}"),
    )
    .expect("write");
    let off = desk.rules("shop/pay").await.expect("rules");
    assert_eq!(off.refusal, None);
}

/// Nobody could add a folder for it, and nothing of the issue is sent.
#[tokio::test]
async fn an_issue_of_a_foreign_repo_that_is_only_mentioned_sets_no_limit() {
    let dir = TempDir::new().expect("a folder");
    let named = |name: &str| format!("github = \"shop/{name}\"\n");
    let repos = repo("/web", &named("web"), "\"claude\"") + &repo("/app", &named("app"), LOCAL);
    let desk = desk(&dir, &repos);
    let with = async |mentioned: &str| {
        let named = NamedProjects {
            of_story: vec![("shop/web".into(), NAMED)],
            mentioned: vec![("shop/web".into(), NAMED), (mentioned.into(), NAMED)],
        };
        let rules = desk.rules_for_code("shop/web", named).await;
        rules.expect("rules")
    };

    let foreign = with("rust-lang/rust").await;
    assert_eq!(programs(&foreign), [Claude]);
    assert_eq!((foreign.refusal, foreign.stays_here), (None, None));

    // Whatever the settings say about a repo counts.
    let known = with("Shop/App").await;
    assert_eq!(programs(&known), []);
    let why = "Your settings allow only models on this computer for Shop/App, so nothing was sent.";
    assert_eq!(known.stays_here.as_deref(), Some(why));
}

#[test]
fn a_story_that_moved_belongs_to_both_projects() {
    let of = |asked: &str, now: &str| projects_of(&StoryKey(asked.into()), &StoryKey(now.into()));
    assert_eq!(of("PAY-1", "OPS-9"), ["PAY", "OPS"]);
    assert_eq!(of("shop/web#1", "shop/ops#9"), ["shop/web", "shop/ops"]);
    assert_eq!(of("PAY-1", "PAY-1"), ["PAY"]);
    assert_eq!(of("shop/web#1", "Shop/Web#1"), ["shop/web"]);
}

/// A repo of PAY.
fn of_pay(path: &str, agents: &str) -> String {
    repo(path, "jira_projects = [\"PAY\"]\n", agents)
}

fn in_ai(programs: &str) -> String {
    format!("[ai]\nprograms = [{programs}]\n")
}

async fn rules_of(settings: &str, project: &str) -> Rules {
    let dir = TempDir::new().expect("a folder");
    let desk = desk(&dir, "");
    fs::write(dir.path().join("settings.toml"), settings).expect("write");
    desk.rules(project).await.expect("rules")
}

/// Why no program may read stories of PAY, without what is always said.
async fn why_none(settings: &str) -> String {
    let rules = rules_of(settings, "PAY").await;
    assert_eq!(programs(&rules), [], "{settings}");
    let why = rules
        .refusal
        .unwrap_or_else(|| panic!("silent: {settings}"));
    let start = "Your settings allow no AI program for PAY, because the models differ. ";
    let rest = why.strip_prefix(start);
    rest.unwrap_or_else(|| panic!("{why}")).into()
}

/// Each repo allows the program, so the user would look for the reason in vain.
#[tokio::test]
async fn a_model_that_every_repo_allows_is_named() {
    let haiku = of_pay("/one", "\"claude: haiku\"");
    let both = of_pay("/two", "\"claude: haiku\", \"claude: sonnet\"");
    let any = of_pay("/three", "\"claude\"");
    let expected = "Every repo of PAY allows \"claude: haiku\", so add that to \"programs\" \
                    under [ai].";
    for settings in [
        in_ai("\"copilot\", \"claude: sonnet\"") + &haiku + &both,
        in_ai("\"claude: sonnet\"") + &both + &haiku + &any,
        in_ai("\"claude\"") + &any + &haiku,
    ] {
        assert_eq!(why_none(&settings).await, expected, "{settings}");
    }

    // One repo is enough, and nobody has to name a program.
    let expected =
        format!("{expected} Then only the programs in this list are asked, for all projects.");
    assert_eq!(why_none(&haiku).await, expected);
}

#[tokio::test]
async fn a_pattern_is_no_name_of_a_model() {
    let settings = of_pay("/one", LOCAL) + &of_pay("/two", "\"opencode: ollama/q*\"");

    let expected = "Every repo of PAY allows \"opencode: ollama/q*\", so add the name of one such \
                    model to \"programs\" under [ai].";
    let why = why_none(&(in_ai("\"opencode: anthropic/x\"") + &settings)).await;
    assert_eq!(why, expected);
    assert!(why_none(&settings).await.starts_with(expected));
}

#[tokio::test]
async fn a_model_for_all_repos_is_said_to_see_their_code() {
    let settings = of_pay("/one", "\"claude: haiku\"") + &of_pay("/two", "\"claude: sonnet\"");

    let why = why_none(&(in_ai("\"claude: haiku\"") + &settings)).await;

    let expected = "No model is in \"agents\" of every repo of PAY. Name the same one in each, in \
                    place of the others of that program, and in \"programs\" under [ai]. An agent \
                    with it may then see the code there too.";
    assert_eq!(why, expected);
    followed("claude", ["claude: haiku", "claude: sonnet"]).await;
}

/// The user names the first model in both repos, in place of the second one. Then the AI may read
/// the stories, and the agents of both repos still know their model.
async fn followed(agent: &str, [model, other]: [&str; 2]) -> Rules {
    let programs_too = in_ai(&format!("\"{model}\"")) + &of_pay("/one", &format!("\"{model}\""));
    let model_in = |second: &str| {
        // Of a missing folder, only the limits are known.
        let dir = TempDir::new().expect("a folder");
        let folder = folder_with(&dir, &[]);
        let second = repo(&folder, "github = \"shop/two\"\n", second);
        let config = Config::parse(&format!("{programs_too}{second}"), None).expect("settings");
        model_of(&config, &config.repos[0], agent)
    };
    let wanted = model.split_once(": ").map(|(_, model)| model.to_owned());
    assert_eq!(model_in(&format!("\"{model}\"")), Ok(wanted));
    let beside = model_in(&format!("\"{other}\", \"{model}\""));
    beside.expect_err("with both, nobody knows which one");

    let settings = format!("{programs_too}{}", of_pay("/two", &format!("\"{model}\"")));
    let after = rules_of(&settings, "PAY").await;
    assert_eq!(after.programs.len(), 1, "{settings}");
    after
}

/// Whoever follows the message keeps the limit.
#[tokio::test]
async fn nobody_is_told_to_let_a_service_into_a_repo_with_only_local_models() {
    let local = of_pay("/one", "\"opencode: ollama/qwen3:8b\"");
    let service = in_ai("\"opencode: anthropic/x\"");
    let why = why_none(&format!("{service}{local}")).await;
    let expected = "Every repo of PAY allows \"opencode: ollama/qwen3:8b\", so add that to \
                    \"programs\" under [ai].";
    assert_eq!(why, expected);
    let changed = in_ai("\"opencode: anthropic/x\", \"opencode: ollama/qwen3:8b\"") + &local;
    let after = rules_of(&changed, "PAY").await;
    assert_eq!(programs(&after), [OpenCode]);
    assert!(after.stays_here.is_some());

    let other = of_pay("/two", "\"opencode: anthropic/x\"");
    let why = why_none(&format!("{service}{local}{other}")).await;
    let expected = "No model is in \"agents\" of every repo of PAY, and one of them allows only \
                    models on this computer. Name the same one in each, in place of the others of \
                    that program, and in \"programs\" under [ai]. It has to be one that runs on \
                    this computer.";
    assert_eq!(why, expected);
    let after = followed(
        "opencode",
        ["opencode: ollama/qwen3:8b", "opencode: anthropic/x"],
    )
    .await;
    assert!(after.stays_here.is_some());
}

/// An issue belongs to a repo, which can have several folders.
#[tokio::test]
async fn the_folders_of_a_repo_can_differ_too() {
    let of = |path: &str, agents: &str| repo(path, "github = \"shop/pay\"\n", agents);
    let settings = in_ai("\"claude\"")
        + &of("/one", "\"claude: haiku\"")
        + &of("/two", "\"claude: haiku\", \"codex\"");

    let why = rules_of(&settings, "shop/pay").await.refusal;

    let expected = "Your settings allow no AI program for shop/pay, because the models differ. \
                    Every folder of shop/pay allows \"claude: haiku\", so add that to \
                    \"programs\" under [ai].";
    assert_eq!(why.as_deref(), Some(expected));
}

#[tokio::test]
async fn models_are_not_the_reason_if_a_repo_lacks_the_program() {
    let claude = of_pay("/one", "\"claude: haiku\"");
    let codex = of_pay("/two", "\"codex\"");
    for settings in [
        in_ai("\"claude: sonnet\"") + &claude + &codex,
        in_ai("") + &claude,
        in_ai(""),
    ] {
        let rules = rules_of(&settings, "PAY").await;
        assert_eq!(
            (programs(&rules), rules.refusal),
            (vec![], None),
            "{settings}"
        );
    }
}

fn alone(key: &str) -> StoryDetails {
    StoryDetails {
        key: StoryKey(key.into()),
        title: String::new(),
        description: Vec::new(),
        criteria: Vec::new(),
        comments: Vec::new(),
        older_comments: 0,
        comment_total: 0,
        comments_problem: None,
        subtasks: Vec::new(),
        links: Vec::new(),
        attachments: Vec::new(),
        url: String::new(),
        closed: Closed::default(),
        updated: None,
        author: None,
    }
}

fn linked(key: &str) -> Linked {
    Linked {
        relation: String::new(),
        key: StoryKey(key.into()),
        title: format!("About {key}"),
        status: "Done".into(),
    }
}

/// Whether these agents get the title of `other`, which `PAY-1` is linked to.
fn is_told(settings: &str, other: &str, agents: &[(&str, Option<&str>)]) -> bool {
    let config = Config::parse(settings, None).expect("settings");
    let agents: Vec<_> = agents
        .iter()
        .map(|(name, model)| AgentEntry {
            name: (*name).into(),
            model: model.map(Into::into),
        })
        .collect();
    let mut story = StoryDetails {
        subtasks: vec![linked("PAY-2"), linked(other)],
        links: vec![linked("pay-3"), linked(other)],
        ..alone("PAY-1")
    };
    leave_out_titles(&config, &StoryKey("PAY-1".into()), &mut story, &agents);
    assert_eq!(story.subtasks[0].title, "About PAY-2");
    assert_eq!(story.links[0].title, "About pay-3");
    let [first, second] = [&story.subtasks[1], &story.links[1]].map(|one| !one.title.is_empty());
    assert_eq!(first, second);
    first
}

#[test]
fn how_hard_a_model_thinks_does_not_change_where_it_runs() {
    let is_local = |model: &str| {
        are_all_local(&[AgentEntry {
            name: "opencode".into(),
            model: Some(model.into()),
        }])
    };
    for level in ["", "#high"] {
        assert!(is_local(&format!("ollama/qwen3:8b{level}")));
        assert!(!is_local(&format!("ollama/qwen3:480b-cloud{level}")));
        assert!(!is_local(&format!("openai/gpt-6-sol{level}")));
    }
}

#[test]
fn the_title_of_a_linked_story_follows_the_limits_of_its_own_project() {
    let claude = [("claude", None)];
    let local = [("opencode", Some("ollama/qwen3:8b"))];
    let cloud = [("opencode", Some("ollama/qwen3:480b-cloud"))];
    let ops = |agents: &str| repo("/ops", "jira_projects = [\"OPS\"]\n", agents);
    let web = |agents: &str| repo("/web", "github = \"shop/web\"\n", agents);

    for (of, other) in [
        (&ops as &dyn Fn(&str) -> String, "OPS-7"),
        (&web, "shop/web#7"),
    ] {
        assert!(is_told(&of("\"claude\", \"codex\""), other, &claude));
        assert!(is_told(&of(LOCAL), other, &local));
        assert!(is_told(&of(""), other, &claude), "it has no limits");
        assert!(!is_told(&of("\"codex\""), other, &claude));
        assert!(!is_told(&of("\"claude: haiku\""), other, &claude));
        assert!(!is_told(&of(LOCAL), other, &cloud));
        // All who may get it count, and each folder of the repo.
        let both = [claude[0], ("codex", None)];
        assert!(!is_told(&of("\"claude\""), other, &both));
        let two = of("\"claude\"") + &of("\"codex\"").replace("path = \"/", "path = \"/2");
        assert!(!is_told(&two, other, &claude));
        assert!(!is_told(&of("\"claude\""), other, &[]));
    }
}

#[test]
fn the_title_of_a_story_of_an_unknown_project_is_left_out_if_there_are_limits() {
    let claude = [("claude", None)];
    for other in ["OPS-7", "shop/web#7", "strange"] {
        assert!(!is_told(&of_pay("/pay", "\"claude\""), other, &claude));
        assert!(is_told(&of_pay("/pay", ""), other, &claude));
        assert!(is_told("", other, &claude));
    }
}

/// Whoever may read stories of the one project may not have to be allowed for the other one.
#[test]
fn beside_a_story_that_moved_no_project_is_its_own() {
    let two = [
        repo("/pay", "jira_projects = [\"PAY\"]\n", "\"claude\""),
        repo("/ops", "jira_projects = [\"OPS\"]\n", "\"codex\""),
    ]
    .concat();
    let config = Config::parse(&two, None).expect("settings");
    let codex = AgentEntry {
        name: "codex".into(),
        model: None,
    };
    let story = StoryDetails {
        links: vec![linked("PAY-2"), linked("OPS-8")],
        ..alone("PAY-1")
    };
    let titles_for = |asked: &str| {
        let asked = StoryKey(asked.into());
        let mut story = story.clone();
        leave_out_titles(&config, &asked, &mut story, std::slice::from_ref(&codex));
        let titles = story.links.iter().map(|one| one.title.clone());
        (titles.collect::<Vec<_>>(), projects_beside(&asked, &story))
    };

    let both = vec!["About PAY-2".to_string(), "About OPS-8".into()];
    assert_eq!(titles_for("PAY-1"), (both, vec!["OPS".into()]));
    let one = vec![String::new(), "About OPS-8".into()];
    assert_eq!(titles_for("OPS-3"), (one, vec!["OPS".into()]));
}
