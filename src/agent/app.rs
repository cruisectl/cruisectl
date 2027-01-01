//! Starts the app of a repo in the sandbox, to see whether an agent could try it out.

use std::time::Duration;

use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::follow::{Cut, follow};
use super::memory::out_of_memory;
use super::passed::without_codes;
use super::watch::Limit;
use super::words::readable;
use super::{AgentPlace, Runner};
use crate::config::{AppSettings, PORT_OF_STORY};
use crate::domain::work::OutOfMemory;
use crate::pty::{Access, Tail};

const SCRIPT: &str = include_str!("app.sh");
/// In bytes. A log of this size becomes the older half, and a new one begins. Both can get up to
/// a megabyte bigger, so together they stay below 10 MB.
const HALF_A_LOG: usize = 3_900_000;
/// More than the script ever says.
const MOST_OUTPUT: usize = 64 * 1024;
/// The script holds its own limit. This is for one that hangs.
const SPARE: Duration = Duration::from_secs(30);

const NOT_ON_MACOS: &str = "On macOS, cruisectl can't start an app to try it yet. The settings of \
    this repo name one with \"start\", so no agent works there by itself.";

/// Why no app can be tried on this computer. The script finds what the app has started in what
/// only Linux tells.
pub(super) fn check_system(is_macos: bool, tries_app: bool) -> Result<(), String> {
    if is_macos && tries_app {
        return Err(NOT_ON_MACOS.into());
    }
    Ok(())
}

/// How the first start of an app went. It doesn't run any more.
///
/// It has no `Debug`, because all text in it comes from the code of the repo.
pub enum AppStart {
    /// It answered after so many seconds. Without an address, it went on for some seconds, or
    /// ended without a fault.
    Ready {
        seconds: u64,
    },
    /// It ended by itself, with this code unless a signal ended all of it.
    Ended {
        code: Option<i32>,
        log: AppLog,
    },
    /// It ran, but gave no good answer in a quarter of the time.
    NotReady {
        /// What came back instead, as a short sentence without a full stop.
        why: String,
        log: AppLog,
    },
    /// It didn't get ready, and the system ended something of it because the memory ran out.
    /// So nobody knows how the app is.
    OutOfMemory(OutOfMemory),
    Stopped,
}

/// What helps to find out why an app doesn't start.
pub struct AppLog {
    /// The end of what it wrote, safe to show.
    pub output: String,
    /// What it wanted to reach and wasn't allowed to, or couldn't, as short sentences without a
    /// full stop.
    pub blocked: Vec<String>,
}

/// The text of a script for bash with the commands `start`, `stop`, `restart` and `log`. It
/// belongs into the same sandbox as the agent that tries the app: only there it finds the app.
///
/// `start` waits until the app is ready, also if it runs already. If it isn't, that fails, and it
/// says why and the end of the log. `stop` ends all that the app has started.
/// The log lies in the temporary folder, and only its end is kept.
pub fn app_script(app: &AppSettings) -> String {
    let patience = (app.limit / 4).as_secs();
    let (port, path) = app.ready.as_ref().map_or_else(Default::default, |ready| {
        let port = ready.port.map(|port| port.to_string());
        let port = port.unwrap_or_else(|| format!("\"${PORT_OF_STORY}\""));
        (port, quoted(&ready.path))
    });
    format!(
        "command_of_app={}\nport={port}\npath={path}\npatience={patience}\n\
         half_a_log={HALF_A_LOG}\n\n{SCRIPT}",
        quoted(&app.start)
    )
}

/// As one word for bash that means nothing else.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

impl Runner {
    /// Starts the app as the tests run, waits until it is ready and ends it. No agent takes
    /// part, so an app that doesn't start costs nothing. It ends only when nothing of the app
    /// runs any more.
    ///
    /// What the app says is no proof that it works.
    pub async fn try_start(
        &self,
        place: &AgentPlace,
        app: &AppSettings,
        stop: CancellationToken,
    ) -> Result<AppStart, String> {
        check_system(cfg!(target_os = "macos"), true)?;
        if stop.is_cancelled() {
            return Ok(AppStart::Stopped);
        }
        let needs_port = app.ready.as_ref().is_some_and(|ready| ready.port.is_none());
        if needs_port
            && !place
                .variables
                .iter()
                .any(|(name, _)| name == PORT_OF_STORY)
        {
            return Err("The story has no port of its own, which \"ready\" needs.".into());
        }
        let args = ["-c", &app_script(app), "app", "start"].map(Into::into);
        let limits = place.limits(None, Access::Write, place.network.clone());
        let launch = self.launch("/bin/bash", args.into(), place, limits);
        let started = self.start(move || Ok((launch, Vec::new()))).await;
        let piped = started.map_err(|refusal| refusal.to_string())?;
        let begin = Instant::now();
        let mut watch = self.watch(place, app.limit / 4 + SPARE, None);
        let mut output = Tail::new(MOST_OUTPUT);
        let followed = follow(&piped, &mut watch, &stop, |piece, _| {
            output.add(piece);
            true
        });
        let followed = followed.await;
        if followed.is_left {
            return Err("Some processes of the app could not be ended.".into());
        }
        let is_ready = followed.cut.is_none() && followed.code == Some(0);
        let is_stopped = matches!(followed.cut, Some(Cut::Stopped));
        if !is_ready
            && !is_stopped
            && let Some(full) = out_of_memory(&piped).await
        {
            return Ok(AppStart::OutOfMemory(full));
        }
        // A terminal ends its lines like this.
        let said = output.text().replace("\r\n", "\n");
        let said = readable(&without_codes(&said));
        let (first, rest) = said.split_once('\n').unwrap_or((&said, ""));
        let log = AppLog {
            output: rest.into(),
            blocked: piped.blocked(),
        };
        match (followed.cut, followed.code) {
            (Some(Cut::Stopped), _) => Ok(AppStart::Stopped),
            (Some(Cut::Limit(Limit::Room)), _) => {
                Err("The disk is nearly full, so the app was ended.".into())
            }
            (Some(Cut::Limit(_)), _) => {
                Err("It took too long to find out whether the app is ready.".into())
            }
            (None, Some(4)) => {
                let why = first.split_once(": ").map_or(first, |(_, why)| why);
                let why = why.trim_end_matches('.').into();
                Ok(AppStart::NotReady { why, log })
            }
            (None, Some(0)) => Ok(AppStart::Ready {
                seconds: begin.elapsed().as_secs(),
            }),
            (None, Some(3)) => Ok(AppStart::Ended {
                code: code_in(first),
                log,
            }),
            (None, _) if first.is_empty() => {
                let errors = readable(&without_codes(&piped.errors().await));
                Err(format!("The app could not be started. {}", errors.trim())
                    .trim()
                    .into())
            }
            (None, _) => Err(first.into()),
        }
    }
}

/// The script says it in its first line.
fn code_in(line: &str) -> Option<i32> {
    let code = line.strip_prefix("The app ended with the code ")?;
    code.strip_suffix('.')?.parse().ok()
}
