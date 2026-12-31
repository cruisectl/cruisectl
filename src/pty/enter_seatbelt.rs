//! Puts the sandbox of macOS around a program, with a way out and a holder.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::StartError;
use super::holder::Hold;
use super::leftovers::{self, VARIABLE};
use super::network::{Direct, Network, Outside};
use super::places::Places;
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
        } = wanted.network;
        // There, localhost is that of the user with all of its servers.
        if local_port.is_some() || model.is_some() {
            let why = "no server of this computer can be reached from it on macOS yet.";
            return Err(StartError::NoSandbox(why.into()));
        }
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
        self.hold = Some(Hold::new(wanted.has_terminal, most)?);
        let value = leftovers::mark();
        self.mark = Some([VARIABLE, "=", &value].concat().into());
        self.variables.push((VARIABLE.into(), value));
        Ok(())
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
