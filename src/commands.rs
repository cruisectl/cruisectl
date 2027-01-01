//! What each command does.

mod background;
mod bug_report;
mod connect;
mod models;
mod start;
mod typing;

use std::fmt::Display;
use std::io::{self, BufRead, IsTerminal, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode};
use std::sync::Arc;
use std::time::Duration;

use crate::ai::Environment;
use crate::clean::clean_lines;
use crate::cli::{Cli, Command, VERSION};
use crate::config::Config;
use crate::config::setup::{Lines, SetupError, Talk};
use crate::files::is_missing;
use crate::github::{Connecting, Wanted, connect as connect_to_github};
use crate::jira::Web;
use crate::paths::{PathError, Paths, Profile};
use crate::ports::PortError;
use crate::secrets::{
    KEYRING_LIMIT, Keyring, SecretError, SecretStore, from_env, variable, within,
};
use crate::service::Service;
use crate::ui::guide::{Guide, GuideWindow};
use crate::ui::link::{self, LinkError};
use crate::ui::terminal::{can_ask, end_on_panic, for_questions};
use background::Told;

const DEMO_NEEDS_NOTHING: &str = "Demo mode needs no setup or login. Run: cruisectl --demo";

/// Everything a command reaches outside the program.
struct Context<'a> {
    paths: &'a Paths,
    /// The profile as an option for the commands in messages, or empty.
    flags: String,
    home: Option<&'a Path>,
    /// The folder where the user started cruisectl.
    started_in: Option<PathBuf>,
    /// Where the programs of the user are.
    programs: Environment,
    /// Whether the standard input is a terminal.
    interactive: bool,
    /// Whether the standard output is a terminal.
    has_screen: bool,
    input: &'a mut dyn BufRead,
    output: &'a mut dyn Write,
    /// Reads a line from the terminal without showing it.
    hidden: &'a dyn Fn() -> io::Result<String>,
    /// What talks to the user instead of lines of text in this terminal.
    other_talk: Option<&'a mut dyn Talk>,
    store: Arc<dyn SecretStore>,
    /// How long the keyring may take to save or to delete a token.
    keyring_limit: Duration,
    /// How long a running engine may take to hear of a new login.
    tell_limit: Duration,
    /// How long an engine that says goodbye may take to end.
    leave_limit: Duration,
    env: &'a dyn Fn(&str) -> Option<String>,
    /// The way to Jira.
    web: &'a dyn Fn() -> Result<Web, PortError>,
    /// The way to GitHub.
    github: &'a dyn Fn(Wanted) -> Connecting,
    /// Whether the setup has just brought the first stories, so that the UI has a tip.
    follows_first_setup: bool,
}

impl Context<'_> {
    /// Whether the setup can ask what needs more room than lines of text.
    fn has_guide(&mut self) -> bool {
        self.talk(|talk| talk.has_screen())
    }

    /// Says or asks something.
    fn talk<T>(&mut self, work: impl FnOnce(&mut dyn Talk) -> T) -> T {
        match &mut self.other_talk {
            Some(talk) => work(*talk),
            None => work(&mut Lines {
                input: self.input,
                output: self.output,
                hidden: self.hidden,
            }),
        }
    }

    /// Gives the terminal back if something else than lines of text had it, and writes
    /// there what the user may not have seen. It is an error if the user wanted to stop
    /// after the last answer.
    fn end_talk(&mut self) -> Result<(), String> {
        let left = self.other_talk.as_mut().map(|talk| talk.leave());
        let left = left.unwrap_or_default();
        for text in left.unseen {
            let written = writeln!(self.output, "{}", clean_lines(&text));
            written.map_err(|error| cannot_write(&error))?;
        }
        if left.is_stopped {
            return Err(SetupError::Cancelled.to_string());
        }
        Ok(())
    }
}

/// What follows once a command is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    End,
    /// The demo opens.
    Demo,
    /// The UI opens with the settings of now.
    Work {
        /// Whether they had no stories to show before.
        is_first: bool,
    },
    /// The setup, for which the UI has closed.
    SetUp,
}

/// Whether the command may ask something, and the user can see more than lines of text.
fn has_guide(cli: &Cli) -> bool {
    matches!(cli.command, None | Some(Command::Setup))
        && !cli.demo
        && io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && can_ask()
}

/// Takes the terminal for the questions of the setup.
fn open_guide<'a>(paths: &Paths, home: Option<&Path>) -> io::Result<Box<dyn GuideWindow + 'a>> {
    // Both before the terminal is taken, as they give it back if the program ends.
    end_on_panic(paths, VERSION);
    typing::listen()?;
    // What is wrong with the settings is said elsewhere.
    let settings = Config::load_at(&paths.config_file, home).unwrap_or_default();
    Ok(Box::new(for_questions(settings.mouse)?))
}

/// Runs the command with the real terminal, folders and keyring.
pub fn run(cli: Cli) -> ExitCode {
    // It runs in a sandbox, where none of the folders below exist.
    if let Some(Command::OpenNetwork { ports }) = &cli.command {
        return open_network(ports);
    }
    if let Some(Command::OwnSockets { command }) = &cli.command {
        let error = crate::pty::with_own_sockets(command);
        return only_for_the_engine(&error);
    }
    if let Some(Command::HoldSandbox { command }) = &cli.command {
        return match crate::pty::hold(command) {
            Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
            Err(error) => only_for_the_engine(&error),
        };
    }
    // It has to work without a home folder.
    if let (Some(Command::BugReport), Ok(profile)) = (&cli.command, profile_of(&cli)) {
        return end(bug_report::run(&profile));
    }
    // The same for every profile.
    if let Some(Command::Models) = &cli.command {
        return end(models::run());
    }
    let mut start = Start::of(cli);
    loop {
        let next = match run_once(&start) {
            Ok(next) => next,
            Err(message) => return end(Err(message)),
        };
        if next == Next::SetUp {
            return end(Err(start.become_setup()));
        }
        match start.then(next) {
            Some(after) => start = after,
            None => return ExitCode::SUCCESS,
        }
    }
}

fn run_once(start: &Start) -> Result<Next, String> {
    let cli = &start.cli;
    profile_of(cli)
        .and_then(|profile| Ok((Paths::for_profile(&profile)?, profile)))
        .map_err(|error| error.to_string())
        .and_then(|(paths, profile)| {
            let stdin = io::stdin();
            let home = std::env::home_dir();
            let mut guide = Guide::new(|| open_guide(&paths, home.as_deref()));
            let mut context = Context {
                paths: &paths,
                flags: profile.flags(),
                home: home.as_deref(),
                started_in: std::env::current_dir().ok(),
                programs: Environment::of_this_process(),
                interactive: stdin.is_terminal(),
                has_screen: io::stdout().is_terminal(),
                input: &mut stdin.lock(),
                output: &mut io::stdout(),
                hidden: &typing::read_hidden,
                other_talk: has_guide(cli).then_some(&mut guide as &mut dyn Talk),
                store: Arc::new(Keyring::new(profile.name())),
                keyring_limit: KEYRING_LIMIT,
                tell_limit: background::TELL_LIMIT,
                leave_limit: background::LEAVE_LIMIT,
                env: &|name| std::env::var(name).ok(),
                web: &Web::new,
                github: &|wanted| Box::pin(connect_to_github(wanted)),
                follows_first_setup: start.follows_first_setup,
            };
            let result = dispatch(cli, &mut context);
            // First, so that why it failed comes last.
            let ended = context.end_talk();
            result.and_then(|next| ended.map(|()| next))
        })
}

/// What the program does, as if the user had typed it.
struct Start {
    cli: Cli,
    /// The setup is for this profile. The demo has none that could be set up.
    own_profile: Option<String>,
    /// Whether the first setup has just led here.
    follows_first_setup: bool,
}

impl Start {
    fn of(cli: Cli) -> Self {
        let own_profile = cli.profile.clone();
        Self {
            cli,
            own_profile,
            follows_first_setup: false,
        }
    }

    /// `None` if the program ends.
    fn then(self, next: Next) -> Option<Self> {
        let (demo, profile, follows_first_setup) = match next {
            Next::End | Next::SetUp => return None,
            Next::Demo => (true, None, false),
            Next::Work { is_first } => (false, self.own_profile.clone(), is_first),
        };
        let cli = Cli {
            demo,
            profile,
            command: None,
        };
        Some(Self {
            cli,
            follows_first_setup,
            ..self
        })
    }

    /// Replaces this process, since the threads of the UI go on: they would take keys and
    /// signals from the setup. Returns only if that fails, and why.
    fn become_setup(&self) -> String {
        let error = match link::program() {
            Ok(program) => LinkError::Start(self.setup(program).exec()),
            Err(error) => error,
        };
        self.without_setup(&error)
    }

    fn without_setup(&self, error: &LinkError) -> String {
        let profile = self.own_profile.as_deref().map(Profile::parse);
        let flags = profile.and_then(Result::ok).map(|profile| profile.flags());
        let flags = flags.unwrap_or_default();
        let why = match error {
            LinkError::Replaced => "cruisectl was updated or removed.".to_string(),
            LinkError::Start(error) => format!("Could not open the setup: {}.", error.kind()),
            LinkError::Client(error) => error.to_string(),
        };
        format!("{why} Run: cruisectl setup{flags}")
    }

    fn setup(&self, program: PathBuf) -> process::Command {
        let mut command = process::Command::new(program);
        command.arg("setup");
        if let Some(profile) = &self.own_profile {
            command.args(["--profile", profile]);
        }
        command
    }
}

fn end(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            complain(&clean_lines(&message));
            ExitCode::FAILURE
        }
    }
}

/// Unlike `eprintln`, this doesn't crash if the terminal is gone, and then there is nobody
/// left to tell.
fn complain(text: &str) {
    let _ = writeln!(io::stderr(), "{text}");
}

fn open_network(ports: &[u16]) -> ExitCode {
    match crate::pty::open_network(ports) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => only_for_the_engine(&error.kind()),
    }
}

fn only_for_the_engine(why: &dyn Display) -> ExitCode {
    complain(&format!("Only the engine can use this command: {why}."));
    ExitCode::FAILURE
}

fn profile_of(cli: &Cli) -> Result<Profile, PathError> {
    match &cli.profile {
        Some(name) => Profile::parse(name),
        None if cli.demo => Ok(Profile::demo()),
        None => Ok(Profile::default()),
    }
}

fn dispatch(cli: &Cli, context: &mut Context) -> Result<Next, String> {
    let done = match cli.command {
        Some(
            Command::OpenNetwork { .. }
            | Command::OwnSockets { .. }
            | Command::HoldSandbox { .. }
            | Command::BugReport
            | Command::Models,
        ) => Ok(()),
        Some(Command::Setup | Command::Login { .. } | Command::Logout { .. }) if cli.demo => {
            Err(DEMO_NEEDS_NOTHING.to_string())
        }
        Some(Command::Setup) => return connect::set_up(context),
        Some(Command::Login {
            service,
            token_stdin,
        }) => connect::login(context, service, token_stdin),
        Some(Command::Logout { service }) => logout(context, service),
        Some(Command::Engine) => background::engine(context, cli.demo),
        Some(Command::Stop { force }) => background::stop(context, force, cli.demo),
        None if !(cli.demo || context.interactive) && is_missing(&context.paths.config_file) => {
            let flags = &context.flags;
            Err(format!(
                "No settings yet. In a terminal, run: cruisectl setup{flags}"
            ))
        }
        None => return start::start(context, cli.demo),
    };
    done.map(|()| Next::End)
}

fn name_of(service: Service) -> &'static str {
    match service {
        Service::Jira => "Jira",
        Service::Github => "GitHub",
    }
}

fn cannot_write(error: &io::Error) -> String {
    format!("Could not write to the terminal: {}.", error.kind())
}

fn say(context: &mut Context, text: &str) -> Result<(), String> {
    let said = context.talk(|talk| talk.say(text));
    said.map_err(|error| cannot_write(&error))
}

fn logout(context: &mut Context, service: Service) -> Result<(), String> {
    let store = context.store.clone();
    let deleted = within(context.keyring_limit, move || store.delete(service));
    // Even if there was no token: the engine may know one from before.
    let told = background::tell_of_logout(context, service)?;
    let left = if told == Told::Nobody {
        background::forget(context, service)
    } else {
        Ok(())
    };
    let result = match left {
        _ if told == Told::Stranger => Err(still_logged_in(deleted, service, &context.flags)),
        Ok(()) => say_logged_out(context, service, deleted, told),
        Err(left) => Err(data_are_left(deleted, &left)),
    };
    if service == Service::Github && result.is_ok() && connect::uses_gh(context) {
        let note =
            "If gh is logged in, cruisectl still uses that. To end it too, run: gh auth logout";
        say(context, note)?;
    }
    // The variable matters even if the keyring failed: it is used then.
    if from_env(service, context.env).is_some() {
        let variable = variable(service);
        // After a failure the keyring may still hold a token, so unsetting is not enough.
        let advice = if result.is_ok() {
            " Unset it to log out."
        } else {
            ""
        };
        let note = format!("{variable} is still set and will be used.{advice}");
        say(context, &note)?;
    }
    result
}

/// `deleted` is whether there was a token.
fn say_logged_out(
    context: &mut Context,
    service: Service,
    deleted: Result<bool, SecretError>,
    told: Told,
) -> Result<(), String> {
    let name = name_of(service);
    let go_on = match told {
        Told::Engine(1) => " 1 session goes on.",
        Told::Engine(count @ 2..) => &format!(" {count} sessions go on."),
        _ => "",
    };
    match deleted {
        Ok(true) => say(context, &format!("Logged out of {name}.{go_on}")),
        Ok(false) => say(
            context,
            &format!("You were not logged in to {name}.{go_on}"),
        ),
        // Even a slow keyring may still delete it.
        Err(error) => Err(format!("{error} Your token may still be in the keyring.")),
    }
}

/// `left` says where the data still are.
fn data_are_left(deleted: Result<bool, SecretError>, left: &str) -> String {
    match deleted {
        Ok(true) => format!("The token is removed from the keyring, but {left}"),
        Ok(false) => format!("There was no token in the keyring, but {left}"),
        Err(error) => {
            format!("{error} Your token may still be in the keyring, and {left}")
        }
    }
}

/// The engine can't be told, so only its end is a logout.
fn still_logged_in(deleted: Result<bool, SecretError>, service: Service, flags: &str) -> String {
    let name = name_of(service).to_lowercase();
    let why = match deleted {
        Ok(true) => {
            "The token is removed from the keyring, but the running engine is still logged in."
        }
        Ok(false) => {
            "There was no token in the keyring, but the running engine may still be logged in."
        }
        Err(error) => &format!(
            "{error} Your token may still be in the keyring, and the running engine may still \
             be logged in."
        ),
    };
    format!("{why} Run: cruisectl stop{flags}, then: cruisectl logout {name}{flags}")
}

#[cfg(test)]
mod tests;
