//! What a program gets to see of the user's environment: only what is named here.

use std::ffi::{OsStr, OsString};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use super::Program;

/// Where things are, the language, and the way to the network.
const COMMON: [&str; 27] = [
    "HOME",
    "USER",
    "LOGNAME",
    "PATH",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TZ",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
    "XDG_CACHE_HOME",
    "XDG_RUNTIME_DIR",
    // The way to the keyring, where programs keep their logins.
    "DBUS_SESSION_BUS_ADDRESS",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
    "NODE_USE_SYSTEM_CA",
    "TMPDIR",
];

/// The start of names that change how a program or its helpers run, whichever it is.
const NEVER: [&str; 9] = [
    "CRUISECTL_",
    "BASH_",
    "BUN_",
    "DYLD_",
    "ENV",
    "GIT_",
    "LD_",
    "NODE_",
    "OTEL_",
];

/// Whether the user may choose to pass this variable on. Our own tokens never
/// are, and neither is a command that would be run.
pub(super) fn may_pass(name: &str) -> bool {
    let name = name.to_uppercase();
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let starts = |list: &[&str]| list.iter().any(|start| name.starts_with(start));
    let mut all = Program::ALL.into_iter().map(Program::about);
    let is_login = all.clone().any(|program| starts(program.logins));
    let is_safe = is_login || !(starts(&NEVER) || all.any(|program| starts(program.never)));
    !name.is_empty() && name.chars().all(is_name) && is_safe && !name.ends_with("_COMMAND")
}

/// The variables of the user, by name.
#[derive(Clone, Default)]
pub struct Environment(Vec<(OsString, OsString)>);

impl Environment {
    pub fn of_this_process() -> Self {
        std::env::vars_os().collect()
    }

    pub(super) fn get(&self, name: &str) -> Option<&OsStr> {
        let mut all = self.0.iter();
        all.find(|(key, _)| key == name)
            .map(|(_, value)| value.as_os_str())
    }

    /// The folder that a variable names, or else this one in the home folder.
    pub(crate) fn folder(&self, variable: &str, or: &str) -> PathBuf {
        let path = |name| self.get(name).map(PathBuf::from);
        let named = path(variable).filter(|path| path.is_absolute());
        named.unwrap_or_else(|| path("HOME").unwrap_or_default().join(or))
    }

    /// What the program gets. `more` are names that the user agreed to.
    pub(super) fn passed(&self, program: Program, more: &[String]) -> Vec<(OsString, OsString)> {
        let names = COMMON.iter().chain(program.about().own).copied();
        let names = names.chain(more.iter().map(String::as_str));
        let values = names.filter_map(|name| Some((name.into(), self.get(name)?.into())));
        values.collect()
    }

    /// So that no proxy gets what goes to an address of this computer.
    pub(super) fn no_proxy_here(&self) -> Vec<(&'static str, OsString)> {
        // A program looks at one of them, and nobody knows at which one.
        let known = ["no_proxy", "NO_PROXY"].map(|name| self.get(name).unwrap_or_default());
        let mut all: OsString = "127.0.0.1,localhost".into();
        for value in known.into_iter().filter(|value| !value.is_empty()) {
            all.push(",");
            all.push(value);
        }
        vec![("no_proxy", all.clone()), ("NO_PROXY", all)]
    }

    /// What is set and would change the login or the safeguards of the program.
    pub(super) fn left_out(&self, program: Program, passed: &[String]) -> Vec<&'static str> {
        let is_set = |name: &str| self.get(name).is_some_and(|value| !value.is_empty());
        let is_passed = |name: &str| passed.iter().any(|other| other == name);
        let names = program.about().risky.iter().copied();
        names
            .filter(|name| is_set(name) && !is_passed(name))
            .collect()
    }

    pub(super) fn has_proxy(&self) -> bool {
        let names = [
            "http_proxy",
            "HTTP_PROXY",
            "all_proxy",
            "ALL_PROXY",
            "https_proxy",
            "HTTPS_PROXY",
        ];
        let mut values = names.iter().filter_map(|name| self.get(name));
        values.any(|value| !value.is_empty())
    }

    /// The full path of the program with this command. Relative folders in `PATH` don't count.
    pub(crate) fn find(&self, command: &str) -> Option<PathBuf> {
        let folders = std::env::split_paths(self.get("PATH")?);
        let files = folders.map(|folder| folder.join(command));
        let mut files = files.filter(|file| file.is_absolute());
        files.find(|file| {
            let metadata = file.metadata();
            metadata.is_ok_and(|data| data.is_file() && data.permissions().mode() & 0o111 != 0)
        })
    }
}

impl FromIterator<(OsString, OsString)> for Environment {
    fn from_iter<T: IntoIterator<Item = (OsString, OsString)>>(variables: T) -> Self {
        Self(variables.into_iter().collect())
    }
}

/// Which programs are there to connect to.
#[derive(Debug, PartialEq, Eq)]
pub struct Installed {
    pub gh: bool,
    pub programs: Vec<Program>,
}

impl Installed {
    /// Only looks for their files. It starts none.
    pub fn look(environment: &Environment) -> Self {
        let is_there = |program: &Program| environment.find(program.command()).is_some();
        Self {
            gh: environment.find("gh").is_some(),
            programs: Program::ALL.into_iter().filter(is_there).collect(),
        }
    }
}

/// Tells the user which login is used, if they may expect another one.
pub fn note(program: Program, left_out: &[&'static str]) -> Option<String> {
    if left_out.is_empty() {
        return None;
    }
    let name = program.name();
    let variables = left_out.join(", ");
    Some(format!(
        "{name} only uses its own login. cruisectl doesn't hand on what you set in {variables}."
    ))
}
