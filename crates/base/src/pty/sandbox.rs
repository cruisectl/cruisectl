//! Builds the sandbox with `bwrap`.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use super::filter::{self, UnixSockets};
use super::go_ahead::{GoAhead, WITH_FILTER, WITH_LIMIT};
use super::network::WayOut;
use super::places::{Places, SHORT_TEMP};
use super::{AgentHome, helper, own_sockets, seatbelt};
use crate::paths::find_bwrap;

/// The first version that has all the options we use, `--disable-userns` above all.
const NEEDED: (u32, u32) = (0, 8);
const BASH: &str = "/bin/bash";
/// How long it may take to try out the sandbox.
pub(super) const MOST_TIME: Duration = Duration::from_secs(10);
/// For each folder in memory, in bytes. Without a limit, one could fill half of
/// it, and all of them together everything.
const MEMORY: &str = "2147483648";
/// The programs of the system. Most of these are links into the first one.
pub(super) const SYSTEM: [&str; 6] = ["/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64"];
/// WSL shows the drivers of Windows there, with programs that Linux would hand to Windows.
pub const OF_WINDOWS: &str = "/usr/lib/wsl";
/// What programs need to know to start, to find servers and to trust them.
const SETTINGS: [&str; 27] = [
    "/etc/alternatives",
    "/etc/ca-certificates",
    "/etc/crypto-policies",
    "/etc/gai.conf",
    "/etc/group",
    "/etc/host.conf",
    "/etc/hosts",
    "/etc/inputrc",
    "/etc/ld.so.cache",
    "/etc/ld.so.conf",
    "/etc/ld.so.conf.d",
    "/etc/locale.conf",
    "/etc/localtime",
    "/etc/mime.types",
    "/etc/nsswitch.conf",
    "/etc/os-release",
    "/etc/passwd",
    "/etc/pki/ca-trust",
    "/etc/pki/tls/certs",
    "/etc/protocols",
    "/etc/resolv.conf",
    "/etc/services",
    "/etc/ssl/cert.pem",
    "/etc/ssl/certs",
    "/etc/ssl/openssl.cnf",
    "/etc/terminfo",
    "/etc/timezone",
];

/// How to start something in `bwrap`.
pub(super) struct Sandbox {
    bwrap: PathBuf,
    arguments: Vec<OsString>,
    /// What the program sees, besides the system.
    shown: Vec<PathBuf>,
    sockets: UnixSockets,
    /// Stays empty, although it lies in a folder of the system.
    hidden: PathBuf,
}

/// Whether every sandbox shows this path, which has to be one without links.
pub fn is_of_system(path: &Path) -> bool {
    SYSTEM.iter().any(|folder| path.starts_with(folder)) && !path.starts_with(OF_WINDOWS)
}

/// Why there is no sandbox if none is found.
pub(super) fn missing() -> String {
    if cfg!(target_os = "linux") {
        "bubblewrap isn't installed. Install the package bubblewrap.".into()
    } else {
        "agents are not available on this system yet, only on Linux and macOS.".into()
    }
}

/// Whether agents can run here. If not, it says why. This takes a moment, so it
/// may not be called where others wait.
pub fn sandbox_works() -> Result<(), String> {
    if cfg!(target_os = "macos") {
        return seatbelt::works();
    }
    let bwrap = find_bwrap().ok_or_else(missing)?;
    Sandbox::empty(&bwrap).try_out(Instant::now() + MOST_TIME)
}

/// Whether the folder of the program and its Git folder can be changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    /// Only the folder. So no commit is possible, and no other setting of Git.
    WriteFiles,
    Write,
}

impl Sandbox {
    pub fn for_agent(bwrap: &Path, places: &Places, access: Access) -> Self {
        let mut sandbox = Self::empty(bwrap);
        if let Some(home) = &places.home {
            sandbox.memory(home);
        }
        if let Some(home) = &places.agent_home {
            sandbox.show_home(home);
        }
        sandbox.open(places, access);
        sandbox
    }

    /// The terminal of whoever started us is out of reach then.
    pub fn without_terminal(&mut self) {
        self.add(["--new-session"]);
    }

    /// What isn't for all agents lies on top of the shared folder. Nothing that
    /// something is mounted on can be renamed or deleted in there.
    fn show_home(&mut self, home: &AgentHome) {
        let around = home.starts_in.as_deref().and_then(Path::parent);
        if let Some(around) = around {
            self.memory(around);
        }
        self.show("--bind", &home.folder, &home.folder);
        for (name, path) in &home.own {
            self.bind("--bind", path, &home.folder.join(name));
        }
        for (name, file) in &home.fixed {
            self.bind("--ro-bind", file, &home.folder.join(name));
        }
        for name in &home.empty {
            self.cover(&home.folder.join(name));
        }
        for path in &home.reads {
            self.show("--ro-bind", path, path);
        }
        for (place, file) in &home.elsewhere {
            self.bind("--ro-bind", file, place);
        }
        if let Some((around, empty)) = around.zip(home.starts_in.as_deref()) {
            self.add([OsStr::new("--dir"), empty.as_os_str()]);
            self.add([OsStr::new("--remount-ro"), around.as_os_str()]);
        }
    }

    /// Shows an empty folder there that can't be changed.
    fn cover(&mut self, path: &Path) {
        self.memory(path);
        self.add([OsStr::new("--remount-ro"), path.as_os_str()]);
    }

    pub fn for_question(bwrap: &Path, places: &Places, access: Access) -> Self {
        let mut sandbox = Self::empty(bwrap);
        sandbox.without_terminal();
        sandbox.open(places, access);
        sandbox.go_to(&places.folder);
        sandbox
    }

    /// The order counts: what comes later lies on top.
    fn open(&mut self, places: &Places, access: Access) {
        for path in &places.reads {
            self.show("--ro-bind", path, path);
        }
        let (how, how_git) = match access {
            Access::Read => ("--ro-bind", "--ro-bind"),
            Access::WriteFiles => ("--bind", "--ro-bind"),
            Access::Write => ("--bind", "--bind"),
        };
        self.show(how, &places.folder, &places.folder);
        if let Some(git) = &places.git {
            self.show(how_git, git, &places.folder.join(".git"));
        }
        // A folder that something is mounted on can't be renamed. Otherwise the
        // cover would move along, and leave its place free.
        for path in places.above_covered() {
            self.bind(how, path, path);
        }
        for path in &places.covered {
            self.cover(path);
        }
        if let Some(temp) = &places.temp {
            self.show("--bind", temp, temp);
            self.bind("--bind", temp, Path::new(SHORT_TEMP));
        }
    }

    pub fn go_to(&mut self, folder: &Path) {
        self.add([OsStr::new("--chdir"), folder.as_os_str()]);
    }

    /// Only the system, without any file of the user, and a network with nothing in
    /// it. For the only way out of that, see [`WayOut`].
    fn empty(bwrap: &Path) -> Self {
        let mut sandbox = Self {
            bwrap: bwrap.into(),
            arguments: Vec::new(),
            shown: Vec::new(),
            sockets: if own_sockets::are_possible() {
                UnixSockets::Open
            } else {
                UnixSockets::Closed
            },
            hidden: OF_WINDOWS.into(),
        };
        sandbox.add(["--unshare-user", "--unshare-pid", "--unshare-ipc"]);
        sandbox.add(["--unshare-uts", "--unshare-cgroup-try", "--unshare-net"]);
        // `bwrap` only leaves rights to root, so the second is for that case.
        sandbox.add(["--disable-userns", "--cap-drop", "ALL"]);
        sandbox.add(["--die-with-parent", "--seccomp", "3"]);
        for path in SYSTEM.iter().map(Path::new) {
            match fs::read_link(path) {
                Ok(target) => sandbox.link(&target, path),
                Err(_) if path.is_dir() => sandbox.bind("--ro-bind", path, path),
                Err(_) => {}
            }
        }
        for path in SETTINGS.iter().map(Path::new) {
            sandbox.add_setting(path);
        }
        sandbox.add(["--proc", "/proc", "--dev", "/dev"]);
        for path in ["/tmp", "/var/tmp", "/dev/shm"] {
            sandbox.memory(Path::new(path));
        }
        sandbox
    }

    /// An empty folder that is gone at the end.
    fn memory(&mut self, path: &Path) {
        self.add(["--size", MEMORY, "--tmpfs"]);
        self.add([path]);
    }

    fn add_setting(&mut self, path: &Path) {
        let Ok(real) = path.canonicalize() else {
            return;
        };
        let is_link = fs::symlink_metadata(path).is_ok_and(|data| data.is_symlink());
        // Some programs read the name of the time zone from the link.
        if is_link && real.starts_with("/usr") {
            self.link(&real, path);
        } else {
            self.bind("--ro-bind", &real, path);
        }
    }

    fn add<T: Into<OsString>, const N: usize>(&mut self, arguments: [T; N]) {
        self.arguments.extend(arguments.map(Into::into));
    }

    fn link(&mut self, target: &Path, path: &Path) {
        self.add([
            OsStr::new("--symlink"),
            target.as_os_str(),
            path.as_os_str(),
        ]);
    }

    fn bind(&mut self, how: &str, from: &Path, to: &Path) {
        self.add([OsStr::new(how), from.as_os_str(), to.as_os_str()]);
    }

    fn show(&mut self, how: &str, from: &Path, to: &Path) {
        self.bind(how, from, to);
        self.shown.extend([from.into(), to.into()]);
    }

    /// Adds the program itself, and says under which path it is there. Nothing
    /// next to it is shown.
    pub fn show_program(&mut self, file: &Path) -> PathBuf {
        if self.sees(file) {
            return file.into();
        }
        let real = file.canonicalize().unwrap_or_else(|_| file.into());
        if self.holds(&real) {
            return real;
        }
        // A link that is there already can't be replaced, but it can be left out.
        let place = if self.holds(file) { &real } else { file };
        self.show("--ro-bind", &real, place);
        place.into()
    }

    /// Whether this file is there for the program, also if a link leads to it.
    pub fn sees(&self, file: &Path) -> bool {
        let is_there = |real: PathBuf| self.holds(file) && self.holds(&real);
        file.canonicalize().is_ok_and(is_there)
    }

    fn holds(&self, file: &Path) -> bool {
        let is_shown = || self.shown.iter().any(|path| file.starts_with(path));
        !file.starts_with(&self.hidden) && (is_of_system(file) || is_shown())
    }

    /// Whether programs can have Unix sockets of their own.
    pub fn has_sockets(&self) -> bool {
        self.sockets == UnixSockets::Open
    }

    /// The program to start, with the arguments before the real program. That one
    /// only starts once it gets this go-ahead.
    pub fn command(&self, go_ahead: &GoAhead) -> Result<(PathBuf, Vec<OsString>), String> {
        if !Path::new(BASH).is_file() {
            return Err(format!("{BASH} is missing. Install the package bash."));
        }
        let filter = filter::filter(self.sockets).map_err(|error| format!("{}.", error.kind()))?;
        let unknown = "sockets and keyrings can't be closed on this kind of processor.";
        let filter = filter.ok_or(unknown)?;
        let mut all: Vec<OsString> = ["-c", WITH_FILTER, "bash"].map(Into::into).into();
        all.push(filter.into());
        all.extend(go_ahead.paths().map(Into::into));
        let way_out = go_ahead.way_out.as_ref();
        all.push(if way_out.is_some() || self.has_sockets() {
            // This path still works if the file was replaced by a newer one.
            format!("/proc/{}/exe", std::process::id()).into()
        } else {
            OsString::new()
        });
        all.push(way_out.map(WayOut::input).unwrap_or_default().into());
        all.push(self.bwrap.clone().into());
        all.extend(self.arguments.iter().cloned());
        // On top of all that is shown, since a folder of the user's choice can be around it.
        if self.hidden.is_dir() {
            all.extend(["--size", MEMORY, "--tmpfs"].map(OsString::from));
            all.extend([self.hidden.clone().into(), "--remount-ro".into()]);
            all.push(self.hidden.clone().into());
        }
        // Now that everything has its place. The devices still work.
        let last = ["--remount-ro", "/dev", "--remount-ro", "/", "--"];
        all.extend(last.map(OsString::from));
        if self.has_sockets() {
            all.extend(own_sockets::before());
        }
        all.extend([BASH, "-c", WITH_LIMIT, "bash"].map(OsString::from));
        let helper = way_out.map(WayOut::command).unwrap_or_default();
        all.push(helper.len().to_string().into());
        all.extend(helper);
        Ok((BASH.into(), all))
    }

    /// Starts nothing in it, to see whether everything can be set up. Later, an
    /// error would only show up as text in the terminal.
    pub fn try_out(&mut self, deadline: Instant) -> Result<(), String> {
        self.check_version(deadline)?;
        let tried = self.start_nothing(deadline);
        let Some(why) = tried.as_ref().err().filter(|_| self.has_sockets()) else {
            return tried;
        };
        // This program may not run in there, for example if its libraries lie elsewhere.
        // Without Unix sockets, nothing in there needs it.
        self.sockets = UnixSockets::Closed;
        self.start_nothing(deadline)?;
        tracing::warn!("a sandbox got no Unix sockets: {why}");
        Ok(())
    }

    fn start_nothing(&self, deadline: Instant) -> Result<(), String> {
        let said = self.run_script(":", deadline)?;
        if said.status.success() {
            return Ok(());
        }
        let line = said.text[1].lines().rfind(|line| !line.trim().is_empty());
        let line = line.unwrap_or("bwrap failed without a reason");
        let line = line.chars().filter(|c| !c.is_control()).take(300);
        Err(line.collect())
    }

    /// Only for scripts of ours, since nothing limits what they do.
    fn run_script(&self, script: &str, deadline: Instant) -> Result<helper::Said, String> {
        let failed = |error: io::Error| format!("{}.", error.kind());
        let go_ahead = GoAhead::new(None).map_err(failed)?;
        let (file, arguments) = self.command(&go_ahead)?;
        go_ahead.give_to_harmless(deadline).map_err(failed)?;
        let mut command = bare(&file);
        command.args(arguments).args(["/bin/sh", "-c", script]);
        run(command, deadline)
    }

    /// One that doesn't say its version is only tried out.
    fn check_version(&self, deadline: Instant) -> Result<(), String> {
        let mut command = bare(&self.bwrap);
        command.arg("--version");
        let said = run(command, deadline)?;
        match version(&said.text[0]) {
            Some(found) if found < NEEDED => Err(format!(
                "it needs bubblewrap {}.{} or newer, and this is {}.{}. Update the package bubblewrap.",
                NEEDED.0, NEEDED.1, found.0, found.1
            )),
            _ => Ok(()),
        }
    }
}

fn bare(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.env_clear().env("PATH", "/usr/bin:/bin");
    command.env("LC_ALL", "C");
    command
}

fn run(command: Command, deadline: Instant) -> Result<helper::Said, String> {
    helper::run(command, deadline).map_err(|error| match error.kind() {
        ErrorKind::TimedOut => "bwrap took too long and was stopped.".into(),
        kind => format!("bwrap can't be run: {kind}."),
    })
}

/// The first two numbers.
fn version(text: &str) -> Option<(u32, u32)> {
    let mut numbers = text.split_whitespace().last()?.split('.');
    let mut next = || numbers.next()?.parse().ok();
    Some((next()?, next()?))
}

#[cfg(test)]
mod tests {
    use super::super::tests::fake::has_sandbox;
    use super::*;

    /// Another folder stands in for that of Windows, which only WSL has.
    #[test]
    fn the_drivers_of_windows_are_hidden() {
        if !has_sandbox() {
            return;
        }
        let bwrap = find_bwrap().expect("bwrap");
        let mut sandbox = Sandbox::empty(&bwrap);
        assert_eq!(sandbox.hidden, Path::new("/usr/lib/wsl"));
        assert!(!is_of_system(&sandbox.hidden.join("drivers/one.exe")));
        // The user can name a folder around it for the agents.
        sandbox.show("--ro-bind", Path::new("/usr"), Path::new("/usr"));
        sandbox.hidden = "/usr/share".into();
        assert!(!sandbox.sees(Path::new("/usr/share")));

        let script = "ls -A /usr/share; echo x >/usr/share/new && echo changed; ls -d /usr/bin";
        let said = sandbox.run_script(script, Instant::now() + MOST_TIME);

        assert_eq!(said.expect("should run").text[0], "/usr/bin\n");
    }

    #[test]
    fn a_computer_without_windows_has_nothing_to_hide() {
        let mut sandbox = Sandbox::empty(Path::new("/usr/bin/bwrap"));
        sandbox.hidden = "/usr/made-up".into();
        let (_, arguments) = sandbox
            .command(&GoAhead::new(None).expect("files"))
            .expect("words");
        assert!(!arguments.contains(&"/usr/made-up".into()), "{arguments:?}");
    }
}
