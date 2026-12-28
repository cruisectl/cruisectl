use std::fs;

use tempfile::TempDir;

use super::*;
use crate::ai::Program::{Claude, OpenCode};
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
               this computer, so nothing was sent. Add it under [[repos]], or write github = \
               \"shop/pay\" in its entry.";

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
    let why = "Your settings don't say which repo is shop/pay, so its issues may only go to a \
               program that every repo allows, and nothing was sent. Add it under [[repos]], or \
               write github = \"shop/pay\" in its entry.";

    let texts = rules(&dir, &repos).await;
    assert_eq!(programs(&texts), []);
    assert_eq!(texts.refusal.as_deref(), Some(why));

    let desk = desk(&dir, &repos);
    let of_code = |issues: &str| {
        let named = NamedProjects {
            of_story: vec![issues.into()],
            mentioned: vec![issues.into()],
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
            of_story: vec!["shop/web".into()],
            mentioned: vec!["shop/web".into(), mentioned.into()],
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

/// Each repo allows the program, so the user would look for the reason in vain.
#[tokio::test]
async fn if_only_the_models_differ_the_refusal_names_them() {
    let dir = TempDir::new().expect("a folder");
    let refusal = async |settings: &str| {
        let desk = desk(&dir, "");
        fs::write(dir.path().join("settings.toml"), settings).expect("write");
        let rules = desk.rules("PAY").await.expect("rules");
        assert_eq!(programs(&rules), [], "{settings}");
        rules.refusal
    };
    let of = |path: &str, agents: &str| repo(path, "jira_projects = [\"PAY\"]\n", agents);
    let haiku = of("/one", "\"claude: haiku\", \"codex\"");
    let sonnet = of("/two", "\"claude: sonnet\"");
    let both = format!("{haiku}{sonnet}");
    let start = "Your settings allow no AI program for PAY, because the models differ: ";
    let end = "Name the same model in \"programs\" and in each \"agents\".";

    let named = "[ai]\nprograms = [\"copilot\", \"claude: haiku\"]\n";
    let expected = format!(
        "{start}\"programs\" under [ai] names \"claude: haiku\", and \"agents\" of its repos name \
         \"claude: haiku\" and \"claude: sonnet\". {end}"
    );
    assert_eq!(refusal(&format!("{named}{both}")).await, Some(expected));

    // One repo is enough, and nobody has to name a program.
    let expected = format!(
        "{start}without \"programs\" under [ai], cruisectl uses \"claude\" without a model, and \
         \"agents\" of its repos name \"claude: sonnet\". {end}"
    );
    assert_eq!(refusal(&sonnet).await, Some(expected));

    // Here one repo doesn't allow the program at all.
    let codex = of("/three", "\"codex\"");
    for settings in [
        format!("{named}{both}{codex}"),
        format!("[ai]\nprograms = []\n{both}"),
        "[ai]\nprograms = []\n".into(),
    ] {
        assert_eq!(refusal(&settings).await, None, "{settings}");
    }
}
