use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, symlink};

use rustix::fs::{CWD, Mode, mkfifoat};
use tempfile::TempDir;

use super::*;
use crate::ai::{Environment, Installed, Program};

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
            host: "github.com".into(),
            latest: Instant::now() + LONG,
        }
    }

    fn suggest(&self, started_in: Option<&str>) -> Suggested<()> {
        self.suggest_with(started_in, &Config::default())
    }

    fn suggest_with(&self, started_in: Option<&str>, settings: &Config) -> Suggested<()> {
        let Search {
            started_in, home, ..
        } = self.search(started_in);
        suggest_within(LONG, started_in, home, settings, || ())
    }
}

fn make_repo(path: &Path, name: &str) {
    let git = path.join(".git");
    fs::create_dir_all(&git).expect("create");
    let config = format!("[remote \"origin\"]\n\turl = git@github.com:shop/{name}.git\n");
    fs::write(git.join("config"), config).expect("write");
}

/// What `git worktree` makes: another folder for the same repo.
fn make_second_folder(repo: &Path, second: &Path) {
    let data = repo.join(".git/worktrees/second");
    fs::create_dir_all(&data).expect("create");
    fs::write(data.join("commondir"), "../..\n").expect("write");
    fs::create_dir_all(second.join("src")).expect("create");
    let place = format!("gitdir: {}\n", data.display());
    fs::write(second.join(".git"), place).expect("write");
}

fn make_submodule(repo: &Path, folder: &str) {
    let inside = repo.join(folder);
    let data = repo.join(".git/modules").join(folder);
    fs::create_dir_all(&data).expect("create");
    fs::create_dir_all(inside.join("src")).expect("create");
    let config = "[remote \"origin\"]\n\turl = git@github.com:shop/part.git\n";
    fs::write(data.join("config"), config).expect("write");
    let place = format!("gitdir: ../.git/modules/{folder}\n");
    fs::write(inside.join(".git"), place).expect("write");
}

fn folders<T>(suggested: &Suggested<T>) -> Vec<&str> {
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
fn a_repo_comes_before_the_one_around_it() {
    let home = Home::new();
    home.repo("elsewhere/outer");
    home.repo("elsewhere/outer/vendor/lib");

    let suggested = home.suggest(Some("elsewhere/outer/vendor/lib"));

    let wanted = ["~/elsewhere/outer/vendor/lib", "~/elsewhere/outer"];
    assert_eq!(folders(&suggested), wanted);
}

#[test]
fn a_second_working_folder_leads_to_its_repo() {
    let home = Home::new();
    let repo = home.repo("elsewhere/web");
    make_second_folder(&repo, &home.path("fix"));

    for started_in in ["fix", "fix/src"] {
        let suggested = home.suggest(Some(started_in));
        assert_eq!(folders(&suggested), ["~/elsewhere/web"], "{started_in}");
        assert_eq!(suggested.gap, None, "{started_in}");
    }

    // Without a first one, nobody knows what to suggest.
    let bare = home.path("elsewhere/bare.git");
    fs::create_dir_all(&bare).expect("create");
    fs::write(bare.join("commondir"), ".\n").expect("write");
    let place = format!("gitdir: {}\n", bare.display());
    fs::write(home.path("fix/.git"), &place).expect("write");
    let suggested = home.suggest(Some("fix/src"));
    assert_eq!(
        (suggested.repos, suggested.gap),
        (vec![], Some(Gap::Unread))
    );

    // Nor does a repo around it make up for that, or for one that was moved away.
    let around = home.repo("elsewhere/around");
    fs::create_dir(around.join("fix")).expect("create");
    for place in [&*place, "gitdir: /nowhere/.git/worktrees/fix\n"] {
        fs::write(around.join("fix/.git"), place).expect("write");
        let suggested = home.suggest(Some("elsewhere/around/fix"));
        assert_eq!(folders(&suggested), ["~/elsewhere/around"], "{place}");
        assert_eq!(suggested.gap, Some(Gap::Unread), "{place}");
    }
}

#[test]
fn a_submodule_leads_to_the_repo_around_it() {
    let home = Home::new();
    make_submodule(&home.repo("elsewhere/web"), "part");
    for started_in in ["elsewhere/web/part", "elsewhere/web/part/src"] {
        let suggested = home.suggest(Some(started_in));
        assert_eq!(folders(&suggested), ["~/elsewhere/web"], "{started_in}");
        assert_eq!(suggested.gap, None, "{started_in}");
    }

    // Its data is there, but there is no repo around it.
    let data = home.path("elsewhere/web/.git/modules/part");
    let place = format!("gitdir: {}\n", data.display());
    fs::create_dir(home.path("apart")).expect("create");
    fs::write(home.path("apart/.git"), place).expect("write");
    assert_eq!(home.suggest(Some("apart")).gap, Some(Gap::Unread));

    // On the way through the usual folders, it's nothing to tell about either.
    make_submodule(&home.repo("work/api"), "part");
    let suggested = home.suggest(None);
    assert_eq!(folders(&suggested), ["~/work/api"]);
    assert_eq!(suggested.gap, None);
}

#[test]
fn a_company_gets_the_repos_of_its_own_github() {
    let home = Home::new();
    home.repo("work/hobby");
    let shop = home.repo("work/shop");
    let config = "[remote \"origin\"]\n\turl = git@example.ghe.com:shop/web.git\n";
    fs::write(shop.join(".git/config"), config).expect("write");
    let settings = "[github]\nhost = \"example.ghe.com\"\n";
    let settings = Config::parse(settings, Some(home.0.path())).expect("valid");

    let suggested = home.suggest_with(None, &settings);

    assert_eq!(folders(&suggested), ["~/work/shop"]);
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

/// Some systems have `/home` as a link, and give the start without it.
#[test]
fn a_home_folder_can_be_a_link() {
    let home = Home::new();
    home.repo("pay");
    home.repo("holidays/photos");
    let other = TempDir::new().expect("temp dir");
    let link = other.path().join("alex");
    symlink(home.0.path(), &link).expect("link");
    let real_home = real(home.0.path()).expect("a path");
    let settings = Config::default();
    let suggest = |started_in: PathBuf| {
        let (start, home) = (Some(started_in), Some(link.clone()));
        suggest_within(LONG, start, home, &settings, || ())
    };

    for start in [&real_home, &link] {
        let suggested = suggest(start.clone());
        assert_eq!(folders(&suggested), ["~/pay"], "not all of it is searched");
        assert_eq!(suggested.repos[0].path, link.join("pay"));
    }

    let suggested = suggest(real_home.join("holidays"));
    assert_eq!(folders(&suggested), ["~/holidays/photos"]);
}

/// An agent that may see it would see everything of the user.
#[test]
fn a_home_folder_in_git_is_not_suggested() {
    let home = Home::new();
    make_repo(home.0.path(), "dotfiles");
    fs::create_dir(home.path("notes")).expect("create");

    make_second_folder(home.0.path(), &home.path("second"));
    make_submodule(home.0.path(), "part");

    let starts = ["", "notes", "second/src", "part/src"].map(Some);
    for started_in in starts.into_iter().chain([None]) {
        assert_eq!(home.suggest(started_in).repos, [], "{started_in:?}");
    }

    // Nor is a repo that has the home folder in it.
    let above = Home::new();
    make_repo(above.0.path(), "homes");
    fs::create_dir_all(above.path("alex/notes")).expect("create");
    for started_in in ["", "alex", "alex/notes"] {
        let search = Search {
            home: Some(above.path("alex")),
            ..above.search(Some(started_in))
        };
        let (steps, received) = channel();
        search.run(&steps);
        let (repos, _) = collect(&received, search.latest);
        assert_eq!(repos, [], "{started_in:?}");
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
    let suggested = suggest_within(limit, None, home_path, &settings, || ());

    assert_eq!(suggested.gap, Some(Gap::TooSlow));
}

#[test]
fn a_slow_look_for_programs_is_given_up() {
    let limit = Duration::from_millis(50);
    let slow = || thread::sleep(Duration::from_secs(5));

    let suggested = suggest_within(limit, None, None, &Config::default(), slow);

    assert_eq!(suggested.installed, None);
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
    let seen = walk(
        &home.path("file"),
        0,
        "github.com",
        &mut |step| match step {
            Seen::Folder => ControlFlow::Continue(()),
            Seen::Repo(_) => ControlFlow::Break("a repo"),
            Seen::Unread => ControlFlow::Break("unread"),
        },
    );
    assert_eq!(seen, ControlFlow::Break("unread"));
    assert_eq!(repos_around(&home.path("file")), (vec![], true));

    // The disk with the code is missing, but a file is no folder with code.
    let home = Home::new();
    fs::write(home.path("src"), "").expect("write");
    assert_eq!(home.suggest(None).gap, None);
    symlink("/nowhere/code", home.path("code")).expect("link");
    assert_eq!(home.suggest(None).gap, Some(Gap::Unread));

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
    for program in [
        "gh", "git", "claude", "copilot", "opencode", "codex", "gemini",
    ] {
        let file = bin.join(program);
        let script = format!("#!/bin/sh\necho {program} >>'{}'\n", mark.display());
        fs::write(&file, script).expect("write");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("chmod");
    }
    let path = |folder: &Path| {
        let variable = ("PATH".into(), folder.as_os_str().to_os_string());
        std::iter::once(variable).collect::<Environment>()
    };
    let suggest = |environment: Environment| {
        let home = Some(home.0.path().to_path_buf());
        let look = move || Installed::look(&environment);
        suggest_within(LONG, None, home, &Config::default(), look)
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
        programs: vec![
            Program::Claude,
            Program::OpenCode,
            Program::Codex,
            Program::Gemini,
        ],
    };
    assert_eq!(suggest(path(&bin)).installed, Some(some));
}
