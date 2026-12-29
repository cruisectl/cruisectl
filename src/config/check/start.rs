//! The checks for how the app of a repo starts.

use std::time::Duration;

use toml::de::DeTable;

use super::Checker;
use crate::config::{AppAddress, AppSettings, PORT_OF_STORY};
use crate::pty::{FIRST_LOCAL_PORT, PROXY_PORT};

const USUAL_MINUTES: u32 = 20;
/// The setup, the start and the agent share them, so with less the agent has no time left.
const LEAST_MINUTES: u32 = 5;

impl Checker<'_> {
    pub(super) fn app(
        &mut self,
        repo: &DeTable<'_>,
        local_port: Option<u16>,
    ) -> Option<AppSettings> {
        let start = self.start(repo);
        let ready = self.ready(repo, local_port);
        let minutes = self.limit(repo, "try_minutes", LEAST_MINUTES..=120, USUAL_MINUTES);
        Some(AppSettings {
            start: start?,
            ready,
            limit: Duration::from_secs(60 * u64::from(minutes)),
        })
    }

    fn start(&mut self, repo: &DeTable<'_>) -> Option<String> {
        let (start, at) = self.text(repo, "start")?;
        if start.trim().is_empty() {
            let message = "\"start\" has no command. Write one, like \"npm run dev\", or take the \
                           line out.";
            self.report(at, message);
            return None;
        }
        Some(start)
    }

    fn ready(&mut self, repo: &DeTable<'_>, local_port: Option<u16>) -> Option<AppAddress> {
        let (written, at) = self.text(repo, "ready")?;
        if !repo.contains_key("start") {
            let message = "\"ready\" needs \"start\", the command that starts the app.";
            self.report(at, message);
            return None;
        }
        let Some(address) = address(&written) else {
            let message = format!(
                "\"ready\" must be an address of the app on localhost with its port, like \
                 \"http://localhost:${PORT_OF_STORY}/health\"."
            );
            self.report(at, message);
            return None;
        };
        // Both lead out of the sandbox, so the app would seem ready without being there.
        if address.port == Some(PROXY_PORT) {
            let message = format!(
                "\"ready\" can't have the port {PROXY_PORT}, which cruisectl needs itself. Let \
                 the app use another one."
            );
            self.report(at, message);
            return None;
        }
        if address.port.is_some() && address.port == local_port {
            let message = "\"ready\" can't have the port of \"local_port\", because your computer \
                           answers there and not the app. Let the app use another one.";
            self.report(at, message);
            return None;
        }
        Some(address)
    }
}

/// `None` if it could be anywhere but at `localhost`, or if a request can't have it as it is.
fn address(written: &str) -> Option<AppAddress> {
    let rest = written.strip_prefix("http://localhost:")?;
    let (port, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let is_of_story =
        port.strip_prefix('$') == Some(PORT_OF_STORY) || port == format!("${{{PORT_OF_STORY}}}");
    let port = if is_of_story {
        None
    } else {
        let is_number = port.bytes().all(|byte| byte.is_ascii_digit());
        let port = port.parse().ok().filter(|_| is_number);
        Some(port.filter(|port| *port >= FIRST_LOCAL_PORT)?)
    };
    let is_plain = |byte: u8| byte.is_ascii_graphic() && !matches!(byte, b'#' | b'$');
    let path = if path.is_empty() { "/" } else { path };
    path.bytes().all(is_plain).then(|| AppAddress {
        port,
        path: path.into(),
    })
}

#[cfg(test)]
#[path = "start_tests.rs"]
mod tests;
