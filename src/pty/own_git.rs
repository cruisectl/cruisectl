//! Shows an agent its own Git folder where nothing can lie on top of the one of the user.
//!
//! On Linux, the agent finds its Git folder as `.git` in the work folder. The sandbox of macOS
//! can only close that place. So the agent gets a `git` that names the other folder, but only
//! for the work folder: a variable alone would also count for each repo that a test or a
//! package manager makes in there.

use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

/// Looks for a repo as Git does, from the folder that the options name up to the work folder.
///
/// `init` and `clone` make a repo of their own. With a variable for the folder, somebody has
/// already decided, such as Git itself for a hook.
const SCRIPT: &[u8] = br#"
[ -n "${GIT_DIR+set}" ] && exec "$git" "$@"
from=. next=
for word do
  case $next in
    folder) case $word in /*) from=$word ;; ?*) from=$from/$word ;; esac; next=; continue ;;
    value) next=; continue ;;
  esac
  case $word in
    -C) next=folder ;;
    -c | --attr-source | --config-env | --namespace | --work-tree) next=value ;;
    --git-dir | --git-dir=* | --bare | init | clone) exec "$git" "$@" ;;
    -*) ;;
    *) break ;;
  esac
done
from=$(CDPATH= cd -- "$from" 2>/dev/null && pwd -P) || exec "$git" "$@"
until [ "$from" = "$work" ]; do
  if [ -z "$from" ] || [ -e "$from/.git" ] || { [ -f "$from/HEAD" ] && [ -d "$from/objects" ]; }
  then exec "$git" "$@"; fi
  from=${from%/*}
done
GIT_DIR=$own GIT_WORK_TREE=$work exec "$git" "$@"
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
        for (name, path) in [("git", git), ("own", own), ("work", work)] {
            file.write_all(name.as_bytes())?;
            file.write_all(b"=")?;
            file.write_all(&quoted(path.as_os_str()))?;
            file.write_all(b"\n")?;
        }
        file.write_all(SCRIPT)?;
        Ok(Self {
            path: folder.path().canonicalize()?,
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
    use std::fs;
    use std::process::{Command, Output};

    use super::super::tests::fake::Fake;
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
        let bare = "git init -q --bare bare && cd bare && git rev-parse --absolute-git-dir";
        let shown = setting.says(work, bare);
        assert_eq!(PathBuf::from(shown), work.join("bare"));

        assert_eq!(setting.commits(&setting.fake.git), before);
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
