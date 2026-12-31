//! Puts the sandbox of macOS around a program, with a way out and a holder.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::StartError;
use super::holder::Hold;
use super::leftovers::{self, VARIABLE};
use super::network::{Direct, Network, Outside};
use super::noted::ToNote;
use super::own_git::OwnGit;
use super::places::Places;
use super::program::find;
use super::sandbox::Access;
use super::seatbelt::{Rules, SANDBOX_EXEC};
use super::start::Plan;

/// What is asked for beside the places.
pub(super) struct WantedInside {
    pub access: Access,
    pub network: Network,
    pub has_terminal: bool,
    /// In bytes, with all that it starts.
    pub most_memory: Option<u64>,
}

impl Plan {
    pub fn enter_seatbelt(
        &mut self,
        places: &Places,
        wanted: WantedInside,
        outside: Arc<dyn Outside>,
    ) -> Result<(), StartError> {
        let Network {
            hosts,
            local_port,
            model,
            open_localhost,
        } = wanted.network;
        // There, localhost is that of the user with all of its servers, so one port alone would
        // look safer than it is: nobody else could start a server at another one.
        if local_port.is_some() && !open_localhost {
            let why = "on macOS, a server of this computer can only be reached with \
                       `localhost_on_macos = true` in the settings of the repo. The agent then \
                       reaches all others too.";
            return Err(StartError::NoSandbox(why.into()));
        }
        if model.is_some() {
            let why = "a model on this computer can't be reached from it on macOS yet.";
            return Err(StartError::NoSandbox(why.into()));
        }
        if let Some(home) = &places.agent_home {
            home.lay_out().map_err(StartError::NoSandbox)?;
        }
        let git = self.own_git(places)?;
        let direct = Direct::new(hosts, outside)?;
        // Rules are about real paths, and a program is often a link to its newest version.
        self.program = self.program.canonicalize()?;
        let holder = std::env::current_exe()?.canonicalize()?;
        let port = direct.as_ref().map(|direct| direct.port);
        let programs = [self.program.as_path(), &holder];
        let rules = Rules::new(places, wanted.access, &programs, port);
        let mut rules = rules.map_err(StartError::NoSandbox)?;
        if wanted.has_terminal {
            rules.open_own_terminal();
        }
        if open_localhost {
            rules.open_localhost();
        }
        if let Some(git) = &git {
            rules.show(git.folder());
        }
        self.check(&|file| rules.sees(file), true)?;
        if let Some(direct) = direct {
            for (name, value) in direct.variables() {
                self.variables.retain(|(other, _)| *other != name);
                self.variables.push((name, value));
            }
            self.open = Some(direct.open);
        }

        let mut arguments = rules.arguments();
        arguments.extend(words_for(&holder));
        arguments.push(self.program.clone().into());
        arguments.append(&mut self.arguments);
        self.arguments = arguments;
        self.program = PathBuf::from(SANDBOX_EXEC);
        // As on Linux, somebody sits beside one with a terminal.
        let most = if wanted.has_terminal {
            None
        } else {
            Some(most_memory(wanted.most_memory)?)
        };
        let temp = places
            .temp
            .as_deref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let others = [Some(&places.folder), places.git.as_ref()];
        let others: Vec<_> = others.into_iter().flatten().map(PathBuf::as_path).collect();
        let note = ToNote::new(temp, &others)?;
        let mut hold = Hold::new(wanted.has_terminal, most, note)?;
        if let Some(git) = git {
            hold.keep(git);
        }
        self.hold = Some(hold);
        let value = leftovers::mark();
        self.mark = Some([VARIABLE, "=", &value].concat().into());
        self.variables.push((VARIABLE.into(), value));
        Ok(())
    }

    /// Puts a `git` that knows the Git folder of the agent before the one of the system.
    fn own_git(&mut self, places: &Places) -> io::Result<Option<OwnGit>> {
        let path = self.variables.iter_mut().find(|(name, _)| name == "PATH");
        let Some((own, (_, path))) = places.git.as_ref().zip(path) else {
            return Ok(None);
        };
        // Without one, the agent can't use Git either way.
        let Ok(real) = find("git".as_ref(), Some(path), &places.folder) else {
            return Ok(None);
        };
        let git = OwnGit::new(&real, own, &places.folder)?;
        *path = format!("{}:{path}", git.folder().display());
        Ok(Some(git))
    }
}

/// How this program, `me`, is started as the holder. The command follows.
fn words_for(me: &Path) -> Vec<OsString> {
    #[cfg(any(test, feature = "testing"))]
    if super::played_helper::is_needed() {
        return super::played_helper::holder(me);
    }
    [me.as_os_str(), "hold-sandbox".as_ref(), "--".as_ref()]
        .map(OsString::from)
        .into()
}

/// Half of the memory of this computer, unless the user wants something else.
fn most_memory(wanted: Option<u64>) -> io::Result<u64> {
    if let Some(wanted) = wanted {
        return Ok(wanted);
    }
    let said = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "hw.memsize"])
        .env_clear()
        .output()?;
    let all = String::from_utf8_lossy(&said.stdout).trim().parse::<u64>();
    all.map(|all| all / 2).map_err(io::Error::other)
}
