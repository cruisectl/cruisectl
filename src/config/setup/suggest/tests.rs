use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, symlink};

use rustix::fs::{CWD, Mode, mkfifoat};
use tempfile::TempDir;

use super::*;

/// So long that a busy computer changes nothing.
const LONG: Duration = Duration::from_secs(60);

struct Home(TempDir);

impl Home {
    fn new() -> Self {
        Self(TempDir::new().expect("temp dir"))
    }

    fn path(&self, folder: &str) -> PathBuf {
        self.0.path().join(folder)
    }

    /// A repo called `shop/<name>`, by the name of its folder.
    fn repo(&self, folder: &str) -> PathBuf {
        let path = self.path(folder);
        let name = path.file_name().expect("a name").to_string_lossy();
        make_repo(&path, &name);
        path
    }

    fn search(&self, started_in: Option<&str>) -> Search {
        Search {
            started_in: started_in.map(|folder| self.path(folder)),
            home: Some(self.0.path().to_path_buf()),
            known: Vec::new(),
            latest: Instant::now() + LONG,
        }
    }

    fn suggest(&self, started_in: Option<&str>) -> Suggested {
        self.suggest_with(started_in, &Config::default())
    }

    fn suggest_with(&self, started_in: Option<&str>, settings: &Config) -> Suggested {
        let Search {
            started_in, home, ..
        } = self.search(started_in);
        suggest_within(LONG, started_in, home, settings, Environment::default())
    }
}

fn make_repo(path: &Path, name: &str) {
    let git = path.join(".git");
    fs::create_dir_all(&git).expect("create");
    let config = format!("[remote \"origin\"]\n\turl = git@github.com:shop/{name}.git\n");
    fs::write(git.join("config"), config).expect("write");
}

fn folders(suggested: &Suggested) -> Vec<&str> {
    let repos = suggested.repos.iter();
    repos.map(|repo| repo.folder.as_str()).collect()
}

#[test]
fn repos_in_the_usual_folders_are_found() {
    let home = Home::new();
    for folder in USUAL.iter().rev() {
        home.repo(&format!("{folder}/in-{folder}"));
    }
    home.repo("holidays/photos");
    let deep = home.repo("work/team/web");

    let suggested = home.suggest(None);

    assert_eq!(
        folders(&suggested),
        [
            "~/work/in-work",
            "~/work/team/web",
            "~/src/in-src",
            "~/code/in-code",
            "~/projects/in-projects",
            "~/dev/in-dev",
            "~/git/in-git",
            "~/repos/in-repos",
        ]
    );
    assert_eq!(suggested.gap, None);
    let web = SuggestedRepo {
        path: deep,
        folder: "~/work/team/web".into(),
        github: "shop/web".into(),
    };
    assert_eq!(suggested.repos[1], web);
}

#[test]
fn the_folder_of_the_start_comes_first() {
    let home = Home::new();
    home.repo("work/api");
    home.repo("work/web");
    home.repo("elsewhere/pay");
    fs::create_dir_all(home.path("work/web/src/ui")).expect("create");

    let suggested = home.suggest(Some("elsewhere"));
    let wanted = ["~/elsewhere/pay", "~/work/api", "~/work/web"];
    assert_eq!(folders(&suggested), wanted);

    // Also from the middle of a repo, and none comes twice.
    let suggested = home.suggest(Some("work/web/src/ui"));
    assert_eq!(folders(&suggested), ["~/work/web", "~/work/api"]);
    let suggested = home.suggest(Some("work/web"));
    assert_eq!(folders(&suggested), ["~/work/web", "~/work/api"]);
}

#[test]
fn a_start_in_the_home_folder_looks_at_little_more_than_the_usual_ones() {
    let home = Home::new();
    make_repo(home.0.path(), "dotfiles");
    home.repo("pay");
    home.repo("holidays/photos");
    home.repo("work/api");

    let suggested = home.suggest(Some(""));

    assert_eq!(folders(&suggested), ["~/pay", "~/work/api"]);

    // Above it there is far more than the user's code.
    let start = home.0.path().parent().expect("a parent").to_path_buf();
    let search = Search {
        started_in: Some(start.clone()),
        ..home.search(None)
    };
    let roots: Vec<_> = search.roots(real(home.0.path()).as_deref()).collect();
    assert!(roots.contains(&(start, 0)), "{roots:?}");
}

/// An agent that may see it would see everything of the user.
#[test]
fn a_home_folder_in_git_is_not_suggested() {
    let home = Home::new();
    make_repo(home.0.path(), "dotfiles");
    fs::create_dir(home.path("notes")).expect("create");

    for started_in in [None, Some(""), Some("notes")] {
        assert_eq!(home.suggest(started_in).repos, []);
    }
}

#[test]
fn a_link_is_not_followed() {
    let home = Home::new();
    let outside = Home::new();
    let repo = outside.repo("team/real");
    fs::create_dir(home.path("work")).expect("create");
    symlink(&repo, home.path("work/repo")).expect("link");
    symlink(outside.path("team"), home.path("work/folder")).expect("link");
    assert_eq!(home.suggest(None).repos, []);

    // But a usual folder can be one itself, such as to a larger disk.
    symlink(outside.path("team"), home.path("code")).expect("link");
    assert_eq!(folders(&home.suggest(None)), ["~/code/real"]);
    symlink(outside.path("team"), home.path("dev")).expect("link");
    let once = home.suggest(None);
    assert_eq!(folders(&once), ["~/code/real"], "two ways to one repo");
}

#[test]
fn a_repo_in_the_settings_is_not_suggested_again() {
    let home = Home::new();
    home.repo("work/api");
    home.repo("work/pay");
    // Through a link, as the settings may name it in another way.
    symlink(home.path("work"), home.path("w")).expect("link");
    let settings = "[[repos]]\npath = \"~/w/pay\"\njira_projects = []\nagents = []\n";
    let settings = Config::parse(settings, Some(home.0.path())).expect("valid");

    let suggested = home.suggest_with(Some("work/pay"), &settings);

    assert_eq!(folders(&suggested), ["~/work/api"]);
}

#[test]
fn a_slow_disk_ends_the_search() {
    let home = Home::new();
    home.repo("work/api");
    let hangs = home.repo("work/pay").join(".git/config");
    fs::remove_file(&hangs).expect("remove");
    // Whoever reads it waits for a writer who never comes.
    mkfifoat(CWD, &hangs, Mode::RUSR | Mode::WUSR).expect("a pipe");
    let home_path = Some(home.0.path().to_path_buf());

    let limit = Duration::from_millis(50);
    let settings = Config::default();
    let suggested = suggest_within(limit, None, home_path, &settings, Environment::default());

    assert_eq!(suggested.gap, Some(Gap::TooSlow));
}

#[test]
fn what_was_found_before_the_disk_hung_is_kept() {
    let (steps, received) = channel();
    let repo = || SuggestedRepo {
        path: "/work/api".into(),
        folder: "/work/api".into(),
        github: "shop/api".into(),
    };
    steps.send(Step::Repo(repo())).expect("send");

    // The other side is still there, but the time is up.
    let collected = collect(&received, Instant::now());

    assert_eq!(collected, (vec![repo()], Some(Gap::TooSlow)));
    drop(steps);
    let collected = collect(&received, Instant::now() + LONG);
    assert_eq!(collected, (vec![], Some(Gap::TooSlow)), "it broke off");
}

/// Else it would go on beside the setup.
#[test]
fn the_search_stops_by_itself_once_the_time_is_up() {
    let home = Home::new();
    home.repo("work/api");
    let (steps, received) = channel();

    let search = Search {
        latest: Instant::now(),
        ..home.search(None)
    };
    search.run(&steps);

    drop(steps);
    let steps: Vec<_> = received.iter().collect();
    assert_eq!(steps, [Step::End(Some(Gap::TooSlow))]);
}

#[test]
fn more_repos_than_the_most_are_left_out_and_it_says_so() {
    let home = Home::new();
    for number in 0..MOST_REPOS {
        home.repo(&format!("work/repo-{number:02}"));
    }
    let all = home.suggest(None);
    assert_eq!((all.repos.len(), all.gap), (MOST_REPOS, None));

    home.repo("work/repo-99");
    let some = home.suggest(None);
    assert_eq!(some.gap, Some(Gap::TooMany));
    assert_eq!(some.repos, all.repos);
}

#[test]
fn what_can_not_be_read_or_saved_is_a_gap() {
    let home = Home::new();
    home.repo("work/api");
    let odd = home.path("work").join(OsStr::from_bytes(b"\xff"));
    make_repo(&odd, "odd");
    let suggested = home.suggest(None);
    assert_eq!(folders(&suggested), ["~/work/api"]);
    assert_eq!(suggested.gap, Some(Gap::Unread));

    // The start is in such a repo, and nobody else looks there.
    let home = Home::new();
    let odd = home.path("").join(OsStr::from_bytes(b"\xff"));
    make_repo(&odd, "odd");
    fs::create_dir(odd.join("src")).expect("create");
    let search = Search {
        started_in: Some(odd.join("src")),
        ..home.search(None)
    };
    let (steps, received) = channel();
    search.run(&steps);
    let collected = collect(&received, search.latest);
    assert_eq!(collected, (vec![], Some(Gap::Unread)));

    // The folder of the start was deleted meanwhile.
    let suggested = Home::new().suggest(Some("gone"));
    assert_eq!(suggested.gap, Some(Gap::Unread));

    // Nobody can tell whether this is a repo. Without looking deeper, nothing else says so.
    let home = Home::new();
    fs::write(home.path("file"), "").expect("write");
    let seen = walk(&home.path("file"), 0, &mut |step| match step {
        Seen::Folder => ControlFlow::Continue(()),
        Seen::Repo(_) => ControlFlow::Break("a repo"),
        Seen::Unread => ControlFlow::Break("unread"),
    });
    assert_eq!(seen, ControlFlow::Break("unread"));

    // Its settings aren't text.
    let home = Home::new();
    home.repo("work/api");
    let broken = home.repo("work/broken").join(".git/config");
    fs::write(broken, b"\xff").expect("write");
    let suggested = home.suggest(None);
    assert_eq!(folders(&suggested), ["~/work/api"]);
    assert_eq!(suggested.gap, Some(Gap::Unread));
}

#[test]
fn no_program_is_started() {
    let home = Home::new();
    home.repo("work/api");
    let bin = home.path("bin");
    fs::create_dir(&bin).expect("create");
    let mark = home.path("started");
    for program in ["gh", "git", "claude", "copilot", "opencode"] {
        let file = bin.join(program);
        let script = format!("#!/bin/sh\necho {program} >>'{}'\n", mark.display());
        fs::write(&file, script).expect("write");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("chmod");
    }
    let path = |folder: &Path| {
        let variable = ("PATH".into(), folder.as_os_str().to_os_string());
        std::iter::once(variable).collect::<Environment>()
    };
    let suggest = |environment| {
        let home = Some(home.0.path().to_path_buf());
        suggest_within(LONG, None, home, &Config::default(), environment)
    };

    let suggested = suggest(path(&bin));

    assert_eq!(folders(&suggested), ["~/work/api"]);
    let all = Installed {
        gh: true,
        programs: Program::ALL.to_vec(),
    };
    assert_eq!(suggested.installed, Some(all));
    assert!(!mark.exists());

    fs::remove_file(bin.join("gh")).expect("remove");
    fs::remove_file(bin.join("copilot")).expect("remove");
    let some = Installed {
        gh: false,
        programs: vec![Program::Claude, Program::OpenCode],
    };
    assert_eq!(suggest(path(&bin)).installed, Some(some));
}
