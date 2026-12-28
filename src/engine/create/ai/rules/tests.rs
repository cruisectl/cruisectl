use std::fs;

use tempfile::TempDir;

use super::*;
use crate::ai::Program::{Claude, OpenCode};
use crate::paths::{Folders, Paths, Profile};
use crate::story_draft::DraftStore;

const PROGRAMS: &str = "[ai]\nprograms = [\"claude\", \"opencode: ollama/qwen3:8b\"]\n";
const LOCAL: &str = "\"opencode: ollama/*\"";

/// What the settings say about texts of `shop/pay`, whose folder this is.
async fn rules(dir: &TempDir, repos: &str) -> Rules {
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
    let desk = Desk::new(DraftStore::new(&paths), Some(file));
    desk.rules("shop/pay").await.expect("rules")
}

fn repo(path: &str, more: &str, agents: &str) -> String {
    format!("[[repos]]\npath = \"{path}\"\n{more}agents = [{agents}]\n")
}

/// An issue belongs to the repo in its key, so nobody has to name that a second time.
#[tokio::test]
async fn what_a_repo_allows_holds_for_its_issues_too() {
    let dir = TempDir::new().expect("a folder");
    let folder = dir.path().join("pay");
    fs::create_dir_all(folder.join(".git")).expect("a folder");
    let config = "[remote \"origin\"]\n\turl = https://github.com/shop/pay.git\n";
    fs::write(folder.join(".git/config"), config).expect("write");
    let folder = folder.display().to_string();
    let named = |name: &str| format!("github = \"{name}\"\n");

    for repos in [
        // The folder is missing, and the name is written in another way.
        repo("/nowhere", &named("Shop/Pay"), LOCAL),
        repo(&folder, "", LOCAL),
        repo("/nowhere", &named("shop/pay"), LOCAL)
            + &repo(&folder, "", "\"claude\", \"opencode\""),
    ] {
        let rules = rules(&dir, &repos).await;
        let programs: Vec<_> = rules.programs.iter().map(|(program, _)| *program).collect();
        assert_eq!(programs, [OpenCode], "{repos}");
        let why = "Your settings allow only models on this computer for shop/pay, so nothing \
                   was sent.";
        assert_eq!(rules.stays_here.as_deref(), Some(why), "{repos}");
    }

    for repos in [
        String::new(),
        repo("/nowhere", &named("shop/web"), LOCAL),
        // Without an agent, a repo says nothing about texts.
        repo(&folder, "", ""),
    ] {
        let rules = rules(&dir, &repos).await;
        let programs: Vec<_> = rules.programs.iter().map(|(program, _)| *program).collect();
        assert_eq!(programs, [Claude, OpenCode], "{repos}");
        assert_eq!(rules.stays_here, None, "{repos}");
    }
}
