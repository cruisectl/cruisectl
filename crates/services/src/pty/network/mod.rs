//! The only way out of a sandbox.
//!
//! A sandbox has a network of its own with nothing in it. If something in there may
//! reach a service, it finds a proxy at [`PROXY_PORT`] of its own computer. Nobody in the
//! sandbox runs that: a helper of ours makes the listening socket before the agent
//! starts, hands it to the engine, and ends. So the agent can talk to the proxy, but
//! it has nothing that leads anywhere else.
//!
//! The proxy takes only encrypted connections to the hosts on the list of this step.
//! It looks up the name itself, refuses every address that isn't on the internet,
//! and connects to the address that it has checked. The name inside of the
//! connection has to be the same, since many hosts can share one address. That also
//! counts for the second first message that a server can ask for.
//!
//! **A host on the list can still receive data.** The proxy can't look into the
//! connections.
//!
//! A model on this computer is reached at a port of its own, and there the proxy reads
//! all that is asked. See `model.rs`.

mod direct;
mod hello;
mod model;
mod outside;
mod places;
mod proxy;
mod question;
mod request;
mod way_out;

use std::sync::{Arc, Mutex, PoisonError};

pub(super) use direct::Direct;
pub(crate) use outside::{Internet, Outside};
pub use way_out::open_network;
pub(super) use way_out::{Open, WayOut};

/// Where the proxy listens in the sandbox. The system gives this port to nobody who
/// doesn't ask for it by its number.
pub const PROXY_PORT: u16 = 61_217;
/// Programs of users can't listen below, but services of the system do.
pub const FIRST_LOCAL_PORT: u16 = 1024;
/// How many different refusals are kept. A program could try any number.
const MOST_REFUSALS: usize = 20;

/// What a program in the sandbox may reach. By default nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Network {
    /// Exactly these, on port 443. Those that aren't [`is_host`] are never reached.
    pub hosts: Vec<String>,
    /// A port of this computer, such as that of a database for tests. In the sandbox
    /// it has the same number.
    pub local_port: Option<u16>,
    pub model: Option<LocalModel>,
    /// On macOS, whether it can start servers on localhost. It then also reaches all those of
    /// the user, since there is only one localhost, and others in the network may reach its own
    /// servers. On Linux, the sandbox always has a localhost for itself.
    pub open_localhost: bool,
}

/// A model of a server on this computer that runs models, such as Ollama. Only this one
/// can be asked, and nothing else of the server.
///
/// Such a server can also hand on the texts to a model on the internet. Whoever makes
/// this has to know that it doesn't do that with this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalModel {
    /// Of 127.0.0.1. In the sandbox it has the same number.
    pub port: u16,
    /// Exactly as the server calls it, such as `qwen3:8b`. Only letters, digits and
    /// `.:-_/`.
    pub name: String,
}

impl Network {
    /// The variables that show programs the way to the proxy. Servers in the
    /// sandbox itself are reached without it.
    pub(super) fn variables(&self) -> Vec<(String, String)> {
        if self.hosts.is_empty() {
            return Vec::new();
        }
        variables(&format!("http://127.0.0.1:{PROXY_PORT}"))
    }

    /// Whether each port in the sandbox leads to one place only.
    fn is_clear(&self) -> bool {
        self.model.as_ref().is_none_or(|LocalModel { port, name }| {
            *port >= FIRST_LOCAL_PORT
                && *port != PROXY_PORT
                && Some(*port) != self.local_port
                && request::is_plain(name)
        })
    }

    fn is_closed(&self) -> bool {
        self.hosts.is_empty() && self.local_port.is_none() && self.model.is_none()
    }
}

/// Those with which programs find this proxy, but reach their own computer without it.
fn variables(proxy: &str) -> Vec<(String, String)> {
    let mut all = Vec::new();
    for name in ["HTTPS_PROXY", "HTTP_PROXY"] {
        all.push((name.into(), proxy.into()));
        all.push((name.to_ascii_lowercase(), proxy.into()));
    }
    for name in ["NO_PROXY", "no_proxy"] {
        all.push((name.into(), "localhost,127.0.0.1,::1".into()));
    }
    all
}

/// Whether this can be the name of a host on the internet, in lowercase. An address
/// is none, and neither is a pattern.
pub fn is_host(name: &str) -> bool {
    let is_part = |part: &str| {
        let is_right = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        !part.is_empty()
            && part.len() <= 63
            && part.chars().all(is_right)
            && !part.starts_with('-')
            && !part.ends_with('-')
    };
    let last = name.rsplit('.').next().unwrap_or_default();
    name.len() <= 253
        && name.contains('.')
        && name.split('.').all(is_part)
        && last.starts_with(|c: char| c.is_ascii_lowercase())
}

/// What the proxy didn't let through, as short sentences without a full stop. They
/// are safe to show, but a program can ask for any name.
#[derive(Clone, Default)]
pub(crate) struct Refusals(Arc<Mutex<Vec<String>>>);

impl Refusals {
    fn add(&self, text: &str) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if all.len() < MOST_REFUSALS && !all.iter().any(|one| one == text) {
            all.push(text.into());
        }
    }

    pub fn all(&self) -> Vec<String> {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.clone()
    }
}

#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod made_up;
#[cfg(test)]
pub(crate) mod tests;
