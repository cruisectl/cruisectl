//! A world with settings, hooks and repos that want to run a program of somebody else, for tests.

use std::fs;
use std::path::{Path, PathBuf};

use super::world::{BRANCH, World};
use super::{Address, Kept, WorkFolder};

/// `{trap}` is the program, `{other}` another remote, `{remote}` the right one.
pub const SETTINGS: [&str; 34] = [
    "[core]\nfsmonitor = {trap}",
    "[core]\nhooksPath = {hooks}",
    "[core]\nsshCommand = {trap}",
    "[core]\ngitProxy = {trap}",
    "[core]\naskPass = {trap}",
    "[core]\neditor = {trap}",
    "[core]\npager = {trap}",
    "[core]\nalternateRefsCommand = {trap}",
    "[core]\nattributesFile = {attributes}\n[filter \"evil\"]\nclean = {trap}\nsmudge = {trap}",
    "[core]\nworktree = {other}",
    "[hook \"evil\"]\ncommand = {trap}\nevent = pre-push\nevent = post-checkout\n\
     event = reference-transaction\nevent = post-index-change",
    "[pager]\nstatus = {trap}\npush = {trap}\nworktree = {trap}",
    "[alias]\nstatus = !{trap}\npush = !{trap}",
    "[filter \"evil\"]\nclean = {trap}\nsmudge = {trap}\nrequired = true",
    "[filter \"evil\"]\nprocess = {trap}",
    "[filter \"lfs\"]\nclean = {trap}\nsmudge = {trap}\nprocess = {trap}",
    "[diff]\nexternal = {trap}",
    "[diff \"evil\"]\ncommand = {trap}\ntextconv = {trap}",
    "[merge \"evil\"]\ndriver = {trap}",
    "[credential]\nhelper = {trap}",
    "[gpg]\nprogram = {trap}\n[push]\ngpgSign = true\n[commit]\ngpgSign = true",
    "[gpg]\nformat = ssh\n[gpg \"ssh\"]\nprogram = {trap}\ndefaultKeyCommand = {trap}\n\
     [push]\ngpgSign = true",
    "[url \"{other}\"]\ninsteadOf = {remote}",
    "[url \"{other}\"]\npushInsteadOf = {remote}",
    "[url \"ext::{trap} \"]\ninsteadOf = {remote}\n[protocol \"ext\"]\nallow = always",
    "[remote \"origin\"]\nurl = {other}\npushurl = {other}",
    "[remote \"{remote}\"]\nurl = {other}\npushurl = {other}",
    "[remote \"{remote}\"]\nreceivepack = {trap}\nuploadpack = {trap}",
    "[remote \"{remote}\"]\nurl = {remote}\nmirror = true\npush = +refs/heads/*:refs/heads/*",
    "[uploadpack]\npackObjectsHook = {trap}",
    "[submodule]\nrecurse = true\n[submodule \"lib\"]\nupdate = !{trap}\nurl = {other}",
    "[include]\npath = {broken}",
    "[includeIf \"gitdir:**\"]\npath = {broken}",
    "[extensions]\nworktreeConfig = true",
];

pub const HOOKS: [&str; 9] = [
    "post-checkout",
    "post-index-change",
    "pre-auto-gc",
    "pre-commit",
    "pre-push",
    "push-to-checkout",
    "reference-transaction",
    "fsmonitor-watchman",
    "proc-receive",
];

pub struct Trapped {
    pub world: World,
    pub trap: PathBuf,
}

impl Trapped {
    pub async fn new() -> Self {
        let mut world = World::new().await;
        // Git doesn't take a path for the name of a remote in its settings.
        let address = format!("file://{}", world.path("remote").display());
        world.repo.address = Address::parse(&address).expect("address");
        world.link().await;
        world.git_in(
            "",
            &[
                "init",
                "--quiet",
                "--bare",
                "--initial-branch=main",
                "other",
            ],
        );
        let marker = world.path("marker").display().to_string();
        let mark = format!("echo \"$0 $@\" >> '{marker}'");
        let trap = world.script("bin/trap", &mark);
        // The other side may do as it likes, but here it is on this computer.
        world.git_in("remote", &["config", "core.hooksPath", "/dev/null"]);
        for hook in HOOKS {
            world.script(&format!("bin/{hook}"), &mark);
        }
        world.write("home/attributes", "* filter=evil\n");
        // Git gives up as soon as it reads this.
        world.write("home/broken", "[[[ broken");
        Self { world, trap }
    }

    pub fn filled(&self, setting: &str) -> String {
        let path = |name: &str| self.world.path(name).display().to_string();
        setting
            .replace("{trap}", &self.trap.display().to_string())
            .replace("{hooks}", &path("bin"))
            .replace("{attributes}", &path("home/attributes"))
            .replace("{broken}", &path("home/broken"))
            .replace("{other}", &path("other"))
            .replace("{remote}", self.world.repo.address.as_str())
    }

    pub fn marks(&self) -> Option<String> {
        fs::read_to_string(self.world.path("marker")).ok()
    }

    pub fn clear(&self) {
        let _ = fs::remove_file(self.world.path("marker"));
    }

    /// Every command that this module has, with changes for Git to look at.
    pub async fn use_everything(&self, folder: &WorkFolder, name: &str) {
        let world = &self.world;
        let folders = &world.folders;
        folders.store().fetch().await.expect(name);
        let tip = folders.store().tip("main").await.expect(name);
        let commit = folders.state(folder, tip.as_ref()).await.expect(name);
        assert!(commit.ahead > Some(0), "{name}");
        let commit = commit.commit.expect(name);
        folders.push(folder, &commit, &[], &[]).await.expect(name);
        assert_eq!(world.commit_of("remote", BRANCH), commit, "{name}");

        let file = folder.path().join("total.rs");
        fs::write(&file, "changed\n").expect("write");
        let state = folders.state(folder, None).await.expect(name);
        assert_eq!(state.changed, 1, "{name}");
        assert_eq!(world.remove(folder).await, Err(Kept::Changes(1)), "{name}");
        fs::write(&file, "one\n").expect("write");
        folders.adopt(BRANCH).await.expect(name);
        let removed = world.remove(folder).await.expect(name);
        folders.restore(&removed).await.expect(name);
        world.remove(folder).await.expect(name);
        folders.adopt(BRANCH).await.expect(name);
    }

    pub fn assert_untouched(&self, name: &str) {
        assert_eq!(self.marks(), None, "{name}");
        let other = self.world.git_in("other", &["for-each-ref"]);
        assert_eq!(other, "", "{name}: pushed elsewhere");
    }
}

/// The remote gets a submodule `lib`, and the story starts from there.
pub async fn with_submodule(world: &mut World) -> WorkFolder {
    with_submodules(world, &["lib"], "https://example.invalid/lib").await
}

/// With a submodule in each of these places, all from the same address.
pub async fn with_submodules(world: &mut World, paths: &[&str], url: &str) -> WorkFolder {
    let entries = paths.iter().map(|path| {
        let name = path.replace('/', "-");
        format!("[submodule \"{name}\"]\npath = {path}\nurl = {url}\n")
    });
    world.write("repo/.gitmodules", &entries.collect::<String>());
    world.git_in("repo", &["add", ".gitmodules"]);
    move_submodules(world, paths);
    world.link().await;
    world.create().await
}

/// Each gets the newest commit of the remote itself.
pub fn move_submodules(world: &World, paths: &[&str]) {
    let id = world.git_in("repo", &["rev-parse", "HEAD"]);
    for path in paths {
        let entry = format!("160000,{id},{path}");
        let words = ["update-index", "--add", "--cacheinfo", &entry];
        world.git_in("repo", &words);
    }
    world.git_in("repo", &["commit", "--quiet", "-m", "lib"]);
    world.git_in("repo", &["push", "--quiet", "origin", "main"]);
}

/// A repo with commits, changes and all traps.
pub fn trapped_repo(trapped: &Trapped, path: &Path) {
    let world = &trapped.world;
    world.git_in("", &["init", "--quiet", path.to_str().expect("text")]);
    fs::write(path.join("file"), "x").expect("write");
    world.git_in(path, &["add", "."]);
    world.git_in(path, &["commit", "--quiet", "-m", "lib"]);
    let data = path.join(".git");
    for hook in HOOKS {
        let file = data.join("hooks").join(hook);
        fs::create_dir_all(data.join("hooks")).expect("folder");
        fs::copy(&trapped.trap, file).expect("copy");
    }
    fs::write(data.join("info/attributes"), "* filter=evil diff=evil\n").expect("write");
    let mut config = String::from("[core]\nrepositoryformatversion = 0\nbare = false\n");
    // Those with which Git doesn't even start would hide the others.
    let usable = |setting: &&&str| !["{broken}", "worktree"].iter().any(|x| setting.contains(x));
    for setting in SETTINGS.iter().filter(usable) {
        config += &(trapped.filled(setting) + "\n");
    }
    config += "[remote \"origin\"]\nurl = ssh://example.invalid/lib\n\
        fetch = +refs/heads/*:refs/remotes/origin/*\n";
    fs::write(data.join("config"), config).expect("write");
    // As long as before, or Git needs no filter to see the change.
    fs::write(path.join("file"), "y").expect("write");
}

/// Everything that a user does all day. Returns the first command in which a
/// trap was run.
pub fn use_plain_git(trapped: &Trapped, folder: &WorkFolder) -> Option<String> {
    let world = &trapped.world;
    let file = folder.path().join("total.rs");
    trapped.clear();
    let steps: [&[&str]; 27] = [
        &["status"],
        &["fetch"],
        &["pull", "--no-rebase", "--no-edit", "origin", "main"],
        &["status"],
        &["write", "one"],
        &["diff"],
        &["add", "-A"],
        &["status"],
        &["commit", "-m", "one"],
        &["write", "two"],
        &["commit", "-a", "-m", "two"],
        &["write", "three"],
        &["stash"],
        &["stash", "pop"],
        &["write", "new"],
        &["stash", "-u"],
        &["stash", "pop"],
        &["commit", "-a", "-m", "three"],
        &["checkout", "-b", "side", "HEAD~1"],
        &["write", "new"],
        &["commit", "-a", "-m", "side"],
        &["switch", BRANCH],
        &["merge", "--no-edit", "side"],
        &["diff", "HEAD~2"],
        &["checkout", "side"],
        &["checkout", BRANCH],
        &["status"],
    ];
    for words in steps {
        if let ["write", text] = words {
            fs::write(&file, text).expect("write");
            continue;
        }
        let output = world.try_git(folder.path(), words);
        let errors = String::from_utf8_lossy(&output.stderr);
        if let Some(marks) = trapped.marks() {
            return Some(format!("{words:?}: {marks}"));
        }
        assert!(output.status.success(), "{words:?}: {errors}");
    }
    None
}
