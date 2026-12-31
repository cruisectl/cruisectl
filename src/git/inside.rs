//! Runs Git so that it sees the Git folder of one agent and nothing else of the
//! user.
//!
//! An agent can put links into its Git folder. Out here they could lead to
//! other repos; in the sandbox they lead nowhere.

use std::ffi::{OsStr, OsString};
use std::fmt::{Debug, Write};
use std::fs;
use std::path::{Path, PathBuf};

use tokio::process::Command;

use crate::paths::find_bwrap;

/// The programs of the system and what they need. Nix keeps all in the last.
const SYSTEM: [&str; 8] = [
    "/usr",
    "/bin",
    "/sbin",
    "/lib",
    "/lib32",
    "/lib64",
    "/etc/ld.so.cache",
    "/nix/store",
];

/// An agent can write a small file that takes all memory to read. This is 4 GB,
/// and it doesn't count the files that Git opens.
const WITH_LIMIT: &str = r#"ulimit -d 4194304 2>/dev/null; exec "$0" "$@""#;

/// What a command sees, besides the programs of the system. It can't change
/// any of it.
#[derive(Clone, Debug, Default)]
pub(super) struct View {
    /// The command starts in this one.
    pub folder: PathBuf,
    pub others: Vec<PathBuf>,
}

pub(super) trait Inside: Debug + Send + Sync {
    /// The program without its arguments, which the caller adds.
    fn command(&self, program: &Path, view: &View) -> Command;
}

#[derive(Debug)]
pub(super) struct Bubblewrap {
    bwrap: PathBuf,
    /// Parts of Git that are not with the programs of the system.
    git: Vec<PathBuf>,
}

impl Bubblewrap {
    /// `None` if it isn't installed. Whether it works is only known after a try.
    pub fn find(git: Vec<PathBuf>) -> Option<Self> {
        let bwrap = find_bwrap()?;
        let is_apart = |path: &PathBuf| !path.starts_with("/usr");
        Some(Self {
            bwrap,
            git: git.into_iter().filter(is_apart).collect(),
        })
    }
}

impl Inside for Bubblewrap {
    fn command(&self, program: &Path, view: &View) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", WITH_LIMIT]).arg(&self.bwrap);
        command.current_dir("/");
        command.args(["--unshare-all", "--die-with-parent", "--new-session"]);
        command.args(["--cap-drop", "ALL"]);
        for path in SYSTEM.iter().map(Path::new) {
            match fs::read_link(path) {
                Ok(target) => add(&mut command, "--symlink", &target, path),
                Err(_) => add(&mut command, "--ro-bind-try", path, path),
            }
        }
        command.args(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]);
        let shown = self.git.iter().chain(&view.others);
        for path in shown.chain([&view.folder]) {
            add(&mut command, "--ro-bind", path, path);
        }
        command.arg("--chdir").arg(&view.folder);
        command.args(["--remount-ro", "/", "--"]).arg(program);
        command
    }
}

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// What every Git gets on macOS: the programs of the system, and nothing of the user.
///
/// What the two lines after the first close would stay open without them. Everything on the disk
/// is a second time in `/System/Volumes/Data`. `sysctl-read` names what tells nothing about other
/// programs.
const RULES: &str = r#"(version 1)
(deny default)
(deny darwin-notification-post file-ioctl iokit-get-properties process-info* socket-ioctl)
(deny mach-lookup (xpc-service-name-prefix ""))
(allow process-exec process-fork)
(allow signal process-info* (target same-sandbox))
(allow sysctl-read
  (sysctl-name-prefix "hw.") (sysctl-name "kern.argmax") (sysctl-name "kern.osproductversion")
  (sysctl-name "kern.osrelease") (sysctl-name "kern.ostype") (sysctl-name "kern.osversion"))
(allow file-read*
  (literal "/") (subpath "/usr") (subpath "/bin") (subpath "/sbin") (subpath "/System")
  (subpath "/Library/Apple") (subpath "/private/var/db/dyld")
  (subpath "/opt/homebrew/Cellar") (subpath "/opt/homebrew/lib") (subpath "/opt/homebrew/opt")
  (literal "/dev/null") (literal "/dev/random") (literal "/dev/urandom") (literal "/dev/zero"))
(deny file-read*
  (subpath "/System/Volumes/Data") (subpath "/usr/local/etc") (subpath "/usr/local/var"))
(allow file-read-metadata
  (literal "/etc") (literal "/private/etc") (literal "/private/var") (literal "/tmp")
  (literal "/var"))
(allow file-write-data (literal "/dev/null"))
"#;

/// The sandbox of macOS. There, nothing enforces the limit for the memory.
#[derive(Debug)]
pub(super) struct Seatbelt {
    /// The folder with the programs of Git.
    programs: PathBuf,
}

impl Seatbelt {
    /// `None` if this isn't macOS. `programs` is what Git says about itself.
    pub fn find(programs: &Path) -> Option<Self> {
        let programs = programs.canonicalize().ok()?;
        let is_there = Path::new(SANDBOX_EXEC).is_file();
        is_there.then_some(Self { programs })
    }
}

impl Inside for Seatbelt {
    fn command(&self, program: &Path, view: &View) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", WITH_LIMIT, SANDBOX_EXEC]);
        command.current_dir(&view.folder);
        // The one in `/usr/bin` only looks for the tools of the developer and starts this one.
        let own = self.programs.join("git");
        let program = if own.is_file() { &own } else { program };
        let shown = [self.programs.as_path(), program, &view.folder];
        let shown = shown
            .into_iter()
            .chain(view.others.iter().map(PathBuf::as_path));
        command.args(rules(shown)).arg(program);
        command
    }
}

/// The rules, with these paths open to be read. The system compares real paths. They are no part
/// of the text, where a sign in a name could end a word and add a rule.
fn rules<'a>(shown: impl Iterator<Item = &'a Path>) -> Vec<OsString> {
    let mut text = RULES.to_string();
    let mut values = Vec::new();
    for (index, path) in shown.enumerate() {
        let name = format!("(param \"PATH_{index}\")");
        // Git asks what the folders above are, but may not see what else is in them.
        let _ = writeln!(text, "(allow file-read-metadata (path-ancestors {name}))");
        let _ = writeln!(text, "(allow file-read* (subpath {name}))");
        let mut value = OsString::from(format!("PATH_{index}="));
        value.push(path.canonicalize().unwrap_or_else(|_| path.into()));
        values.extend(["-D".into(), value]);
    }
    [vec!["-p".into(), text.into()], values].concat()
}

fn add(command: &mut Command, how: &str, from: &Path, to: &Path) {
    command.args([OsStr::new(how), from.as_os_str(), to.as_os_str()]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_path_gets_into_the_text_of_the_rules() {
        let odd = Path::new("/a\")) (allow default) (");

        let words = rules([odd].into_iter());

        let [flag, text, define, value] = &words[..] else {
            panic!("{words:?}");
        };
        assert_eq!((flag, define), (&"-p".into(), &"-D".into()));
        assert!(
            !text
                .to_str()
                .is_some_and(|text| text.contains("default) ("))
        );
        assert_eq!(*value, *format!("PATH_0={}", odd.display()));
    }
}
