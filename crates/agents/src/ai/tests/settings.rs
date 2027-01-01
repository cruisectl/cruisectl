//! What the settings and the search for programs say about the same programs.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use tempfile::TempDir;

use super::*;
use crate::config::Config;

/// The settings can't ask which programs there are, so they have lists of their own.
#[test]
fn every_program_that_writes_stories_can_be_in_the_settings() {
    let home = TempDir::new().expect("temp dir");
    fs::create_dir_all(home.path().join("work/web")).expect("create");
    let parse = |text: &str| Config::parse(text, Some(home.path()));
    let allowed = |text: &str| -> Vec<String> {
        let entries = parse(text).expect("loads").ai.allowed("PAY", &[]);
        entries.into_iter().map(|entry| entry.name).collect()
    };
    let writers = Program::ALL
        .into_iter()
        .filter(|program| program.writes_stories());
    for program in writers.map(Program::command) {
        let ai = format!("[ai]\nprograms = [\"{program}\"]\n");
        assert_eq!(allowed(&ai), [program]);
        let agents = format!(
            "[[repos]]\npath = \"~/work/web\"\njira_projects = [\"PAY\"]\nagents = [\"{program}\"]\n"
        );
        assert_eq!(allowed(&format!("{ai}{agents}")), [program]);
        let found = parse("[ai]\nprograms = [\"other\"]\n").expect_err("no such program");
        assert!(found[0].message.contains(program), "{found:?}");
    }
}

#[test]
fn no_program_is_started() {
    let home = TempDir::new().expect("temp dir");
    let bin = home.path();
    let mark = bin.join("started");
    for program in ["gh", "git", "claude", "copilot", "opencode", "codex", "agy"] {
        let file = bin.join(program);
        let script = format!("#!/bin/sh\necho {program} >>'{}'\n", mark.display());
        fs::write(&file, script).expect("write");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("chmod");
    }
    let path = |folder: &Path| {
        let variable = ("PATH".into(), folder.as_os_str().to_os_string());
        std::iter::once(variable).collect::<Environment>()
    };

    let all = Installed {
        gh: true,
        programs: Program::ALL.to_vec(),
    };
    assert_eq!(Installed::look(&path(bin)), all);
    assert!(!mark.exists());

    fs::remove_file(bin.join("gh")).expect("remove");
    fs::remove_file(bin.join("copilot")).expect("remove");
    let some = Installed {
        gh: false,
        programs: vec![
            Program::Claude,
            Program::OpenCode,
            Program::Codex,
            Program::Antigravity,
        ],
    };
    assert_eq!(Installed::look(&path(bin)), some);
}
