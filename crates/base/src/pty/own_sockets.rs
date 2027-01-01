//! Lets the programs in a sandbox have Unix sockets of their own, and reach no others.
//!
//! A folder that can only be read doesn't stop anybody from talking to a socket in it,
//! and a program of the user can make one in any shown folder at any time. So looking
//! for them doesn't help, and only the kernel can tell whose they are. Landlock does so
//! since Linux 7.1: once a process has given up the right to reach sockets by their
//! path, it and its children only reach those that they have made themselves. That
//! counts for each path, also over a link, and for each kind of socket.
//!
//! This has to happen in the sandbox, after the last mount and before anything of the
//! agent runs. So this program starts itself in there, gives up the right, and becomes
//! the next program. If the kernel can't do all of it, nobody can make a Unix socket.
//! See [`filter`](super::filter).
//!
//! The other way round, programs of the user can reach a socket that an agent left in
//! its work folder, just as they can read its files.

use std::ffi::OsString;
use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;

#[cfg(target_os = "linux")]
use landlock::{
    AccessFs, CompatLevel, Compatible, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreated,
    RulesetCreatedAttr, RulesetError, RulesetStatus, Scope,
};

/// The command with which this program becomes another one, see [`with_own_sockets`].
pub const COMMAND: [&str; 2] = ["own-sockets", "--"];
/// How the sandbox starts this program. It is open there as file 7.
const HELPER: [&str; 3] = ["/proc/self/fd/7", COMMAND[0], COMMAND[1]];

/// Whether the kernel can keep all other sockets out of reach.
#[cfg(target_os = "linux")]
pub fn are_possible() -> bool {
    rules().is_ok()
}

#[cfg(not(target_os = "linux"))]
pub fn are_possible() -> bool {
    false
}

/// The words before a command that starts it without a way to other sockets.
pub(super) fn before() -> Vec<OsString> {
    #[cfg(any(test, feature = "testing"))]
    if super::played_helper::is_needed() {
        return super::played_helper::sockets();
    }
    HELPER.map(OsString::from).into()
}

/// It fails if the kernel doesn't know one of these rights.
#[cfg(target_os = "linux")]
fn rules() -> Result<RulesetCreated, RulesetError> {
    let rules = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        // Without this one, any rule forbids moving files between folders.
        .handle_access(AccessFs::Refer)?
        .handle_access(AccessFs::ResolveUnix)?
        .scope(Scope::AbstractUnixSocket)?;
    rules.create()
}

/// What this program does in the sandbox: it gives up the way to all sockets that
/// others have made, and becomes this command. It only comes back if that fails.
pub fn with_own_sockets(command: &[OsString]) -> io::Error {
    let Some((program, arguments)) = command.split_first() else {
        return io::ErrorKind::InvalidInput.into();
    };
    if let Err(error) = give_up_others() {
        return error;
    }
    Command::new(program).args(arguments).exec()
}

/// For this thread, and for what it starts or becomes.
#[cfg(target_os = "linux")]
fn give_up_others() -> io::Result<()> {
    let root = PathFd::new("/").map_err(io::Error::other)?;
    let moving = PathBeneath::new(root, AccessFs::Refer);
    let status = rules()
        .and_then(|rules| rules.add_rule(moving))
        .and_then(RulesetCreated::restrict_self)
        .map_err(io::Error::other)?;
    if status.ruleset == RulesetStatus::FullyEnforced {
        Ok(())
    } else {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(not(target_os = "linux"))]
fn give_up_others() -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_starts_without_a_command() {
        let error = with_own_sockets(&[]);
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
}
