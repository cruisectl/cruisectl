//! Puts the parts together.

use std::ffi::OsString;
use std::io;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use pty_process::Command;
use rustix::fs::{Access, access};
use rustix::pty::ptsname;
use tokio::process::Child;
use tokio::runtime::Handle;

use super::child::Running;
use super::crew::{Crew, Send};
use super::enter_seatbelt::WantedInside;
use super::environment::{CAREFUL_GIT, OF_HOME, Variables, get, keep_path_out_of, passed, proxies};
use super::go_ahead::{GoAhead, NO_LOGIN};
use super::helper::id_of;
use super::holder::{Held, Hold};
use super::leftovers::{self, VARIABLE};
use super::memory::{Group, kills::Counted};
use super::network::{Internet, Open, Outside, WayOut};
use super::own_home;
use super::places::{Places, SHORT_TEMP, Wanted};
use super::program::{check_interpreter, find};
use super::sandbox::{self, MOST_TIME, Sandbox};
use super::seatbelt::own_terminal;
use super::starter::on_lasting_thread;
use super::stop::Session;
use super::{AgentHome, Launch, Limits, Size, StartError};
use crate::family::Process;

/// Everything is decided, and only the start is left.
pub(super) struct Plan {
    pub program: PathBuf,
    pub arguments: Vec<OsString>,
    pub folder: PathBuf,
    pub variables: Variables,
    /// The variable that marks everything in the sandbox, as `NAME=value`.
    pub mark: Option<OsString>,
    /// Without it, nothing in the sandbox starts.
    pub go_ahead: Option<GoAhead>,
    /// Keeps the way out open, if there is one.
    pub open: Option<Open>,
    /// Whether it can have Unix sockets of its own.
    pub has_sockets: bool,
    /// Ends all in a sandbox of macOS.
    pub hold: Option<Hold>,
}

/// What an agent is locked in.
#[derive(Clone, Copy)]
pub(crate) enum Walls<'a> {
    /// The path of `bwrap`, if there is one.
    Bwrap(Option<&'a Path>),
    /// The sandbox of macOS.
    Seatbelt,
}

impl<'a> Walls<'a> {
    pub fn of_system(bwrap: Option<&'a Path>) -> Self {
        if cfg!(target_os = "macos") {
            Self::Seatbelt
        } else {
            Self::Bwrap(bwrap)
        }
    }
}

impl<'a> From<Option<&'a Path>> for Walls<'a> {
    fn from(bwrap: Option<&'a Path>) -> Self {
        Self::Bwrap(bwrap)
    }
}

pub(super) fn start_with<'a>(
    launch: Launch,
    walls: impl Into<Walls<'a>>,
) -> Result<Running, StartError> {
    start_sending(launch, walls, Process::send)
}

/// `send` ends the programs of a shell. A test can pretend that it may not.
pub(super) fn start_sending<'a>(
    launch: Launch,
    walls: impl Into<Walls<'a>>,
    send: Send,
) -> Result<Running, StartError> {
    let runtime = Handle::try_current().map_err(io::Error::other)?;
    let size = launch.size;
    let (is_agent, home) = match &launch.limits {
        Limits::Agent { home, .. } => (true, home.clone()),
        Limits::CleanUpOnly { .. } => (false, None),
    };
    let left_out = if is_agent {
        proxies(&launch.env)
    } else {
        Vec::new()
    };
    let plan = plan(launch, walls.into(), &left_out, true, Arc::new(Internet))?;
    // For a moment, our side of the terminal has no mark against being
    // inherited: the library sets it after opening, and takes over a handle of
    // our own only in unsafe code. On this thread no other program starts
    // meanwhile, and a sandbox closes all handles that it doesn't know. But runs
    // of `crate::ai` start theirs on other threads, so one of those could get it.
    let started = on_lasting_thread(move || {
        let _runtime = runtime.enter();
        open(plan, size, left_out, send, home)
    });
    started?.map_err(StartError::from)
}

/// Everything that is `left_out` doesn't reach the program.
pub(super) fn plan(
    launch: Launch,
    walls: Walls<'_>,
    left_out: &[String],
    has_terminal: bool,
    outside: Arc<dyn Outside>,
) -> Result<Plan, StartError> {
    let Launch {
        program,
        args,
        folder,
        mut env,
        more,
        limits,
        ..
    } = launch;
    let folder = std::path::absolute(&folder)?;
    if !folder.is_dir() || access(&folder, Access::EXEC_OK).is_err() {
        return Err(StartError::NoFolder(folder));
    }
    env.retain(|(name, _)| !left_out.contains(name));
    let is_agent = matches!(limits, Limits::Agent { .. });
    let mut variables = passed(env, is_agent);
    if let Limits::Agent {
        folder,
        git,
        temp,
        home,
        ..
    } = &limits
    {
        let mut written = vec![folder.as_path(), git, temp];
        written.extend(
            home.iter()
                .flat_map(|home| home.written())
                .map(PathBuf::as_path),
        );
        keep_path_out_of(&written, &mut variables);
    }
    let program = find(&program, get(&variables, "PATH"), &folder)?;
    let inside = match &limits {
        Limits::Agent {
            access,
            network,
            most_memory,
            ..
        } => Some(WantedInside {
            access: *access,
            network: network.clone(),
            has_terminal,
            most_memory: most_memory.map(NonZeroU64::get),
        }),
        Limits::CleanUpOnly { .. } => None,
    };
    let places = match limits {
        Limits::CleanUpOnly { in_work_folder } => {
            let careful = CAREFUL_GIT.iter().filter(|_| in_work_folder);
            let careful = careful.map(|(name, value)| ((*name).into(), (*value).into()));
            variables.extend(careful);
            None
        }
        Limits::Agent { .. } => {
            if matches!(walls, Walls::Bwrap(None)) {
                return Err(StartError::NoSandbox(sandbox::missing()));
            }
            Some(places_of(&limits, &folder, walls, &mut variables)?)
        }
    };
    for (name, value) in more {
        if get(&variables, &name).is_none() {
            variables.push((name, value));
        }
    }
    let mut plan = Plan {
        program,
        arguments: args,
        folder,
        variables,
        mark: None,
        go_ahead: None,
        open: None,
        has_sockets: true,
        hold: None,
    };
    match (places.zip(inside), walls) {
        (Some(((places, real_folder), inside)), Walls::Bwrap(Some(bwrap))) => {
            let mut sandbox = Sandbox::for_agent(bwrap, &places, inside.access);
            let home = places.agent_home.as_ref();
            let empty = home.and_then(|home| home.starts_in.as_ref());
            sandbox.go_to(empty.unwrap_or(&real_folder));
            if !has_terminal {
                sandbox.without_terminal();
            }
            let way = WayOut::new(inside.network, outside, has_terminal)?;
            plan.enter(sandbox, way, Instant::now() + MOST_TIME)?;
        }
        (Some(((places, _), inside)), Walls::Seatbelt) => {
            plan.enter_seatbelt(&places, inside, outside)?;
        }
        (Some(_), Walls::Bwrap(None)) => return Err(StartError::NoSandbox(sandbox::missing())),
        (None, _) => plan.check(&|_| true, false)?,
    }
    Ok(plan)
}

/// Checks the places of an agent, and tells it about them in its variables. The second one is
/// where it starts, without links, since the sandbox doesn't show those.
fn places_of(
    limits: &Limits,
    folder: &Path,
    walls: Walls<'_>,
    variables: &mut Variables,
) -> Result<(Places, PathBuf), StartError> {
    let Limits::Agent {
        folder: work_folder,
        git,
        access: _,
        covered,
        reads,
        home: agent_home,
        temp,
        network,
        most_memory: _,
    } = limits
    else {
        return Err(StartError::Unsafe("there are none.".into()));
    };
    let home = get(variables, "HOME");
    let home = home.ok_or_else(|| StartError::Unsafe("the variable HOME is missing.".into()))?;
    let places = Places::check(Wanted {
        home: Some(home),
        folder: work_folder,
        git: Some(git),
        temp: Some(temp),
        covered,
        reads,
        agent_home: agent_home.as_deref(),
    });
    let places = places.map_err(StartError::Unsafe)?;
    places.make_covered()?;
    let folder = folder.canonicalize()?;
    let is_in = |open: &PathBuf| folder.starts_with(open);
    if !is_in(&places.folder) && !places.temp.as_ref().is_some_and(is_in) {
        let text = format!("{} is outside of its work folder.", folder.display());
        return Err(StartError::Unsafe(text));
    }
    let shown_network = match walls {
        Walls::Bwrap(_) => {
            variables.push(("TMPDIR".into(), SHORT_TEMP.into()));
            network.variables()
        }
        // Nothing has another place there, and the way out comes later.
        Walls::Seatbelt => {
            let own = places.temp.as_ref();
            let own = own.map(|temp| own_home::make(temp, Path::new(home), &places.reads));
            let own = own.transpose()?;
            variables.retain(|(name, _)| !OF_HOME.contains(&name.as_str()));
            if let Some((temp, home)) = places.temp.as_ref().zip(own) {
                variables.push(("HOME".into(), home.display().to_string()));
                variables.push(("TMPDIR".into(), temp.display().to_string()));
                // Without it, Claude Code only uses `/tmp`, which is closed and may hold files
                // of the user's own sessions.
                variables.push(("CLAUDE_CODE_TMPDIR".into(), temp.display().to_string()));
                // zsh doesn't look there, and needs a file for each text after `<<`.
                variables.push(("TMPPREFIX".into(), temp.join("zsh").display().to_string()));
            }
            Vec::new()
        }
    };
    // The user may have set the same ones, for their own programs.
    let ours = agent_home.iter().flat_map(|home| home.variables.clone());
    let secrets = agent_home.iter().flat_map(|home| &home.secrets);
    let secrets = secrets.map(|secret| (secret.name.into(), secret.value.as_str().into()));
    for (name, value) in ours.chain(secrets).chain(shown_network) {
        variables.retain(|(other, _)| *other != name);
        variables.push((name, value));
    }
    Ok((places, folder))
}

impl Plan {
    /// Puts the group with its limit around all of it, and says how to follow that.
    pub fn enter_group(&mut self, mut group: Group) -> Counted {
        group.arguments.push(self.program.clone().into());
        group.arguments.append(&mut self.arguments);
        (self.program, self.arguments) = (group.program, group.arguments);
        self.variables.extend(group.variables);
        group.counted
    }

    /// Puts the sandbox around the program, and tries it out until the deadline.
    pub fn enter(
        &mut self,
        mut sandbox: Sandbox,
        way: Option<(WayOut, Open)>,
        deadline: Instant,
    ) -> Result<(), StartError> {
        self.program = sandbox.show_program(&self.program);
        self.check(&|file| sandbox.sees(file), true)?;
        sandbox.try_out(deadline).map_err(StartError::NoSandbox)?;
        self.has_sockets = sandbox.has_sockets();
        let (way_out, open) = way.unzip();
        if way_out.is_some() {
            let (name, value) = NO_LOGIN;
            self.variables.push((name.into(), value.into()));
        }
        self.open = open;
        let go_ahead = GoAhead::new(way_out)?;
        let (file, mut arguments) = sandbox.command(&go_ahead).map_err(StartError::NoSandbox)?;
        self.go_ahead = Some(go_ahead);
        arguments.push(self.program.clone().into());
        arguments.append(&mut self.arguments);
        (self.program, self.arguments) = (file, arguments);
        // The paths of the sandbox are full ones, and it goes there itself.
        self.folder = "/".into();
        let value = leftovers::mark();
        self.mark = Some([VARIABLE, "=", &value].concat().into());
        self.variables.push((VARIABLE.into(), value));
        Ok(())
    }

    pub fn check(&self, sees: &dyn Fn(&Path) -> bool, in_sandbox: bool) -> Result<(), StartError> {
        let path = get(&self.variables, "PATH");
        let checked = check_interpreter(&self.program, path, sees);
        checked.map_err(|interpreter| StartError::NoInterpreter {
            program: self.program.clone(),
            interpreter,
            in_sandbox,
        })
    }
}

/// Needs a runtime, and a thread that lives as long as the program.
fn open(
    mut plan: Plan,
    size: Size,
    left_out: Vec<String>,
    send: Send,
    home: Option<Box<AgentHome>>,
) -> io::Result<Running> {
    let (pty, pts) = pty_process::open().map_err(plain)?;
    let name = ptsname(&pty, Vec::new())?.to_string_lossy().into_owned();
    pty.resize(pty_process::Size::new(
        size.rows.max(1),
        size.columns.max(1),
    ))
    .map_err(plain)?;
    if plan.hold.is_some() {
        plan.arguments.splice(0..0, own_terminal(&name));
    }
    let mut command = Command::new(plan.program)
        .args(plan.arguments)
        .current_dir(plan.folder)
        .env_clear()
        .envs(plan.variables)
        // A shell is not killed but hung up, see `Session`.
        .kill_on_drop(plan.mark.is_some() && plan.hold.is_none());
    let way_out = plan.go_ahead.as_mut().and_then(|all| all.way_out.as_mut());
    if let Some(way_out) = way_out {
        command = command.stdin(way_out.socket()?);
    }
    if let Some(hold) = &mut plan.hold {
        command = command.stdin(hold.socket()?);
    }
    let mut child: Child = command.spawn(pts).map_err(plain)?;
    let held = begin(plan.hold, &mut child)?;
    let id = id_of(child.id().unwrap_or_default())?;
    if let Some(go_ahead) = plan.go_ahead {
        go_ahead.give(id)?;
    }
    let is_shell = plan.mark.is_none();
    let crew = match (held, plan.mark) {
        (Some(held), mark) => Crew::held(id, held, mark.unwrap_or_default(), true),
        (None, Some(mark)) => Crew::in_sandbox(id, mark),
        (None, None) => Crew::in_terminal(id, name.into(), send),
    };
    let refusals = plan.open.as_ref().map(Open::refusals).unwrap_or_default();
    let session = Session::new(child, crew)?.keep(home, plan.open);
    Running::new(pty, session, is_shell, left_out, refusals)
}

/// The agent only starts once this has succeeded, so its holder is all there is to end.
pub(super) fn begin(hold: Option<Hold>, holder: &mut Child) -> io::Result<Option<Held>> {
    let begun = hold.map(|hold| {
        let id = id_of(holder.id().unwrap_or_default())?;
        hold.begin(id, Instant::now() + MOST_TIME)
    });
    begun.transpose().inspect_err(|_| {
        let _ = holder.start_kill();
    })
}

fn plain(error: pty_process::Error) -> io::Error {
    match error {
        pty_process::Error::Io(error) => error,
        pty_process::Error::Rustix(error) => error.into(),
        error => io::Error::other(error.to_string()),
    }
}
