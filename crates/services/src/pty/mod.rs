//! Starts programs in pseudo-terminals, or agents that nobody watches with
//! pipes, and ends them with all that belongs to them.
//!
//! A shell has the rights of the user. When it ends, its terminal is closed, and
//! what is still in its session after 3 s is killed. What the user detached
//! stays, such as a server of tmux, or a program started with `nohup` or
//! `setsid`. A job that was only taken off the list of the shell (`disown`) does
//! not stay, unlike in other terminals. There is no sandbox around it, since
//! programs like `sudo` don't work in one.
//!
//! Before the engine ends, it has to call [`stop_all`]. After a crash, all agents
//! end and shells lose their terminal, but nobody looks for jobs that go on.
//!
//! An agent gets a sandbox that starts empty: the system's programs, its work
//! folder with a Git folder of its own, a temp folder, the objects that this one
//! borrows, and an [`AgentHome`] with a login that belongs to cruisectl. Nothing
//! else of this computer's files is there, and what isn't there needs no rule.
//! What an agent can still learn are the names of the folders that are shown, and
//! with them that of the user: the system lists them in `/proc/self/mountinfo`.
//! Without a working sandbox no agent starts, and there is no way around that.
//!
//! **An agent has a network of its own**, with only the hosts that its [`Network`]
//! names. No server of this computer or of the local network is in it, except for one
//! port if that is named. A host on the list can still receive all that the agent can
//! read. It reaches no Unix socket of this computer either: no keyring, desktop,
//! `ssh-agent` or Docker. It can have some of its own where the kernel tells them
//! apart, since Linux 7.1. Before, it can make none, and programs that need one
//! don't work in there.
//!
//! **Git runs programs that its settings and hooks name**, so agent and user
//! share none. The agent never sees the `.git` of the work folder: its own lies
//! on top of it. Don't move or replace the folder `.git` while an agent is in
//! there: that takes the cover away, and the agent can then read **and change** the
//! new one, with its settings and hooks.
//!
//! **What stays:** the agent writes the files of the project. Whoever runs its
//! tests, its scripts, or hooks that live in its files (`core.hooksPath` in the
//! work folder, as some tools set it) runs the agent's code. The same goes for
//! Git inside a repo that the agent made in a folder below. So look for such
//! repos before a shell opens, and say with [`Limits::CleanUpOnly`] that it opens
//! in a work folder. For questions to the agent's Git folder, use [`ask`].

mod child;
mod crew;
mod enter_seatbelt;
mod environment;
mod filter;
mod go_ahead;
mod hand_over;
mod helper;
mod holder;
mod home;
mod leftovers;
mod memory;
mod network;
mod noted;
mod output;
mod own_git;
mod own_home;
mod own_sockets;
mod piped;
mod places;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod played_helper;
mod program;
mod quiet;
mod sandbox;
mod seatbelt;
mod start;
mod starter;
mod stop;
mod systemd;
mod tail;

#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
#[path = "tests/fake.rs"]
pub mod fake;
#[cfg(test)]
pub(crate) mod tests;

use std::ffi::OsString;
use std::io;
use std::num::NonZeroU64;
use std::path::PathBuf;

pub use child::{Running, WriteError, stop_all};
pub use helper::{id_of, watch_exit};
pub use holder::hold;
pub use home::{AgentHome, HomeLock, HomeSecret};
pub use leftovers::clear_leftovers;
pub use memory::{kills::MemoryFull, most_memory};
#[cfg(any(test, feature = "testing"))]
pub use network::made_up as network_made_up;
pub use network::{FIRST_LOCAL_PORT, LocalModel, Network, PROXY_PORT, is_host, open_network};
#[cfg(test)]
pub(crate) use network::{Internet, tests as network_tests};
#[cfg(any(test, feature = "testing"))]
pub use noted::note_agent;
pub use noted::{may_run, wake_left};
#[cfg(any(test, feature = "testing"))]
pub use own_sockets::COMMAND as OWN_SOCKETS;
#[cfg(any(test, feature = "testing"))]
pub use own_sockets::are_possible as own_sockets_are_possible;
pub use own_sockets::with_own_sockets;
#[cfg(test)]
pub(crate) use piped::start_piped_with;
pub use piped::{Piped, start_piped};
pub(crate) use places::{SHORT_TEMP, shown_temp};
pub use quiet::{Question, QuestionError, Reply, ask};
pub(crate) use sandbox::OF_WINDOWS;
pub use sandbox::{Access, is_of_system, sandbox_works};
pub use seatbelt::without_keychain;
pub(crate) use tail::Tail;

use self::start::Walls;
use crate::paths::find_bwrap;

/// What to start. It has no `Debug`, since variables can hold secrets.
pub struct Launch {
    /// A path, or a name to look for in the `PATH` of `env`.
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub folder: PathBuf,
    /// Variables of the user. The program only gets those that are on our list,
    /// so all of them may be handed over.
    pub env: Vec<(String, String)>,
    /// Ours for this program, such as a port of its own. All of them reach it, but none
    /// takes the place of a variable that it has anyway.
    pub more: Vec<(String, String)>,
    /// Without a terminal it has no meaning.
    pub size: Size,
    pub limits: Limits,
}

/// In characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub rows: u16,
    pub columns: u16,
}

/// What a program may reach.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Limits {
    /// Everything that the user may.
    CleanUpOnly {
        /// Whether an agent worked in its folder. Git then doesn't run what a repo
        /// in there names as its monitor, and uses no bare repo by accident. It
        /// still runs what such a repo names as `filter.*`, `diff.external` or
        /// `core.pager`.
        in_work_folder: bool,
    },
    /// Only this. All paths are full ones without links. Nobody but the user
    /// may be able to put a link there meanwhile, so none of them may be inside
    /// a folder that an agent can write to.
    Agent {
        /// The work folder. It has a `.git` folder, which the agent never sees.
        folder: PathBuf,
        /// The agent's own Git folder, which is shown in place of that one. The
        /// agent can change all of it, so never use it outside of a sandbox.
        git: PathBuf,
        /// Whether it may change these two. It can always write into its temp folder
        /// and its home.
        access: Access,
        /// Folders in the work folder that are shown empty and can't be changed,
        /// such as those of submodules. One that is missing is made. The agent
        /// can't rename or delete a folder above them either, and to move
        /// something into or out of such a folder, it has to copy it.
        covered: Vec<PathBuf>,
        /// What else can be read, such as the folder with the objects that the
        /// Git folder borrows.
        reads: Vec<PathBuf>,
        /// For a program that needs a login. Tests of a repo don't.
        home: Option<Box<AgentHome>>,
        /// An existing folder that only this agent uses.
        temp: PathBuf,
        /// All of the network that is there for it.
        network: Network,
        /// How much memory it may take with all its children, in bytes. Without it, that
        /// depends on how much is free. Only [`start_piped`] limits it.
        most_memory: Option<NonZeroU64>,
    },
}

/// What came out of stopping a program.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "something may still run"]
pub enum Stopped {
    /// Nothing of it runs any more, except for what the user detached.
    Gone,
    /// These could not be ended, for example since they belong to root. The list
    /// is empty if nobody could look in time.
    Left { processes: Vec<Leftover> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leftover {
    pub id: u32,
    pub name: String,
}

/// How a program ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Code(i32),
    /// In `bwrap`, a program that exits with 128 and the number of a signal
    /// looks the same as one that this signal ended.
    Signal(i32),
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StartError {
    #[error("Could not find the program {}. Install it, or check its path.", .0.display())]
    NoProgram(PathBuf),
    #[error("{} can't be run. Check that it is a program and that you may run it.", .0.display())]
    NotRunnable(PathBuf),
    #[error(
        "{} needs {}, which isn't there{}. Install it, or check the first line of the program.",
        program.display(),
        interpreter.display(),
        if *in_sandbox { " for an agent" } else { "" }
    )]
    NoInterpreter {
        program: PathBuf,
        interpreter: PathBuf,
        in_sandbox: bool,
    },
    #[error("The folder {} doesn't exist or can't be opened.", .0.display())]
    NoFolder(PathBuf),
    #[error("Agents only run in a sandbox, and it doesn't work here: {0}")]
    NoSandbox(String),
    /// Something would open more to the agent than it may see or change.
    #[error("The agent was not started, because its limits would not hold: {0}")]
    Unsafe(String),
    #[error("Could not start the program: {0}.")]
    Io(io::ErrorKind),
}

impl From<io::Error> for StartError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}

/// Starts a program. This needs a runtime of tokio, and it takes a moment, so
/// it may not be called where others wait. The thread may end afterwards.
pub fn start(launch: Launch) -> Result<Running, StartError> {
    start::start_with(launch, Walls::of_system(find_bwrap().as_deref()))
}
