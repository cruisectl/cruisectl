//! The rules for the sandbox of macOS, for its own `sandbox-exec`.
//!
//! `bwrap` builds another tree of folders, in which the rest isn't there. Here, a
//! program sees the real one, and gets an error for all that no rule allows. The system
//! follows links first and then compares the path, and the last rule that fits counts.
//! Nothing can be shown at another place, so the Git folder of an agent can't lie on top
//! of the one of the user: that one is closed, and the program has to be told where its
//! own is.
//!
//! What a program starts gets the same rules and can't lose them. But it has no numbers
//! of processes and no network of its own: other programs of the user reach its servers,
//! and nothing here ends what it leaves behind or limits its memory.
//!
//! Apple doesn't describe these rules, and a new macOS can change what they mean. So the
//! tests that try to break out count for more than the text.

use std::ffi::OsString;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::home::AgentHome;
use super::places::Places;
use super::sandbox::Access;

pub(super) const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// Leads to the tools for developers that the user has chosen. The Git and the compiler of
/// the system only start those.
const XCODE_LINK: &str = "/private/var/db/xcode_select_link";

/// What every program gets: the system, and nothing of the user.
///
/// - `sysctl-read` names single values. Others tell the arguments and variables of all
///   programs of the user, which can hold tokens (`kern.procargs2`), or which ones run.
///   `sysctl.name` and `sysctl.oidfmt` only tell how a value is called and printed.
/// - What the second line closes stays open without it, also the paths and open files of
///   all programs, the serial number of the computer and the names of its devices.
/// - Which numbers of programs are in use is no secret: a signal to one tells it too, even if
///   it is refused.
/// - The Git and the compiler of the system only start if somebody has agreed to the license
///   of Xcode, which is noted in its settings for all users.
/// - Everything on the disk is a second time in `/System/Volumes/Data`.
/// - Homebrew keeps settings and databases in `etc` and `var`, and OpenSSL a folder for
///   private keys beside its certificates.
/// - Without the condition for terminals, those in the other windows of the user could be
///   read and written.
const FOR_ALL: &str = r#"(version 1)
(deny default)
(allow process-exec process-fork)
(deny darwin-notification-post file-ioctl iokit-get-properties process-info* socket-ioctl)
(deny mach-lookup (xpc-service-name-prefix ""))
(allow process-info-listpids)
(allow signal process-info* mach-priv-task-port (target same-sandbox))
(allow sysctl-read
  (sysctl-name-prefix "hw.") (sysctl-name-prefix "machdep.cpu.")
  (sysctl-name-prefix "sysctl.name") (sysctl-name-prefix "sysctl.oidfmt.")
  (sysctl-name "kern.argmax") (sysctl-name "kern.boottime") (sysctl-name "kern.hostname")
  (sysctl-name "kern.iossupportversion")
  (sysctl-name "kern.maxfiles") (sysctl-name "kern.maxfilesperproc")
  (sysctl-name "kern.maxproc") (sysctl-name "kern.maxprocperuid") (sysctl-name "kern.ngroups")
  (sysctl-name "kern.osproductversion") (sysctl-name "kern.osrelease")
  (sysctl-name "kern.ostype") (sysctl-name "kern.osvariant_status")
  (sysctl-name "kern.osversion") (sysctl-name "kern.secure_kernel")
  (sysctl-name "kern.usrstack64") (sysctl-name "kern.version")
  (sysctl-name "kern.willshutdown") (sysctl-name "machdep.ptrauth_enabled")
  (sysctl-name "security.mac.lockdown_mode_state") (sysctl-name "sysctl.proc_cputype")
  (sysctl-name "sysctl.proc_translated") (sysctl-name "vm.loadavg"))
(allow mach-lookup
  (global-name "com.apple.system.logger")
  (global-name "com.apple.system.notification_center")
  (global-name "com.apple.system.opendirectoryd.libinfo"))
(allow file-read*
  (literal "/")
  (subpath "/usr") (subpath "/bin") (subpath "/sbin") (subpath "/System")
  (subpath "/Library/Apple") (subpath "/Library/Developer")
  (subpath "/opt/homebrew")
  (literal "/private/etc/hosts") (literal "/private/etc/localtime")
  (literal "/private/etc/passwd") (literal "/private/etc/shells")
  (literal "/private/etc/ssl/cert.pem") (subpath "/private/etc/ssl/certs")
  (literal "/private/etc/ssl/openssl.cnf")
  (subpath "/private/var/db/dyld") (subpath "/private/var/db/timezone")
  (literal "/private/var/db/xcode_select_link")
  (literal "/Library/Preferences/com.apple.dt.Xcode.plist")
  (literal "/private/var/select/developer_dir") (literal "/private/var/select/sh")
  (literal "/dev") (literal "/dev/autofs_nowait") (literal "/dev/dtracehelper") (literal "/dev/null")
  (literal "/dev/random") (literal "/dev/tty") (literal "/dev/urandom") (literal "/dev/zero"))
(deny file-read*
  (subpath "/System/Volumes/Data")
  (subpath "/opt/homebrew/etc") (subpath "/opt/homebrew/var")
  (subpath "/usr/local/etc") (subpath "/usr/local/var"))
(allow file-read*
  (literal "/opt/homebrew/etc/ca-certificates/cert.pem")
  (literal "/usr/local/etc/ca-certificates/cert.pem")
  (regex #"^/(opt/homebrew|usr/local)/etc/openssl@[0-9.]+/(cert\.pem|openssl\.cnf|certs|certs/.*)$"))
(allow ipc-posix-shm-read-data (ipc-posix-name "apple.shm.notification_center"))
(allow file-read-metadata
  (literal "/Library") (literal "/etc") (literal "/private/etc") (literal "/private/var")
  (literal "/tmp") (literal "/var"))
(allow file-write-data file-ioctl
  (literal "/dev/dtracehelper") (literal "/dev/null") (literal "/dev/tty") (literal "/dev/zero"))
(allow pseudo-tty)
(allow file-read* file-write* file-ioctl
  (literal "/dev/ptmx")
  (require-all (regex #"^/dev/ttys[0-9]+$") (extension "com.apple.sandbox.pty")))
"#;

/// The name of the terminal of a program in its rules.
const TERMINAL: &str = "TERMINAL";

/// What comes before the other arguments, once the path of the terminal is known.
pub(super) fn own_terminal(path: &str) -> [OsString; 2] {
    ["-D".into(), format!("{TERMINAL}={path}").into()]
}

/// Where [`FOR_ALL`] lets programs be read, and where not.
const SYSTEM: [&str; 7] = [
    "/usr",
    "/bin",
    "/sbin",
    "/System",
    "/Library/Apple",
    "/Library/Developer",
    "/opt/homebrew",
];
const NOT_SYSTEM: [&str; 5] = [
    "/System/Volumes/Data",
    "/opt/homebrew/etc",
    "/opt/homebrew/var",
    "/usr/local/etc",
    "/usr/local/var",
];

/// Whether macOS takes our rules. If not, it says why.
pub(super) fn works() -> Result<(), String> {
    let mut command = Command::new(SANDBOX_EXEC);
    command.args(["-p", FOR_ALL, "/usr/bin/true"]).env_clear();
    let output = command.stdin(Stdio::null()).output();
    let output = output.map_err(|error| format!("{SANDBOX_EXEC}: {}.", error.kind()))?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let line = said.lines().rfind(|line| !line.trim().is_empty());
    let line = line.unwrap_or("sandbox-exec failed without a reason");
    Err(line.chars().filter(|c| !c.is_control()).take(300).collect())
}

/// This command for a shell of the user, but the keychain refuses it. A program that would keep
/// a login there can then put it into a file instead, which its agents can have a copy of.
///
/// macOS takes a keychain that can't be reached for one that is missing. Whoever then adds
/// something to the usual one makes it ask the user to reset that. So `authd`, which asks, is
/// closed too. The tool `security` has to stay open: Claude Code only takes the file if that
/// runs and fails, and else loses the login without a word.
pub fn without_keychain(command: &str) -> String {
    format!(
        "{SANDBOX_EXEC} -p '(version 1)(allow default)(deny mach-lookup \
         (global-name \"com.apple.SecurityServer\") \
         (global-name-prefix \"com.apple.securityd\") \
         (global-name \"com.apple.authd\"))' {command}"
    )
}

/// The rules for one program. Paths are never part of the text, where a sign in a name
/// could end a word and add a rule.
pub(super) struct Rules {
    text: String,
    /// What can be read besides the system.
    shown: Vec<PathBuf>,
    paths: Vec<PathBuf>,
}

impl Rules {
    /// `programs` are the real paths of what is started, and `proxy` is the port of the
    /// way to the internet. The home of an agent has to be laid out already.
    pub fn new(
        places: &Places,
        access: Access,
        programs: &[&Path],
        proxy: Option<u16>,
    ) -> Result<Self, String> {
        let mut rules = Self {
            text: FOR_ALL.into(),
            shown: Vec::new(),
            paths: Vec::new(),
        };
        for program in programs {
            rules.read(program, "literal");
        }
        if let Some(app) = xcode(Path::new(XCODE_LINK)) {
            rules.read(&app, "subpath");
        }
        for path in &places.reads {
            rules.read(path, "subpath");
        }
        let folder = &places.folder;
        rules.open(folder, access != Access::Read);
        if let Some(git) = &places.git {
            rules.open(git, access == Access::Write);
        }
        if let Some(temp) = &places.temp {
            rules.open(temp, true);
            rules.own_sockets(temp);
        }
        if let Some(home) = &places.agent_home {
            rules.open_home(home)?;
        }
        if let Some(port) = proxy {
            rules.open_port(port);
        }
        // A rule is about a path. So whoever could move a folder with a closed one in it
        // would get to see that under its new path.
        for path in places.above_covered() {
            rules.keep_in_place(path);
        }
        let opened = [Some(folder), places.git.as_ref(), places.temp.as_ref()];
        for path in opened.into_iter().flatten() {
            rules.keep_in_place(path);
        }
        // The Git folder of the user, with their settings and hooks.
        let git = folder.join(".git");
        if places.git.is_some() {
            keep_real(&git)?;
        }
        rules.close(&git);
        if places.git.is_some() {
            // Only that it is there. Without it, Claude Code thinks that this is no repo, and
            // takes what the user keeps in their home for a part of it.
            rules.about(&git, "(allow file-read-metadata (literal {}))");
        }
        for path in &places.covered {
            keep_real(path)?;
            rules.close(path);
        }
        Ok(rules)
    }

    /// Lets the program reach whatever is at this port of this computer.
    pub fn open_port(&mut self, port: u16) {
        self.line(&format!(
            "(allow network-outbound (remote tcp \"localhost:{port}\"))"
        ));
    }

    /// Lets the program start servers on localhost, and reach all that are there.
    ///
    /// macOS only looks at the address of a server when it starts to listen. For it, `localhost`
    /// also means all addresses at once and the one in the local network, and it takes no
    /// number instead. So other computers can reach a server that listens there. A rule about
    /// who asks (`remote`) either closes all servers or changes nothing.
    pub fn open_localhost(&mut self) {
        self.line("(allow network-bind network-inbound (local ip \"localhost:*\"))");
        self.line("(allow network-outbound (remote ip \"localhost:*\"))");
    }

    /// Lets the program use the terminal that it runs in, which [`own_terminal`] names later.
    pub fn open_own_terminal(&mut self) {
        let rule =
            format!("(allow file-read* file-write* file-ioctl (literal (param \"{TERMINAL}\")))");
        self.line(&rule);
    }

    /// Whether this file can be read, which counts for where links lead to.
    pub fn sees(&self, file: &Path) -> bool {
        let is_in = |file: &Path, all: &[&str]| all.iter().any(|path| file.starts_with(path));
        file.canonicalize().is_ok_and(|real| {
            is_in(&real, &SYSTEM) && !is_in(&real, &NOT_SYSTEM)
                || self.shown.iter().any(|path| real.starts_with(path))
        })
    }

    /// What comes before the program and its arguments.
    pub fn arguments(&self) -> Vec<OsString> {
        let mut all: Vec<OsString> = vec!["-p".into(), self.text.clone().into()];
        for (index, path) in self.paths.iter().enumerate() {
            let mut value = OsString::from(format!("{}=", name(index)));
            value.push(path);
            all.extend(["-D".into(), value]);
        }
        all
    }

    fn line(&mut self, rule: &str) {
        self.text.push_str(rule);
        self.text.push('\n');
    }

    /// Adds a rule about this path, which is `{}` in it.
    fn about(&mut self, path: &Path, rule: &str) {
        let known = self.paths.iter().position(|known| known == path);
        let index = known.unwrap_or_else(|| {
            self.paths.push(path.into());
            self.paths.len() - 1
        });
        let mut path = String::new();
        let _ = write!(path, "(param \"{}\")", name(index));
        self.line(&rule.replace("{}", &path));
    }

    /// Programs ask what the folders above a file are, but may not see what else is in them.
    fn read(&mut self, path: &Path, kind: &str) {
        self.shown.push(path.into());
        self.about(path, "(allow file-read-metadata (path-ancestors {}))");
        self.about(path, &format!("(allow file-read* ({kind} {{}}))"));
    }

    fn open(&mut self, path: &Path, can_write: bool) {
        self.read(path, "subpath");
        if can_write {
            self.about(path, "(allow file-write* (subpath {}))");
        }
    }

    /// What this agent has for itself lies elsewhere, and links in the home lead there.
    fn open_home(&mut self, home: &AgentHome) -> Result<(), String> {
        for path in &home.reads {
            // The sandbox compares the path that a link leads to.
            let real = path.canonicalize();
            let real = real.map_err(|error| format!("a file can't be read: {}.", error.kind()))?;
            self.read(&real, "subpath");
        }
        for path in home.written() {
            self.open(path, true);
            self.keep_in_place(path);
        }
        let fixed = home.fixed.iter().map(|(name, _)| name);
        for name in home.empty.iter().chain(fixed) {
            let path = home.folder.join(name);
            keep_real(&path)?;
            self.about(&path, "(deny file-write* file-write-unlink (subpath {}))");
        }
        Ok(())
    }

    /// Lets the program read this folder.
    pub fn show(&mut self, folder: &Path) {
        self.read(folder, "subpath");
    }

    fn own_sockets(&mut self, path: &Path) {
        self.line("(allow system-socket (socket-domain AF_UNIX))");
        self.about(
            path,
            "(allow network-bind network-inbound (local unix-socket (subpath {})))",
        );
        self.about(
            path,
            "(allow network-outbound (remote unix-socket (subpath {})))",
        );
    }

    fn keep_in_place(&mut self, path: &Path) {
        self.about(path, "(deny file-write-unlink (literal {}))");
    }

    /// A rule about `file-read*` wins against one about `file*`, wherever they stand. So
    /// this has to name all that others allow.
    fn close(&mut self, path: &Path) {
        self.about(
            path,
            "(deny file* file-ioctl file-read* file-read-metadata file-write* file-write-data \
             (subpath {}))",
        );
    }
}

/// Whether the path is what the disk calls it. Most disks of a Mac take `Lib` for `lib`, but
/// a rule with the wrong one closes nothing.
fn keep_real(path: &Path) -> Result<(), String> {
    let shown = path.display();
    match path.canonicalize() {
        Ok(real) if real == path => Ok(()),
        Ok(real) => Err(format!("{shown} is really {}.", real.display())),
        Err(error) => Err(format!("{shown} can't be closed: {}.", error.kind())),
    }
}

fn name(index: usize) -> String {
    format!("PATH_{index}")
}

/// The app with these tools. Without one, they are in `/Library/Developer`, which everybody
/// can read. Any other place could be a folder of the user.
fn xcode(link: &Path) -> Option<PathBuf> {
    app_of(&link.canonicalize().ok()?)
}

pub(super) fn app_of(tools: &Path) -> Option<PathBuf> {
    let is_app = |path: &&Path| {
        path.parent() == Some(Path::new("/Applications"))
            && path.extension().is_some_and(|extension| extension == "app")
    };
    tools.ancestors().find(is_app).map(Path::to_path_buf)
}
