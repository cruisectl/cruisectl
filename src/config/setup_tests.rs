use std::fs;
use std::io::Cursor;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::*;
use crate::config::edit::complete;

fn make_repo(root: &Path, folder: &str, url: &str) -> PathBuf {
    let repo = root.join(folder);
    fs::create_dir_all(repo.join(".git")).expect("create");
    let config = format!("[core]\n\tbare = false\n[remote \"origin\"]\n\turl = {url}\n");
    fs::write(repo.join(".git/config"), config).expect("write");
    repo
}

fn find_repos(root: &Path, depth: usize) -> Vec<FoundRepo> {
    find_repos_while(root, depth, &|| true)
}

fn names(found: &[FoundRepo]) -> Vec<&str> {
    found.iter().map(|repo| repo.github.as_str()).collect()
}

#[test]
fn repos_with_a_github_remote_are_found_up_to_depth_three() {
    let root = TempDir::new().expect("temp dir");
    let urls = [
        ("a", "git@github.com:acme/a.git"),
        ("x/b", "https://github.com/acme/b"),
        ("x/y/c", "ssh://git@github.com/acme/c.git"),
        ("x/y/z/too-deep", "https://github.com/acme/deep"),
        ("elsewhere", "git@gitlab.com:acme/e.git"),
        ("lookalike", "https://notgithub.com/acme/f"),
    ];
    for (folder, url) in urls {
        make_repo(root.path(), folder, url);
    }
    fs::create_dir(root.path().join("plain")).expect("create");

    let found = find_repos(root.path(), 3);

    assert_eq!(names(&found), ["acme/a", "acme/b", "acme/c"]);
    assert_eq!(found[2].path, root.path().join("x/y/c"));
}

#[test]
fn a_login_in_a_remote_address_is_not_kept() {
    let root = TempDir::new().expect("temp dir");
    make_repo(
        root.path(),
        "a",
        "https://alex:s3cret@github.com/acme/a.git",
    );

    let found = find_repos(root.path(), 3);

    assert_eq!(names(&found), ["acme/a"]);
    assert!(!format!("{found:?}").contains("s3cret"));
}

#[test]
fn build_and_hidden_folders_are_skipped() {
    let root = TempDir::new().expect("temp dir");
    for folder in ["node_modules/a", "target/b", ".cache/c"] {
        make_repo(root.path(), folder, "git@github.com:acme/skipped.git");
    }

    assert!(find_repos(root.path(), 3).is_empty());
}

#[test]
fn links_are_not_followed() {
    let root = TempDir::new().expect("temp dir");
    let outside = TempDir::new().expect("temp dir");
    let repo = make_repo(outside.path(), "real", "git@github.com:acme/real.git");
    symlink(&repo, root.path().join("linked")).expect("link");
    symlink(outside.path(), root.path().join("folder")).expect("link");

    assert!(find_repos(root.path(), 3).is_empty());
}

#[test]
fn the_search_folder_may_be_a_repo_itself() {
    let root = TempDir::new().expect("temp dir");
    make_repo(root.path(), ".", "git@github.com:acme/root.git");

    assert_eq!(names(&find_repos(root.path(), 3)), ["acme/root"]);
}

const NO_SECRET: fn() -> io::Result<String> = || unreachable!("no secret is asked for");

struct Home {
    home: TempDir,
}

impl Home {
    fn new() -> Self {
        let home = TempDir::new().expect("temp dir");
        make_repo(
            home.path(),
            "work/billing-api",
            "git@github.com:acme/billing-api.git",
        );
        make_repo(home.path(), "work/web", "git@github.com:acme/web.git");
        Self { home }
    }

    fn file(&self) -> PathBuf {
        self.home.path().join(".config/cruisectl/default.toml")
    }

    fn run(&self, answers: &str) -> (Result<(), SetupError>, String) {
        let mut output = Vec::new();
        let target = Target {
            file: &self.file(),
            home: Some(self.home.path()),
            started_in: None,
            is_login_open: false,
            has_projects: true,
        };
        let mut talk = Lines {
            input: &mut Cursor::new(answers),
            output: &mut output,
            hidden: &NO_SECRET,
        };
        let jira = ask_account(&mut talk, None);
        let result = jira.and_then(|jira| {
            complete(target.file, target.home, &jira)?;
            let settings = fs::read_to_string(target.file).expect("written");
            let settings = Config::parse(&settings, target.home).expect("loads");
            add_repos(&target, &settings, &mut talk).map(drop)
        });
        (result, String::from_utf8(output).expect("utf-8"))
    }
}

const ANSWERS: &str = "example.atlassian.net\nalex@example.com\n~/work\nPAY, OPS\n\n";

#[test]
fn setup_writes_settings_that_load() {
    let home = Home::new();

    let (result, output) = home.run(ANSWERS);

    result.expect("should succeed");
    let text = fs::read_to_string(home.file()).expect("written");
    assert!(text.contains("path = \"~/work/billing-api\""), "{text}");
    let config = Config::parse(&text, Some(home.home.path())).expect("loads");
    assert_eq!(config.jira.expect("jira").site, "example.atlassian.net");
    assert_eq!(config.repos[0].jira_projects, ["PAY", "OPS"]);
    assert!(config.repos[1].jira_projects.is_empty());
    assert!(config.repos.iter().all(|repo| repo.agents.is_empty()));
    assert!(output.contains("~/work/billing-api is saved."), "{output}");
    assert!(
        output.contains("No agent may see their code yet."),
        "{output}"
    );
}

#[test]
fn the_settings_are_private() {
    let home = Home::new();

    home.run(ANSWERS).0.expect("should succeed");

    let mode = |path: &Path| fs::metadata(path).expect("exists").permissions().mode() & 0o777;
    assert_eq!(mode(&home.file()), 0o600);
    assert_eq!(mode(home.file().parent().expect("parent")), 0o700);
}

#[test]
fn existing_settings_are_never_overwritten() {
    let home = Home::new();
    fs::create_dir_all(home.file().parent().expect("parent")).expect("create");
    let account = "[jira]\nsite = \"example.atlassian.net\"\nemail = \"sam@example.com\"\n";
    for (settings, is_fine) in [("# mine\n", true), (account, false)] {
        fs::write(home.file(), settings).expect("write");

        let (result, _) = home.run(ANSWERS);

        assert_eq!(result.is_ok(), is_fine);
        let text = fs::read_to_string(home.file()).expect("read");
        assert!(text.starts_with(settings), "{text}");
        assert_eq!(text == settings, !is_fine);
    }
}

/// The end of the input comes after the first of two repos.
#[test]
fn each_repo_is_saved_before_the_next_question() {
    let home = Home::new();

    let (result, output) = home.run("a.atlassian.net\na@example.com\n~/work\nPAY\n");

    assert!(matches!(result, Err(SetupError::Cancelled)));
    let text = fs::read_to_string(home.file()).expect("written");
    let config = Config::parse(&text, Some(home.home.path())).expect("loads");
    assert_eq!(config.repos.len(), 1);
    assert_eq!(config.repos[0].jira_projects, ["PAY"]);
    assert!(!output.contains("web is saved"), "{output}");
}

/// The settings are text, so they would name another folder.
#[test]
#[cfg_attr(target_os = "macos", ignore = "macOS has no such names")]
fn a_repo_whose_path_is_no_text_is_left_out() {
    use std::os::unix::ffi::OsStringExt;
    let home = Home::new();
    let odd = std::ffi::OsString::from_vec(b"pay\xe9".to_vec());
    let repo = |name: std::ffi::OsString| {
        let path = home.home.path().join(name);
        fs::create_dir(&path).expect("create");
        FoundRepo {
            path,
            github: "acme/web".into(),
        }
    };
    let (odd, web) = (repo(odd), repo("web".into()));
    // Beside another repo there is a question which ones to add.
    for (found, answers, is_saved) in [
        (vec![odd.clone()], "PAY\n", false),
        (vec![odd, web], "\nPAY\n", true),
    ] {
        let mut output = Vec::new();
        let mut talk = Lines {
            input: &mut Cursor::new(answers),
            output: &mut output,
            hidden: &NO_SECRET,
        };
        let target = Target {
            file: &home.file(),
            home: Some(home.home.path()),
            started_in: None,
            is_login_open: false,
            has_projects: true,
        };

        add_found(&target, &Config::default(), &found, &mut talk).expect("should succeed");

        let output = String::from_utf8(output).expect("utf-8");
        let why = "is left out, as its name isn't valid UTF-8. Rename the folder to add it.";
        assert!(output.contains(why), "{output}");
        assert_eq!(output.contains("Jira projects"), is_saved, "{output}");
        assert_eq!(home.file().exists(), is_saved);
    }
}

/// Else it would keep the disk busy for nobody.
#[test]
fn a_search_ends_once_nobody_waits_for_it() {
    let root = tempfile::tempdir().expect("a folder");
    for name in ["a", "b", "c"] {
        fs::create_dir(root.path().join(name)).expect("create");
    }
    let asked = std::cell::Cell::new(0);
    let found = find_repos_while(root.path(), 3, &|| {
        asked.set(asked.get() + 1);
        asked.get() < 2
    });
    assert!(found.is_empty());
    assert_eq!(asked.get(), 2);
}

#[test]
fn wrong_answers_are_asked_again() {
    let home = Home::new();
    let answers =
        "https://a.example.com\na.atlassian.net\n\nalex\na@example.com\n~/nope\n~/work\n\n\n";

    let (result, output) = home.run(answers);

    result.expect("should succeed");
    assert!(output.contains("isn't a site in Jira Cloud"), "{output}");
    assert_eq!(output.matches("Please type your email").count(), 2);
    assert!(output.contains("is not a folder"), "{output}");
}

#[test]
fn a_folder_without_repos_still_writes_the_settings() {
    let home = Home::new();
    fs::create_dir(home.home.path().join("empty")).expect("create");

    let (result, output) = home.run("a.atlassian.net\na@example.com\n~/empty\n");

    result.expect("should succeed");
    assert!(output.contains("No GitHub repos found"), "{output}");
    let text = fs::read_to_string(home.file()).expect("written");
    let config = Config::parse(&text, None).expect("loads");
    assert!(config.repos.is_empty());
}

#[test]
fn ending_the_input_writes_nothing() {
    let home = Home::new();

    let (result, output) = home.run("a.atlassian.net\n");

    let error = result.expect_err("should stop");
    assert_eq!(error.to_string(), "Setup was cancelled.");
    assert!(output.ends_with('\n'), "the error gets its own line");
    assert!(!home.file().exists());
}

#[test]
fn quotes_in_answers_stay_text() {
    let home = Home::new();

    home.run("a.atlassian.net\na\"b\\c@example.com\n~/work\n\n\n")
        .0
        .expect("should succeed");

    let text = fs::read_to_string(home.file()).expect("written");
    let config = Config::parse(&text, Some(home.home.path())).expect("loads");
    assert_eq!(config.jira.expect("jira").email, "a\"b\\c@example.com");
}

#[test]
fn a_folder_that_cannot_be_read_is_asked_again() {
    let home = Home::new();
    let locked = home.home.path().join("locked");
    fs::create_dir(&locked).expect("create");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");
    // Root can read it all the same, so there is nothing to test then.
    if fs::read_dir(&locked).is_ok() {
        return;
    }

    let (result, output) = home.run("a.atlassian.net\na@example.com\n~/locked\n~/work\n\n\n");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).expect("chmod");

    result.expect("should succeed");
    assert!(output.contains("Could not read that folder"), "{output}");
    assert!(!output.contains("No GitHub repos found"), "{output}");
}

#[test]
fn unreadable_subfolders_are_skipped() {
    let root = TempDir::new().expect("temp dir");
    make_repo(root.path(), "a", "git@github.com:acme/a.git");
    let locked = root.path().join("locked");
    fs::create_dir(&locked).expect("create");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");

    let found = find_repos(root.path(), 3);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).expect("chmod");

    assert_eq!(names(&found), ["acme/a"]);
}

#[test]
fn the_host_may_be_written_in_any_case_or_use_port_443() {
    let root = TempDir::new().expect("temp dir");
    make_repo(root.path(), "a", "git@GitHub.com:acme/a.git");
    make_repo(root.path(), "b", "ssh://git@ssh.github.com:443/acme/b.git");
    make_repo(root.path(), "c", "https://GITHUB.COM/acme/c");
    make_repo(root.path(), "d", "ssh://git@ssh.gitlab.com:443/acme/d.git");

    assert_eq!(
        names(&find_repos(root.path(), 3)),
        ["acme/a", "acme/b", "acme/c"]
    );
}

#[test]
fn a_company_has_its_own_host() {
    let root = TempDir::new().expect("temp dir");
    let ours = make_repo(root.path(), "a", "shop@shop.ghe.com:shop/pay.git");
    let public = make_repo(root.path(), "b", "git@github.com:shop/web.git");

    let on = |folder: &Path, host| github_remote(folder, host);
    assert_eq!(on(&ours, "shop.ghe.com").as_deref(), Some("shop/pay"));
    assert_eq!(on(&ours, "github.com"), None);
    assert_eq!(on(&public, "github.com").as_deref(), Some("shop/web"));
    assert_eq!(on(&public, "shop.ghe.com"), None);
    assert_eq!(on(root.path(), "github.com"), None, "it is no repo");
}

/// As `git worktree add` makes it.
#[test]
fn a_second_working_folder_has_the_remote_of_its_repo() {
    let root = TempDir::new().expect("temp dir");
    let repo = make_repo(root.path(), "pay", "git@github.com:shop/pay.git");
    let (data, folder) = (repo.join(".git/worktrees/fix"), root.path().join("fix"));
    fs::create_dir_all(&data).expect("create");
    fs::create_dir(&folder).expect("create");
    fs::write(data.join("commondir"), "../..\n").expect("write");
    let place = format!("gitdir: {}\n", data.display());
    fs::write(folder.join(".git"), place).expect("write");

    let found = github_remote(&folder, "github.com");

    assert_eq!(found.as_deref(), Some("shop/pay"));
    assert_eq!(
        names(&find_repos(root.path(), 3)),
        ["shop/pay"],
        "listed once"
    );
}

/// A folder may be called anything, also something that a terminal obeys.
#[test]
fn a_folder_name_cannot_control_the_terminal() {
    let home = Home::new();
    let folder = "work/\u{1b}]0;owned\u{7}\u{202e}\nweb2";
    make_repo(home.home.path(), folder, "git@github.com:acme/web2.git");

    let (result, output) = home.run(&format!("{ANSWERS}\n"));

    result.expect("should succeed");
    let is_harmless = |c: char| c == '\n' || !(c.is_control() || c == '\u{202e}');
    assert!(output.chars().all(is_harmless), "{output:?}");
    assert!(output.contains("web2, such as PAY"), "{output}");
    let text = fs::read_to_string(home.file()).expect("written");
    let config = Config::parse(&text, Some(home.home.path())).expect("loads");
    let real = home.home.path().join(folder);
    assert!(config.repos.iter().any(|repo| repo.path == real));
}

#[test]
fn enter_repeats_an_account_that_did_not_work() {
    let before = JiraConfig {
        site: "a.atlassian.net".into(),
        email: "a@example.com".into(),
        board: None,
    };
    let mut output = Vec::new();
    let mut talk = Lines {
        input: &mut Cursor::new("\nb@example.com\n"),
        output: &mut output,
        hidden: &NO_SECRET,
    };

    let jira = ask_account(&mut talk, Some(&before)).expect("should succeed");

    assert_eq!(
        (&*jira.site, &*jira.email),
        ("a.atlassian.net", "b@example.com")
    );
    let output = String::from_utf8(output).expect("utf-8");
    assert!(output.contains("(Enter for a.atlassian.net)"), "{output}");
}

#[test]
fn a_site_can_be_pasted_from_the_browser() {
    let home = Home::new();
    let answers = ANSWERS.replacen(
        "example.atlassian.net",
        "https://example.atlassian.net/jira/software/projects/PAY/boards/7",
        1,
    );

    let (result, output) = home.run(&answers);

    result.expect("should succeed");
    let text = fs::read_to_string(home.file()).expect("written");
    let config = Config::parse(&text, Some(home.home.path())).expect("loads");
    assert_eq!(config.jira.expect("jira").site, "example.atlassian.net");
    assert!(!output.contains("isn't a site"), "{output}");
}

/// Else somebody types the same again.
#[test]
fn a_refused_site_says_why_and_what_a_right_one_looks_like() {
    let home = Home::new();

    let (result, output) = home.run(&format!("https://jira.example.com/browse/PAY-1\n{ANSWERS}"));

    result.expect("should succeed");
    let why = "This isn't a site in Jira Cloud. The address of one has a name before \
        .atlassian.net, like example.atlassian.net. A Jira on a server of its own doesn't work \
        with cruisectl.";
    assert!(output.contains(why), "{output}");
    assert!(!output.contains("jira.example.com"), "{output}");
}

#[test]
fn an_empty_answer_skips_the_folder() {
    let home = Home::new();

    let (result, output) = home.run("a.atlassian.net\na@example.com\n\n");

    result.expect("should succeed");
    assert!(output.contains("(Enter to skip)"), "{output}");
    assert!(!output.contains("not a folder"), "{output}");
    assert!(
        output.contains("add [[repos]] to the file later"),
        "{output}"
    );
    let text = fs::read_to_string(home.file()).expect("written");
    assert!(Config::parse(&text, None).expect("loads").repos.is_empty());
}

/// Nobody can tick anything there, so nothing may count as wanted that isn't at first.
#[test]
fn lines_of_text_leave_the_ticks_as_they_are() {
    let mut output = Vec::new();
    let mut lines = Lines {
        input: &mut Cursor::new("\n"),
        output: &mut output,
        hidden: &NO_SECRET,
    };
    let options = ["a".to_string(), "b".to_string()];
    for (are_ticked, wanted) in [(true, vec![0, 1]), (false, vec![])] {
        let ticked = lines.tick("Which", &options, are_ticked);
        assert_eq!(ticked.expect("should succeed"), wanted);
    }
}

#[test]
fn every_question_in_lines_of_text_is_cleaned() {
    let mut output = Vec::new();
    let mut lines = Lines {
        input: &mut Cursor::new("1\n\n1\n"),
        output: &mut output,
        hidden: &|| Ok(String::new()),
    };
    let odd = "x\u{1b}[2J\u{202e}";

    lines.ask(odd, Some(odd)).expect("asked");
    lines.agree(odd).expect("asked");
    lines.secret(odd).expect("asked");
    lines.choose(odd, &[odd.to_string()]).expect("asked");
    lines.say(odd).expect("said");

    let output = String::from_utf8(output).expect("utf-8");
    assert_eq!(output.matches("x[2J").count(), 7, "{output:?}");
    assert!(!output.contains(['\u{1b}', '\u{202e}']), "{output:?}");
}
