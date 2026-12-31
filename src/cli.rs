//! Command line arguments.

use std::ffi::OsString;

use clap::{CommandFactory, Parser, Subcommand, error::ErrorKind};

use crate::service::Service;

/// The version with its commit, if the build knew one. Between the UI and the engine only
/// the plain version counts, since another commit alone is no reason for a restart.
pub const VERSION: &str = env!("CRUISECTL_VERSION");

/// What the user can run to report a problem. `flags` is the option of the profile.
pub fn report_command(flags: &str) -> String {
    format!("cruisectl bug-report{flags}")
}

/// A terminal UI for issues, pull requests and coding agents.
#[derive(Debug, Parser)]
#[command(version = VERSION)]
pub struct Cli {
    /// Show sample data instead of connecting to Jira and GitHub
    #[arg(long, global = true, conflicts_with = "profile")]
    pub demo: bool,

    /// Use this profile
    #[arg(long, global = true, value_name = "NAME")]
    pub profile: Option<String>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

impl Cli {
    /// Parses the arguments, including the program name.
    ///
    /// Clap misses the conflict between `--demo` and `--profile` when a command
    /// separates them, so it is checked again here.
    pub fn try_parse_checked<I, T>(args: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<OsString> + Clone,
    {
        let cli = Self::try_parse_from(args)?;
        if cli.demo && cli.profile.is_some() {
            return Err(Self::command().error(
                ErrorKind::ArgumentConflict,
                "the argument '--demo' cannot be used with '--profile <NAME>'",
            ));
        }
        Ok(cli)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum Command {
    /// Run the background engine
    #[command(hide = true)]
    Engine,
    /// Open the network of a sandbox for the engine, from inside
    #[command(hide = true)]
    OpenNetwork {
        #[arg(required = true)]
        ports: Vec<u16>,
    },
    /// Start a program in a sandbox that reaches only its own Unix sockets, for the engine
    #[command(hide = true)]
    OwnSockets {
        #[arg(required = true, last = true)]
        command: Vec<OsString>,
    },
    /// Start a program in a sandbox of macOS and end all of it, for the engine
    #[command(hide = true)]
    HoldSandbox {
        #[arg(required = true, last = true)]
        command: Vec<OsString>,
    },
    /// Stop the background process
    Stop {
        /// Stop even if agents or shells are running
        #[arg(long)]
        force: bool,
    },
    /// Set up a profile
    Setup,
    /// Log in to a service
    Login {
        service: Service,
        /// Read the token from a pipe, such as from a password manager
        #[arg(long)]
        token_stdin: bool,
    },
    /// Log out of a service
    Logout { service: Service },
    /// Show how to choose a model for agents that runs on this computer
    Models,
    /// Show a report about a problem. Nothing is sent without you
    BugReport,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_checked(std::iter::once("cruisectl").chain(args.iter().copied()))
    }

    #[test]
    fn definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn no_arguments_open_the_ui_without_a_profile() {
        let cli = parse(&[]).expect("should parse");

        assert!(!cli.demo);
        assert_eq!(cli.profile, None);
        assert_eq!(cli.command, None);
    }

    #[test]
    fn profile_takes_a_name() {
        let cli = parse(&["--profile", "work"]).expect("should parse");

        assert_eq!(cli.profile.as_deref(), Some("work"));
    }

    /// If they didn't fit, no sandbox would have sockets, and nobody would notice.
    #[test]
    fn the_sandbox_can_start_this_program_as_its_helper() {
        let mut words = crate::pty::OWN_SOCKETS.to_vec();
        words.extend(["/bin/bash", "-c", "--", "-x"]);
        let cli = parse(&words).expect("should parse");

        let command = ["/bin/bash", "-c", "--", "-x"].map(Into::into).into();
        assert_eq!(cli.command, Some(Command::OwnSockets { command }));
    }

    #[test]
    fn every_command_is_parsed() {
        let cases: [(&[&str], Command); 12] = [
            (
                &["hold-sandbox", "--", "/bin/bash", "-c", "--"],
                Command::HoldSandbox {
                    command: ["/bin/bash", "-c", "--"].map(Into::into).into(),
                },
            ),
            (&["engine"], Command::Engine),
            (
                &["open-network", "61217", "5432"],
                Command::OpenNetwork {
                    ports: vec![61217, 5432],
                },
            ),
            (&["stop"], Command::Stop { force: false }),
            (&["stop", "--force"], Command::Stop { force: true }),
            (&["setup"], Command::Setup),
            (&["bug-report"], Command::BugReport),
            (&["models"], Command::Models),
            (
                &["login", "jira"],
                Command::Login {
                    service: Service::Jira,
                    token_stdin: false,
                },
            ),
            (
                &["login", "github", "--token-stdin"],
                Command::Login {
                    service: Service::Github,
                    token_stdin: true,
                },
            ),
            (
                &["logout", "jira"],
                Command::Logout {
                    service: Service::Jira,
                },
            ),
            (
                &["logout", "github"],
                Command::Logout {
                    service: Service::Github,
                },
            ),
        ];

        for (args, expected) in cases {
            let cli = parse(args).expect("should parse");

            assert_eq!(cli.command, Some(expected), "{args:?}");
        }
    }

    #[test]
    fn login_needs_a_known_service() {
        let missing = parse(&["login"]).expect_err("should fail");
        let unknown = parse(&["login", "gitlab"]).expect_err("should fail");

        assert_eq!(missing.kind(), ErrorKind::MissingRequiredArgument);
        assert_eq!(unknown.kind(), ErrorKind::InvalidValue);
    }

    #[test]
    fn flags_are_accepted_after_a_command() {
        let demo = parse(&["stop", "--demo"]).expect("should parse");
        let profile = parse(&["login", "jira", "--profile", "work"]).expect("should parse");

        assert!(demo.demo);
        assert_eq!(demo.command, Some(Command::Stop { force: false }));
        assert_eq!(profile.profile.as_deref(), Some("work"));
    }

    #[test]
    fn demo_and_profile_conflict_in_any_position() {
        let cases: [&[&str]; 4] = [
            &["--demo", "--profile", "work", "stop"],
            &["stop", "--demo", "--profile", "work"],
            &["--demo", "stop", "--profile", "work"],
            &["--profile", "work", "stop", "--demo"],
        ];

        for args in cases {
            let error = parse(args).expect_err("should fail");

            assert_eq!(error.kind(), ErrorKind::ArgumentConflict, "{args:?}");
        }
    }
}
