//! Shows an agent its own Git folder where nothing can lie on top of the one of the user.
//!
//! On Linux, the agent finds its Git folder as `.git` in the work folder. The sandbox of macOS
//! can only close that place. So the agent gets a `git` that names the other folder, but only
//! for the work folder: a variable alone would also count for each repo that a test or a
//! package manager makes in there.

use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, symlink};
use std::path::{Path, PathBuf};

use tempfile::TempDir;

/// Looks for a repo as Git does, from the folder that the options name up to the work folder.
///
/// `init` and `clone` make a repo of their own. With a variable for the folder, somebody has
/// already decided.
///
/// Git hands its variables on to what it starts, such as a test, and puts its own programs first
/// in `PATH`. So it gets this `git` as one of its programs, and in there the variables that are
/// from here don't count. Git itself changes the one for the work folder to `.`. If somebody has
/// named another work folder, all variables count as usual. The agent may have variables too, so
/// these have names of their own.
const SCRIPT: &[u8] = br#"
if [ "${GIT_EXEC_PATH-}" = "$_cruisectl_core" ]; then
  if [ "${GIT_DIR-}" = "$_cruisectl_own" ]; then
    case ${GIT_WORK_TREE-.} in . | "$_cruisectl_work") unset GIT_DIR GIT_WORK_TREE ;; esac
  fi
  if [ "$*" = --exec-path ]; then unset GIT_EXEC_PATH; fi
fi
[ -n "${GIT_DIR+set}" ] && exec "$_cruisectl_git" "$@"
_cruisectl_from=. _cruisectl_next= _cruisectl_tree=${GIT_WORK_TREE+set}
for _cruisectl_word do
  case $_cruisectl_next in
    folder)
      case $_cruisectl_word in
        /*) _cruisectl_from=$_cruisectl_word ;;
        ?*) _cruisectl_from=$_cruisectl_from/$_cruisectl_word ;;
      esac
      _cruisectl_next=; continue ;;
    value) _cruisectl_next=; continue ;;
  esac
  case $_cruisectl_word in
    -C) _cruisectl_next=folder ;;
    --work-tree) _cruisectl_tree=set _cruisectl_next=value ;;
    -c | --attr-source | --config-env | --namespace) _cruisectl_next=value ;;
    --work-tree=*) _cruisectl_tree=set ;;
    --exec-path | --git-dir | --git-dir=* | --bare | init | init-db | clone)
      exec "$_cruisectl_git" "$@" ;;
    -*) ;;
    # The first moves to a folder of its own and tells Git so with these variables. The second
    # wants the folder of Git's own programs to be the first one in the path.
    filter-branch | subtree) _cruisectl_tree=set; break ;;
    *) break ;;
  esac
done
_cruisectl_from=$(CDPATH= cd -- "$_cruisectl_from" 2>/dev/null && pwd -P) ||
  exec "$_cruisectl_git" "$@"
until [ "$_cruisectl_from" = "$_cruisectl_work" ]; do
  if [ -z "$_cruisectl_from" ] || [ -e "$_cruisectl_from/.git" ] ||
    { [ -f "$_cruisectl_from/HEAD" ] && [ -d "$_cruisectl_from/objects" ]; }
  then exec "$_cruisectl_git" "$@"; fi
  _cruisectl_from=${_cruisectl_from%/*}
done
export GIT_DIR="$_cruisectl_own"
if [ -n "$_cruisectl_tree" ]; then
  if [ "${GIT_EXEC_PATH-}" = "$_cruisectl_core" ]; then unset GIT_EXEC_PATH; fi
  : "${GIT_WORK_TREE=$_cruisectl_work}"
  export GIT_WORK_TREE
  exec "$_cruisectl_git" "$@"
fi
export GIT_WORK_TREE="$_cruisectl_work"
if [ "${GIT_EXEC_PATH-}" != "$_cruisectl_core" ]; then
  PATH=$PATH:$(unset GIT_DIR GIT_WORK_TREE; "$_cruisectl_git" --exec-path)
  export PATH GIT_EXEC_PATH="$_cruisectl_core"
fi
exec "$_cruisectl_git" "$@"
"#;

/// The folder with this `git`. The agent can read it, but not change it.
pub(super) struct OwnGit {
    /// The real path, as the sandbox compares it.
    path: PathBuf,
    _folder: TempDir,
}

impl OwnGit {
    /// `git` is the program that does the work, `own` the Git folder of the agent, and `work`
    /// the work folder. All of them are full and real paths.
    pub fn new(git: &Path, own: &Path, work: &Path) -> io::Result<Self> {
        let folder = tempfile::Builder::new().prefix("cruisectl-git").tempdir()?;
        let mut options = OpenOptions::new();
        let options = options.write(true).create_new(true).mode(0o700);
        let mut file = options.open(folder.path().join("git"))?;
        file.write_all(b"#!/bin/sh\n")?;
        let path = folder.path().canonicalize()?;
        let core = path.join("core");
        for (name, path) in [("git", git), ("own", own), ("work", work), ("core", &core)] {
            file.write_all(format!("_cruisectl_{name}=").as_bytes())?;
            file.write_all(&quoted(path.as_os_str()))?;
            file.write_all(b"\n")?;
        }
        file.write_all(SCRIPT)?;
        fs::create_dir(&core)?;
        symlink("../git", core.join("git"))?;
        Ok(Self {
            path,
            _folder: folder,
        })
    }

    pub fn folder(&self) -> &Path {
        &self.path
    }
}

/// As one word of a shell, whatever is in it.
fn quoted(text: &OsStr) -> Vec<u8> {
    let mut word = vec![b'\''];
    for byte in text.as_bytes() {
        match byte {
            b'\'' => word.extend(br"'\''"),
            other => word.push(*other),
        }
    }
    word.push(b'\'');
    word
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Output};

    use super::super::tests::fake::{Fake, write};
    use super::*;

    /// A work folder with a Git folder that nobody may see, and what its agent uses.
    struct Setting {
        fake: Fake,
        git: OwnGit,
    }

    impl Setting {
        fn new(name: &str) -> Self {
            let fake = Fake::named(name);
            let path = std::env::var_os("PATH").expect("set");
            let mut all = std::env::split_paths(&path).map(|folder| folder.join("git"));
            let real = all.find(|git| git.is_file()).expect("git");
            let git = OwnGit::new(&real, &fake.git, &fake.folder).expect("should be written");
            Self { fake, git }
        }

        fn run(&self, folder: &Path, script: &str) -> Output {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", script]).current_dir(folder);
            let path = format!("{}:/usr/bin:/bin", self.git.folder().display());
            command.env_clear().env("PATH", path);
            command.env("HOME", &self.fake.home);
            command.env("GIT_CONFIG_NOSYSTEM", "1");
            command.output().expect("should run")
        }

        fn says(&self, folder: &Path, script: &str) -> String {
            let output = self.run(folder, script);
            assert!(output.status.success(), "{script}: {output:?}");
            let text = String::from_utf8(output.stdout).expect("text");
            text.trim_end().into()
        }

        fn commits(&self, git: &Path) -> usize {
            let all = self.fake.git(git, &["log", "--format=%h", "main"]);
            all.lines().count()
        }
    }

    #[test]
    fn a_commit_gets_into_the_folder_of_the_agent() {
        let setting = Setting::new("it's $HOME \"a\" folder");
        let work = &setting.fake.folder;
        fs::create_dir(work.join("deep")).expect("create");
        let before = setting.commits(&setting.fake.data());

        for (place, script) in [
            ("", "echo 1 >>file && git commit -qam one"),
            ("deep", "echo 2 >>../file && git commit -qam two"),
            (
                "deep",
                "echo 3 >new && git -C .. add deep/new && git -c a.b=c commit -qm three",
            ),
        ] {
            setting.says(&work.join(place), script);
        }

        assert_eq!(setting.commits(&setting.fake.git), before + 3);
        assert_eq!(setting.commits(&setting.fake.data()), before);
        let top = setting.says(&work.join("deep"), "git rev-parse --show-toplevel");
        assert_eq!(Path::new(&top), work);
        let from_outside = format!(
            "git -C '{}' status --short",
            work.display().to_string().replace('\'', r"'\''")
        );
        assert_eq!(setting.says(&setting.fake.root, &from_outside), "");
    }

    #[test]
    fn another_repo_in_the_work_folder_is_its_own() {
        let setting = Setting::new("work");
        let work = &setting.fake.folder;
        let commit = "echo x >x && git add x && git -c user.name=a -c user.email=a@example.com \
             commit -qm other && git rev-list --count HEAD";
        let before = setting.commits(&setting.fake.git);

        assert_eq!(
            setting.says(work, &format!("git init -q new && cd new && {commit}")),
            "1"
        );
        let clone = format!(
            "git clone -q '{}' copy && cd copy && {commit}",
            setting.fake.store.display()
        );
        assert_eq!(setting.says(work, &clone), (before + 1).to_string());
        let bare = "git init-db -q --bare bare && cd bare && git rev-parse --absolute-git-dir";
        let shown = setting.says(work, bare);
        assert_eq!(PathBuf::from(shown), work.join("bare"));

        assert_eq!(setting.commits(&setting.fake.git), before);
    }

    /// Git hands its variables on to all of these.
    #[test]
    fn what_git_starts_can_have_a_repo_of_its_own() {
        let setting = Setting::new("work");
        let work = &setting.fake.folder;
        let other = tempfile::tempdir().expect("a folder");
        let other = other.path().canonicalize().expect("a path");
        write(
            &setting.fake.root.join("test"),
            &format!(
                "set -e; rm -rf '{0}/new'; mkdir '{0}/new'; (cd '{0}/new'; git init -q; echo x >x; \
                 git add x; git -c user.name=a -c user.email=a@example.com commit -qm other; \
                 git rev-list --count HEAD) >>'{0}/said'; git rev-parse --show-toplevel >>'{0}/said'",
                other.display()
            ),
        );
        setting.says(
            work,
            "echo 1 >>file && git commit -qam one && echo 2 >>file && git commit -qam two",
        );
        let settings = || setting.says(work, "git config --local --list");
        let (commits, before) = (setting.commits(&setting.fake.git), settings());
        let test = format!("/bin/sh {}", setting.fake.root.join("test").display());

        for script in [
            format!("git rebase -q --exec '{test}' HEAD~1"),
            format!("git bisect start HEAD HEAD~2 && git bisect run {test}; git bisect reset"),
            format!("git -c alias.x='!{test}' x"),
        ] {
            setting.says(work, &script);
            let said = fs::read_to_string(other.join("said")).expect("it should run");
            let expected = format!("1\n{}\n", work.display());
            assert!(
                !said.is_empty() && said.replace(&expected, "").is_empty(),
                "{script}: {said}"
            );
            fs::remove_file(other.join("said")).expect("remove");
            assert_eq!(setting.commits(&setting.fake.git), commits, "{script}");
            assert_eq!(settings(), before, "{script}");
        }
    }

    #[test]
    fn variables_of_the_agent_stay_as_they_are() {
        let setting = Setting::new("work");
        let work = &setting.fake.folder;
        let script = "export git=1 own=2 work=3 from=4 next=5 word=6 core=7; \
             git -c alias.x='!echo $git $own $work $from $next $word $core' x";
        assert_eq!(setting.says(work, script), "1 2 3 4 5 6 7");

        let elsewhere = setting.fake.root.join("elsewhere");
        fs::create_dir(&elsewhere).expect("create");
        let script = format!(
            "GIT_WORK_TREE='{}' git rev-parse --show-toplevel",
            elsewhere.display()
        );
        let shown = setting.says(work, &script);
        assert_eq!(PathBuf::from(shown), elsewhere);

        // Its filter runs in a folder that lies in the work folder.
        let filter = "FILTER_BRANCH_SQUELCH_WARNING=1 git filter-branch -f --tree-filter \
             'echo filtered >file' HEAD && git show HEAD:file && git status --short";
        assert!(setting.says(work, filter).ends_with("filtered"));
    }

    #[test]
    fn programs_beside_git_are_found() {
        let setting = Setting::new("work");
        let work = &setting.fake.folder;
        let usual = setting.says(Path::new("/"), "git --exec-path");
        for script in ["git --exec-path", "git -c alias.x='!git --exec-path' x"] {
            assert_eq!(setting.says(work, script), usual, "{script}");
        }
        // It is a script, not a part of Git's main program.
        setting.says(work, "git submodule status");
        // Not every Git has this one.
        let output = setting.run(work, "git subtree split --prefix=none");
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(!said.contains("PATH"), "{said}");
    }

    #[test]
    fn who_names_a_repo_gets_that_one() {
        let setting = Setting::new("work");
        let other = setting.fake.repo.join(".git").display().to_string();
        for script in [
            format!("GIT_DIR='{other}' git rev-parse --absolute-git-dir"),
            format!("git --git-dir='{other}' rev-parse --absolute-git-dir"),
            format!("git --git-dir '{other}' rev-parse --absolute-git-dir"),
            format!(
                "git -C '{}' rev-parse --absolute-git-dir",
                setting.fake.repo.display()
            ),
        ] {
            assert_eq!(
                setting.says(&setting.fake.folder, &script),
                other,
                "{script}"
            );
        }
    }

    #[test]
    fn outside_of_every_repo_it_is_the_usual_git() {
        let setting = Setting::new("work");
        // The folders of the setting can be in the repo of cruisectl itself.
        let elsewhere = tempfile::tempdir().expect("a folder");
        for folder in [Path::new("/"), elsewhere.path()] {
            let output = setting.run(folder, "git status");
            let said = String::from_utf8_lossy(&output.stderr);
            assert!(said.contains("not a git repository"), "{output:?}");
        }
        assert!(
            setting
                .says(Path::new("/"), "git --version")
                .starts_with("git version")
        );
    }
}
