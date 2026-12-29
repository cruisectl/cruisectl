use std::fs::Permissions;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::sync::Barrier;

use tempfile::TempDir;

use super::*;

const JIRA: &str = "[jira]\nsite = \"example.atlassian.net\"\nemail = \"alex@example.com\"\n";

fn account() -> JiraConfig {
    JiraConfig {
        site: "example.atlassian.net".into(),
        email: "alex@example.com".into(),
        board: Some(42),
    }
}

/// Settings in a folder of their own.
struct Settings {
    folder: TempDir,
    file: PathBuf,
}

impl Settings {
    fn new(text: &str) -> Self {
        let folder = TempDir::new().expect("temp dir");
        let file = folder.path().join("default.toml");
        fs::write(&file, text).expect("write");
        Self { folder, file }
    }

    fn complete(&self) -> Result<(), EditError> {
        complete(&self.file, None, &account())
    }

    fn text(&self) -> String {
        fs::read_to_string(&self.file).expect("read")
    }

    fn files(&self) -> usize {
        fs::read_dir(self.folder.path()).expect("list").count()
    }
}

fn completed(text: &str) -> String {
    let settings = Settings::new(text);
    settings.complete().expect("should succeed");
    assert_eq!(settings.files(), 1, "nothing else is left");
    settings.text()
}

#[test]
fn comments_in_the_settings_stay() {
    let before = "# Mine\n\n[jira] # work\nemail = \"alex@example.com\"   # not the old one\n\
                  site=\"example.atlassian.net\"\n\n[keys]\n# vim\nundo = [\"U\"]\n";

    let after = completed(before);

    assert_eq!(
        after,
        "# Mine\n\n[jira] # work\nemail = \"alex@example.com\"   # not the old one\nboard = 42\n\
         site=\"example.atlassian.net\"\n\n[keys]\n# vim\nundo = [\"U\"]\n"
    );
}

#[test]
fn the_board_is_added_in_every_way_to_write_a_table() {
    let cases = [
        // Without a line end, with the line ends of Windows, and indented.
        (JIRA.trim_end().to_string(), format!("{JIRA}board = 42")),
        (
            JIRA.replace('\n', "\r\n"),
            format!("{JIRA}board = 42\n").replace('\n', "\r\n"),
        ),
        (
            JIRA.replace("\nemail", "\n  email"),
            format!("{JIRA}  board = 42\n").replace("\nemail", "\n  email"),
        ),
        (
            "jira = { site = \"example.atlassian.net\", email = \"alex@example.com\" }\n".into(),
            "jira = { site = \"example.atlassian.net\", email = \"alex@example.com\", board = 42 }\n"
                .into(),
        ),
        (
            "jira.site = \"example.atlassian.net\"\njira.email = \"alex@example.com\"\n".into(),
            "jira.site = \"example.atlassian.net\"\njira.email = \"alex@example.com\"\n\
             jira.board = 42\n"
                .into(),
        ),
    ];

    for (before, after) in cases {
        assert_eq!(completed(&before), after);
    }
}

#[test]
fn a_missing_account_is_added_at_the_end() {
    let table = format!("{JIRA}board = 42\n");

    assert_eq!(completed(""), table);
    assert_eq!(completed("# mine\n"), format!("# mine\n\n{table}"));
    assert_eq!(
        completed("[keys]\nundo = [\"U\"]"),
        format!("[keys]\nundo = [\"U\"]\n\n{table}")
    );
}

#[test]
fn a_link_stays_and_only_the_owner_can_read_the_file() {
    let settings = Settings::new(JIRA);
    fs::set_permissions(&settings.file, Permissions::from_mode(0o640)).expect("chmod");
    let link = settings.folder.path().join("link.toml");
    symlink(&settings.file, &link).expect("link");

    complete(&link, None, &account()).expect("should succeed");

    assert!(link.symlink_metadata().expect("exists").is_symlink());
    assert!(settings.text().contains("board = 42"));
    let mode = settings.file.metadata().expect("exists").permissions();
    assert_eq!(mode.mode() & 0o777, 0o600);
}

#[test]
fn a_file_that_must_not_change_stays() {
    let settings = Settings::new(JIRA);
    fs::set_permissions(&settings.file, Permissions::from_mode(0o400)).expect("chmod");

    let error = settings.complete().expect_err("should fail").to_string();

    assert!(error.contains("is read-only"), "{error}");
    assert!(error.ends_with("board = 42"), "{error}");
    assert_eq!(settings.text(), JIRA);
    assert_eq!(settings.files(), 1);
}

/// The settings of a company can belong to somebody else, in a folder of the user.
#[test]
fn a_file_that_only_others_may_change_stays() {
    if rustix::process::geteuid().is_root() {
        // root may write everything.
        return;
    }
    let settings = Settings::new(JIRA);
    fs::set_permissions(&settings.file, Permissions::from_mode(0o420)).expect("chmod");

    let error = settings.complete().expect_err("should fail").to_string();

    assert!(error.contains("permission denied"), "{error}");
    assert!(error.ends_with("board = 42"), "{error}");
    assert_eq!(settings.text(), JIRA);
}

/// Someone may have edited the file while the setup asked its questions.
#[test]
fn a_file_that_has_changed_since_is_not_overwritten() {
    for text in [
        JIRA.replace("alex", "sam"),
        format!("{JIRA}board = 7\n"),
        "[jira\n".to_string(),
    ] {
        let settings = Settings::new(&text);

        settings.complete().expect_err("should fail");

        assert_eq!(settings.text(), text);
    }
}

#[test]
fn a_mouse_that_is_off_stays_off() {
    let after = completed("mouse = false\n");
    let config = Config::parse(&after, None).expect("valid");
    assert!(!config.mouse, "{after}");
}

/// Whatever way of writing the account is tried, no other setting may change.
#[test]
fn every_other_setting_has_to_stay() {
    let parse = |text: &str| Config::parse(text, None).expect("valid");
    let old = parse("leave_terminal = \"f12\"\n");
    let wanted = with_account(&old, &account());
    let with_account = completed("leave_terminal = \"f12\"\n");
    assert!(is_same(&parse(&with_account), &wanted));

    let table = format!("{JIRA}board = 42\n");
    for other in [
        "",
        "leave_terminal = \"f11\"\n",
        "leave_terminal = \"f12\"\nmouse = false\n",
        "leave_terminal = \"f12\"\nnotifications = false\n",
        "leave_terminal = \"f12\"\n[notifications]\ncomments = false\n",
        "leave_terminal = \"f12\"\ncontinue_after_limit = true\n",
        "leave_terminal = \"f12\"\ndemo_template = \"/look.pptx\"\n",
        "leave_terminal = \"f12\"\n[keys]\nundo = [\"U\"]\n",
    ] {
        let new = parse(&format!("{other}{table}"));
        assert!(!is_same(&new, &wanted), "{other:?}");
    }
}

#[test]
fn an_account_that_is_there_already_changes_nothing() {
    let before = format!("{JIRA}board = 7\n");
    let settings = Settings::new(&before);
    let without_board = JiraConfig {
        board: None,
        ..account()
    };

    complete(&settings.file, None, &without_board).expect("nothing to do");
    assert_eq!(settings.text(), before, "the board stays");

    settings.complete().expect_err("another board");
    assert_eq!(settings.text(), before);
}

#[test]
fn settings_are_made_if_there_are_none() {
    let folder = TempDir::new().expect("temp dir");
    let file = folder.path().join("cruisectl/default.toml");

    complete(&file, None, &account()).expect("should succeed");

    let text = fs::read_to_string(&file).expect("read");
    assert_eq!(text, format!("{JIRA}board = 42\n"));
    let mode = |path: &Path| path.metadata().expect("exists").permissions().mode() & 0o777;
    assert_eq!(mode(&file), 0o600);
    assert_eq!(mode(file.parent().expect("a folder")), 0o700);
}

impl Settings {
    /// A folder beside the settings.
    fn repo(&self, name: &str) -> PathBuf {
        let repo = self.folder.path().join(name);
        fs::create_dir_all(&repo).expect("create");
        repo
    }

    fn add(&self, repo: &Path, projects: &[&str]) -> Result<Added, EditError> {
        let projects: Vec<_> = projects.iter().map(ToString::to_string).collect();
        add_repo(&self.file, Some(self.folder.path()), repo, &projects)
    }

    fn config(&self) -> Config {
        Config::parse(&self.text(), Some(self.folder.path())).expect("valid")
    }
}

fn paths(config: &Config) -> Vec<&Path> {
    config.repos.iter().map(|repo| &*repo.path).collect()
}

#[test]
fn a_repo_is_added_and_comments_stay() {
    let old = "# Mine\n[[repos]] # the first\npath = \"~/web\"\ntest = \"just test\" # all\n\
               \n[keys]\n# vim\nundo = [\"U\"]";
    for (old, end) in [(old.to_string(), "\n"), (old.replace('\n', "\r\n"), "\r\n")] {
        let settings = Settings::new(&old);
        let (web, pay) = (settings.repo("web"), settings.repo("pay"));

        let added = settings.add(&pay, &["PAY", "OPS"]);

        assert_eq!(added.expect("should succeed"), Added::Now);
        let text = settings.text();
        let rest = text.strip_prefix(&old).expect("all of it stays");
        let start = format!("{end}{end}[[repos]]{end}path = \"~/pay\"{end}");
        assert!(rest.starts_with(&start), "{rest:?}");
        assert_eq!(rest.matches('\n').count(), rest.matches(end).count());
        let config = settings.config();
        assert_eq!(paths(&config), [web, pay]);
        assert_eq!(config.repos[0].test.as_deref(), Some("just test"));
        assert_eq!(config.repos[1].jira_projects, ["PAY", "OPS"]);
        assert!(config.repos[1].agents.is_empty(), "no agent may see it yet");
        assert_eq!(config.keys["undo"], ["U"]);
    }
}

#[test]
fn a_repo_is_added_to_a_list_in_one_piece() {
    for old in [
        "repos = []\n[keys]\n",
        "repos = [{ path = \"~/web\" }]\n",
        "repos = [\n  { path = \"~/web\" }, # mine\n]\nmouse = false\n",
        "repos = [\n  { path = \"~/web\" } # mine\n]\n",
    ] {
        let settings = Settings::new(old);
        settings.repo("web");
        let pay = settings.repo("pay");
        let before = settings.config();

        let added = settings.add(&pay, &["PAY"]);

        assert_eq!(added.expect(old), Added::Now);
        let after = settings.config();
        assert_eq!(after.repos.len(), before.repos.len() + 1, "{old}");
        assert_eq!(after.repos.last().expect("one").jira_projects, ["PAY"]);
        assert_eq!(settings.text().contains("# mine"), old.contains("# mine"));
    }
}

#[test]
fn the_same_repo_is_not_added_twice() {
    let settings = Settings::new("");
    let pay = settings.repo("pay");
    symlink(&pay, settings.folder.path().join("link")).expect("link");
    settings.add(&pay, &["PAY"]).expect("should succeed");
    let before = settings.text();

    for path in ["pay", "link", "link/../pay"] {
        let path = settings.folder.path().join(path);
        let added = settings.add(&path, &["OPS"]).expect("no failure");
        assert_eq!(added, Added::Before);
    }

    assert_eq!(settings.text(), before);
}

#[test]
fn a_repo_that_is_gone_is_not_added() {
    let settings = Settings::new(JIRA);
    let gone = settings.folder.path().join("gone");

    assert_eq!(settings.add(&gone, &[]).expect("no failure"), Added::Gone);

    assert_eq!(settings.text(), JIRA);
}

/// Another window or an editor may write while the setup asks.
#[test]
fn settings_that_changed_meanwhile_are_not_overwritten() {
    let settings = Settings::new(JIRA);
    let (web, pay) = (settings.repo("web"), settings.repo("pay"));
    settings.add(&web, &[]).expect("should succeed");

    let edited = format!("mouse = false # new\n{}", settings.text());
    fs::write(&settings.file, &edited).expect("write");
    settings.add(&pay, &[]).expect("should succeed");
    assert!(settings.text().starts_with(&edited));
    assert_eq!(paths(&settings.config()), [web, pay.clone()]);

    let broken = "[jira\n";
    fs::write(&settings.file, broken).expect("write");
    let error = settings.add(&pay, &[]).expect_err("should fail");
    assert!(error.to_string().contains("it has a mistake"), "{error}");
    assert_eq!(settings.text(), broken);
}

#[test]
fn an_edit_at_the_last_moment_stays() {
    let settings = Settings::new(JIRA);
    let old = Old::read(&settings.file, None).expect("fine");
    let edited = format!("{JIRA}# mine\n");
    fs::write(&settings.file, &edited).expect("write");

    let new = candidates(&old.text, &account());
    let wanted = with_account(&old.config, &account());
    let error = old.change(new, &wanted, None).expect_err("should fail");

    assert_eq!(error, "it was edited in the meantime");
    assert_eq!(settings.text(), edited);
}

/// Its folder may be on a disk that isn't plugged in.
#[test]
fn a_repo_whose_folder_is_missing_stays_in_the_settings() {
    let before = "[[repos]]\npath = \"/not/there\"\ngithub = \"shop/web\"\n";
    let settings = Settings::new(before);
    let pay = settings.repo("pay");

    let added = settings.add(&pay, &[]).expect("should succeed");

    assert_eq!(added, Added::Now);
    assert!(settings.text().starts_with(before));
}

/// A name that is too long stops the new file too, and also for the user root.
#[test]
fn a_full_disk_names_the_lines_to_add() {
    let mut settings = Settings::new(JIRA);
    let pay = settings.repo("pay");
    let long = settings
        .folder
        .path()
        .join(format!("{}.toml", "x".repeat(240)));
    fs::rename(&settings.file, &long).expect("rename");
    settings.file = long;

    let error = settings.add(&pay, &["PAY"]).expect_err("should fail");
    let error = error.to_string();
    let lines = "Make sure that it has these lines:\n[[repos]]\npath = \"~/pay\"\n\
                 jira_projects = [\"PAY\"]\nagents = []";
    assert!(error.contains(lines), "{error}");

    let error = settings.complete().expect_err("should fail").to_string();
    let lines = format!("Make sure that it has these lines:\n{JIRA}board = 42");
    assert!(error.ends_with(&lines), "{error}");
    assert_eq!(settings.text(), JIRA);

    let missing = settings.file.with_file_name("y".repeat(300));
    let error = complete(&missing, None, &account()).expect_err("should fail");
    assert!(error.to_string().ends_with(&lines), "{error}");
}

/// Two setups at once. Each one says "is saved" only if it stays.
#[test]
fn repos_of_two_setups_at_once_are_all_kept() {
    let settings = Settings::new(JIRA);
    let link = settings.folder.path().join("link.toml");
    symlink(&settings.file, &link).expect("link");
    let repos: Vec<_> = (0..40).map(|at| settings.repo(&format!("r{at}"))).collect();
    let (one, other) = repos.split_at(20);

    // Both begin at once each time. One that never pauses could keep the other out for
    // longer than that waits.
    let begin = Barrier::new(2);
    let add_all = |file: &Path, repos: &[PathBuf]| -> Vec<_> {
        let add = |repo: &PathBuf| {
            begin.wait();
            add_repo(file, None, repo, &[]).map_err(|error| error.to_string())
        };
        repos.iter().map(add).collect()
    };
    let added = std::thread::scope(|scope| {
        let other = scope.spawn(|| add_all(&link, other));
        [
            add_all(&settings.file, one),
            other.join().expect("no panic"),
        ]
        .concat()
    });

    assert_eq!(added, vec![Ok(Added::Now); repos.len()]);
    assert_eq!(settings.config().repos.len(), repos.len());
    assert_eq!(settings.files(), repos.len() + 2, "nothing else is left");
}

/// It holds the lock for a moment only, so something is wrong.
#[test]
fn another_setup_that_never_ends_is_not_waited_for_forever() {
    let settings = Settings::new(JIRA);
    let other = fs::File::open(settings.folder.path()).expect("open");
    other.lock().expect("lock");

    let error = settings.complete().expect_err("should fail").to_string();

    assert!(error.contains("another setup is changing it"), "{error}");
    assert_eq!(settings.text(), JIRA);
}

#[test]
fn settings_that_another_setup_makes_first_are_completed() {
    let folder = TempDir::new().expect("temp dir");
    let file = folder.path().join("default.toml");
    let other = fs::File::open(folder.path()).expect("open");
    other.lock().expect("lock");

    std::thread::scope(|scope| {
        let ours = scope.spawn(|| complete(&file, None, &account()));
        // Long enough to begin, and it makes no difference if it isn't.
        std::thread::sleep(Duration::from_millis(100));
        fs::write(&file, "mouse = false\n").expect("write");
        drop(other);
        ours.join().expect("no panic").expect("should succeed");
    });

    let text = fs::read_to_string(&file).expect("read");
    assert_eq!(text, format!("mouse = false\n\n{JIRA}board = 42\n"));
}

impl Settings {
    fn allow(&self, repos: &[&str], agent: &str) -> Result<Allowed, EditError> {
        let folders: Vec<_> = repos.iter().map(|x| self.folder.path().join(x)).collect();
        allow_agent(
            &self.file,
            Some(self.folder.path()),
            &folders,
            &entry(agent),
            |_| true,
        )
    }
}

/// As it is written in the settings.
fn entry(agent: &str) -> AgentEntry {
    let (name, model) = agent.split_once(": ").unzip();
    AgentEntry {
        name: name.unwrap_or(agent).into(),
        model: model.map(Into::into),
    }
}

/// The agents of each repo, also of those whose folder is missing.
fn agents(config: &Config) -> Vec<Vec<AgentEntry>> {
    let repos = config.ai.projects.iter();
    repos.map(|repo| repo.agents.clone()).collect()
}

#[test]
fn an_agent_is_allowed_and_comments_stay() {
    // As the setup writes it, and with the line ends of Windows.
    let old = format!(
        "# Mine\n\n{}\n[keys]\n# vim\nundo = [\"U\"]\n",
        render_repo("~/pay", &["PAY".into()])
    );
    for old in [old.clone(), old.replace('\n', "\r\n")] {
        let settings = Settings::new(&old);
        let pay = settings.repo("pay");

        let allowed = settings.allow(&["pay"], "claude").expect("no failure");

        assert_eq!(allowed, Allowed::Now);
        let wanted = old.replace("agents = []", "agents = [\"claude\"]");
        assert_eq!(settings.text(), wanted);
        let config = settings.config();
        assert_eq!(paths(&config), [pay]);
        assert_eq!(config.repos[0].agents, [entry("claude")]);
        assert_eq!(settings.files(), 2, "nothing else is left");
    }
}

#[test]
fn an_agent_is_allowed_in_every_way_to_write_a_repo() {
    let cases = [
        // Without agents, also at the end of the file, and indented.
        (
            "[[repos]]\npath = \"~/pay\" # mine\ntest = \"just test\"\n",
            "[[repos]]\npath = \"~/pay\" # mine\nagents = [\"claude\"]\ntest = \"just test\"\n",
        ),
        (
            "[[repos]]\n  path = \"~/pay\"",
            "[[repos]]\n  path = \"~/pay\"\n  agents = [\"claude\"]",
        ),
        // Beside others.
        (
            "[[repos]]\nagents = [\"opencode: ollama/*\"]\npath = \"~/pay\"\n",
            "[[repos]]\nagents = [\"opencode: ollama/*\", \"claude\"]\npath = \"~/pay\"\n",
        ),
        (
            "[[repos]]\npath = \"~/pay\"\nagents = [\n  \"copilot\", # on GitHub\n]\n",
            "[[repos]]\npath = \"~/pay\"\nagents = [\n  \"copilot\", \"claude\", # on GitHub\n]\n",
        ),
        // In one piece.
        (
            "repos = [{ path = \"~/pay\", jira_projects = [\"PAY\"] }]\n",
            "repos = [{ path = \"~/pay\", agents = [\"claude\"], jira_projects = [\"PAY\"] }]\n",
        ),
        (
            "repos = [\n  { path = \"~/pay\", agents = [] }, # mine\n]\n",
            "repos = [\n  { path = \"~/pay\", agents = [\"claude\"] }, # mine\n]\n",
        ),
    ];

    for (before, after) in cases {
        let settings = Settings::new(before);
        settings.repo("pay");

        let allowed = settings.allow(&["pay"], "claude").expect(before);

        assert_eq!(allowed, Allowed::Now);
        assert_eq!(settings.text(), after);
    }
}

#[test]
fn other_repos_keep_their_agents() {
    let settings = Settings::new(
        "[[repos]]\npath = \"~/web\"\n[[repos]]\npath = \"~/pay\"\nagents = []\n\
         [[repos]]\npath = \"~/docs\"\nagents = [\"copilot\"]\n",
    );
    for repo in ["web", "pay", "docs"] {
        settings.repo(repo);
    }

    let model = "opencode: ollama/qwen3:8b";
    settings.allow(&["pay"], model).expect("should succeed");

    let config = settings.config();
    let wanted = [vec![], vec![entry(model)], vec![entry("copilot")]];
    assert_eq!(agents(&config), wanted);
    let repos: Vec<_> = config.repos.iter().map(|x| x.agents.clone()).collect();
    assert_eq!(repos, wanted);
}

#[test]
fn an_agent_that_is_allowed_already_changes_nothing() {
    let before = "[[repos]]\npath = \"~/pay\"\nagents = [\"claude\", \"opencode: ollama/*\"]\n";
    let settings = Settings::new(before);
    settings.repo("pay");

    for agent in ["claude", "claude: opus", "opencode: ollama/qwen3:8b"] {
        let allowed = settings.allow(&["pay"], agent).expect("no failure");
        assert_eq!(allowed, Allowed::Before, "{agent}");
    }

    assert_eq!(settings.text(), before);
}

/// An agent may only see a repo that allows it in every folder, so half of it is no yes.
#[test]
fn all_folders_are_changed_or_none() {
    let before = "[[repos]]\npath = \"~/pay\"\n[[repos]]\npath = \"~/pay-2\"\nagents = []\n\
                  [[repos]]\npath = \"~/pay-3\"\nagents = [\"claude\"]\n";
    let settings = Settings::new(before);
    for repo in ["pay", "pay-2", "pay-3"] {
        settings.repo(repo);
    }

    for folders in [&["pay", "gone"][..], &[]] {
        let allowed = settings.allow(folders, "claude");
        assert_eq!(allowed.expect("no failure"), Allowed::Gone);
    }
    assert_eq!(settings.text(), before);

    let allowed = settings.allow(&["pay", "pay-2", "pay-3"], "claude");
    assert_eq!(allowed.expect("no failure"), Allowed::Now);
    let claude = || vec![entry("claude")];
    assert_eq!(agents(&settings.config()), [claude(), claude(), claude()]);
}

/// It may be on a disk that isn't plugged in.
#[test]
fn a_folder_that_is_missing_right_now_counts_too() {
    let settings = Settings::new(
        "[[repos]]\npath = \"~/pay\"\n[[repos]]\npath = \"~/disk\"\ngithub = \"shop/pay\"\n\
         [[repos]]\npath = \"~/other\"\n",
    );
    settings.repo("pay");

    let allowed = settings.allow(&["pay", "disk", "other"], "claude");

    assert_eq!(allowed.expect("no failure"), Allowed::Now);
    let config = settings.config();
    assert_eq!(config.repos[0].agents, [entry("claude")]);
    assert_eq!(config.missing_repos[0].agents, [entry("claude")]);
    assert_eq!(config.missing_folders[0].agents, [entry("claude")]);
    assert_eq!(agents(&config)[2], [entry("claude")]);
}

#[test]
fn the_line_to_add_is_named_if_the_file_can_not_change() {
    let before = "[[repos]]\npath = \"~/pay\"\n[[repos]]\npath = \"~/pay-2\"\n";
    let settings = Settings::new(before);
    for repo in ["pay", "pay-2"] {
        settings.repo(repo);
    }
    fs::set_permissions(&settings.file, Permissions::from_mode(0o400)).expect("chmod");

    let error = settings.allow(&["pay", "pay-2"], "claude: opus");

    let error = error.expect_err("should fail").to_string();
    let wanted = "it is read-only. Add \"claude: opus\" to \"agents\" of the repo in ~/pay and in \
                  ~/pay-2, like this:\nagents = [\"claude: opus\"]";
    assert!(error.ends_with(wanted), "{error}");
    assert_eq!(settings.text(), before);

    // Nobody can tell what a file with a mistake means.
    let settings = Settings::new("[[repos]]\npath = \"~/pay\"\nagents = [\"claud\"]\n");
    let error = settings.allow(&["pay"], "claude").expect_err("a mistake");
    assert!(error.to_string().contains("it has a mistake"), "{error}");
}

/// The yes was about the repo that the user saw, and the wait for the lock can be long.
#[test]
fn a_yes_counts_only_for_what_the_user_saw() {
    let before = "[[repos]]\npath = \"~/pay\"\ngithub = \"shop/web\"\nagents = []\n";
    let another_repo = before
        .replace("shop/web", "bank/secret")
        .replace("[]", "[\"copilot\"]");
    let another_folder = format!("{before}[[repos]]\npath = \"~/pay-2\"\ngithub = \"shop/web\"\n");
    for after in [another_repo, another_folder] {
        let settings = Settings::new(before);
        for repo in ["pay", "pay-2"] {
            settings.repo(repo);
        }
        let seen = settings.config().repos;
        let (file, home) = (&settings.file, settings.folder.path());
        let allow = || {
            let is_still = |config: &Config| config.repos == seen;
            let folders = [home.join("pay")];
            allow_agent(file, Some(home), &folders, &entry("claude"), is_still)
        };
        let other = fs::File::open(home).expect("open");
        other.lock().expect("lock");

        std::thread::scope(|scope| {
            let ours = scope.spawn(allow);
            // Long enough to begin, and it makes no difference if it isn't.
            std::thread::sleep(Duration::from_millis(100));
            fs::write(file, &after).expect("write");
            drop(other);
            let allowed = ours.join().expect("no panic").expect("no failure");
            assert_eq!(allowed, Allowed::Changed);
        });
        assert_eq!(settings.text(), after);

        fs::write(file, before).expect("write");
        assert_eq!(allow().expect("no failure"), Allowed::Now);
    }
}

#[test]
fn a_yes_without_settings_leaves_nothing_behind() {
    let folder = TempDir::new().expect("temp dir");
    let (file, pay) = (
        folder.path().join("new/default.toml"),
        folder.path().join("pay"),
    );

    let allowed = allow_agent(&file, None, &[pay], &entry("claude"), |_| true);

    assert_eq!(allowed.expect("no failure"), Allowed::Gone);
    assert!(!folder.path().join("new").exists());
}

/// Settings for tidying up a repo, also without the one that switches it on. They come with a
/// warning, and a line above them moves them.
fn with_tidy_topics() -> [(Settings, String); 3] {
    ["", "tidy = \"weekly\" # often\n", "tidy = \"off\"\n"].map(|tidy| {
        let settings = Settings::new("");
        let pay = settings.repo("pay");
        let text = format!(
            "{JIRA}\n[[repos]]\npath = \"{}\" # mine\n{tidy}tidy_topics = [\"old names\"] # ours\n",
            pay.display()
        );
        fs::write(&settings.file, &text).expect("write");
        (settings, text)
    })
}

#[test]
fn a_board_is_added_above_topics_for_tidying_up() {
    for (settings, before) in with_tidy_topics() {
        settings.complete().expect(&before);

        let after = before.replace(JIRA, &format!("{JIRA}board = 42\n"));
        assert_eq!(settings.text(), after);
    }
}

#[test]
fn an_agent_is_allowed_above_topics_for_tidying_up() {
    for (settings, before) in with_tidy_topics() {
        let allowed = settings.allow(&["pay"], "claude").expect(&before);

        assert_eq!(allowed, Allowed::Now);
        let after = before.replace("# mine\n", "# mine\nagents = [\"claude\"]\n");
        assert_eq!(settings.text(), after);
    }
}

fn issues() -> IssuesConfig {
    IssuesConfig {
        repos: vec!["shop/pay".into(), "shop/web".into()],
        project: Some("shop/7".into()),
    }
}

const ISSUES: &str = "[issues]\nrepos = [\"shop/pay\", \"shop/web\"]\nproject = \"shop/7\"\n";

#[test]
fn issues_are_added_and_all_the_rest_stays() {
    let no_project = IssuesConfig {
        project: None,
        ..issues()
    };
    let keys = "# Mine\n\n[keys] # vim\nundo = [\"U\"]";
    for (before, issues, after) in [
        ("", issues(), ISSUES.to_string()),
        (keys, issues(), format!("{keys}\n\n{ISSUES}")),
        (
            "[github]\r\nlogin = \"gh\"\r\n",
            no_project,
            "[github]\r\nlogin = \"gh\"\r\n\r\n\
             [issues]\r\nrepos = [\"shop/pay\", \"shop/web\"]\r\n"
                .to_string(),
        ),
    ] {
        let settings = Settings::new(before);
        // The second time, they are there already.
        for _ in 0..2 {
            add_issues(&settings.file, None, &issues).expect("should succeed");
            assert_eq!(settings.text(), after);
        }
    }
}

#[test]
fn settings_are_made_for_issues_if_there_are_none() {
    let settings = Settings::new("");
    fs::remove_file(&settings.file).expect("remove");

    add_issues(&settings.file, None, &issues()).expect("should succeed");

    assert_eq!(settings.text(), ISSUES);
    let mode = settings.file.metadata().expect("exists").permissions();
    assert_eq!(mode.mode() & 0o777, 0o600);
}

/// A profile shows one board, and the user has to say which one goes.
#[test]
fn issues_never_replace_what_the_settings_say_about_stories() {
    let other = "[issues]\nrepos = [\"shop/pay\"]\n";
    for (before, instead) in [
        (JIRA, "Remove [jira] first, or use another profile."),
        (other, "Make sure that it has these lines:\n[issues]\n"),
    ] {
        let settings = Settings::new(before);

        let error = add_issues(&settings.file, None, &issues()).expect_err("should fail");

        assert!(error.to_string().contains(instead), "{error}");
        assert_eq!(settings.text(), before);
    }
}

impl Settings {
    fn set_up(&self, repo: &str, seen: Option<&str>, setup: &str) -> Result<SetupSaved, EditError> {
        let home = self.folder.path();
        save_setup(&self.file, Some(home), &home.join(repo), seen, setup)
    }
}

#[test]
fn a_setup_is_saved_and_all_the_rest_stays() {
    let cases = [
        (
            "# Mine\n[[repos]]\npath = \"~/pay\" # here\ntest = \"just test\"\n\n[keys]\n# vim\n",
            "# Mine\n[[repos]]\npath = \"~/pay\" # here\nsetup = \"npm ci\"\ntest = \"just test\"\n\n\
             [keys]\n# vim\n",
        ),
        (
            "[[repos]]\r\n  path = \"~/pay\"\r\n",
            "[[repos]]\r\n  path = \"~/pay\"\r\n  setup = \"npm ci\"\r\n",
        ),
        (
            "repos = [{ path = \"~/pay\", agents = [] }]\n",
            "repos = [{ path = \"~/pay\", setup = \"npm ci\", agents = [] }]\n",
        ),
    ];
    for (before, after) in cases {
        let settings = Settings::new(before);
        settings.repo("pay");

        let saved = settings.set_up("pay", None, "npm ci").expect(before);

        assert_eq!(saved, SetupSaved::Yes);
        assert_eq!(settings.text(), after);
        let setup = settings.config().repos[0].prepare.setup.clone();
        assert_eq!(setup.as_deref(), Some("npm ci"));
        // Another yes to the same changes nothing.
        let again = settings.set_up("pay", None, "npm ci").expect(before);
        assert_eq!(again, SetupSaved::Yes);
        assert_eq!(settings.text(), after);
    }
}

#[test]
fn a_new_setup_takes_the_place_of_the_one_before() {
    let settings = Settings::new(
        "[[repos]]\npath = \"~/web\"\nsetup = \"npm ci\"\n\n[[repos]]\npath = \"~/pay\"\n\
         setup = 'npm ci' # as before\nsetup_minutes = 5\n",
    );
    for repo in ["web", "pay"] {
        settings.repo(repo);
    }

    let command = "bash -c 'a \"b\" \\ é'";
    let saved = settings.set_up("pay", Some("npm ci"), command);

    assert_eq!(saved.expect("no failure"), SetupSaved::Yes);
    let config = settings.config();
    let setups: Vec<_> = config
        .repos
        .iter()
        .map(|x| x.prepare.setup.as_deref())
        .collect();
    assert_eq!(setups, [Some("npm ci"), Some(command)]);
    assert_eq!(config.repos[1].prepare.minutes, 5);
    assert!(
        settings
            .text()
            .contains(" # as before\nsetup_minutes = 5\n")
    );
}

/// The user can have written one of their own meanwhile.
#[test]
fn a_setup_that_the_user_has_not_seen_stays() {
    let with = |setup: &str| format!("[[repos]]\npath = \"~/pay\"\n{setup}");
    for (setup, seen) in [
        ("setup = \"make\"\n", None),
        ("setup = \"make\"\n", Some("npm ci")),
        ("", Some("npm ci")),
    ] {
        let settings = Settings::new(&with(setup));
        settings.repo("pay");
        let saved = settings
            .set_up("pay", seen, "yarn install")
            .expect("no failure");
        assert_eq!(saved, SetupSaved::Changed, "{setup}{seen:?}");
        assert_eq!(settings.text(), with(setup));
    }

    let settings = Settings::new(&with(""));
    // Its folder is missing, or it isn't in the settings at all.
    for repo in ["pay", "web"] {
        let saved = settings.set_up(repo, None, "npm ci").expect("no failure");
        assert_eq!(saved, SetupSaved::Changed);
    }
    assert_eq!(settings.text(), with(""));
}

#[test]
fn the_setup_to_add_is_named_if_the_file_can_not_change() {
    let settings = Settings::new("[[repos]]\npath = \"~/pay\"\n");
    settings.repo("pay");
    fs::set_permissions(&settings.file, Permissions::from_mode(0o400)).expect("chmod");

    let error = settings
        .set_up("pay", None, "npm ci")
        .expect_err("should fail");

    let wanted = "it is read-only. Give the repo in ~/pay this line:\nsetup = \"npm ci\"";
    assert!(error.to_string().ends_with(wanted), "{error}");
}

#[test]
fn a_setup_without_settings_leaves_nothing_behind() {
    let folder = TempDir::new().expect("temp dir");
    let file = folder.path().join("new/default.toml");
    let saved = save_setup(&file, None, &folder.path().join("pay"), None, "npm ci");
    assert_eq!(saved.expect("no failure"), SetupSaved::Changed);
    assert!(!folder.path().join("new").exists());
}

/// Somebody may have written an answer since the settings were read.
#[test]
fn a_login_is_closed_only_if_there_is_none() {
    for (text, expected) in [
        ("", "[github]\nlogin = \"own\"\n"),
        ("[github]\nlogin = \"gh\"\n", "[github]\nlogin = \"gh\"\n"),
        ("[github]\nlogin = \"own\"\n", "[github]\nlogin = \"own\"\n"),
    ] {
        let settings = Settings::new(text);
        close_login(&settings.file, None).expect("no error");
        assert_eq!(settings.text(), expected);
    }
}

fn with_login(text: &str, login: TokenFrom) -> Result<String, EditError> {
    let settings = Settings::new(text);
    set_login(&settings.file, None, login).map(|()| settings.text())
}

#[test]
fn a_login_for_github_is_set_in_every_way_to_write_a_table() {
    for (text, expected) in [
        ("", "[github]\nlogin = \"own\"\n"),
        (JIRA, &*format!("{JIRA}\n[github]\nlogin = \"own\"\n")),
        (
            "[github] # work\nuser = \"alex\" # me\n\n[keys]\n",
            "[github] # work\nuser = \"alex\" # me\nlogin = \"own\"\n\n[keys]\n",
        ),
        (
            "[github]\nlogin = \"gh\" # mine\n",
            "[github]\nlogin = \"own\" # mine\n",
        ),
        (
            "[github]\n\n[keys]\n",
            "[github]\nlogin = \"own\"\n\n[keys]\n",
        ),
        ("[github]", "[github]\nlogin = \"own\""),
        (
            "github.user = \"alex\"\n",
            "github.user = \"alex\"\ngithub.login = \"own\"\n",
        ),
        (
            "github = { user = \"alex\" }\n",
            "github = { user = \"alex\", login = \"own\" }\n",
        ),
        ("github = {}\n", "github = {login = \"own\"}\n"),
        (
            "[github]\nai_reviewers = [\n  \"helper\",\n]\r\n",
            "[github]\nai_reviewers = [\n  \"helper\",\n]\r\nlogin = \"own\"\r\n",
        ),
    ] {
        let after = with_login(text, TokenFrom::Own).expect(text);
        assert_eq!(after, expected, "{text:?}");
    }
}

#[test]
fn a_login_for_github_that_is_there_changes_nothing() {
    let text = "[github]\nlogin = 'gh'\n";
    let after = with_login(text, TokenFrom::Gh).expect("should succeed");
    assert_eq!(after, text);
}

#[test]
fn the_login_to_set_is_named_if_the_file_can_not_change() {
    let error = with_login("[github", TokenFrom::Gh).expect_err("a mistake");
    let end = "it has a mistake. Set login = \"gh\" below [github].";
    assert!(error.to_string().ends_with(end), "{error}");
}
