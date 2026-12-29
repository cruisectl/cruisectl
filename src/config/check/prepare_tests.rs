use crate::config::tests::{home, one, problems, repo};
use crate::config::{Config, Prepare};

fn prepare(rest: &str) -> Prepare {
    let home = home();
    let config = Config::parse(&repo(rest), Some(home.path())).expect("should load");
    config.repos[0].prepare.clone()
}

#[test]
fn without_settings_nothing_is_prepared() {
    let nothing = Prepare {
        setup: None,
        minutes: 15,
        files: Vec::new(),
    };
    assert_eq!(prepare(""), nothing);
}

#[test]
fn a_setup_and_files_can_be_named() {
    let named = prepare(
        "setup = \"\"\"\nnpm ci\nnpm run build\n\"\"\"\nsetup_minutes = 120\n\
         copy_files = [\".env.test\", \"./config/local.toml\", \".github.env\", \"..a\"]",
    );
    assert_eq!(named.setup.as_deref(), Some("npm ci\nnpm run build\n"));
    assert_eq!(named.minutes, 120);
    let files = [".env.test", "./config/local.toml", ".github.env", "..a"];
    assert_eq!(named.files, files);
}

#[test]
fn a_wrong_setup_is_explained() {
    let empty = "\"setup\" has no command. Write one, like \"npm ci\", or take the line out.";
    assert_eq!(problems(&repo("setup = \" \"")), one(3, empty));
    let no_text = "\"setup\" must be text in quotes.";
    assert_eq!(problems(&repo("setup = true")), one(3, no_text));
    let limit = "\"setup_minutes\" must be a whole number from 1 to 120.";
    for wrong in ["0", "121", "\"5\""] {
        assert_eq!(
            problems(&repo(&format!("setup_minutes = {wrong}"))),
            one(3, limit)
        );
    }
}

#[test]
fn a_repo_can_have_its_own_limit_for_the_memory() {
    let limit = |line: &str| {
        let home = home();
        let config = Config::parse(&repo(line), Some(home.path())).expect("should load");
        config.repos[0].memory_gb
    };
    assert_eq!(limit(""), None);
    assert_eq!(limit("memory_gb = 1"), Some(1));
    assert_eq!(limit("memory_gb = 24"), Some(24));
    let message = "\"memory_gb\" must be a whole number from 1 to 1024.";
    for wrong in ["0", "1025", "1.5", "\"24\""] {
        assert_eq!(
            problems(&repo(&format!("memory_gb = {wrong}"))),
            one(3, message)
        );
    }
}

#[test]
fn only_files_in_the_repo_can_be_copied() {
    for wrong in [
        "",
        ".",
        "config/",
        "config/.",
        "/etc/passwd",
        "~/.env",
        "../other/.env",
        "config/../../.env",
        ".git/config",
        "lib/.GIT/config",
        "a\\u0000b",
    ] {
        let found = problems(&repo(&format!("copy_files = [\"{wrong}\"]")));
        let shown = wrong.replace("\\u0000", "\0");
        let message = format!(
            "\"{shown}\" is not the path of a file in the repo. Write it like .env.test or \
             config/local.toml."
        );
        assert_eq!(found, one(3, &message), "{wrong}");
    }
}

/// Otherwise a file with a secret could get to an agent without a word.
#[test]
fn a_pattern_names_no_file() {
    for wrong in [".env*", "config/?.toml"] {
        let found = problems(&repo(&format!("copy_files = [\"{wrong}\"]")));
        let message = format!(
            "\"{wrong}\" is a pattern. Name each file on its own, since agents can read all of \
             them."
        );
        assert_eq!(found, one(3, &message));
    }
}
